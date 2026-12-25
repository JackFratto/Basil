//! Meshes on the GPU.
//!
//! A building has thousands of different parts, and in a browser each draw costs a few
//! microseconds however little it draws. So most shapes are merged into a few large buffers,
//! drawn in one go: each vertex names its element, and the shader looks up where that element is
//! and how it looks in a table (a texture, since WebGL2 has no storage buffers) that is written
//! every frame. An element that isn't drawn is marked so in the table, and its triangles
//! collapse. Outlines work the same way: a merged buffer holds the edges of its shapes, each one
//! drawn as an instance of a stroke.
//!
//! Merging takes a copy of the triangles for each use, so a shape with many vertices in all its
//! uses together gets buffers of its own and is drawn with instancing. So does see-through
//! glass, which is blended in order of distance.

use crate::edges::Edge;
use crate::mesh::{SolidVertex, Surface};
use crate::{BoxInstance, FrameData, MeshPen, Solids};
use basil_core::Mesh;
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::ops::Range;
use wgpu::util::DeviceExt;

/// A shape is merged while all its uses together have at most this many vertices.
const MERGED_VERTICES: usize = 4096;
/// The size of a merged buffer. A shape larger than this gets one to itself.
const CHUNK_VERTICES: usize = 1 << 16;
const CHUNK_INDICES: usize = 3 << 16;
const CHUNK_EDGES: usize = 3 << 14;
/// Elements in a row of the table (as in `shaders.wgsl`).
const ROW: usize = 256;
/// Texels that hold one element.
const TEXELS: u32 = (size_of::<Element>() / 16) as u32;

/// Which solids of a frame to draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Set {
    Opaque,
    Ghosts,
    Glass,
}

/// A vertex in a merged buffer.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct MergedVertex {
    solid: SolidVertex,
    /// The row of the table that says where this copy of the shape is.
    element: u32,
}

/// An edge in a merged buffer.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct MergedEdge {
    edge: Edge,
    element: u32,
}

/// An element in the table.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Element {
    instance: BoxInstance,
    /// 0 when it isn't drawn, or one more than its [`Set`].
    set: f32,
    pen: MeshPen,
}

/// A shape's own buffers.
struct Buffers {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
    /// Four corners of a stroke for each edge, and their triangles.
    edges: wgpu::Buffer,
    edge_indices: wgpu::Buffer,
    edge_count: u32,
}

/// A copy of a shape in a merged buffer.
struct Copy {
    element: usize,
    chunk: usize,
}

struct Shape {
    mesh: Mesh,
    /// Vertices and indices of its surface, once that has been built.
    counts: Option<(usize, usize)>,
    own: Option<Buffers>,
    copies: Vec<Copy>,
    /// Times it is drawn in this frame, apart from as glass, and how many have a copy so far.
    uses: usize,
    placed: usize,
}

/// Many shapes in one set of buffers.
pub(super) struct Chunk {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    vertex_count: usize,
    index_count: usize,
    edges: wgpu::Buffer,
    edge_count: usize,
    vertex_capacity: usize,
    index_capacity: usize,
    edge_capacity: usize,
    /// Added in this frame, and not uploaded yet.
    new_vertices: Vec<MergedVertex>,
    new_indices: Vec<u32>,
    new_edges: Vec<MergedEdge>,
    /// Whether anything in it is drawn as [`Set::Opaque`], and as [`Set::Ghosts`].
    drawn: [bool; 2],
}

/// Instances drawn by themselves.
pub(super) struct Direct {
    /// The shape's [`Mesh::data_id`], or `None` for boxes.
    pub shape: Option<usize>,
    /// Where they are among the set's instances.
    pub instances: Range<u32>,
    /// Where the first of them is in [`Shapes::loose`], if they are meshes.
    loose: u32,
}

pub(super) struct Shapes {
    /// By [`Mesh::data_id`].
    by_id: HashMap<usize, Shape>,
    chunks: Vec<Chunk>,
    /// The elements that merged copies name: each keeps its row of the table between frames.
    elements: Vec<Element>,
    /// The other meshes in this frame. Their rows come after those.
    loose: Vec<Element>,
    table: wgpu::Texture,
    most_elements: usize,
    /// Vertices in the chunks, and those of shapes that are gone.
    merged: usize,
    dead: usize,
    /// By [`Set`].
    direct: [Vec<Direct>; 3],
}

