//! The site's ground ([`basil_core::Voxels`]) as a mesh, in one of two styles, both cut from the
//! same surface (the triangles between column middles that picking uses too):
//!
//! - **Smooth**: the surface itself. Triangles share their vertices, whose normals come from the
//!   heights around them, so no edge shows.
//! - **Card**: an architect's site model. The part of each triangle at or above a level is a flat
//!   sheet at that level, and where the surface crosses the level stands a step, one sheet tall.
//!   Outlines are the surface's own contours, straight within each triangle, so the grid
//!   doesn't show in them.
//!
//! Materials meet along a line, not at the columns' square sides: a triangle whose corners differ
//! is split where the balance between the two around each corner tips over, so a curve painted
//! on the ground is drawn as one. A steep bank is in the material of the ground above it.
//!
//! Around the grid's border the model is cut, down to its base, and a span hanging over the ground
//! (an overhang) is a block of its own. Nothing is drawn twice in one place. A terrain that
//! hasn't been edited is drawn from its height field as columns
//! ([`basil_core::Terrain::voxelized`]), so editing it changes nothing but the edit. The mesh is
//! made in chunks of [`CHUNK`] × [`CHUNK`] squares, and an edit rebuilds only the chunks it
//! reaches ([`TerrainMesh::rebuilt`]).

use basil_core::Terrain;
use basil_core::voxels::{Voxels, spans};
use bytemuck::{Pod, Zeroable};
use glam::DVec3;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use ts_rs::TS;

/// The board the site is cut from (sRGB): the ground's first material.
pub const SITE_COLOR: [f32; 3] = [0.90, 0.89, 0.86];
/// Squares along each side of a chunk.
pub const CHUNK: u32 = 32;
/// A sheet of card reaches this much lower (meters) than its level, so ground lying on a level, as
/// near as its whole millimetres tell, is a sheet and not the edge of one.
const CUT: f64 = 4e-4;
/// Heights are whole millimetres, so the ground they stand for is within half of one (meters).
const ROUNDING: f64 = 5e-4;
/// How much each node counts, from two before to two after, for what is around one: the balance
/// of materials, and the evened heights of a card model (sixteenths, along x and along y).
const AROUND: [f64; 5] = [1.0, 4.0, 6.0, 4.0, 1.0];
/// The least a node's own material outweighs another there: every column keeps some ground in
/// its own material, however thin what is painted.
const OWN: f64 = 0.1;
/// A bank this steep (rise over run) starts to show the material of the ground above it, and one
/// twice as steep shows only that, down to its foot.
const BANK: f64 = 1.25;
/// How far below the ground's surface its border is in the surface's own material (meters).
const SKIN: f64 = basil_core::voxels::SKIN as f64 / 1000.0;

/// How the ground is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum GroundStyle {
    /// Its surface, shaded.
    #[default]
    Smooth,
    /// A site model in card, with a sheet every `step` millimetres of height.
    Card { step: u32 },
}

impl GroundStyle {
    /// The sheets hosts offer (mm).
    pub const STEPS: [u32; 4] = [250, 500, 1000, 2000];
    /// The sheet a card model starts with (mm).
    pub const DEFAULT_STEP: u32 = 500;
    /// The thinnest and thickest sheet a card model can be cut from (mm).
    pub const RANGE: (u32, u32) = (50, 20_000);

    /// The height of a sheet (meters), if it is card.
    pub fn interval(self) -> Option<f64> {
        match self {
            GroundStyle::Smooth => None,
            GroundStyle::Card { step } => {
                Some(f64::from(step.clamp(GroundStyle::RANGE.0, GroundStyle::RANGE.1)) / 1000.0)
            }
        }
    }
}

/// A vertex of the terrain mesh, relative to [`TerrainMesh::origin`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct TerrainVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    /// sRGB.
    pub color: [f32; 3],
    /// The height of the ground's surface there. On a sheet of card that is up to a step higher,
    /// and it rises to the next level as the step up comes near, so that step can shade the sheet.
    /// On a side: its own height.
    pub ground: f32,
}

/// One chunk's triangles.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TerrainChunk {
    pub vertices: Vec<TerrainVertex>,
    pub indices: Vec<u32>,
}

/// The terrain as triangles for the GPU (see the [module docs](self)), built once and then
/// rebuilt a chunk at a time. Positions are relative to [`TerrainMesh::origin`] in f32
/// (ADR 0003), so they stay exact at survey coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct TerrainMesh {
    /// The columns' origin: the world position the vertices are relative to.
    pub origin: DVec3,
    /// Extent east and north (meters).
    pub size: [f32; 2],
    pub style: GroundStyle,
    /// Chunks along x, and along y.
    pub chunks_x: u32,
    pub chunks_y: u32,
    /// Row by row from the south-west, shared between frames and meshes until rebuilt.
    pub chunks: Vec<Arc<TerrainChunk>>,
}

impl TerrainMesh {
    /// The mesh of `t`'s ground: its columns, or its height field as columns.
    pub fn build(t: &Terrain, style: GroundStyle) -> TerrainMesh {
        match &t.voxels {
            Some(v) => TerrainMesh::from_voxels(v, style),
            None => TerrainMesh::from_voxels(&t.voxelized(), style),
        }
    }

    pub fn from_voxels(v: &Voxels, style: GroundStyle) -> TerrainMesh {
        let (chunks_x, chunks_y) = chunks(v);
        let chunks = (0..chunks_y)
            .flat_map(|cy| (0..chunks_x).map(move |cx| (cx, cy)))
            .map(|(cx, cy)| Arc::new(chunk(v, style, cx, cy)))
            .collect();
        TerrainMesh {
            origin: DVec3::from(v.origin),
            size: [
                (f64::from(v.columns) * v.size) as f32,
                (f64::from(v.rows) * v.size) as f32,
            ],
            style,
            chunks_x,
            chunks_y,
            chunks,
        }
    }

