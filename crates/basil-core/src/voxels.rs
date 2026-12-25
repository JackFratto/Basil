//! Voxel terrain: the site's ground as a 3D grid of cubes, each solid or empty and of one
//! material. Every terrain tool edits it, and the renderer draws it as a model in card.
//!
//! Stored as columns: for each cell of the plan, its solid runs from the bottom up (a layer and
//! a height in voxels, and a material). Plain ground is one run per column; overhangs and
//! caves are more than one. Positions are world meters, Z-up (ADR 0004): voxel `(i, j, k)`
//! spans `origin + [i, j, k] × size` to `origin + [i + 1, j + 1, k + 1] × size`.

use crate::coords::Vec3;
use crate::geom::Ray;
use crate::terrain::Terrain;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The edge of a voxel (meters), unless a grid says otherwise.
pub const VOXEL_SIZE: f64 = 0.5;
/// How deep a voxelized site goes below its lowest ground (meters): room to dig a basement or
/// a pond, and the thickness of the model's base at its edges.
pub const BASE_DEPTH: f64 = 4.0;

/// Solid voxels stacked in one column, all of one material: layers `bottom` to
/// `bottom + height - 1`. Serialized as `[bottom, height, material]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(try_from = "[i64; 3]", into = "[i64; 3]")]
#[ts(type = "[number, number, number]")]
pub struct Run {
    pub bottom: i32,
    pub height: u32,
    pub material: u8,
}