impl Shapes {
    pub fn new(device: &wgpu::Device) -> Shapes {
        Shapes {
            by_id: HashMap::new(),
            chunks: Vec::new(),
            elements: Vec::new(),
            loose: Vec::new(),
            table: table(device, 1),
            most_elements: device.limits().max_texture_dimension_2d as usize * ROW,
            merged: 0,
            dead: 0,
            direct: Default::default(),
        }
    }

    /// The table of elements, for the shaders.
    pub fn table(&self) -> wgpu::TextureView {
        self.table
            .create_view(&wgpu::TextureViewDescriptor::default())
    }

    /// Gets the meshes in `frame` ready to draw. True if the table was replaced, and has to be
    /// bound again.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: &FrameData,
    ) -> bool {
        self.count_uses(frame);
        for element in &mut self.elements {
            element.set = 0.0;
        }
        for chunk in &mut self.chunks {
            chunk.drawn = [false; 2];
        }
        self.loose.clear();
        self.direct = [
            self.place(device, &frame.boxes, Set::Opaque),
            self.place(device, &frame.ghosts, Set::Ghosts),
            self.place(device, &frame.glass, Set::Glass),
        ];
        for chunk in &mut self.chunks {
            chunk.upload(queue);
        }
        self.upload_table(device, queue)
    }

    fn count_uses(&mut self, frame: &FrameData) {
        for shape in self.by_id.values_mut() {
            (shape.uses, shape.placed) = (0, 0);
        }
        let mut new = false;
        for (solids, uses) in [(&frame.boxes, 1), (&frame.ghosts, 1), (&frame.glass, 0)] {
            for run in &solids.runs {
                let Some(mesh) = &run.mesh else { continue };
                let shape = self.by_id.entry(mesh.data_id()).or_insert_with(|| {
                    new = true;
                    Shape {
                        mesh: mesh.clone(),
                        counts: None,
                        own: None,
                        copies: Vec::new(),
                        uses: 0,
                        placed: 0,
                    }
                });
                shape.uses += run.count as usize * uses;
            }
        }
        // New shapes often replace old ones: let go of those that only this cache still holds.
        if new {
            let dead = &mut self.dead;
            self.by_id.retain(|_, shape| {
                let keep = shape.mesh.copies() > 1;
                if !keep {
                    *dead += shape.copies.len() * shape.counts.map_or(0, |(vertices, _)| vertices);
                }
                keep
            });
            // Start the merged buffers again once most of what they hold is gone.
            if self.dead * 2 > self.merged {
                self.chunks.clear();
                self.elements.clear();
                (self.merged, self.dead) = (0, 0);
                for shape in self.by_id.values_mut() {
                    shape.copies.clear();
                }
            }
        }
    }

    /// Finds or makes what each run of `solids` is drawn from. Returns those drawn by themselves.
    fn place(&mut self, device: &wgpu::Device, solids: &Solids, set: Set) -> Vec<Direct> {
        let mut direct = Vec::new();
        let mut first = 0;
        for run in &solids.runs {
            let instances = first..first + run.count;
            first = instances.end;
            let Some(mesh) = &run.mesh else {
                direct.push(Direct {
                    shape: None,
                    instances,
                    loose: 0,
                });
                continue;
            };
            let elements = instances.clone().map(|i| Element {
                instance: solids[i as usize],
                set: f32::from(set as u8) + 1.0,
                pen: solids.pens.get(i as usize).copied().unwrap_or_default(),
            });
            let id = mesh.data_id();
            let shape = self
                .by_id
                .get_mut(&id)
                .expect("count_uses adds every shape in the frame");
            let mut surface = None;
            let (vertices, indices) = *shape.counts.get_or_insert_with(|| {
                let built = surface.insert(Surface::build(mesh));
                (built.vertices.len(), built.indices.len())
            });
            if indices == 0 {
                // Nothing but slivers.
                continue;
            }
            let missing = shape.uses.saturating_sub(shape.copies.len());
            let merge = set != Set::Glass
                && shape.uses * vertices <= MERGED_VERTICES.max(vertices)
                && self.elements.len() + missing <= self.most_elements;
            if !merge {
                if shape.own.is_none() {
                    let surface = surface.unwrap_or_else(|| Surface::build(mesh));
                    shape.own = Some(Buffers::new(device, &surface));
                }
                direct.push(Direct {
                    shape: Some(id),
                    instances: instances.clone(),
                    loose: self.loose.len() as u32,
                });
                self.loose.extend(elements);
                continue;
            }
            if missing > 0 {
                let surface = surface.unwrap_or_else(|| Surface::build(mesh));
                for _ in 0..missing {
                    let element = self.elements.len();
                    self.elements.push(Element::zeroed());
                    let chunk = add(&mut self.chunks, device, &surface, element as u32);
                    shape.copies.push(Copy { element, chunk });
                    self.merged += vertices;
                }
            }
            for element in elements {
                let copy = &shape.copies[shape.placed];
                shape.placed += 1;
                self.elements[copy.element] = element;
                self.chunks[copy.chunk].drawn[set as usize] = true;
            }
        }
        direct
    }

    fn upload_table(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        // The loose elements follow the kept ones, for this frame only.
        let kept = self.elements.len();
        self.elements.extend_from_slice(&self.loose);
        self.elements.truncate(self.most_elements);
        if self.elements.is_empty() {
            return false;
        }
        let rows = self.elements.len().div_ceil(ROW);
        let replace = rows > self.table.height() as usize;
        if replace {
            let height = rows.next_power_of_two().min(self.most_elements / ROW);
            self.table = table(device, height as u32);
        }
        // Whole rows are written, so the last one is padded.
        self.elements.resize(rows * ROW, Element::zeroed());
        queue.write_texture(
            self.table.as_image_copy(),
            bytemuck::cast_slice(&self.elements),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some((ROW * size_of::<Element>()) as u32),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: self.table.width(),
                height: rows as u32,
                depth_or_array_layers: 1,
            },
        );
        self.elements.truncate(kept);
        replace
    }

    /// What of `set` is drawn by itself.
    pub fn direct(&self, set: Set) -> &[Direct] {
        &self.direct[set as usize]
    }

    /// Draws a shape's triangles for `instances` of the instance buffer.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, shape: usize, instances: Range<u32>) {
        if let Some(own) = self.own(shape) {
            pass.set_vertex_buffer(0, own.vertices.slice(..));
            pass.set_index_buffer(own.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..own.count, 0, instances);
        }
    }

    /// Draws the edges of the meshes in `direct`.
    pub fn draw_edges(&self, pass: &mut wgpu::RenderPass<'_>, direct: &Direct) {
        if let Some(own) = direct.shape.and_then(|id| self.own(id))
            && own.edge_count > 0
        {
            // The shader finds an instance's element by its number.
            let first = self.elements.len() as u32 + direct.loose;
            let count = direct.instances.end - direct.instances.start;
            pass.set_vertex_buffer(0, own.edges.slice(..));
            pass.set_index_buffer(own.edge_indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..own.edge_count * 6, 0, first..first + count);
        }
    }

    fn own(&self, shape: usize) -> Option<&Buffers> {
        self.by_id.get(&shape)?.own.as_ref()
    }

    /// The merged buffers with something of `set` in them.
    pub fn merged(&self, set: Set) -> impl Iterator<Item = &Chunk> {
        let drawn = move |c: &&Chunk| c.drawn.get(set as usize).is_some_and(|drawn| *drawn);
        self.chunks.iter().filter(drawn)
    }
}

