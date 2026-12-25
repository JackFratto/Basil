//! The terrain's voxels ([`basil_core::Voxels`]) as one mesh of card, like an architect's site
//! model: a sheet for every layer, cut along a smooth outline.
//!
//! Each layer's occupancy is smoothed a little at the voxel centers (0.6 for the voxel itself
//! and 0.1 for each of its four neighbors) and cut at one half. A solid voxel stays solid and an
//! empty one empty, but staircases straighten and corners round, and a straight edge lands
//! exactly on the voxels' faces. The centers make a lattice of cells, each split into two
//! triangles; within a triangle every layer's field is linear, so the part of it where a layer
//! is solid and the one above isn't is the intersection of two half-planes, convex and exact:
//!
//! - a **top** where a layer is solid and the one above isn't (in that voxel's material),
//! - an **underside** where it is solid and the one below isn't (an overhang),
//! - a **side** along each layer's outline, between its bottom and top.
//!
//! Nothing is ever drawn twice in one place. A terrain that has no voxels yet is drawn from its
//! height field voxelized ([`basil_core::Terrain::voxelized`]), so editing it changes nothing
//! but the edit. The mesh is cut into chunks of [`CHUNK`] × [`CHUNK`] cells, and an edit
//! rebuilds only the chunks it reaches ([`TerrainMesh::rebuilt`]).

use basil_core::Terrain;
use basil_core::voxels::{Run, Voxels};
use bytemuck::{Pod, Zeroable};
use glam::DVec3;
use std::sync::Arc;

/// Height between the terrain's levels (meters): the edge of a voxel, and so the thickness of
/// each sheet of card.
pub const LEVEL_INTERVAL: f64 = basil_core::voxels::VOXEL_SIZE;
/// The board the site is cut from (sRGB): the voxels' first material.
pub const SITE_COLOR: [f32; 3] = [0.90, 0.89, 0.86];
/// Lattice cells along each side of a chunk.
pub const CHUNK: u32 = 32;

/// A vertex of the terrain mesh, relative to [`TerrainMesh::origin`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct TerrainVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    /// sRGB.
    pub color: [f32; 3],
    /// On a top: a height that rises from the top toward the next layer up as the outline of
    /// the layer above comes near, so that step can shade the sheet below it. Elsewhere: its
    /// own height.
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
    /// The voxels' origin: the world position the vertices are relative to.
    pub origin: DVec3,
    /// Extent east and north (meters).
    pub size: [f32; 2],
    /// The edge of a voxel (meters): the height of each sheet.
    pub level: f64,
    /// Chunks along x, and along y.
    pub chunks_x: u32,
    pub chunks_y: u32,
    /// Row by row from the south-west, shared between frames and meshes until rebuilt.
    pub chunks: Vec<Arc<TerrainChunk>>,
}

impl TerrainMesh {
    /// The mesh of `t`'s voxels, or of its height field voxelized.
    pub fn build(t: &Terrain) -> TerrainMesh {
        match &t.voxels {
            Some(v) => TerrainMesh::from_voxels(v),
            None => TerrainMesh::from_voxels(&t.voxelized()),
        }
    }

    pub fn from_voxels(v: &Voxels) -> TerrainMesh {
        let lattice = Lattice::new(v);
        let (chunks_x, chunks_y) = lattice.chunks();
        let chunks = (0..chunks_y)
            .flat_map(|cy| (0..chunks_x).map(move |cx| (cx, cy)))
            .map(|(cx, cy)| Arc::new(lattice.chunk(cx, cy)))
            .collect();
        TerrainMesh {
            origin: DVec3::from(v.origin),
            size: [
                (f64::from(v.columns) * v.size) as f32,
                (f64::from(v.rows) * v.size) as f32,
            ],
            level: v.size,
            chunks_x,
            chunks_y,
            chunks,
        }
    }

