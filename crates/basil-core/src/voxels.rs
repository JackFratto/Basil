//! The site's ground as columns of solid material: a grid of 0.5 m squares in plan, each with its
//! solid runs from the bottom up, measured to the millimetre. Every terrain tool edits it, and
//! the renderer draws it smooth or as a model in card.
//!
//! Plain ground is one run per column; overhangs and caves are more than one. Positions are world
//! meters, Z-up (ADR 0004): column `(i, j)` covers `origin + [i, j] × size` to
//! `origin + [i + 1, j + 1] × size`, and a run's heights are millimetres above `origin`'s.
//!
//! **The surface.** Heights are exact at the middle of every column (a *node*). Each square of
//! four nodes is two triangles, split along the diagonal whose ends are closer in height, and
//! outside the outermost nodes the ground runs level to the grid's border. Drawing, picking
//! and [`Voxels::surface_at`] all use these triangles, so what is seen is what is picked.
//! They join each column's lowest solid span; a span hanging over it (an overhang) is a block of
//! its own, flat on top and as wide as its column.

use crate::coords::Vec3;
use crate::geom::Ray;
use crate::terrain::Terrain;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The edge of a column in plan (meters), unless a grid says otherwise.
pub const VOXEL_SIZE: f64 = 0.5;
/// How deep a site goes below its lowest ground at first (meters): the thickness of the model's
/// base at its edges.
pub const BASE_DEPTH: f64 = 4.0;
/// How deep a surface's material goes when it is painted or cut (mm).
pub const SKIN: i32 = 200;
/// The least ground left under a surface dug below its column's base (mm).
const LEAST: i32 = 1000;

/// Solid ground in one column, all of one material: from `bottom` up by `height`, in
/// millimetres above the grid's origin. Serialized as `[bottom, height, material]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(try_from = "[i64; 3]", into = "[i64; 3]")]
#[ts(type = "[number, number, number]")]
pub struct Run {
    pub bottom: i32,
    pub height: u32,
    pub material: u8,
}

impl Run {
    /// Where it ends (mm).
    #[inline]
    pub fn top(&self) -> i32 {
        self.bottom.saturating_add_unsigned(self.height)
    }
}

impl TryFrom<[i64; 3]> for Run {
    type Error = String;
    fn try_from([bottom, height, material]: [i64; 3]) -> Result<Self, Self::Error> {
        Ok(Run {
            bottom: i32::try_from(bottom).map_err(|e| e.to_string())?,
            height: u32::try_from(height).map_err(|e| e.to_string())?,
            material: u8::try_from(material).map_err(|e| e.to_string())?,
        })
    }
}

impl From<Run> for [i64; 3] {
    fn from(r: Run) -> Self {
        [
            i64::from(r.bottom),
            i64::from(r.height),
            i64::from(r.material),
        ]
    }
}

/// What the ground is made of, as drawn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Material {
    pub name: String,
    /// sRGB, 0..1.
    pub color: [f32; 3],
}

impl Material {
    pub fn new(name: &str, color: [f32; 3]) -> Self {
        Material {
            name: name.into(),
            color,
        }
    }
}

/// The materials new ground starts with: the site's board first, then the ground a person draws
/// with.
pub fn default_materials() -> Vec<Material> {
    vec![
        Material::new("Card", [0.90, 0.89, 0.86]),
        Material::new("Grass", [0.47, 0.64, 0.36]),
        Material::new("Earth", [0.66, 0.52, 0.38]),
        Material::new("Sand", [0.88, 0.81, 0.62]),
        Material::new("Water", [0.50, 0.70, 0.88]),
        Material::new("Paving", [0.66, 0.66, 0.64]),
    ]
}

/// One column's new runs: what [`Voxels::edit`] and `Command::EditVoxels` apply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ColumnEdit {
    /// The column, `row * columns + column`.
    pub index: u32,
    pub runs: Vec<Run>,
}

/// Where a ray met the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroundHit {
    /// Distance along the ray.
    pub t: f64,
    /// The unit normal of the face hit: upward on the surface, outward on a side.
    pub normal: Vec3,
}

/// The ground as columns. See the [module docs](self).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Voxels {
    /// The world position of column `(0, 0)`'s south-west corner, and the height runs are
    /// measured from, `[x, y, z]` (meters).
    pub origin: [f64; 3],
    /// The edge of every column in plan (meters).
    pub size: f64,
    pub columns: u32,
    pub rows: u32,
    /// Each column's runs (mm), bottom up, apart and not touching when they share a material:
    /// `runs[row * columns + column]`.
    pub runs: Vec<Vec<Run>>,
    /// Indexed by [`Run::material`].
    pub materials: Vec<Material>,
}

/// `runs` in order, without empty ones, with touching runs of one material merged.
pub fn normalize(runs: &[Run]) -> Vec<Run> {
    let mut sorted: Vec<Run> = runs.iter().copied().filter(|r| r.height > 0).collect();
    sorted.sort_by_key(|r| r.bottom);
    let mut out: Vec<Run> = Vec::with_capacity(sorted.len());
    for r in sorted {
        match out.last_mut() {
            Some(last) if last.top() > r.bottom => {
                // Overlapping: the later one wins where they overlap.
                let keep = Run {
                    height: (r.bottom - last.bottom).max(0) as u32,
                    ..*last
                };
                let above = (last.top() > r.top()).then(|| Run {
                    bottom: r.top(),
                    height: (last.top() - r.top()) as u32,
                    material: last.material,
                });
                out.pop();
                if keep.height > 0 {
                    out.push(keep);
                }
                out.push(r);
                if let Some(a) = above {
                    out.push(a);
                }
            }
            Some(last) if last.top() == r.bottom && last.material == r.material => {
                last.height += r.height;
            }
            _ => out.push(r),
        }
    }
    out
}