fn table(device: &wgpu::Device, height: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("mesh elements"),
        size: wgpu::Extent3d {
            width: ROW as u32 * TEXELS,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

impl Buffers {
    fn new(device: &wgpu::Device, surface: &Surface) -> Buffers {
        let buffer = |label, contents, usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        let strokes: Vec<Edge> = surface.edges.iter().flat_map(|e| [*e; 4]).collect();
        let stroke_indices: Vec<[u32; 6]> = (0..surface.edges.len() as u32)
            .map(|i| [0, 1, 2, 0, 2, 3].map(|corner| i * 4 + corner))
            .collect();
        Buffers {
            vertices: buffer(
                "mesh vertices",
                bytemuck::cast_slice(&surface.vertices),
                wgpu::BufferUsages::VERTEX,
            ),
            indices: buffer(
                "mesh indices",
                bytemuck::cast_slice(&surface.indices),
                wgpu::BufferUsages::INDEX,
            ),
            count: surface.indices.len() as u32,
            edges: buffer(
                "mesh edges",
                bytemuck::cast_slice(&strokes),
                wgpu::BufferUsages::VERTEX,
            ),
            edge_indices: buffer(
                "mesh edge indices",
                bytemuck::cast_slice(&stroke_indices),
                wgpu::BufferUsages::INDEX,
            ),
            edge_count: surface.edges.len() as u32,
        }
    }
}

/// Adds a copy of `surface` to the last chunk, or to a new one if it doesn't fit. Returns which.
fn add(chunks: &mut Vec<Chunk>, device: &wgpu::Device, surface: &Surface, element: u32) -> usize {
    if !chunks.last().is_some_and(|c| c.fits(surface)) {
        chunks.push(Chunk::new(device, surface));
    }
    let last = chunks.len() - 1;
    let chunk = &mut chunks[last];
    let base = chunk.vertex_count as u32;
    let vertex = |solid: &SolidVertex| MergedVertex {
        solid: *solid,
        element,
    };
    chunk
        .new_vertices
        .extend(surface.vertices.iter().map(vertex));
    chunk
        .new_indices
        .extend(surface.indices.iter().map(|i| i + base));
    let edge = |edge: &Edge| MergedEdge {
        edge: *edge,
        element,
    };
    chunk.new_edges.extend(surface.edges.iter().map(edge));
    chunk.vertex_count += surface.vertices.len();
    chunk.index_count += surface.indices.len();
    chunk.edge_count += surface.edges.len();
    last
}

impl Chunk {
    /// A chunk with room for `first`, and usually for much more.
    fn new(device: &wgpu::Device, first: &Surface) -> Chunk {
        let vertex_capacity = first.vertices.len().max(CHUNK_VERTICES);
        let index_capacity = first.indices.len().max(CHUNK_INDICES);
        let edge_capacity = first.edges.len().max(CHUNK_EDGES);
        let buffer = |label, size: usize, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        Chunk {
            vertices: buffer(
                "merged mesh vertices",
                vertex_capacity * size_of::<MergedVertex>(),
                wgpu::BufferUsages::VERTEX,
            ),
            indices: buffer(
                "merged mesh indices",
                index_capacity * size_of::<u32>(),
                wgpu::BufferUsages::INDEX,
            ),
            edges: buffer(
                "merged mesh edges",
                edge_capacity * size_of::<MergedEdge>(),
                wgpu::BufferUsages::VERTEX,
            ),
            vertex_count: 0,
            index_count: 0,
            edge_count: 0,
            vertex_capacity,
            index_capacity,
            edge_capacity,
            new_vertices: Vec::new(),
            new_indices: Vec::new(),
            new_edges: Vec::new(),
            drawn: [false; 2],
        }
    }

    fn fits(&self, surface: &Surface) -> bool {
        self.vertex_count + surface.vertices.len() <= self.vertex_capacity
            && self.index_count + surface.indices.len() <= self.index_capacity
            && self.edge_count + surface.edges.len() <= self.edge_capacity
    }

    /// Draws the triangles of every shape in it.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.index_count as u32, 0, 0..1);
    }

    /// Draws the edges of every shape in it.
    pub fn draw_edges(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.edge_count > 0 {
            pass.set_vertex_buffer(0, self.edges.slice(..));
            pass.draw(0..6, 0..self.edge_count as u32);
        }
    }

    fn upload(&mut self, queue: &wgpu::Queue) {
        if self.new_indices.is_empty() {
            return;
        }
        let vertices = std::mem::take(&mut self.new_vertices);
        let indices = std::mem::take(&mut self.new_indices);
        let edges = std::mem::take(&mut self.new_edges);
        let offset = (self.vertex_count - vertices.len()) * size_of::<MergedVertex>();
        queue.write_buffer(
            &self.vertices,
            offset as u64,
            bytemuck::cast_slice(&vertices),
        );
        let offset = (self.index_count - indices.len()) * size_of::<u32>();
        queue.write_buffer(&self.indices, offset as u64, bytemuck::cast_slice(&indices));
        if !edges.is_empty() {
            let offset = (self.edge_count - edges.len()) * size_of::<MergedEdge>();
            queue.write_buffer(&self.edges, offset as u64, bytemuck::cast_slice(&edges));
        }
    }
}