    /// This mesh with the chunks that a change to columns `region` (`[west, south, east,
    /// north]`, inclusive) reaches built again from `v`; the rest are shared.
    #[must_use]
    pub fn rebuilt(&self, v: &Voxels, region: [u32; 4]) -> TerrainMesh {
        let lattice = Lattice::new(v);
        if lattice.chunks() != (self.chunks_x, self.chunks_y)
            || DVec3::from(v.origin) != self.origin
        {
            return TerrainMesh::from_voxels(v);
        }
        // A column's change moves the field at its neighbors, and so every cell with one of
        // them for a corner: cells from two before it to one after it. Cells are numbered from
        // -1, so cell `c` is in chunk `(c + 1) / CHUNK`.
        let chunk_of = |cell: i64, count: u32| ((cell + 1).max(0) as u32 / CHUNK).min(count - 1);
        let [i0, j0, i1, j1] = region.map(i64::from);
        let (cx0, cx1) = (
            chunk_of(i0 - 2, self.chunks_x),
            chunk_of(i1 + 1, self.chunks_x),
        );
        let (cy0, cy1) = (
            chunk_of(j0 - 2, self.chunks_y),
            chunk_of(j1 + 1, self.chunks_y),
        );
        let mut next = self.clone();
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                next.chunks[(cy * self.chunks_x + cx) as usize] = Arc::new(lattice.chunk(cx, cy));
            }
        }
        next
    }

    /// Every vertex, all chunks together.
    pub fn vertex_count(&self) -> usize {
        self.chunks.iter().map(|c| c.vertices.len()).sum()
    }
}

/// The voxel centers as a lattice, with a ring of empty nodes around the grid so the outer
/// voxels get their edges too.
struct Lattice<'a> {
    v: &'a Voxels,
    /// The lowest layer of any voxel: no undersides are drawn there (the site's base).
    floor: i32,
    empty: Vec<Run>,
}

/// A point in a triangle being clipped: plan position and the smoothed occupancy of the layers
/// below and above a boundary.
#[derive(Clone, Copy, Debug)]
struct Corner {
    x: f64,
    y: f64,
    below: f64,
    above: f64,
}

impl<'a> Lattice<'a> {
    fn new(v: &'a Voxels) -> Self {
        let floor = v
            .runs
            .iter()
            .filter_map(|c| c.first().map(|r| r.bottom))
            .min()
            .unwrap_or(0);
        Lattice {
            v,
            floor,
            empty: Vec::new(),
        }
    }

    /// Chunks along x and y: cells run from -1 to the last column (and row).
    fn chunks(&self) -> (u32, u32) {
        (
            (self.v.columns + 1).div_ceil(CHUNK),
            (self.v.rows + 1).div_ceil(CHUNK),
        )
    }

    /// Node (`i`, `j`)'s runs (none outside the grid).
    fn runs(&self, i: i64, j: i64) -> &[Run] {
        if (0..i64::from(self.v.columns)).contains(&i) && (0..i64::from(self.v.rows)).contains(&j) {
            self.v.column(i as u32, j as u32)
        } else {
            &self.empty
        }
    }

    fn solid(&self, i: i64, j: i64, k: i32) -> f64 {
        if self.runs(i, j).iter().any(|r| r.bottom <= k && k < r.top()) {
            1.0
        } else {
            0.0
        }
    }

    /// The smoothed occupancy of layer `k` at node (`i`, `j`).
    fn field(&self, i: i64, j: i64, k: i32) -> f64 {
        0.6 * self.solid(i, j, k)
            + 0.1
                * (self.solid(i - 1, j, k)
                    + self.solid(i + 1, j, k)
                    + self.solid(i, j - 1, k)
                    + self.solid(i, j + 1, k))
    }

