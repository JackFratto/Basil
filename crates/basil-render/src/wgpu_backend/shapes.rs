//! Meshes on the GPU.
//!
//! A building has thousands of different parts, and in a browser each draw costs a few
//! microseconds however little it draws. So most shapes are merged into a few large buffers,
//! drawn in one go: each vertex names its element, and the shader looks up where that element is
//! and how it looks in a table (a texture, since WebGL2 has no storage buffers) that is written
//! every frame. An element that isn't drawn is marked so in the table, and its triangles
//! collapse.
//!
//! Merging takes a copy of the triangles for each use, so a shape with many vertices in all its
//! uses together gets buffers of its own and is drawn with instancing. So does see-through
//! glass, which is blended in order of distance.

use crate::mesh::{SolidVertex, Surface};
use crate::{BoxInstance, FrameData, Solids};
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

/// An element in the table.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Element {
    instance: BoxInstance,
    /// 0 when it isn't drawn, or one more than its [`Set`].
    set: f32,
}

/// A shape's own buffers.
struct Buffers {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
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

/// Many shapes in one pair of buffers.
struct Chunk {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    vertex_count: usize,
    index_count: usize,
    vertex_capacity: usize,
    index_capacity: usize,
    /// Added in this frame, and not uploaded yet.
    new_vertices: Vec<MergedVertex>,
    new_indices: Vec<u32>,
    /// Whether anything in it is drawn as [`Set::Opaque`], and as [`Set::Ghosts`].
    drawn: [bool; 2],
}

/// Buffers ready to draw, once a pipeline is set.
pub(super) struct Draw<'a> {
    vertices: &'a wgpu::Buffer,
    indices: &'a wgpu::Buffer,
    count: u32,
}

impl Draw<'_> {
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, instances: Range<u32>) {
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.count, 0, instances);
    }
}

/// Instances drawn by themselves: boxes (`None`), or a shape by its [`Mesh::data_id`].
type Direct = (Option<usize>, Range<u32>);

pub(super) struct Shapes {
    /// By [`Mesh::data_id`].
    by_id: HashMap<usize, Shape>,
    chunks: Vec<Chunk>,
    elements: Vec<Element>,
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
                direct.push((None, instances));
                continue;
            };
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
                direct.push((Some(id), instances));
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
            for instance in &solids[instances.start as usize..instances.end as usize] {
                let copy = &shape.copies[shape.placed];
                shape.placed += 1;
                self.elements[copy.element] = Element {
                    instance: *instance,
                    set: set as u8 as f32 + 1.0,
                };
                self.chunks[copy.chunk].drawn[set as usize] = true;
            }
        }
        direct
    }

    fn upload_table(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        if self.elements.is_empty() {
            return false;
        }
        let rows = self.elements.len().div_ceil(ROW);
        let replace = rows > self.table.height() as usize;
        if replace {
            let height = rows.next_power_of_two().min(self.most_elements / ROW);
            self.table = table(device, height as u32);
        }
        // Whole rows are written. The rest of the last one is padding, not elements.
        let used = self.elements.len();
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
        self.elements.truncate(used);
        replace
    }

    /// What of `set` is drawn by itself.
    pub fn direct(&self, set: Set) -> &[Direct] {
        &self.direct[set as usize]
    }

    /// The buffers of a shape in [`Shapes::direct`].
    pub fn own(&self, id: usize) -> Option<Draw<'_>> {
        let own = self.by_id.get(&id)?.own.as_ref()?;
        Some(Draw {
            vertices: &own.vertices,
            indices: &own.indices,
            count: own.count,
        })
    }

    /// The merged buffers with something of `set` in them.
    pub fn merged(&self, set: Set) -> impl Iterator<Item = Draw<'_>> {
        let drawn = move |c: &&Chunk| c.drawn.get(set as usize).is_some_and(|drawn| *drawn);
        self.chunks.iter().filter(drawn).map(|c| Draw {
            vertices: &c.vertices,
            indices: &c.indices,
            count: c.index_count as u32,
        })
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
        }
    }
}

/// Adds a copy of `surface` to the last chunk, or to a new one if it doesn't fit. Returns which.
fn add(chunks: &mut Vec<Chunk>, device: &wgpu::Device, surface: &Surface, element: u32) -> usize {
    let (vertices, indices) = (surface.vertices.len(), surface.indices.len());
    if !chunks.last().is_some_and(|c| c.fits(vertices, indices)) {
        chunks.push(Chunk::new(
            device,
            vertices.max(CHUNK_VERTICES),
            indices.max(CHUNK_INDICES),
        ));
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
    chunk.vertex_count += vertices;
    chunk.index_count += indices;
    last
}

impl Chunk {
    fn new(device: &wgpu::Device, vertex_capacity: usize, index_capacity: usize) -> Chunk {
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
            vertex_count: 0,
            index_count: 0,
            vertex_capacity,
            index_capacity,
            new_vertices: Vec::new(),
            new_indices: Vec::new(),
            drawn: [false; 2],
        }
    }

    fn fits(&self, vertices: usize, indices: usize) -> bool {
        self.vertex_count + vertices <= self.vertex_capacity
            && self.index_count + indices <= self.index_capacity
    }

    fn upload(&mut self, queue: &wgpu::Queue) {
        if self.new_indices.is_empty() {
            return;
        }
        let vertices = std::mem::take(&mut self.new_vertices);
        let indices = std::mem::take(&mut self.new_indices);
        let offset = (self.vertex_count - vertices.len()) * size_of::<MergedVertex>();
        queue.write_buffer(
            &self.vertices,
            offset as u64,
            bytemuck::cast_slice(&vertices),
        );
        let offset = (self.index_count - indices.len()) * size_of::<u32>();
        queue.write_buffer(&self.indices, offset as u64, bytemuck::cast_slice(&indices));
    }
}