    /// This mesh with the chunks that a change to columns `region` (`[west, south, east,
    /// north]`, inclusive) reaches built again from `v`; the rest are shared.
    #[must_use]
    pub fn rebuilt(&self, v: &Voxels, region: [u32; 4]) -> TerrainMesh {
        if chunks(v) != (self.chunks_x, self.chunks_y) || DVec3::from(v.origin) != self.origin {
            return TerrainMesh::from_voxels(v, self.style);
        }
        // A column's change turns the normals at its neighbors and the balance of materials two
        // nodes away, and so every square with one of those for a corner: squares from three
        // before it to two after it. Squares are numbered from -1, so square `c` is in chunk
        // `(c + 1) / CHUNK`.
        let chunk_of = |c: i64, count: u32| ((c + 1).max(0) as u32 / CHUNK).min(count - 1);
        let [i0, j0, i1, j1] = region.map(i64::from);
        let mut next = self.clone();
        for cy in chunk_of(j0 - 3, self.chunks_y)..=chunk_of(j1 + 2, self.chunks_y) {
            for cx in chunk_of(i0 - 3, self.chunks_x)..=chunk_of(i1 + 2, self.chunks_x) {
                next.chunks[(cy * self.chunks_x + cx) as usize] =
                    Arc::new(chunk(v, self.style, cx, cy));
            }
        }
        next
    }

    /// Every vertex, all chunks together.
    pub fn vertex_count(&self) -> usize {
        self.chunks.iter().map(|c| c.vertices.len()).sum()
    }
}

/// Chunks along x and y: squares run from node -1 (on the border) to the last column's.
fn chunks(v: &Voxels) -> (u32, u32) {
    (
        (v.columns + 1).div_ceil(CHUNK),
        (v.rows + 1).div_ceil(CHUNK),
    )
}

fn chunk(v: &Voxels, style: GroundStyle, cx: u32, cy: u32) -> TerrainChunk {
    let (a0, b0) = (i64::from(cx * CHUNK) - 1, i64::from(cy * CHUNK) - 1);
    let a1 = (a0 + i64::from(CHUNK)).min(i64::from(v.columns));
    let b1 = (b0 + i64::from(CHUNK)).min(i64::from(v.rows));
    let mut m = Builder {
        v,
        nodes: Nodes::new(v, [a0, b0, a1, b1], style != GroundStyle::Smooth),
        sheets: style.interval().map(|interval| Sheets {
            interval,
            phase: v.origin[2].rem_euclid(interval),
        }),
        out: TerrainChunk::default(),
    };
    m.surface([a0, b0, a1, b1]);
    m.border([a0, b0, a1, b1]);
    m.overhangs([a0, b0, a1, b1]);
    m.out
}

/// A place on the surface: where it is (from the origin, meters), and how it is drawn there.
#[derive(Clone, Copy, Debug)]
struct Node {
    at: DVec3,
    normal: DVec3,
    color: [f32; 3],
}

impl Node {
    /// Between two places in one material.
    fn lerp(&self, other: &Node, t: f64) -> Node {
        Node {
            at: self.at.lerp(other.at, t),
            normal: self.normal.lerp(other.normal, t).normalize(),
            color: self.color,
        }
    }

    fn colored(self, color: [f32; 3]) -> Node {
        Node { color, ..self }
    }
}

/// The nodes a chunk's squares have for corners.
struct Nodes {
    west: i64,
    south: i64,
    across: usize,
    list: Vec<Node>,
    /// The material at each node (none over a column with no ground), with two rings around.
    materials: Vec<Option<u8>>,
}

impl Nodes {
    /// The corners of squares `[a0, b0]` up to `[a1, b1]` (exclusive).
    ///
    /// `evened`: with the heights evened out over their neighbors, as far as their rounding to a
    /// millimetre leaves open. Nearly level ground is plateaus a millimetre apart, whose edges
    /// follow the grid, and a sheet of card cut along one would too.
    fn new(v: &Voxels, [a0, b0, a1, b1]: [i64; 4], evened: bool) -> Nodes {
        // Positions, with a ring around for the normals.
        let wide = (a1 - a0 + 3) as usize;
        let at: Vec<DVec3> = (b0 - 1..=b1 + 1)
            .flat_map(|j| (a0 - 1..=a1 + 1).map(move |i| v.node(i, j)))
            .collect();
        let get = |i: i64, j: i64| at[(j - b0 + 1) as usize * wide + (i - a0 + 1) as usize];
        // The slope along `axis` between the nodes either side, averaged with the rows beside it
        // so that a bank running across the grid is shaded evenly (on the border, which has no
        // nodes beyond it, the ground runs level).
        let slope = |i: i64, j: i64, axis: usize| {
            let between = |(p, q): (DVec3, DVec3)| {
                let run = q[axis] - p[axis];
                if run > 0.0 { (q.z - p.z) / run } else { 0.0 }
            };
            let row = |k: i64| {
                between(if axis == 0 {
                    (get(i - 1, j + k), get(i + 1, j + k))
                } else {
                    (get(i + k, j - 1), get(i + k, j + 1))
                })
            };
            0.25 * row(-1) + 0.5 * row(0) + 0.25 * row(1)
        };
        let material = |i: i64, j: i64| {
            let (i, j) = v.node_column(i, j);
            spans(v.column(i, j)).next().map(|r| r.material)
        };
        let materials: Vec<Option<u8>> = (b0 - 2..=b1 + 2)
            .flat_map(|j| (a0 - 2..=a1 + 2).map(move |i| material(i, j)))
            .collect();
        let wide_m = (a1 - a0 + 5) as usize;
        // The heights evened along x, then along y.
        let across = (a1 - a0 + 1) as usize;
        let rows: Vec<f64> = if evened {
            let height: Vec<f64> = (b0 - 2..=b1 + 2)
                .flat_map(|j| (a0 - 2..=a1 + 2).map(move |i| f64::from(v.ground(i, j))))
                .collect();
            let evenly = |w: &[f64]| w.iter().zip(AROUND).map(|(h, k)| h * k).sum();
            height
                .chunks_exact(wide_m)
                .flat_map(|row| row.windows(AROUND.len()).map(evenly))
                .collect()
        } else {
            Vec::new()
        };
        let even = |i: i64, j: i64| {
            let p = get(i, j);
            if !evened {
                return p;
            }
            // (Sums of whole millimetres, so exact.)
            let first = (j - b0) as usize * across + (i - a0) as usize;
            let sum: f64 = (0..)
                .zip(AROUND)
                .map(|(b, k)| k * rows[first + b * across])
                .sum();
            let around = sum / 256.0 / 1000.0;
            p.with_z(around.clamp(p.z - ROUNDING, p.z + ROUNDING))
        };
        let list = (b0..=b1)
            .flat_map(|j| (a0..=a1).map(move |i| (i, j)))
            .map(|(i, j)| Node {
                at: even(i, j),
                normal: DVec3::new(-slope(i, j, 0), -slope(i, j, 1), 1.0).normalize(),
                color: color(
                    v,
                    materials[(j - b0 + 2) as usize * wide_m + (i - a0 + 2) as usize],
                ),
            })
            .collect();
        Nodes {
            west: a0,
            south: b0,
            across: (a1 - a0 + 1) as usize,
            list,
            materials,
        }
    }