    /// The layers where node (`i`, `j`)'s field can change: its own and its neighbors' run
    /// bottoms and tops.
    fn events(&self, i: i64, j: i64, out: &mut Vec<i32>) {
        for (a, b) in [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)] {
            for r in self.runs(i + a, j + b) {
                out.extend([r.bottom, r.top()]);
            }
        }
    }

    fn material_color(&self, i: i64, j: i64, k: i32) -> Option<[f32; 3]> {
        let m = self
            .runs(i, j)
            .iter()
            .find(|r| r.bottom <= k && k < r.top())?
            .material;
        Some(
            self.v
                .materials
                .get(usize::from(m))
                .map_or(SITE_COLOR, |m| m.color),
        )
    }

    /// The world plan position of node (`i`, `j`).
    fn at(&self, i: i64, j: i64) -> [f64; 2] {
        [
            self.v.origin[0] + (i as f64 + 0.5) * self.v.size,
            self.v.origin[1] + (j as f64 + 0.5) * self.v.size,
        ]
    }

    /// Cell (`a`, `b`) is flat if its corners and the columns around them are all the same:
    /// then it is whole tops and undersides only.
    fn flat(&self, a: i64, b: i64) -> Option<&[Run]> {
        let first = self.runs(a, b);
        let around = [
            (a + 1, b),
            (a, b + 1),
            (a + 1, b + 1),
            (a - 1, b),
            (a - 1, b + 1),
            (a + 2, b),
            (a + 2, b + 1),
            (a, b - 1),
            (a + 1, b - 1),
            (a, b + 2),
            (a + 1, b + 2),
        ];
        around
            .iter()
            .all(|&(i, j)| self.runs(i, j) == first)
            .then_some(first)
    }

    fn chunk(&self, cx: u32, cy: u32) -> TerrainChunk {
        let mut m = Builder {
            origin: DVec3::from(self.v.origin),
            level: self.v.size,
            out: TerrainChunk::default(),
        };
        let a0 = i64::from(cx * CHUNK) - 1;
        let b0 = i64::from(cy * CHUNK) - 1;
        let a1 = (a0 + i64::from(CHUNK)).min(i64::from(self.v.columns));
        let b1 = (b0 + i64::from(CHUNK)).min(i64::from(self.v.rows));
        if a1 <= a0 || b1 <= b0 {
            return m.out;
        }
        // Flat cells, merged along each row where their columns match.
        let width = (a1 - a0) as usize;
        let mut done = vec![false; width * (b1 - b0) as usize];
        let cell = |a: i64, b: i64| (b - b0) as usize * width + (a - a0) as usize;
        for b in b0..b1 {
            let mut a = a0;
            while a < a1 {
                let Some(runs) = self.flat(a, b) else {
                    a += 1;
                    continue;
                };
                let mut end = a + 1;
                while end < a1 && self.flat(end, b) == Some(runs) {
                    end += 1;
                }
                for k in a..end {
                    done[cell(k, b)] = true;
                }
                let [x0, y0] = self.at(a, b);
                let [x1, y1] = self.at(end, b + 1);
                for r in runs {
                    let color = self
                        .v
                        .materials
                        .get(usize::from(r.material))
                        .map_or(SITE_COLOR, |c| c.color);
                    m.rect([x0, y0, x1, y1], self.v.layer_z(r.top()), DVec3::Z, color);
                    if r.bottom > self.floor {
                        m.rect([x0, y0, x1, y1], self.v.layer_z(r.bottom), -DVec3::Z, color);
                    }
                }
                a = end;
            }
        }
        // The rest, triangle by triangle.
        let mut events = Vec::new();
        for b in b0..b1 {
            for a in a0..a1 {
                if done[cell(a, b)] {
                    continue;
                }
                for tri in [
                    [(a, b), (a + 1, b), (a + 1, b + 1)],
                    [(a, b), (a + 1, b + 1), (a, b + 1)],
                ] {
                    events.clear();
                    for (i, j) in tri {
                        self.events(i, j, &mut events);
                    }
                    events.sort_unstable();
                    events.dedup();
                    self.triangle(&mut m, tri, &events);
                }
            }
        }
        m.out
    }

    /// One triangle's tops, undersides and sides at each of its `events` (sorted layers).
    fn triangle(&self, m: &mut Builder, tri: [(i64, i64); 3], events: &[i32]) {
        let pos = tri.map(|(i, j)| self.at(i, j));
        let field = |k: i32| tri.map(|(i, j)| self.field(i, j, k));
        let mut below = [0.0; 3];
        for (q, &k) in events.iter().enumerate() {
            let above = field(k);
            let corners: Vec<Corner> = (0..3)
                .map(|n| Corner {
                    x: pos[n][0],
                    y: pos[n][1],
                    below: below[n],
                    above: above[n],
                })
                .collect();
            let z = self.v.layer_z(k);
            // A top: solid below, empty above.
            let top = clip(&clip(&corners, |c| c.below, true), |c| c.above, false);
            if top.len() >= 3 {
                let colors = self.colors(tri, &pos, &top, k - 1);
                m.top(&top, z, &colors);
            }
            // An underside: solid above, empty below (not at the site's base).
            if k > self.floor {
                let under = clip(&clip(&corners, |c| c.above, true), |c| c.below, false);
                if under.len() >= 3 {
                    let colors = self.colors(tri, &pos, &under, k);
                    m.under(&under, z, &colors);
                }
            }
            // Sides, up to the next event, where the layer's outline crosses the triangle.
            if let Some(&next) = events.get(q + 1)
                && let Some((p0, p1, out)) = outline(&pos, &above)
            {
                let mid = [(p0[0] + p1[0]) * 0.5, (p0[1] + p1[1]) * 0.5];
                let color = self.nearest_color(tri, &pos, mid, k).unwrap_or(SITE_COLOR);
                m.side(p0, p1, z, self.v.layer_z(next), out, color);
            }
            below = above;
        }
    }

    /// Each corner's color: the material of the nearest of the triangle's voxels solid in
    /// layer `k`.
    fn colors(
        &self,
        tri: [(i64, i64); 3],
        pos: &[[f64; 2]; 3],
        poly: &[Corner],
        k: i32,
    ) -> Vec<[f32; 3]> {
        poly.iter()
            .map(|c| {
                self.nearest_color(tri, pos, [c.x, c.y], k)
                    .unwrap_or(SITE_COLOR)
            })
            .collect()
    }

    fn nearest_color(
        &self,
        tri: [(i64, i64); 3],
        pos: &[[f64; 2]; 3],
        p: [f64; 2],
        k: i32,
    ) -> Option<[f32; 3]> {
        (0..3)
            .filter_map(|n| {
                let (i, j) = tri[n];
                let c = self.material_color(i, j, k)?;
                let d = (pos[n][0] - p[0]).hypot(pos[n][1] - p[1]);
                Some((d, c))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, c)| c)
    }
}