impl Run {
    /// The layer just above it.
    #[inline]
    pub fn top(&self) -> i32 {
        self.bottom + self.height as i32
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

/// What a voxel is made of, as drawn.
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

/// The materials a new voxel grid starts with: the site's board first, then the ground a person
/// draws with.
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

/// Where a ray met the voxels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoxelHit {
    /// Distance along the ray.
    pub t: f64,
    /// The voxel hit, `[column, row, layer]`.
    pub voxel: [i32; 3],
    /// The outward normal of the face hit (a unit axis).
    pub normal: Vec3,
}

/// A grid of cubic voxels. See the [module docs](self).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Voxels {
    /// The world position of voxel `(0, 0, 0)`'s minimum corner, `[x, y, z]` (meters).
    pub origin: [f64; 3],
    /// The edge of every voxel (meters).
    pub size: f64,
    pub columns: u32,
    pub rows: u32,
    /// Each column's runs, bottom up, apart and not touching when they share a material:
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

/// A column's layers as a list of `(layer, material)`, bottom up, for edits layer by layer.
fn expand(runs: &[Run]) -> Vec<(i32, u8)> {
    runs.iter()
        .flat_map(|r| (r.bottom..r.top()).map(move |k| (k, r.material)))
        .collect()
}

fn collapse(layers: &[(i32, u8)]) -> Vec<Run> {
    normalize(
        &layers
            .iter()
            .map(|&(k, m)| Run {
                bottom: k,
                height: 1,
                material: m,
            })
            .collect::<Vec<_>>(),
    )
}

/// The column with its ground at `top` (the layer above the new surface): everything at `top`
/// and above is cut away, and if the ground was lower, it is filled up to `top` with
/// `material`. The new surface layer takes `material` either way (caves below stay).
pub fn with_top(runs: &[Run], top: i32, material: u8) -> Vec<Run> {
    let mut layers: Vec<(i32, u8)> = expand(runs).into_iter().filter(|(k, _)| *k < top).collect();
    let ground = layers.last().map_or(top - 1, |(k, _)| k + 1);
    for k in ground..top {
        layers.push((k, material));
    }
    if let Some(last) = layers.last_mut() {
        last.1 = material;
    }
    collapse(&layers)
}

/// The column with its surface layer in `material`.
pub fn painted(runs: &[Run], material: u8) -> Vec<Run> {
    let mut layers = expand(runs);
    if let Some(last) = layers.last_mut() {
        last.1 = material;
    }
    collapse(&layers)
}

/// The column one layer higher (in its surface's material), or one lower (keeping at least
/// one layer).
pub fn stepped(runs: &[Run], up: bool) -> Vec<Run> {
    let mut layers = expand(runs);
    match (up, layers.last().copied()) {
        (true, Some((k, m))) => layers.push((k + 1, m)),
        (false, Some(_)) if layers.len() > 1 => {
            layers.pop();
        }
        _ => {}
    }
    collapse(&layers)
}

/// The column's surface moved to `top`, keeping its surface material.
pub fn moved_to(runs: &[Run], top: i32) -> Vec<Run> {
    let material = runs.last().map_or(0, |r| r.material);
    with_top(
        runs,
        top.max(runs.first().map_or(top, |r| r.bottom + 1)),
        material,
    )
}

impl Voxels {
    /// The height field `t` as voxels `size` meters on an edge, all of `material`: each column
    /// solid from [`BASE_DEPTH`] below the lowest ground (to a whole voxel) up to its surface,
    /// the surface at the level its middle reaches, rounded down to a whole voxel.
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
                let top = ((h - oz) / size + 1e-9).floor().max(1.0) as u32;
                vec![Run {
                    bottom: 0,
                    height: top,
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

    /// A finite origin, a positive size, at least one column, a column of runs for each cell,
    /// every column normalized and every material known and in range.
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
        runs.iter()
            .all(|r| r.height > 0 && usize::from(r.material) < self.materials.len())
            && runs.windows(2).all(|w| {
                w[0].top() < w[1].bottom
                    || (w[0].top() == w[1].bottom && w[0].material != w[1].material)
            })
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
        [
            x,
            y,
            x + f64::from(self.columns) * self.size,
            y + f64::from(self.rows) * self.size,
        ]
    }

    /// The column holding (`x`, `y`).
    pub fn cell_at(&self, x: f64, y: f64) -> Option<(u32, u32)> {
        let i = ((x - self.origin[0]) / self.size).floor();
        let j = ((y - self.origin[1]) / self.size).floor();
        let inside = |v: f64, n: u32| v >= 0.0 && v < f64::from(n);
        (inside(i, self.columns) && inside(j, self.rows)).then_some((i as u32, j as u32))
    }

    /// The middle of column (`column`, `row`) in plan.
    pub fn center(&self, column: u32, row: u32) -> [f64; 2] {
        [
            self.origin[0] + (f64::from(column) + 0.5) * self.size,
            self.origin[1] + (f64::from(row) + 0.5) * self.size,
        ]
    }

    /// The height of the bottom of `layer` (meters).
    pub fn layer_z(&self, layer: i32) -> f64 {
        self.origin[2] + f64::from(layer) * self.size
    }

    /// The layer holding height `z`.
    pub fn layer_at(&self, z: f64) -> i32 {
        ((z - self.origin[2]) / self.size + 1e-9).floor() as i32
    }

    /// The material of voxel (`column`, `row`, `layer`), if it is solid.
    pub fn material(&self, column: u32, row: u32, layer: i32) -> Option<u8> {
        self.column(column, row)
            .iter()
            .find(|r| r.bottom <= layer && layer < r.top())
            .map(|r| r.material)
    }

    /// The layer above column (`column`, `row`)'s highest solid voxel.
    pub fn top(&self, column: u32, row: u32) -> Option<i32> {
        self.column(column, row).last().map(Run::top)
    }

    /// The height of the ground's surface at (`x`, `y`): the top of its column's highest voxel.
    pub fn surface_at(&self, x: f64, y: f64) -> Option<f64> {
        let (i, j) = self.cell_at(x, y)?;
        Some(self.layer_z(self.top(i, j)?))
    }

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
        let column_ok = |runs: &[Run]| {
            runs.iter()
                .all(|r| r.height > 0 && usize::from(r.material) < count)
                && runs.windows(2).all(|w| {
                    w[0].top() < w[1].bottom
                        || (w[0].top() == w[1].bottom && w[0].material != w[1].material)
                })
        };
        if fixed
            .iter()
            .any(|(i, runs)| *i >= self.runs.len() || !column_ok(runs))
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

    /// Where `ray` first meets a solid voxel: walks the columns under its path in order, and in
    /// each finds where it enters a run (through a side, the top or the bottom).
    pub fn raycast(&self, ray: &Ray) -> Option<VoxelHit> {
        let s = self.size;
        let [ox, oy, _] = self.origin;
        let [x0, y0, x1, y1] = self.extent();
        let (o, d) = (ray.origin, ray.dir);
        // Where the ray is over the grid (in plan), and the side it came in by.
        let (mut lo, mut hi) = (0.0f64, f64::INFINITY);
        let mut side = Vec3::ZERO;
        for (axis, a, b) in [(0, x0, x1), (1, y0, y1)] {
            let (oa, da) = (o[axis], d[axis]);
            if da.abs() < 1e-15 {
                if oa < a || oa > b {
                    return None;
                }
                continue;
            }
            let (ta, tb) = ((a - oa) / da, (b - oa) / da);
            let enter = ta.min(tb);
            if enter > lo {
                lo = enter;
                side = Vec3::ZERO;
                side[axis] = -da.signum();
            }
            hi = hi.min(ta.max(tb));
        }
        if lo > hi {
            return None;
        }
        let p = ray.at(lo + 1e-9);
        let clamp = |v: f64, n: u32| (v.floor() as i64).clamp(0, i64::from(n) - 1);
        let mut i = clamp((p.x - ox) / s, self.columns);
        let mut j = clamp((p.y - oy) / s, self.rows);
        let step = |v: f64| if v > 0.0 { 1i64 } else { -1 };
        let (sx, sy) = (step(d.x), step(d.y));
        let edge = |c: i64, st: i64, origin: f64| origin + (c + i64::from(st > 0)) as f64 * s;
        let span = |e: f64, from: f64, dv: f64| {
            if dv.abs() < 1e-15 {
                f64::INFINITY
            } else {
                (e - from) / dv
            }
        };
        let mut t_x = span(edge(i, sx, ox), o.x, d.x);
        let mut t_y = span(edge(j, sy, oy), o.y, d.y);
        let (dt_x, dt_y) = (span(s, 0.0, d.x.abs()), span(s, 0.0, d.y.abs()));
        let mut t_enter = lo;
        let steps = self.columns as usize + self.rows as usize + 2;
        for _ in 0..steps {
            let t_exit = t_x.min(t_y).min(hi);
            let z_in = o.z + d.z * t_enter;
            let mut best: Option<(f64, i32, Vec3)> = None;
            for r in self.column(i as u32, j as u32) {
                let (zb, zt) = (self.layer_z(r.bottom), self.layer_z(r.top()));
                let hit = if (zb..=zt).contains(&z_in) {
                    // In through the side (or starting inside it).
                    let k = self.layer_at(z_in).clamp(r.bottom, r.top() - 1);
                    Some((t_enter, k, side))
                } else if d.z < 0.0 && z_in > zt {
                    let t = (zt - o.z) / d.z;
                    (t <= t_exit).then_some((t, r.top() - 1, Vec3::Z))
                } else if d.z > 0.0 && z_in < zb {
                    let t = (zb - o.z) / d.z;
                    (t <= t_exit).then_some((t, r.bottom, -Vec3::Z))
                } else {
                    None
                };
                if let Some(h) = hit
                    && best.is_none_or(|b| h.0 < b.0)
                {
                    best = Some(h);
                }
            }
            if let Some((t, k, normal)) = best {
                return Some(VoxelHit {
                    t,
                    voxel: [i as i32, j as i32, k],
                    normal,
                });
            }
            if t_exit >= hi {
                return None;
            }
            if t_x < t_y {
                i += sx;
                t_enter = t_x;
                t_x += dt_x;
                side = Vec3::new(-sx as f64, 0.0, 0.0);
            } else {
                j += sy;
                t_enter = t_y;
                t_y += dt_y;
                side = Vec3::new(0.0, -sy as f64, 0.0);
            }
            if !(0..i64::from(self.columns)).contains(&i) || !(0..i64::from(self.rows)).contains(&j)
            {
                return None;
            }
        }
        None
    }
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

    #[test]
    fn a_height_field_becomes_columns_at_its_levels() {
        let t = slope();
        let v = grid();
        assert!(v.is_valid());
        assert_eq!((v.columns, v.rows), (40, 40), "0.5 m over 20 m");
        for j in 0..v.rows {
            for i in 0..v.columns {
                let [x, y] = v.center(i, j);
                let h = t.height_at(x, y).unwrap();
                let top = v.surface_at(x, y).unwrap();
                assert!(
                    top <= h + 1e-9 && h - top < VOXEL_SIZE,
                    "{i},{j}: {top} for {h}"
                );
                assert_eq!(v.column(i, j).len(), 1, "one run");
            }
        }
        let json = serde_json::to_string(&v).unwrap();
        assert!(json.contains("[0,"), "runs are compact triples");
        assert_eq!(serde_json::from_str::<Voxels>(&json).unwrap(), v);
    }

    #[test]
    fn rays_meet_the_first_solid_face() {
        let v = grid();
        // Straight down onto a column's top.
        let [x, y] = v.center(10, 12);
        let top = v.surface_at(x, y).unwrap();
        let down = Ray::new(Vec3::new(x, y, 50.0), -Vec3::Z);
        let hit = v.raycast(&down).unwrap();
        assert!((hit.t - (50.0 - top)).abs() < 1e-9);
        assert_eq!(hit.normal, Vec3::Z);
        assert_eq!(&hit.voxel[..2], &[10, 12]);
        // Along the ground from the low side: into the side of the first column tall enough.
        let level = top - 0.1;
        let east = Ray::new(Vec3::new(-5.0, y, level), Vec3::X);
        let hit = v.raycast(&east).unwrap();
        let p = east.at(hit.t);
        assert!(v.surface_at(p.x + 0.01, p.y).unwrap() > level);
        assert!(hit.normal == -Vec3::X || hit.normal == Vec3::Z, "{hit:?}");
        // Missing it entirely.
        assert!(
            v.raycast(&Ray::new(Vec3::new(-5.0, -5.0, 50.0), Vec3::Z))
                .is_none()
        );
        // At survey coordinates, the same hit.
        let far = v.translated(Vec3::new(5.0e6, -5.0e6, 1000.0));
        let down_far = Ray::new(Vec3::new(x + 5.0e6, y - 5.0e6, 1050.0), -Vec3::Z);
        assert!((far.raycast(&down_far).unwrap().t - hit_t(&v, &down)).abs() < 1e-6);
    }

    fn hit_t(v: &Voxels, r: &Ray) -> f64 {
        v.raycast(r).unwrap().t
    }

    #[test]
    fn overhangs_are_columns_of_several_runs() {
        let mut v = grid();
        let i = v.index(5, 5) as u32;
        let base = v.column(5, 5)[0];
        // A slab hanging two voxels above the ground.
        let runs = vec![
            base,
            Run {
                bottom: base.top() + 2,
                height: 1,
                material: 5,
            },
        ];
        assert!(v.edit(&[ColumnEdit { index: i, runs }]));
        assert_eq!(v.column(5, 5).len(), 2);
        let [x, y] = v.center(5, 5);
        // From below the slab (inside the gap), looking up: its underside.
        let gap = v.layer_z(base.top()) + 0.25;
        let hit = v.raycast(&Ray::new(Vec3::new(x, y, gap), Vec3::Z)).unwrap();
        assert_eq!(hit.normal, -Vec3::Z);
        assert!((hit.t - 0.75).abs() < 1e-9);
        // An invalid edit changes nothing.
        let before = v.clone();
        let bad = vec![Run {
            bottom: 0,
            height: 1,
            material: 99,
        }];
        assert!(!v.edit(&[ColumnEdit {
            index: i,
            runs: bad
        }]));
        assert_eq!(v, before);
    }

    #[test]
    fn column_operations() {
        let col = vec![Run {
            bottom: 0,
            height: 4,
            material: 0,
        }];
        // Fill up to 6 in grass, cut down to 2 in water.
        let filled = with_top(&col, 6, 1);
        assert_eq!(filled.last().unwrap().top(), 6);
        assert_eq!(filled.last().unwrap().material, 1);
        let cut = with_top(&col, 2, 4);
        assert_eq!(cut.last().unwrap().top(), 2);
        assert_eq!(cut.last().unwrap().material, 4, "the new surface");
        assert_eq!(painted(&col, 3).last().unwrap().material, 3);
        assert_eq!(painted(&col, 3)[0].height, 3, "only the top layer");
        assert_eq!(stepped(&col, true).last().unwrap().top(), 5);
        assert_eq!(stepped(&col, false).last().unwrap().top(), 3);
        let one = vec![Run {
            bottom: 0,
            height: 1,
            material: 0,
        }];
        assert_eq!(stepped(&one, false), one, "never down to nothing");
        assert_eq!(moved_to(&col, 7).last().unwrap().top(), 7);
        // Normalizing merges touching runs of one material and drops empty ones.
        let messy = [
            Run {
                bottom: 2,
                height: 2,
                material: 1,
            },
            Run {
                bottom: 0,
                height: 2,
                material: 1,
            },
            Run {
                bottom: 9,
                height: 0,
                material: 1,
            },
        ];
        assert_eq!(
            normalize(&messy),
            vec![Run {
                bottom: 0,
                height: 4,
                material: 1
            }]
        );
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
            runs: stepped(v.column(i, j), true),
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
        assert_eq!(now.top(3, 4), v.top(3, 4).map(|k| k + 1));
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
        // Picking lands on the voxels' surface.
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
        let ray = e.observe().screen_ray(200.0, 150.0, &e.viewport());
        let hit = v.raycast(&ray).expect("over the voxels");
        assert!((p - ray.at(hit.t)).length() < 1e-6, "{p:?} vs {hit:?}");
        // On a voxel's top or side, not the plane under it.
        assert!(p.z >= v.layer_z(0) && (p.z - top).abs() < 1.0, "{p:?}");
    }
}