/// The solid spans of a column, bottom up: touching runs joined, in the top one's material.
/// The first is the ground; any more hang over it.
#[inline]
pub fn spans(runs: &[Run]) -> impl Iterator<Item = Run> + '_ {
    let mut rest = runs.iter().copied().peekable();
    std::iter::from_fn(move || {
        let mut span = rest.next()?;
        while let Some(r) = rest.next_if(|r| r.bottom == span.top()) {
            span.height += r.height;
            span.material = r.material;
        }
        Some(span)
    })
}

/// How much of a column is solid (mm).
pub fn solid(runs: &[Run]) -> i64 {
    runs.iter().map(|r| i64::from(r.height)).sum()
}

/// `runs` below `z` (mm).
fn below(runs: &[Run], z: i32) -> Vec<Run> {
    runs.iter()
        .filter(|r| r.bottom < z)
        .map(|r| Run {
            height: r.height.min((z - r.bottom) as u32),
            ..*r
        })
        .collect()
}

/// The column with its surface at `top` (mm): everything above is cut away, and if the ground
/// was lower, it is filled up to `top` with `material`. The new surface takes `material` either
/// way, [`SKIN`] deep (caves below stay). Dug below its base, the column goes deeper.
pub fn with_top(runs: &[Run], top: i32, material: u8) -> Vec<Run> {
    let mut out = below(runs, top);
    let ground = out.last().map_or(top.saturating_sub(LEAST), Run::top);
    if ground < top {
        out.push(Run {
            bottom: ground,
            height: (top - ground) as u32,
            material,
        });
    }
    painted(&normalize(&out), material)
}

/// The column with its surface in `material`, [`SKIN`] deep.
pub fn painted(runs: &[Run], material: u8) -> Vec<Run> {
    let Some(span) = spans(runs).last() else {
        return Vec::new();
    };
    let from = span.bottom.max(span.top() - SKIN);
    let mut out = below(runs, from);
    out.push(Run {
        bottom: from,
        height: (span.top() - from) as u32,
        material,
    });
    normalize(&out)
}

/// The column's surface moved to `top` (mm), keeping its surface material.
pub fn moved_to(runs: &[Run], top: i32) -> Vec<Run> {
    with_top(runs, top, runs.last().map_or(0, |r| r.material))
}

/// Four nodes and the surface between them.
#[derive(Clone, Copy, Debug)]
struct Cell {
    /// Heights (meters above the origin): south-west, south-east, north-east, north-west.
    z: [f64; 4],
    /// Split from the south-west to the north-east node (else from the south-east to the
    /// north-west one).
    rising: bool,
}

impl Cell {
    /// The height `u` of the way east and `v` north (0..=1): exact at the nodes, and on level
    /// ground everywhere.
    fn at(&self, u: f64, v: f64) -> f64 {
        let [sw, _, ne, _] = self.z;
        let (east, north) = self.gradient(u, v);
        if !self.rising && u + v > 1.0 {
            ne - (1.0 - u) * east - (1.0 - v) * north
        } else {
            sw + u * east + v * north
        }
    }

    /// How fast the height changes east and north at (`u`, `v`), per cell.
    fn gradient(&self, u: f64, v: f64) -> (f64, f64) {
        let [sw, se, ne, nw] = self.z;
        match (self.rising, u >= v, u + v <= 1.0) {
            (true, true, _) => (se - sw, ne - se),
            (true, false, _) => (ne - nw, nw - sw),
            (false, _, true) => (se - sw, nw - sw),
            (false, _, false) => (ne - nw, ne - se),
        }
    }

    /// Something that is zero on the diagonal and linear across the cell.
    fn split(&self, u: f64, v: f64) -> f64 {
        if self.rising { u - v } else { u + v - 1.0 }
    }
}

impl Voxels {
    /// The height field `t` as columns `size` meters wide, all of `material`: each one solid from
    /// [`BASE_DEPTH`] below the lowest ground up to the height at its middle, to the nearest
    /// millimetre.
    pub fn from_height_field(
        t: &Terrain,
        size: f64,
        materials: Vec<Material>,
        material: u8,
    ) -> Voxels {
        let [x0, y0, x1, y1] = t.extent();
        let lowest = t.heights.iter().copied().fold(f64::INFINITY, f64::min);
        let oz = ((lowest / size + 1e-9).floor() - (BASE_DEPTH / size).ceil().max(1.0)) * size;
        let columns = (((x1 - x0) / size).round() as u32).max(1);
        let rows = (((y1 - y0) / size).round() as u32).max(1);
        let runs = (0..rows)
            .flat_map(|j| (0..columns).map(move |i| (i, j)))
            .map(|(i, j)| {
                let x = (x0 + (f64::from(i) + 0.5) * size).min(x1);
                let y = (y0 + (f64::from(j) + 0.5) * size).min(y1);
                let h = t.height_at(x, y).unwrap_or(lowest);
                vec![Run {
                    bottom: 0,
                    height: ((h - oz) * 1000.0).round().max(1.0) as u32,
                    material,
                }]
            })
            .collect();
        Voxels {
            origin: [x0, y0, oz],
            size,
            columns,
            rows,
            runs,
            materials,
        }
    }