/// The part of convex `poly` where `value` is at least one half (`keep_solid`) or below it.
fn clip(poly: &[Corner], value: impl Fn(&Corner) -> f64, keep_solid: bool) -> Vec<Corner> {
    let inside = |c: &Corner| (value(c) >= 0.5) == keep_solid;
    let mut out = Vec::with_capacity(poly.len() + 1);
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if inside(&a) {
            out.push(a);
        }
        if inside(&a) != inside(&b) {
            let (va, vb) = (value(&a), value(&b));
            let t = (0.5 - va) / (vb - va);
            let lerp = |p: f64, q: f64| p + (q - p) * t;
            out.push(Corner {
                x: lerp(a.x, b.x),
                y: lerp(a.y, b.y),
                below: lerp(a.below, b.below),
                above: lerp(a.above, b.above),
            });
        }
    }
    out
}

/// Where the half level of `values` (at the triangle's corners `pos`) crosses it, and the way
/// out of the solid side, if it does.
fn outline(pos: &[[f64; 2]; 3], values: &[f64; 3]) -> Option<([f64; 2], [f64; 2], DVec3)> {
    let solid = values.map(|v| v >= 0.5);
    if solid.iter().all(|s| *s) || solid.iter().all(|s| !*s) {
        return None;
    }
    let cross: Vec<[f64; 2]> = (0..3)
        .filter_map(|n| {
            let m = (n + 1) % 3;
            (solid[n] != solid[m]).then(|| {
                let t = (0.5 - values[n]) / (values[m] - values[n]);
                [
                    pos[n][0] + (pos[m][0] - pos[n][0]) * t,
                    pos[n][1] + (pos[m][1] - pos[n][1]) * t,
                ]
            })
        })
        .collect();
    let [p0, p1] = cross[..] else {
        return None;
    };
    // The field's gradient points into the solid: its opposite is out.
    let e1 = DVec3::new(
        pos[1][0] - pos[0][0],
        pos[1][1] - pos[0][1],
        values[1] - values[0],
    );
    let e2 = DVec3::new(
        pos[2][0] - pos[0][0],
        pos[2][1] - pos[0][1],
        values[2] - values[0],
    );
    let n = e1.cross(e2);
    let out = DVec3::new(n.x, n.y, 0.0).normalize_or_zero() * n.z.signum();
    (out != DVec3::ZERO).then_some((p0, p1, out))
}