    /// Where the node at `index` is among [`Nodes::materials`].
    fn material_index(&self, index: usize) -> usize {
        (index / self.across + 2) * (self.across + 4) + index % self.across + 2
    }

    fn material(&self, index: usize) -> Option<u8> {
        self.materials[self.material_index(index)]
    }

    /// How much more of its own material than of `other` there is around the node at `index`.
    fn balance(&self, index: usize, other: Option<u8>) -> f64 {
        let (at, wide) = (self.material_index(index), self.across + 4);
        let own = self.materials[at];
        let mut sum = 0.0;
        for (b, along_y) in AROUND.iter().enumerate() {
            for (a, along_x) in AROUND.iter().enumerate() {
                let m = self.materials[at + b * wide + a - 2 * wide - 2];
                if m == own {
                    sum += along_x * along_y;
                } else if m == other {
                    sum -= along_x * along_y;
                }
            }
        }
        (sum / 256.0).max(OWN)
    }

    /// Where on the way between the nodes at `a` and `b`, of different materials, they meet: the
    /// same place whichever way round, so the triangles either side agree exactly.
    fn meeting(&self, a: usize, b: usize) -> Node {
        let (a, b) = (a.min(b), a.max(b));
        let (own, other) = (
            self.balance(a, self.material(b)),
            self.balance(b, self.material(a)),
        );
        let (from, to) = (&self.list[a], &self.list[b]);
        let level = own / (own + other);
        let rise = to.at.z - from.at.z;
        let steep = rise.abs() / (to.at - from.at).truncate().length().max(1e-9);
        let bank = ((steep / BANK) - 1.0).clamp(0.0, 1.0);
        let foot = if rise > 0.0 { 0.05 } else { 0.95 };
        from.lerp(to, level + (foot - level) * bank)
    }

    /// The triangle of the nodes at `index`, in a convex piece for each material it has.
    fn pieces(&self, index: [usize; 3]) -> Vec<Vec<Node>> {
        let m = index.map(|i| self.material(i));
        let node = |k: usize| self.list[index[k % 3]];
        let meet = |k: usize| self.meeting(index[k % 3], index[(k + 1) % 3]);
        let color = |k: usize| node(k).color;
        if let Some(k) = (0..3).find(|k| m[(k + 1) % 3] == m[(k + 2) % 3]) {
            // One corner differs from the other two.
            if m[k] == m[(k + 1) % 3] {
                return vec![index.map(|i| self.list[i]).to_vec()];
            }
            let (on, back) = (meet(k), meet(k + 2));
            let others = [on, node(k + 1), node(k + 2), back];
            return vec![
                [node(k), on, back].map(|n| n.colored(color(k))).to_vec(),
                others.map(|n| n.colored(color(k + 1))).to_vec(),
            ];
        }
        let x = [meet(0), meet(1), meet(2)];
        let middle = x[0].lerp(&x[1], 0.5).lerp(&x[2], 1.0 / 3.0);
        (0..3)
            .map(|k| {
                [node(k), x[k], middle, x[(k + 2) % 3]]
                    .map(|n| n.colored(color(k)))
                    .to_vec()
            })
            .collect()
    }

    fn index(&self, (i, j): (i64, i64)) -> usize {
        (j - self.south) as usize * self.across + (i - self.west) as usize
    }
}

fn color(v: &Voxels, material: Option<u8>) -> [f32; 3] {
    material
        .and_then(|m| v.materials.get(usize::from(m)))
        .map_or(SITE_COLOR, |m| m.color)
}

/// The levels a card model's sheets lie at: whole multiples of `interval` in world height, so
/// they stay on their elevations at any coordinates.
#[derive(Clone, Copy)]
struct Sheets {
    interval: f64,
    /// The origin's height above a level.
    phase: f64,
}

impl Sheets {
    /// The sheet that ground at height `z` (from the origin) is on.
    fn of(&self, z: f64) -> i64 {
        ((z + self.phase + CUT) / self.interval).floor() as i64
    }

    /// The height of sheet `k`.
    fn height(&self, k: i64) -> f64 {
        k as f64 * self.interval - self.phase
    }

    /// The ground's height where sheet `k` is cut.
    fn cut(&self, k: i64) -> f64 {
        self.height(k) - CUT
    }
}