    /// A finite origin, a positive size, at least one column, runs for each column, every column
    /// normalized and every material known and in range.
    pub fn is_valid(&self) -> bool {
        self.origin.iter().all(|v| v.is_finite())
            && self.size.is_finite()
            && self.size > 0.0
            && self.columns >= 1
            && self.rows >= 1
            && self.runs.len() == self.columns as usize * self.rows as usize
            && !self.materials.is_empty()
            && self.materials.len() <= 256
            && self
                .materials
                .iter()
                .all(|m| m.color.iter().all(|c| (0.0..=1.0).contains(c)))
            && self.runs.iter().all(|c| self.column_is_valid(c))
    }

    /// Runs in order, apart (or touching only when their materials differ), with known
    /// materials.
    pub fn column_is_valid(&self, runs: &[Run]) -> bool {
        column_ok(runs, self.materials.len())
    }

    #[inline]
    pub fn index(&self, column: u32, row: u32) -> usize {
        row as usize * self.columns as usize + column as usize
    }

    /// The runs of column (`column`, `row`).
    #[inline]
    pub fn column(&self, column: u32, row: u32) -> &[Run] {
        &self.runs[self.index(column, row)]
    }

    /// `[west, south, east, north]` (meters).
    pub fn extent(&self) -> [f64; 4] {
        let [x, y, _] = self.origin;
        let [w, d] = self.span();
        [x, y, x + w, y + d]
    }

    /// Meters across, east and north.
    #[inline]
    fn span(&self) -> [f64; 2] {
        [
            f64::from(self.columns) * self.size,
            f64::from(self.rows) * self.size,
        ]
    }

    /// The column holding (`x`, `y`); on the east and north borders, the last one.
    pub fn cell_at(&self, x: f64, y: f64) -> Option<(u32, u32)> {
        let on = |p: f64, o: f64, n: u32| {
            let f = (p - o) / self.size;
            (0.0..=f64::from(n))
                .contains(&f)
                .then(|| (f.floor() as u32).min(n - 1))
        };
        Some((
            on(x, self.origin[0], self.columns)?,
            on(y, self.origin[1], self.rows)?,
        ))
    }

    /// The middle of column (`column`, `row`) in plan.
    pub fn center(&self, column: u32, row: u32) -> [f64; 2] {
        [
            self.origin[0] + (f64::from(column) + 0.5) * self.size,
            self.origin[1] + (f64::from(row) + 0.5) * self.size,
        ]
    }

    /// The world height of `mm`.
    pub fn height(&self, mm: i32) -> f64 {
        self.origin[2] + f64::from(mm) / 1000.0
    }

    /// World height `z` in millimetres above the origin, to the nearest one.
    pub fn mm(&self, z: f64) -> i32 {
        ((z - self.origin[2]) * 1000.0).round() as i32
    }

    /// Where column (`column`, `row`)'s highest run ends (mm).
    pub fn top(&self, column: u32, row: u32) -> Option<i32> {
        self.column(column, row).last().map(Run::top)
    }

    // ------------------------------------------------------------------ the surface

    /// The column of node (`i`, `j`): one ring of nodes lies beyond the outermost columns, on the
    /// grid's border, and takes its ground from them.
    #[inline]
    pub fn node_column(&self, i: i64, j: i64) -> (u32, u32) {
        (
            i.clamp(0, i64::from(self.columns) - 1) as u32,
            j.clamp(0, i64::from(self.rows) - 1) as u32,
        )
    }

    /// The height of the ground at node (`i`, `j`) (mm): the top of its column's lowest span (an
    /// empty column has none: its base).
    #[inline]
    pub fn ground(&self, i: i64, j: i64) -> i32 {
        let (i, j) = self.node_column(i, j);
        match self.column(i, j) {
            [] => 0,
            [only] => only.top(),
            runs => spans(runs).next().map_or(0, |s| s.top()),
        }
    }

    /// Node (`i`, `j`) in meters from the origin (so it is exact at any coordinates).
    #[inline]
    pub fn node(&self, i: i64, j: i64) -> Vec3 {
        let [w, d] = self.span();
        Vec3::new(
            ((i as f64 + 0.5) * self.size).clamp(0.0, w),
            ((j as f64 + 0.5) * self.size).clamp(0.0, d),
            f64::from(self.ground(i, j)) / 1000.0,
        )
    }

    /// The nodes of the two triangles of the square north-east of node (`i`, `j`),
    /// counter-clockwise seen from above.
    #[inline]
    pub fn triangles(&self, i: i64, j: i64) -> [[(i64, i64); 3]; 2] {
        let (sw, se, ne, nw) = ((i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1));
        if self.cell(i, j).rising {
            [[sw, se, ne], [sw, ne, nw]]
        } else {
            [[sw, se, nw], [se, ne, nw]]
        }
    }