struct Builder {
    origin: DVec3,
    level: f64,
    out: TerrainChunk,
}

impl Builder {
    fn vertex(&mut self, x: f64, y: f64, z: f64, normal: DVec3, color: [f32; 3], ground: f64) {
        let o = self.origin;
        self.out.vertices.push(TerrainVertex {
            pos: [(x - o.x) as f32, (y - o.y) as f32, (z - o.z) as f32],
            normal: normal.as_vec3().to_array(),
            color,
            ground: (ground - o.z) as f32,
        });
    }

    fn fan(&mut self, first: u32, n: u32) {
        for k in 1..n.saturating_sub(1) {
            self.out.indices.extend([first, first + k, first + k + 1]);
        }
    }

    /// A top at `z`: its shading rises toward the next layer where the one above comes near.
    fn top(&mut self, poly: &[Corner], z: f64, colors: &[[f32; 3]]) {
        let first = self.out.vertices.len() as u32;
        for (c, color) in poly.iter().zip(colors) {
            let ground = z + self.level * (c.above / 0.5).clamp(0.0, 1.0);
            self.vertex(c.x, c.y, z, DVec3::Z, *color, ground);
        }
        self.fan(first, poly.len() as u32);
    }

    fn under(&mut self, poly: &[Corner], z: f64, colors: &[[f32; 3]]) {
        let first = self.out.vertices.len() as u32;
        for (c, color) in poly.iter().zip(colors).rev() {
            self.vertex(c.x, c.y, z, -DVec3::Z, *color, z);
        }
        self.fan(first, poly.len() as u32);
    }

    /// A flat rectangle `[x0, y0, x1, y1]` at `z`, facing up or down.
    fn rect(&mut self, r: [f64; 4], z: f64, normal: DVec3, color: [f32; 3]) {
        let first = self.out.vertices.len() as u32;
        for (x, y) in [(r[0], r[1]), (r[2], r[1]), (r[2], r[3]), (r[0], r[3])] {
            self.vertex(x, y, z, normal, color, z);
        }
        self.fan(first, 4);
    }