struct Builder<'a> {
    v: &'a Voxels,
    nodes: Nodes,
    /// The card model's sheets (none: smooth).
    sheets: Option<Sheets>,
    out: TerrainChunk,
}

impl Builder<'_> {
    fn vertex(&mut self, p: DVec3, normal: DVec3, color: [f32; 3], ground: f64) -> u32 {
        self.out.vertices.push(TerrainVertex {
            pos: p.as_vec3().to_array(),
            normal: normal.as_vec3().to_array(),
            color,
            ground: ground as f32,
        });
        self.out.vertices.len() as u32 - 1
    }

    /// The surface over squares `[a0, b0]` up to `[a1, b1]` (exclusive).
    fn surface(&mut self, [a0, b0, a1, b1]: [i64; 4]) {
        // One vertex a node, shared by every triangle around it: on the surface, or on its sheet.
        for k in 0..self.nodes.list.len() {
            let n = self.nodes.list[k];
            match self.sheets {
                None => self.vertex(n.at, n.normal, n.color, n.at.z),
                Some(s) => {
                    let sheet = n.at.with_z(s.height(s.of(n.at.z)));
                    self.vertex(sheet, DVec3::Z, n.color, n.at.z)
                }
            };
        }
        for b in b0..b1 {
            for a in a0..a1 {
                for tri in self.v.triangles(a, b) {
                    let index = tri.map(|n| self.nodes.index(n));
                    let m = index.map(|i| self.nodes.material(i));
                    if m[0] != m[1] || m[1] != m[2] {
                        for piece in self.nodes.pieces(index) {
                            self.piece(&piece);
                        }
                        continue;
                    }
                    let split = self.sheets.is_some_and(|s| {
                        let k = index.map(|i| s.of(self.nodes.list[i].at.z));
                        k[0] != k[1] || k[1] != k[2]
                    });
                    if split {
                        self.piece(&index.map(|i| self.nodes.list[i]));
                    } else {
                        self.out.indices.extend(index.map(|i| i as u32));
                    }
                }
            }
        }
    }

    /// A convex piece of the surface in one material, with vertices of its own: as it is, or on
    /// card, the part on each sheet and a step at each level between them.
    fn piece(&mut self, corners: &[Node]) {
        let Some(s) = self.sheets else {
            self.fan(corners, None);
            return;
        };
        let (low, high) = corners
            .iter()
            .map(|n| s.of(n.at.z))
            .fold((i64::MAX, i64::MIN), |(lo, hi), k| (lo.min(k), hi.max(k)));
        let mut poly: Vec<Node> = Vec::with_capacity(6);
        for k in low..=high {
            // This sheet: the surface from its cut up to the next one's.
            poly.clear();
            poly.extend_from_slice(corners);
            if k > low {
                poly = clip(&poly, s.cut(k), true).0;
            }
            if k < high {
                poly = clip(&poly, s.cut(k + 1), false).0;
            }
            let z = s.height(k);
            self.fan(&poly, Some(z));
            // The step up to it, along its outline.
            if k > low
                && let Some([p, q]) = clip(corners, s.cut(k), true).1
            {
                self.side(&p, &q, [s.height(k - 1); 2], [z; 2], None);
            }
        }
    }

    /// Convex `poly` facing up, on the surface or flat on a sheet at height `sheet`.
    fn fan(&mut self, poly: &[Node], sheet: Option<f64>) {
        let first = self.out.vertices.len() as u32;
        for n in poly {
            let (at, normal) = match sheet {
                None => (n.at, n.normal),
                Some(z) => (n.at.with_z(z), DVec3::Z),
            };
            self.vertex(at, normal, n.color, n.at.z);
        }
        for q in 1..(poly.len() as u32).saturating_sub(1) {
            self.out.indices.extend([first, first + q, first + q + 1]);
        }
    }

    /// A vertical face from `p` to `q`, from heights `from` up to `to` at each; facing `out`, or
    /// down the slope there: to the right, going from `p` to `q`.
    fn side(&mut self, p: &Node, q: &Node, from: [f64; 2], to: [f64; 2], out: Option<DVec3>) {
        if (p.at.x - q.at.x).hypot(p.at.y - q.at.y) < 1e-9 {
            return;
        }
        let first = self.out.vertices.len() as u32;
        let right = (q.at - p.at).cross(DVec3::Z).normalize_or(DVec3::X);
        for (n, z) in [(p, from[0]), (q, from[1]), (q, to[1]), (p, to[0])] {
            let normal = out.unwrap_or_else(|| {
                // (On rough ground the slope around a place can face away from the step there.)
                n.normal
                    .with_z(0.0)
                    .try_normalize()
                    .filter(|d| d.dot(right) > 0.0)
                    .unwrap_or(right)
            });
            self.vertex(n.at.with_z(z), normal, n.color, z);
        }
        self.out
            .indices
            .extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }

    /// The sides of the model along the grid's border, down to its base.
    fn border(&mut self, [a0, b0, a1, b1]: [i64; 4]) {
        let (east, north) = (i64::from(self.v.columns), i64::from(self.v.rows));
        /// From one node to the next, and the way out of the grid there.
        type Edge = ((i64, i64), (i64, i64), DVec3);
        let mut edges: Vec<Edge> = Vec::new();
        for a in a0..a1 {
            if b0 == -1 {
                edges.push(((a, -1), (a + 1, -1), -DVec3::Y));
            }
            if b1 == north {
                edges.push(((a + 1, north), (a, north), DVec3::Y));
            }
        }
        for b in b0..b1 {
            if a0 == -1 {
                edges.push(((-1, b + 1), (-1, b), -DVec3::X));
            }
            if a1 == east {
                edges.push(((east, b), (east, b + 1), DVec3::X));
            }
        }
        // In a piece for each material along the way.
        let mut pieces: Vec<(Node, Node, [f32; 3], DVec3)> = Vec::new();
        for (p, q, out) in edges {
            let (i, j) = self.v.node_column(p.0, p.1);
            let board = color(self.v, self.v.column(i, j).first().map(|r| r.material));
            let (p, q) = (self.nodes.index(p), self.nodes.index(q));
            let (from, to) = (self.nodes.list[p], self.nodes.list[q]);
            if self.nodes.material(p) == self.nodes.material(q) {
                pieces.push((from, to, board, out));
            } else {
                let meet = self.nodes.meeting(p, q);
                pieces.push((from, meet.colored(from.color), board, out));
                pieces.push((meet.colored(to.color), to, board, out));
            }
        }
        for (from, to, board, out) in pieces {
            match self.sheets {
                None => self.cut_face(&from, &to, [from.at.z, to.at.z], board, out),
                Some(s) => {
                    // Up to its sheet, in a piece for each one it reaches.
                    let (k0, k1) = (s.of(from.at.z), s.of(to.at.z));
                    let mut at = from;
                    let mut k = k0;
                    loop {
                        let end = if k == k1 {
                            to
                        } else {
                            let cut = s.cut(k.max(k + (k1 - k0).signum()));
                            from.lerp(&to, (cut - from.at.z) / (to.at.z - from.at.z))
                        };
                        self.cut_face(&at, &end, [s.height(k); 2], board, out);
                        if k == k1 {
                            break;
                        }
                        at = end;
                        k += (k1 - k0).signum();
                    }
                }
            }
        }
    }

    /// The model cut through from `p` to `q`: the surface's material just under it (at heights
    /// `top`), and the `board` it lies on down to the base.
    fn cut_face(&mut self, p: &Node, q: &Node, top: [f64; 2], board: [f32; 3], out: DVec3) {
        // The base, or a meter under ground dug deeper.
        let base = top[0].min(top[1]).min(1.0) - 1.0;
        let skin = top.map(|z| (z - SKIN).max(base));
        self.side(p, q, skin, top, Some(out));
        self.side(
            &p.colored(board),
            &q.colored(board),
            [base; 2],
            skin,
            Some(out),
        );
    }

    /// Spans hanging over the ground of columns `[a0, b0]` up to `[a1, b1]` (exclusive): a block
    /// each, open where the one beside it carries on.
    fn overhangs(&mut self, [a0, b0, a1, b1]: [i64; 4]) {
        let (v, s) = (self.v, self.v.size);
        for b in b0.max(0)..b1 {
            for a in a0.max(0)..a1 {
                let runs = v.column(a as u32, b as u32);
                if runs.len() < 2 {
                    continue;
                }
                for span in spans(runs).skip(1) {
                    let (z0, z1) = (
                        f64::from(span.bottom) / 1000.0,
                        f64::from(span.top()) / 1000.0,
                    );
                    let c = color(v, Some(span.material));
                    let corner = |i: i64, j: i64| Node {
                        at: DVec3::new((a + i) as f64 * s, (b + j) as f64 * s, z1),
                        normal: DVec3::Z,
                        color: c,
                    };
                    let around = [corner(0, 0), corner(1, 0), corner(1, 1), corner(0, 1)];
                    // Its top, and its underside the other way round.
                    for (z, up, order) in [
                        (z1, 1.0, [0, 1, 2, 0, 2, 3]),
                        (z0, -1.0, [0, 2, 1, 0, 3, 2]),
                    ] {
                        let i = around.map(|n| self.vertex(n.at.with_z(z), DVec3::Z * up, c, z));
                        self.out.indices.extend(order.map(|k: usize| i[k]));
                    }
                    for (k, (i, j)) in [(0, -1), (1, 0), (0, 1), (-1, 0)].into_iter().enumerate() {
                        let beside = (a + i, b + j);
                        let hidden = v.node_column(beside.0, beside.1)
                            == (beside.0 as u32, beside.1 as u32)
                            && spans(v.column(beside.0 as u32, beside.1 as u32))
                                .skip(1)
                                .any(|o| o.bottom <= span.bottom && o.top() >= span.top());
                        if !hidden {
                            let out = DVec3::new(i as f64, j as f64, 0.0);
                            self.side(
                                &around[k],
                                &around[(k + 1) % 4],
                                [z0; 2],
                                [z1; 2],
                                Some(out),
                            );
                        }
                    }
                }
            }
        }
    }
}