    #[inline]
    fn cell(&self, i: i64, j: i64) -> Cell {
        let mm = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)].map(|(a, b)| self.ground(a, b));
        let [sw, se, ne, nw] = mm.map(i64::from);
        Cell {
            z: mm.map(|h| f64::from(h) / 1000.0),
            rising: (sw - ne).abs() <= (se - nw).abs(),
        }
    }

    /// The ground's surface at (`x`, `y`): the highest there is (an overhang's top, over one).
    pub fn surface_at(&self, x: f64, y: f64) -> Option<f64> {
        let (i, j) = self.cell_at(x, y)?;
        let runs = self.column(i, j);
        if runs.len() > 1
            && let Some(over) = spans(runs).skip(1).last()
        {
            return Some(self.height(over.top()));
        }
        let along = |p: f64, o: f64| {
            let f = (p - o) / self.size - 0.5;
            (f.floor() as i64, f - f.floor())
        };
        let ((a, u), (b, v)) = (along(x, self.origin[0]), along(y, self.origin[1]));
        Some(self.origin[2] + self.cell(a, b).at(u, v))
    }

    // ------------------------------------------------------------------ edits

    /// Replace the runs of each column `edits` names (normalized). False, changing nothing, if
    /// an index is out of range or a column isn't valid.
    pub fn edit(&mut self, edits: &[ColumnEdit]) -> bool {
        self.apply(edits, None)
    }

    /// [`Voxels::edit`], and if given, the materials replaced too. All or nothing: false,
    /// changing nothing, if the materials aren't valid, an edited column isn't, or a column
    /// left as it is uses a material that would be gone.
    pub fn apply(&mut self, edits: &[ColumnEdit], materials: Option<&[Material]>) -> bool {
        let count = materials.map_or(self.materials.len(), <[Material]>::len);
        let fixed: Vec<(usize, Vec<Run>)> = edits
            .iter()
            .map(|e| (e.index as usize, normalize(&e.runs)))
            .collect();
        if fixed
            .iter()
            .any(|(i, runs)| *i >= self.runs.len() || !column_ok(runs, count))
        {
            return false;
        }
        if let Some(m) = materials {
            let edited: std::collections::HashSet<usize> = fixed.iter().map(|(i, _)| *i).collect();
            let palette_ok = !m.is_empty()
                && m.len() <= 256
                && m.iter()
                    .all(|m| m.color.iter().all(|c| (0.0..=1.0).contains(c)));
            let kept_ok = count >= self.materials.len()
                || self.runs.iter().enumerate().all(|(i, runs)| {
                    edited.contains(&i) || runs.iter().all(|r| usize::from(r.material) < count)
                });
            if !palette_ok || !kept_ok {
                return false;
            }
            self.materials = m.to_vec();
        }
        for (i, runs) in fixed {
            self.runs[i] = runs;
        }
        true
    }

    /// The columns' `[west, south, east, north]` indices that `edits` touch (inclusive).
    pub fn region(&self, edits: &[ColumnEdit]) -> Option<[u32; 4]> {
        edits.iter().fold(None, |r, e| {
            let (i, j) = (e.index % self.columns, e.index / self.columns);
            Some(match r {
                None => [i, j, i, j],
                Some([a, b, c, d]) => [a.min(i), b.min(j), c.max(i), d.max(j)],
            })
        })
    }

    /// This grid moved by `offset`.
    #[must_use]
    pub fn translated(&self, offset: Vec3) -> Voxels {
        Voxels {
            origin: [
                self.origin[0] + offset.x,
                self.origin[1] + offset.y,
                self.origin[2] + offset.z,
            ],
            ..self.clone()
        }
    }

    // ------------------------------------------------------------------ picking

    /// Where `ray` first meets the ground: its surface, an overhang, or the side of the model at
    /// the grid's border. Walks the squares between nodes under its path in order; within each,
    /// the surface is linear on either side of the diagonal, so where the ray crosses it is
    /// exact, and a crossing right on an edge can't slip through.
    pub fn raycast(&self, ray: &Ray) -> Option<GroundHit> {
        /// Farther than any site reaches (meters), so the walk ends for a vertical ray too.
        const FAR: f64 = 1.0e7;
        let s = self.size;
        let (o, d) = (ray.origin - Vec3::from(self.origin), ray.dir);
        let at = |t: f64| o + d * t;
        // Where the ray is over the grid (in plan), and the side it came in by.
        let (mut lo, mut hi) = (0.0f64, f64::INFINITY);
        let mut side = Vec3::ZERO;
        for (axis, width) in self.span().into_iter().enumerate() {
            if d[axis].abs() < 1e-15 {
                if o[axis] < 0.0 || o[axis] > width {
                    return None;
                }
                continue;
            }
            let (a, b) = (-o[axis] / d[axis], (width - o[axis]) / d[axis]);
            if a.min(b) > lo {
                lo = a.min(b);
                side = Vec3::ZERO;
                side[axis] = -d[axis].signum();
            }
            hi = hi.min(a.max(b));
        }
        if lo > hi {
            return None;
        }
        hi = hi.min(lo + FAR);

        // Squares between nodes: the one north-east of node `i` covers `i + 0.5` to `i + 1.5`
        // columns.
        let start = at(lo);
        let square = |p: f64, n: u32| ((p / s - 0.5).floor() as i64).clamp(-1, i64::from(n) - 1);
        let (mut i, mut j) = (square(start.x, self.columns), square(start.y, self.rows));
        let step = |v: f64| if v > 0.0 { 1i64 } else { -1 };
        let (sx, sy) = (step(d.x), step(d.y));
        let edge = |c: i64, st: i64| (c as f64 + 0.5 + f64::from(u8::from(st > 0))) * s;
        let reach = |to: f64, from: f64, dv: f64| {
            if dv.abs() < 1e-15 {
                f64::INFINITY
            } else {
                (to - from) / dv
            }
        };

        // The ray's height over the surface at `t`, in square `c` at (`i`, `j`).
        let over = |c: &Cell, i: i64, j: i64, t: f64| {
            let p = at(t);
            let u = (p.x / s - 0.5 - i as f64).clamp(0.0, 1.0);
            let v = (p.y / s - 0.5 - j as f64).clamp(0.0, 1.0);
            (p.z - c.at(u, v), c.split(u, v), u, v)
        };
        let mut cell = self.cell(i, j);
        let (mut t0, (mut f0, ..)) = (lo, over(&cell, i, j, lo));
        // Into the side of the model.
        if lo > 0.0 && f0 < 0.0 && start.z >= 0.0 {
            return Some(GroundHit {
                t: lo,
                normal: side,
            });
        }
        let above = f0 >= 0.0;
        for _ in 0..self.columns as usize + self.rows as usize + 4 {
            let t_x = reach(edge(i, sx), o.x, d.x);
            let t_y = reach(edge(j, sy), o.y, d.y);
            let t_out = t_x.min(t_y).min(hi).max(t0);
            // The surface: linear up to the diagonal, and past it.
            let (_, s0, ..) = over(&cell, i, j, t0);
            let (_, s1, ..) = over(&cell, i, j, t_out);
            let diagonal = (s0 * s1 < 0.0).then(|| t0 + (t_out - t0) * s0 / (s0 - s1));
            let mut hit: Option<GroundHit> = None;
            for t1 in diagonal.into_iter().chain([t_out]) {
                let (f1, ..) = over(&cell, i, j, t1);
                if hit.is_none() && (if above { f1 <= 0.0 } else { f1 >= 0.0 }) {
                    let k = if f0 == f1 { 0.0 } else { f0 / (f0 - f1) };
                    let t = t0 + (t1 - t0) * k.clamp(0.0, 1.0);
                    let (_, _, u, v) = over(&cell, i, j, (t0 + t1) * 0.5);
                    let (gx, gy) = cell.gradient(u, v);
                    hit = Some(GroundHit {
                        t,
                        normal: Vec3::new(-gx, -gy, s).normalize(),
                    });
                }
                (t0, f0) = (t1, f1);
            }
            // Overhangs over the columns it is within.
            let nearest = hit.map_or(t_out, |h| h.t);
            let hanging = self.overhang(i, j, o, d, lo);
            if let Some(h) = hanging.filter(|h| h.t <= nearest + 1e-9) {
                hit = Some(h);
            }
            if hit.is_some() || t_out >= hi {
                return hit;
            }
            if t_x < t_y {
                i += sx;
            } else {
                j += sy;
            }
            if !(-1..i64::from(self.columns)).contains(&i)
                || !(-1..i64::from(self.rows)).contains(&j)
            {
                return None;
            }
            cell = self.cell(i, j);
        }
        None
    }

    /// Where the ray from `o` along `d` (from the grid's origin) first enters an overhang over
    /// one of the four columns around the square at (`i`, `j`), after `lo`.
    fn overhang(&self, i: i64, j: i64, o: Vec3, d: Vec3, lo: f64) -> Option<GroundHit> {
        let mut best: Option<GroundHit> = None;
        for (a, b) in [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)] {
            let (Ok(a), Ok(b)) = (u32::try_from(a), u32::try_from(b)) else {
                continue;
            };
            if a >= self.columns || b >= self.rows || self.column(a, b).len() < 2 {
                continue;
            }
            for span in spans(self.column(a, b)).skip(1) {
                let min = Vec3::new(
                    f64::from(a) * self.size,
                    f64::from(b) * self.size,
                    f64::from(span.bottom) / 1000.0,
                );
                let max = Vec3::new(
                    min.x + self.size,
                    min.y + self.size,
                    f64::from(span.top()) / 1000.0,
                );
                if let Some(h) = enter_box(o, d, min, max)
                    && h.t >= lo
                    && best.is_none_or(|b| h.t < b.t)
                {
                    best = Some(h);
                }
            }
        }
        best
    }
}