    fn side(&mut self, a: [f64; 2], b: [f64; 2], z0: f64, z1: f64, out: DVec3, color: [f32; 3]) {
        if z1 - z0 < 1e-9 || (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-12 {
            return;
        }
        let first = self.out.vertices.len() as u32;
        for (p, z) in [(a, z0), (b, z0), (b, z1), (a, z1)] {
            self.vertex(p[0], p[1], z, out, color, z);
        }
        self.out
            .indices
            .extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use basil_core::voxels::{ColumnEdit, default_materials, stepped};

    /// A slope rising 1 m in 10 to the east, voxelized, with a raised patch and a slab hanging
    /// over a gap (an overhang).
    fn grid() -> Voxels {
        let t = Terrain::from_fn([0.0, 0.0], 2.0, 11, 11, |x, _| 0.1 * x);
        let mut v = Voxels::from_height_field(&t, 0.5, default_materials(), 0);
        let mut edits = Vec::new();
        for j in 10..16 {
            for i in 8..14 {
                let mut runs = v.column(i, j).to_vec();
                for _ in 0..3 {
                    runs = stepped(&runs, true);
                }
                edits.push(ColumnEdit {
                    index: v.index(i, j) as u32,
                    runs,
                });
            }
        }
        for j in 25..30 {
            for i in 25..30 {
                let mut runs = v.column(i, j).to_vec();
                let top = runs.last().map_or(0, Run::top);
                runs.push(Run {
                    bottom: top + 2,
                    height: 1,
                    material: 5,
                });
                edits.push(ColumnEdit {
                    index: v.index(i, j) as u32,
                    runs,
                });
            }
        }
        assert!(v.edit(&edits));
        v
    }

    /// Every face of `m` over plan point `p` facing up (`up`) or down, as heights.
    fn faces_over(m: &TerrainMesh, p: [f64; 2], up: bool) -> Vec<f64> {
        let rel = [p[0] - m.origin.x, p[1] - m.origin.y];
        let mut out = Vec::new();
        for c in &m.chunks {
            for tri in c.indices.chunks(3) {
                let v = [tri[0], tri[1], tri[2]].map(|i| c.vertices[i as usize]);
                let n = v[0].normal[2];
                if (up && n < 0.5) || (!up && n > -0.5) {
                    continue;
                }
                let q = v.map(|v| [f64::from(v.pos[0]), f64::from(v.pos[1])]);
                let s: Vec<f64> = (0..3)
                    .map(|i| {
                        let (a, b) = (q[i], q[(i + 1) % 3]);
                        (b[0] - a[0]) * (rel[1] - a[1]) - (b[1] - a[1]) * (rel[0] - a[0])
                    })
                    .collect();
                if s.iter().all(|s| *s > 1e-9) || s.iter().all(|s| *s < -1e-9) {
                    out.push(f64::from(v[0].pos[2]) + m.origin.z);
                }
            }
        }
        out
    }

    #[test]
    fn one_top_per_run_in_every_place_at_the_voxels_heights() {
        let v = grid();
        let m = TerrainMesh::from_voxels(&v);
        for j in 0..v.rows {
            for i in 0..v.columns {
                // Near the voxel's middle (not on a lattice vertex).
                let [x, y] = v.center(i, j);
                let p = [x + 0.031, y + 0.017];
                let mut tops = faces_over(&m, p, true);
                tops.sort_by(f64::total_cmp);
                assert!(
                    tops.windows(2).all(|w| w[1] - w[0] > 1e-6),
                    "{i},{j}: {tops:?}"
                );
                // A top at every run's top, and only there.
                let expect: Vec<f64> = v.column(i, j).iter().map(|r| v.layer_z(r.top())).collect();
                assert_eq!(tops.len(), expect.len(), "{i},{j}: {tops:?} vs {expect:?}");
                for (a, b) in tops.iter().zip(&expect) {
                    assert!((a - b).abs() < 1e-4, "{i},{j}: {a} vs {b}");
                }
                // An underside under every run but the base.
                let unders = faces_over(&m, p, false);
                assert_eq!(
                    unders.len(),
                    v.column(i, j).len() - 1,
                    "{i},{j}: {unders:?}"
                );
            }
        }
    }

    #[test]
    fn an_edit_rebuilds_only_the_chunks_it_reaches() {
        let t = Terrain::from_fn([0.0, 0.0], 2.0, 51, 51, |x, y| 0.05 * x + 0.02 * y);
        let mut v = t.voxelized();
        let m = TerrainMesh::from_voxels(&v);
        assert!(m.chunks.len() >= 9, "{} chunks", m.chunks.len());
        assert_eq!(
            TerrainMesh::build(&t),
            m,
            "unedited: drawn from its voxelized height field"
        );
        let edit = ColumnEdit {
            index: v.index(50, 50) as u32,
            runs: stepped(v.column(50, 50), true),
        };
        assert!(v.edit(std::slice::from_ref(&edit)));
        let region = v.region(&[edit]).unwrap();
        let next = m.rebuilt(&v, region);
        let changed = (0..m.chunks.len())
            .filter(|&i| !Arc::ptr_eq(&m.chunks[i], &next.chunks[i]))
            .count();
        assert!((1..=4).contains(&changed), "{changed} chunks rebuilt");
        assert_eq!(
            next,
            TerrainMesh::from_voxels(&v),
            "the same as building it all again"
        );
    }
}