/// The part of convex `poly` (counter-clockwise) at or above `level` (or under it), and where its
/// outline leaves that part and comes back to it: the part is to the left of the way between.
fn clip(poly: &[Node], level: f64, above: bool) -> (Vec<Node>, Option<[Node; 2]>) {
    let inside = |n: &Node| (n.at.z >= level) == above;
    let mut kept = Vec::with_capacity(poly.len() + 1);
    let (mut leaves, mut returns) = (None, None);
    for (i, a) in poly.iter().enumerate() {
        let b = &poly[(i + 1) % poly.len()];
        if inside(a) {
            kept.push(*a);
        }
        if inside(a) != inside(b) {
            // From the lower end whichever way round, so both sides of an edge agree exactly.
            let (lo, hi) = if a.at.z < b.at.z { (a, b) } else { (b, a) };
            let n = lo.lerp(hi, (level - lo.at.z) / (hi.at.z - lo.at.z));
            kept.push(n);
            *(if inside(a) { &mut leaves } else { &mut returns }) = Some(n);
        }
    }
    (kept, leaves.zip(returns).map(|(a, b)| [a, b]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use basil_core::voxels::{ColumnEdit, Run, default_materials, moved_to};

    const CARD: GroundStyle = GroundStyle::Card { step: 500 };

    /// Rolling ground 20 m square, at `z`, with a patch raised steeply and a slab hanging over a
    /// gap (an overhang).
    fn grid(z: f64) -> Voxels {
        let t = Terrain::from_fn([0.0, 0.0], 2.0, 11, 11, |x, y| {
            z + 0.1 * x + 0.4 * (y * 0.5).sin()
        });
        let mut v = Voxels::from_height_field(&t, 0.5, default_materials(), 0);
        let mut edits = Vec::new();
        for (i, j) in (8..14).flat_map(|i| (10..16).map(move |j| (i, j))) {
            edits.push(ColumnEdit {
                index: v.index(i, j) as u32,
                runs: moved_to(v.column(i, j), v.top(i, j).unwrap() + 1700),
            });
        }
        for (i, j) in (25..30).flat_map(|i| (25..30).map(move |j| (i, j))) {
            let mut runs = v.column(i, j).to_vec();
            runs.push(Run {
                bottom: v.top(i, j).unwrap() + 1000,
                height: 500,
                material: 5,
            });
            edits.push(ColumnEdit {
                index: v.index(i, j) as u32,
                runs,
            });
        }
        assert!(v.edit(&edits));
        v
    }

    /// The heights of every face of `m` over plan point `p` facing up (`up`) or down.
    fn faces_over(m: &TerrainMesh, p: [f64; 2], up: bool) -> Vec<f64> {
        let q = [p[0] - m.origin.x, p[1] - m.origin.y];
        let mut out = Vec::new();
        for c in &m.chunks {
            for tri in c.indices.chunks(3) {
                let v = [tri[0], tri[1], tri[2]].map(|i| c.vertices[i as usize]);
                let facing = v[0].normal[2];
                if (up && facing < 1e-3) || (!up && facing > -1e-3) {
                    continue;
                }
                let at = v.map(|v| glam::Vec3::from(v.pos).as_dvec3());
                // How much of the point is at each corner.
                let cross =
                    |a: DVec3, b: DVec3| (a.x - q[0]) * (b.y - q[1]) - (a.y - q[1]) * (b.x - q[0]);
                let w = [
                    cross(at[1], at[2]),
                    cross(at[2], at[0]),
                    cross(at[0], at[1]),
                ];
                if w.iter().all(|w| *w > 1e-9) || w.iter().all(|w| *w < -1e-9) {
                    let sum: f64 = w.iter().sum();
                    out.push((0..3).map(|k| at[k].z * w[k] / sum).sum::<f64>() + m.origin.z);
                }
            }
        }
        out.sort_by(f64::total_cmp);
        out
    }

    #[test]
    fn one_ground_in_every_place_at_the_surface_or_its_sheet() {
        // On a level, and at an elevation that isn't on one.
        for z in [0.0, 1000.3] {
            let v = grid(z);
            for style in [GroundStyle::Smooth, CARD, GroundStyle::Card { step: 2000 }] {
                let m = TerrainMesh::from_voxels(&v, style);
                for k in 0..1500 {
                    // Points all over, off the nodes and edges.
                    let p = [
                        (0.0137 + f64::from(k) * 0.618_034) % 20.0,
                        (0.0071 + f64::from(k) * 0.754_877) % 20.0,
                    ];
                    let (i, j) = v.cell_at(p[0], p[1]).unwrap();
                    let over = spans(v.column(i, j)).nth(1);
                    let tops = faces_over(&m, p, true);
                    assert_eq!(
                        tops.len(),
                        1 + usize::from(over.is_some()),
                        "{p:?} {tops:?}"
                    );
                    // An overhang has its own top, and an underside; the ground has none.
                    let unders = faces_over(&m, p, false);
                    let expect: Vec<f64> = over.iter().map(|o| v.height(o.bottom)).collect();
                    assert_eq!(unders.len(), expect.len(), "{p:?}");
                    if let Some(o) = over {
                        assert!((tops[1] - v.height(o.top())).abs() < 1e-4);
                        assert!((unders[0] - expect[0]).abs() < 1e-4);
                        continue;
                    }
                    let ground = v.surface_at(p[0], p[1]).unwrap();
                    if let Some(s) = style.interval()
                        && (ground / s - (ground / s).round()).abs() * s < CUT + ROUNDING
                    {
                        continue; // on a level, to the millimetre: either sheet
                    }
                    let expect = style
                        .interval()
                        .map_or(ground, |s| (ground / s).floor() * s);
                    assert!(
                        (tops[0] - expect).abs() < 1e-4,
                        "{style:?} {p:?}: {} for {expect}",
                        tops[0]
                    );
                }
            }
        }
    }

    #[test]
    fn every_face_is_seen_from_the_side_its_normal_points_to() {
        let mut v = grid(1000.3);
        let edits: Vec<ColumnEdit> = (0..v.columns * v.rows)
            .filter(|k| (k * 7919) % 5 == 0)
            .map(|k| ColumnEdit {
                index: k,
                runs: basil_core::voxels::painted(&v.runs[k as usize], (k % 4) as u8),
            })
            .collect();
        assert!(v.edit(&edits));
        for style in [GroundStyle::Smooth, CARD] {
            let m = TerrainMesh::from_voxels(&v, style);
            let mut faces = 0;
            for c in &m.chunks {
                for tri in c.indices.as_chunks::<3>().0 {
                    let v = tri.map(|i| c.vertices[i as usize]);
                    let at = v.map(|v| glam::Vec3::from(v.pos).as_dvec3());
                    let n = (at[1] - at[0]).cross(at[2] - at[0]);
                    if n.length() < 1e-6 {
                        continue; // too thin to see
                    }
                    faces += 1;
                    for v in v {
                        let shown = glam::Vec3::from(v.normal).as_dvec3();
                        assert!(n.dot(shown) > 0.0, "{style:?} {at:?}: {n} for {shown}");
                    }
                }
            }
            assert!(faces > 3000, "{faces}");
        }
    }

    /// How far along the way from `from` to `to` the first face of `m` turned toward `from` is, and
    /// the first turned either way.
    fn first_faces(m: &TerrainMesh, from: DVec3, to: DVec3) -> (Option<f64>, Option<f64>) {
        let d = to - from;
        let (mut front, mut any) = (None, None);
        for c in &m.chunks {
            for tri in c.indices.as_chunks::<3>().0 {
                let at = tri.map(|i| glam::Vec3::from(c.vertices[i as usize].pos).as_dvec3());
                let (e1, e2) = (at[1] - at[0], at[2] - at[0]);
                let n = e1.cross(e2);
                let facing = -n.dot(d);
                if facing.abs() < 1e-12 {
                    continue;
                }
                let t = n.dot(from - at[0]) / facing;
                let q = from + d * t - at[0];
                let n2 = n.dot(n);
                let (u, w) = (q.cross(e2).dot(n) / n2, e1.cross(q).dot(n) / n2);
                if t > 0.0 && u >= -1e-7 && w >= -1e-7 && u + w <= 1.0 + 1e-7 {
                    let near = |o: &mut Option<f64>| *o = Some(o.map_or(t, |o: f64| o.min(t)));
                    near(&mut any);
                    if facing > 0.0 {
                        near(&mut front);
                    }
                }
            }
        }
        (front, any)
    }

    #[test]
    fn a_bank_has_no_holes() {
        let t = Terrain::from_fn([0.0, 0.0], 2.0, 11, 11, |_, _| 0.0);
        let mut v = t.voxelized();
        let edits: Vec<ColumnEdit> = (0..v.rows)
            .flat_map(|j| (0..v.columns).map(move |i| (i, j)))
            .filter(|&(i, j)| {
                let [x, y] = v.center(i, j);
                (x - 10.0).hypot(y - 10.0) < 6.0
            })
            .map(|(i, j)| ColumnEdit {
                index: v.index(i, j) as u32,
                runs: basil_core::voxels::with_top(v.column(i, j), v.top(i, j).unwrap() + 2000, 1),
            })
            .collect();
        assert!(v.edit(&edits));
        for style in [GroundStyle::Smooth, CARD] {
            let m = TerrainMesh::from_voxels(&v, style);
            for k in 0..2000 {
                let a = f64::from(k) * 2.399_963;
                let out = DVec3::new(a.cos(), a.sin(), 0.0);
                let z = 4.001 + 1.99 * (f64::from(k) * 0.618_034).fract();
                let to = DVec3::new(10.0, 10.0, z) + out * 5.0;
                let from = to + out * 20.0 + DVec3::Z * 14.0;
                let (front, any) = first_faces(&m, from, to);
                let (Some(front), Some(any)) = (front, any) else {
                    panic!("{style:?}: a ray to {to} meets nothing");
                };
                assert!(
                    (front - any).abs() < 1e-6,
                    "{style:?}: a back face toward {to}"
                );
            }
        }
    }

    #[test]
    fn paint_is_drawn_along_the_curve_it_was_painted_on() {
        // A disc painted column by column, as a brush does: the line where its color ends stays
        // near the circle all the way round, not on the columns' sides (up to 0.35 m off it).
        let (radius, grass) = (6.3, 1);
        let t = Terrain::from_fn([0.0, 0.0], 2.0, 11, 11, |x, _| 0.05 * x);
        let mut v = Voxels::from_height_field(&t, 0.5, default_materials(), 0);
        let from_middle = |x: f64, y: f64| (x - 10.0).hypot(y - 10.0);
        let edits: Vec<ColumnEdit> = (0..v.rows)
            .flat_map(|j| (0..v.columns).map(move |i| (i, j)))
            .filter(|&(i, j)| {
                let [x, y] = v.center(i, j);
                from_middle(x, y) <= radius
            })
            .map(|(i, j)| ColumnEdit {
                index: v.index(i, j) as u32,
                runs: basil_core::voxels::painted(v.column(i, j), grass),
            })
            .collect();
        assert!(v.edit(&edits));
        let green = default_materials()[usize::from(grass)].color;
        let m = TerrainMesh::from_voxels(&v, GroundStyle::Smooth);
        // Every place both colors have a vertex is on the line between them.
        let mut colors: std::collections::HashMap<[u32; 2], [bool; 2]> =
            std::collections::HashMap::new();
        for c in &m.chunks {
            for v in c.indices.iter().map(|&i| c.vertices[i as usize]) {
                assert!(v.color == green || v.color == SITE_COLOR, "no blends");
                let at = [v.pos[0].to_bits(), v.pos[1].to_bits()];
                colors.entry(at).or_default()[usize::from(v.color == green)] = true;
            }
        }
        let off: Vec<f64> = colors
            .iter()
            .filter(|(_, c)| c[0] && c[1])
            .map(|(at, _)| {
                let [x, y] = at.map(|b| f64::from(f32::from_bits(b)));
                from_middle(x, y) - radius
            })
            .collect();
        let worst = off.iter().fold(0.0f64, |m, d| m.max(d.abs()));
        let rms = (off.iter().map(|d| d * d).sum::<f64>() / off.len() as f64).sqrt();
        assert!(off.len() > 100, "{} places", off.len());
        println!("paint edge: worst {worst:.3} m, rms {rms:.3} m off its circle");
        assert!(worst < 0.2 && rms < 0.1, "{worst} m, rms {rms}");
        // One column painted alone still shows.
        let mut v = Voxels::from_height_field(&t, 0.5, default_materials(), 0);
        let k = v.index(20, 20) as u32;
        let runs = basil_core::voxels::painted(&v.runs[k as usize], grass);
        assert!(v.edit(&[ColumnEdit { index: k, runs }]));
        let m = TerrainMesh::from_voxels(&v, GroundStyle::Smooth);
        assert!(
            m.chunks
                .iter()
                .any(|c| c.vertices.iter().any(|v| v.color == green))
        );
    }

    #[test]
    fn steps_stand_between_the_sheets_they_join() {
        // Every vertical face inside the card model runs from one level to the next, on the
        // contour where the surface crosses it.
        let v = grid(1000.3);
        let m = TerrainMesh::from_voxels(&v, CARD);
        let level = |z: f32| f64::from(z) + m.origin.z;
        let mut steps = 0;
        for c in &m.chunks {
            for quad in c.vertices.windows(4) {
                let [a, b, p, q] = [quad[0], quad[1], quad[2], quad[3]];
                let inside = |v: &TerrainVertex| {
                    v.pos[0] > 0.0 && v.pos[1] > 0.0 && v.pos[0] < 20.0 && v.pos[1] < 20.0
                };
                let upright = a.normal[2] == 0.0
                    && a.pos[..2] == q.pos[..2]
                    && b.pos[..2] == p.pos[..2]
                    && a.pos[2] < q.pos[2];
                let (x, y) = (f64::from(a.pos[0]), f64::from(a.pos[1]));
                // (An overhang's sides are its own.)
                let hanging = [(-0.01, -0.01), (0.01, -0.01), (-0.01, 0.01), (0.01, 0.01)]
                    .iter()
                    .filter_map(|(dx, dy)| v.cell_at(x + dx, y + dy))
                    .any(|(i, j)| v.column(i, j).len() > 1);
                if !upright || ![a, b].iter().all(inside) || hanging {
                    continue;
                }
                steps += 1;
                // It faces the lower ground, and is wound to be seen from there.
                let [pa, pb] = [a, b].map(|v| glam::Vec3::from(v.pos).as_dvec3());
                let right = (pb - pa).cross(DVec3::Z).normalize_or_zero() * 0.01;
                let middle = (pa + pb) * 0.5;
                let height = |p: DVec3| v.surface_at(p.x, p.y).unwrap();
                if (pb - pa).length() > 0.03 {
                    assert!(
                        height(middle + right) < height(middle - right),
                        "a step at {middle} faces up the slope"
                    );
                }
                assert!(right.dot(glam::Vec3::from(a.normal).as_dvec3()) >= 0.0);
                let (z0, z1) = (level(a.pos[2]), level(q.pos[2]));
                assert!((z1 - z0 - 0.5).abs() < 1e-4, "{z0} to {z1}");
                assert!(
                    (z1 / 0.5 - (z1 / 0.5).round()).abs() < 1e-3,
                    "on a level: {z1}"
                );
                let ground = v.surface_at(x, y).unwrap();
                assert!(
                    (ground - z1).abs() < 1e-3,
                    "on its contour: {ground} vs {z1}"
                );
            }
        }
        assert!(steps > 100, "{steps} steps");
    }

    #[test]
    fn smooth_ground_shares_its_vertices_and_carries_its_colors() {
        let mut v = grid(0.0);
        let grass = 1;
        let index = v.index(3, 3);
        let runs = basil_core::voxels::painted(&v.runs[index], grass);
        assert!(v.edit(&[ColumnEdit {
            index: index as u32,
            runs
        }]));
        let m = TerrainMesh::from_voxels(&v, GroundStyle::Smooth);
        let at = |i: i64, j: i64| {
            let p = v.node(i, j).as_vec3();
            m.chunks
                .iter()
                .flat_map(|c| &c.vertices)
                .filter(|q| glam::Vec3::from(q.pos).distance(p) < 1e-5 && q.normal[2] > 0.0)
                .collect::<Vec<_>>()
        };
        // One vertex for the six triangles around a node, away from other materials.
        let plain = at(6, 6);
        assert_eq!(plain.len(), 1);
        assert_eq!(plain[0].color, SITE_COLOR);
        // Around a painted one, each triangle has its own piece in its material.
        let painted = at(3, 3);
        assert!(painted.len() > 1);
        assert!(painted.iter().all(|q| q.color == v.materials[1].color));
        // A node on a seam between chunks looks the same from both.
        let seam = at(i64::from(CHUNK) - 1, 4);
        assert_eq!(seam.len(), 2, "in the chunks either side");
        assert_eq!(seam[0], seam[1]);
    }

    #[test]
    fn an_edit_rebuilds_only_the_chunks_it_reaches() {
        let t = Terrain::from_fn([0.0, 0.0], 2.0, 51, 51, |x, y| 0.05 * x + 0.02 * y);
        for style in [GroundStyle::Smooth, CARD] {
            let mut v = t.voxelized();
            let m = TerrainMesh::from_voxels(&v, style);
            assert!(m.chunks.len() >= 9, "{} chunks", m.chunks.len());
            assert_eq!(
                TerrainMesh::build(&t, style),
                m,
                "unedited: drawn from its height field as columns"
            );
            // Everywhere a column can lie: in a chunk, at its seams and on the border.
            for (i, j) in [(50, 50), (31, 31), (32, 63), (0, 0), (199, 100), (30, 199)] {
                let edit = ColumnEdit {
                    index: v.index(i, j) as u32,
                    runs: moved_to(v.column(i, j), v.top(i, j).unwrap() + 700),
                };
                let before = TerrainMesh::from_voxels(&v, style);
                assert!(v.edit(std::slice::from_ref(&edit)));
                let next = before.rebuilt(&v, v.region(&[edit]).unwrap());
                let changed = (0..m.chunks.len())
                    .filter(|&k| !Arc::ptr_eq(&before.chunks[k], &next.chunks[k]))
                    .count();
                assert!((1..=4).contains(&changed), "{changed} chunks rebuilt");
                assert_eq!(
                    next,
                    TerrainMesh::from_voxels(&v, style),
                    "{i}, {j}: the same as building it all again"
                );
            }
        }
    }
}