/// Runs in order, apart (or touching only when their materials differ), of the first `count`
/// materials, and within range.
fn column_ok(runs: &[Run], count: usize) -> bool {
    runs.iter().all(|r| {
        r.height > 0
            && usize::from(r.material) < count
            && r.bottom.checked_add_unsigned(r.height).is_some()
    }) && runs.windows(2).all(|w| {
        w[0].top() < w[1].bottom || (w[0].top() == w[1].bottom && w[0].material != w[1].material)
    })
}

/// Where the ray from `o` along `d` enters the box from `min` to `max`, from outside it.
fn enter_box(o: Vec3, d: Vec3, min: Vec3, max: Vec3) -> Option<GroundHit> {
    let (mut lo, mut hi) = (0.0f64, f64::INFINITY);
    let mut normal = Vec3::ZERO;
    for k in 0..3 {
        if d[k].abs() < 1e-15 {
            if o[k] < min[k] || o[k] > max[k] {
                return None;
            }
            continue;
        }
        let (a, b) = ((min[k] - o[k]) / d[k], (max[k] - o[k]) / d[k]);
        if a.min(b) > lo {
            lo = a.min(b);
            normal = Vec3::ZERO;
            normal[k] = -d[k].signum();
        }
        hi = hi.min(a.max(b));
    }
    (lo <= hi && normal != Vec3::ZERO).then_some(GroundHit { t: lo, normal })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slope() -> Terrain {
        Terrain::from_fn([0.0, 0.0], 2.0, 11, 11, |x, y| 0.1 * x + 0.05 * y)
    }

    fn grid() -> Voxels {
        Voxels::from_height_field(&slope(), VOXEL_SIZE, default_materials(), 0)
    }

    /// Uneven ground, some of it steep.
    fn hills() -> Voxels {
        let t = Terrain::from_fn([-20.0, -10.0], 2.0, 21, 16, |x, y| {
            0.2 * x + (x * 0.4).sin() * (y * 0.5).cos() * 2.0
        });
        Voxels::from_height_field(&t, VOXEL_SIZE, default_materials(), 0)
    }

    fn run(bottom: i32, height: u32, material: u8) -> Run {
        Run {
            bottom,
            height,
            material,
        }
    }

    #[test]
    fn a_height_field_becomes_columns_at_its_heights() {
        let t = slope();
        let v = grid();
        assert!(v.is_valid());
        assert_eq!((v.columns, v.rows), (40, 40), "0.5 m over 20 m");
        for j in 0..v.rows {
            for i in 0..v.columns {
                let [x, y] = v.center(i, j);
                let (h, top) = (t.height_at(x, y).unwrap(), v.surface_at(x, y).unwrap());
                assert!((top - h).abs() <= 0.0005 + 1e-9, "{i},{j}: {top} for {h}");
                assert_eq!(v.column(i, j).len(), 1, "one run");
            }
        }
        let json = serde_json::to_string(&v).unwrap();
        assert!(json.contains("[0,"), "runs are compact triples");
        assert_eq!(serde_json::from_str::<Voxels>(&json).unwrap(), v);
    }

    #[test]
    fn the_surface_is_continuous_and_runs_level_to_the_border() {
        let v = hills();
        let [x0, y0, x1, y1] = v.extent();
        // Either side of every kind of edge (between squares, across diagonals), it agrees.
        let mut y = y0 + 0.01;
        while y < y1 {
            let mut x = x0 + 0.01;
            while x < x1 - 0.02 {
                let (a, b) = (
                    v.surface_at(x, y).unwrap(),
                    v.surface_at(x + 1e-7, y).unwrap(),
                );
                assert!((a - b).abs() < 1e-6, "at {x}, {y}: {a} and {b}");
                x += 0.12;
            }
            y += 0.37;
        }
        // Outside the outermost nodes, the height of the nearest one, up to the border and on it.
        let [x, y] = v.center(0, 7);
        for x in [x, x0 + 0.1, x0] {
            let h = v.surface_at(x, y).unwrap();
            assert!((h - v.height(v.ground(0, 7))).abs() < 1e-12, "{h}");
        }
        let [_, y] = v.center(0, 7);
        assert!(
            v.surface_at(x1, y).is_some(),
            "the far border is ground too"
        );
        assert_eq!(v.surface_at(x1 + 0.01, y), None);
        assert_eq!(v.surface_at(x0, y1 + 0.01), None);
    }

    #[test]
    fn rays_land_on_the_surface_where_they_first_cross_it() {
        let near = hills();
        let offset = Vec3::new(5.0e6, -5.0e6, 1000.0);
        for (v, o, eps) in [
            (near.clone(), Vec3::ZERO, 1e-9),
            (near.translated(offset), offset, 1e-6),
        ] {
            let mut hits = 0;
            for k in 0..600 {
                // From around and above, at points across the site, some rays nearly level.
                let a = f64::from(k) * 0.7;
                let aim = Vec3::new(
                    -20.0 + f64::from(k % 25) * 1.6,
                    -10.0 + f64::from(k % 19) * 1.5,
                    0.0,
                );
                let from = Vec3::new(30.0 * a.cos(), 25.0 * a.sin(), 3.0 + f64::from(k % 7) * 4.0);
                let ray = Ray::new(o + from, aim - from);
                let over = |t: f64| {
                    let p = ray.at(t);
                    v.surface_at(p.x, p.y).map(|s| p.z - s)
                };
                // The first place it goes under, stepping along it.
                let step = 0.01;
                let first = (0..12_000)
                    .map(|n| f64::from(n) * step)
                    .find(|t| over(*t).is_some_and(|h| h < 0.0));
                match (v.raycast(&ray), first) {
                    (Some(h), Some(t)) => {
                        assert!(
                            h.t <= t + 1e-9 && h.t > t - step - 1e-6,
                            "{k}: {} vs {t}",
                            h.t
                        );
                        if h.normal.z > 0.0 {
                            assert!(over(h.t).unwrap().abs() < eps, "{k}: on the surface");
                            hits += 1;
                        } else {
                            // In through the side of the model.
                            assert!(over(h.t + 1e-6).unwrap() < 0.0, "{k}");
                        }
                    }
                    (hit, None) => {
                        // (Stepping can pass over a crest it only just clips.)
                        assert!(
                            hit.is_none_or(|h| over(h.t + step).is_none_or(|d| d < 0.02)),
                            "{k}"
                        );
                    }
                    (None, t) => panic!("{k}: missed the ground at {t:?}"),
                }
            }
            assert!(hits > 300, "{hits} on the surface");
        }
    }

    #[test]
    fn rays_meet_nodes_edges_sides_and_nothing_else() {
        let v = grid();
        // Straight down onto a node, and onto the border.
        let [x, y] = v.center(10, 12);
        for (x, y) in [(x, y), (0.0, y), (20.0, 20.0)] {
            let top = v.surface_at(x, y).unwrap();
            let hit = v
                .raycast(&Ray::new(Vec3::new(x, y, 50.0), -Vec3::Z))
                .unwrap();
            assert!((hit.t - (50.0 - top)).abs() < 1e-9, "{x}, {y}: {hit:?}");
            assert!(hit.normal.z > 0.9);
        }
        // Along the ground from the low side: into the edge of the model.
        let level = v.surface_at(0.0, y).unwrap() - 0.1;
        let hit = v
            .raycast(&Ray::new(Vec3::new(-5.0, y, level), Vec3::X))
            .unwrap();
        assert!(
            (hit.t - 5.0).abs() < 1e-9 && hit.normal == -Vec3::X,
            "{hit:?}"
        );
        // A little higher it clears the edge and meets the slope.
        let hit = v
            .raycast(&Ray::new(Vec3::new(-5.0, y, level + 0.4), Vec3::X))
            .unwrap();
        let p = Vec3::new(-5.0 + hit.t, y, level + 0.4);
        assert!(
            (v.surface_at(p.x, p.y).unwrap() - p.z).abs() < 1e-9 && p.x > 1.0,
            "{p:?}"
        );
        // The slope rises 1 in 10 east and 1 in 20 north.
        assert!((hit.normal.x / hit.normal.z + 0.1).abs() < 0.01, "{hit:?}");
        // Up, past and over it: nothing.
        for (from, dir) in [
            (Vec3::new(-5.0, -5.0, 50.0), Vec3::Z),
            (Vec3::new(5.0, 5.0, 50.0), Vec3::Z),
            (Vec3::new(-5.0, y, 40.0), Vec3::X),
            (Vec3::new(-5.0, -1.0, 0.0), Vec3::X),
        ] {
            assert_eq!(v.raycast(&Ray::new(from, dir)), None, "{from:?} {dir:?}");
        }
    }

    #[test]
    fn overhangs_are_columns_of_several_spans() {
        let mut v = grid();
        let index = v.index(5, 5) as u32;
        let base = v.column(5, 5)[0];
        // A slab 0.5 m thick, a meter above the ground.
        let runs = vec![base, run(base.top() + 1000, 500, 5)];
        assert!(v.edit(&[ColumnEdit { index, runs }]));
        assert_eq!(spans(v.column(5, 5)).count(), 2);
        let [x, y] = v.center(5, 5);
        let ground = v.height(base.top());
        assert_eq!(
            v.surface_at(x, y),
            Some(v.height(base.top() + 1500)),
            "its top"
        );
        assert_eq!(v.ground(5, 5), base.top(), "over the ground");
        // From below it, looking up: its underside. From above: its top. From beside it: its
        // side; under it, a ray goes through.
        let up = v
            .raycast(&Ray::new(Vec3::new(x, y, ground + 0.25), Vec3::Z))
            .unwrap();
        assert!(
            up.normal == -Vec3::Z && (up.t - 0.75).abs() < 1e-9,
            "{up:?}"
        );
        let down = v
            .raycast(&Ray::new(Vec3::new(x, y, ground + 10.0), -Vec3::Z))
            .unwrap();
        assert!(
            down.normal == Vec3::Z && (down.t - 8.5).abs() < 1e-9,
            "{down:?}"
        );
        let across = |z: f64| v.raycast(&Ray::new(Vec3::new(x - 2.0, y, ground + z), Vec3::X));
        let side = across(1.25).unwrap();
        assert!(
            side.normal == -Vec3::X && (side.t - 1.75).abs() < 1e-9,
            "{side:?}"
        );
        assert!(
            across(0.6).unwrap().t > 3.0,
            "under it, to the slope beyond"
        );
        // An invalid edit changes nothing.
        let before = v.clone();
        for bad in [vec![run(0, 1, 99)], vec![run(i32::MAX, 5, 0)]] {
            assert!(!v.edit(&[ColumnEdit { index, runs: bad }]));
        }
        assert_eq!(v, before);
    }

    #[test]
    fn a_hole_goes_down_to_the_base() {
        let mut v = grid();
        let index = v.index(8, 8) as u32;
        assert!(v.edit(&[ColumnEdit {
            index,
            runs: Vec::new()
        }]));
        assert!(v.is_valid());
        let [x, y] = v.center(8, 8);
        assert_eq!(v.surface_at(x, y), Some(v.height(0)));
        let hit = v
            .raycast(&Ray::new(Vec3::new(x, y, 50.0), -Vec3::Z))
            .unwrap();
        assert!((50.0 - hit.t - v.height(0)).abs() < 1e-9);
    }

    #[test]
    fn column_operations() {
        let col = vec![run(0, 4000, 0)];
        // Fill up to 4.123 m in grass, cut down to 1.5 m in water: that surface, 200 mm deep.
        assert_eq!(
            with_top(&col, 4123, 1),
            vec![run(0, 3923, 0), run(3923, 200, 1)]
        );
        assert_eq!(
            with_top(&col, 5000, 1),
            vec![run(0, 4000, 0), run(4000, 1000, 1)]
        );
        assert_eq!(
            with_top(&col, 1500, 4),
            vec![run(0, 1300, 0), run(1300, 200, 4)]
        );
        let lawn = painted(&col, 1);
        assert_eq!(lawn, vec![run(0, 3800, 0), run(3800, 200, 1)]);
        assert_eq!(painted(&lawn, 0), col, "painted back");
        // Moved by a millimetre or by meters, a lawn stays a lawn.
        for top in [4001, 6000, 3999, 2500] {
            let moved = moved_to(&lawn, top);
            let last = moved.last().unwrap();
            assert_eq!((last.top(), last.material), (top, 1));
            assert_eq!(moved[0].material, 0, "on the same board");
        }
        // Below its base, the column goes deeper rather than away.
        let deep = moved_to(&col, -2500);
        assert_eq!(deep, vec![run(-3500, 1000, 0)]);
        assert_eq!(solid(&with_top(&col, 4123, 1)), 4123);
        // Under an overhang, the ground stays as it was.
        let cave = vec![run(0, 1000, 0), run(3000, 500, 2)];
        assert_eq!(
            moved_to(&cave, 3600),
            vec![run(0, 1000, 0), run(3000, 600, 2)]
        );
        assert_eq!(painted(&cave, 1)[0], run(0, 1000, 0));
        // Normalizing merges touching runs of one material and drops empty ones.
        let messy = [run(200, 200, 1), run(0, 200, 1), run(900, 0, 1)];
        assert_eq!(normalize(&messy), vec![run(0, 400, 1)]);
    }

    #[test]
    fn the_engine_edits_voxels_all_or_nothing_and_picks_them() {
        use crate::camera::CameraCommand;
        use crate::engine::{Command, Engine, Event};
        let mut e = Engine::new();
        let mut t = slope();
        e.dispatch(&Command::SetViewport {
            width: 400.0,
            height: 300.0,
        })
        .unwrap();
        e.dispatch(&Command::SetTerrain {
            terrain: Some(t.clone()),
        })
        .unwrap();
        let raise = |v: &Voxels, i: u32, j: u32| ColumnEdit {
            index: v.index(i, j) as u32,
            runs: moved_to(v.column(i, j), v.top(i, j).unwrap() + 37),
        };
        // No voxels yet: refused.
        let v = grid();
        assert!(
            e.dispatch(&Command::EditVoxels {
                columns: vec![raise(&v, 3, 4)],
                materials: None
            })
            .is_err()
        );
        t.voxels = Some(v.clone());
        e.dispatch(&Command::SetTerrain { terrain: Some(t) })
            .unwrap();
        // One event, for the region edited.
        let events = e
            .dispatch(&Command::EditVoxels {
                columns: vec![raise(&v, 3, 4), raise(&v, 7, 2)],
                materials: None,
            })
            .unwrap();
        assert_eq!(
            events,
            vec![Event::VoxelsChanged {
                region: [3, 2, 7, 4]
            }]
        );
        let now = e.scene().terrain().unwrap().voxels.clone().unwrap();
        assert_eq!(now.top(3, 4), v.top(3, 4).map(|k| k + 37), "by 37 mm");
        // Invalid: nothing changes.
        let bad = ColumnEdit {
            index: 10_000,
            runs: vec![],
        };
        assert!(
            e.dispatch(&Command::EditVoxels {
                columns: vec![raise(&now, 1, 1), bad],
                materials: None
            })
            .is_err()
        );
        assert_eq!(e.scene().terrain().unwrap().voxels.as_ref(), Some(&now));
        // A material it doesn't know yet, with the palette grown in the same edit.
        let mut palette = now.materials.clone();
        palette.push(Material::new("Clay", [0.7, 0.4, 0.3]));
        let clay = (palette.len() - 1) as u8;
        e.dispatch(&Command::EditVoxels {
            columns: vec![ColumnEdit {
                index: now.index(5, 5) as u32,
                runs: painted(now.column(5, 5), clay),
            }],
            materials: Some(palette),
        })
        .unwrap();
        let v = e.scene().terrain().unwrap().voxels.clone().unwrap();
        assert_eq!(v.column(5, 5).last().unwrap().material, clay);
        // Picking lands on the surface.
        let [x, y] = v.center(3, 4);
        let top = v.surface_at(x, y).unwrap();
        e.dispatch(&Command::Camera {
            command: CameraCommand::LookAt {
                eye: Vec3::new(x, y - 0.01, top + 30.0),
                target: Vec3::new(x, y, top),
            },
        })
        .unwrap();
        let p = e.pick(200.0, 150.0).expect("a pick");
        assert!((p - Vec3::new(x, y, top)).length() < 0.5, "{p:?}");
        assert!(
            (v.surface_at(p.x, p.y).unwrap() - p.z).abs() < 1e-9,
            "{p:?}"
        );
    }
}
