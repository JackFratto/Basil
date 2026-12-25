//! The site's ground: a height field over a regular grid of nodes, in world meters (Z-up, f64:
//! ADR 0004). Contextualism comes first (docs/vision.md): the terrain is part of the scene, so it
//! is picked, built on and drawn like the rest of the model.
//!
//! The surface is the grid's cells, each split into two triangles along its south-west to
//! north-east diagonal. [`Terrain::height_at`] and [`Terrain::raycast`] describe that surface.
//!
//! Once it is edited, the ground is [`Voxels`]: the height field as columns, to the millimetre,
//! then reshaped and painted by the terrain tools. [`Terrain::ground_at`] and
//! [`Terrain::raycast_ground`] answer for whichever is the ground: the columns when there are
//! some, else the height field.

use crate::coords::Vec3;
use crate::geom::{Aabb, Ray};
use crate::voxels::Voxels;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A height field: one absolute height per node of a regular grid.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Terrain {
    /// Where node (0, 0) is, `[x, y]` in meters: the grid's south-west corner.
    pub origin: [f64; 2],
    /// Distance between neighboring nodes (meters), the same east and north.
    pub cell: f64,
    /// Nodes from west to east, and from south to north (at least 2 each).
    pub columns: u32,
    pub rows: u32,
    /// The height (absolute z, meters) of each node, row by row from the south and west:
    /// `heights[row * columns + column]`.
    pub heights: Vec<f64>,
    /// The ground as columns, once it has been edited (see [`Voxels`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub voxels: Option<Voxels>,
}

impl Terrain {
    /// A grid of `columns` × `rows` nodes `cell` meters apart from `origin`, each at the height
    /// `height(x, y)` gives for its world position.
    pub fn from_fn(
        origin: [f64; 2],
        cell: f64,
        columns: u32,
        rows: u32,
        height: impl Fn(f64, f64) -> f64,
    ) -> Terrain {
        let heights = (0..rows)
            .flat_map(|r| (0..columns).map(move |c| (c, r)))
            .map(|(c, r)| {
                height(
                    origin[0] + f64::from(c) * cell,
                    origin[1] + f64::from(r) * cell,
                )
            })
            .collect();
        Terrain {
            origin,
            cell,
            columns,
            rows,
            heights,
            voxels: None,
        }
    }

    /// A finite origin and heights, a positive cell, at least 2 × 2 nodes, one height per node.
    pub fn is_valid(&self) -> bool {
        self.origin.iter().all(|v| v.is_finite())
            && self.cell.is_finite()
            && self.cell > 0.0
            && self.columns >= 2
            && self.rows >= 2
            && self.heights.len() == self.columns as usize * self.rows as usize
            && self.heights.iter().all(|h| h.is_finite())
            && self.voxels.as_ref().is_none_or(Voxels::is_valid)
    }

    /// The height of node (`column`, `row`).
    pub fn height(&self, column: u32, row: u32) -> f64 {
        self.heights[row as usize * self.columns as usize + column as usize]
    }

    /// The world position of node (`column`, `row`).
    pub fn node(&self, column: u32, row: u32) -> Vec3 {
        Vec3::new(
            self.origin[0] + f64::from(column) * self.cell,
            self.origin[1] + f64::from(row) * self.cell,
            self.height(column, row),
        )
    }

    /// `[west, south, east, north]` (meters).
    pub fn extent(&self) -> [f64; 4] {
        [
            self.origin[0],
            self.origin[1],
            self.origin[0] + f64::from(self.columns - 1) * self.cell,
            self.origin[1] + f64::from(self.rows - 1) * self.cell,
        ]
    }

    pub fn bounds(&self) -> Aabb {
        let [x0, y0, x1, y1] = self.extent();
        let (lo, hi) = self
            .heights
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), h| {
                (lo.min(*h), hi.max(*h))
            });
        Aabb::new(Vec3::new(x0, y0, lo), Vec3::new(x1, y1, hi))
    }

    /// This terrain moved by `offset` (heights and voxels included).
    #[must_use]
    pub fn translated(&self, offset: Vec3) -> Terrain {
        Terrain {
            origin: [self.origin[0] + offset.x, self.origin[1] + offset.y],
            heights: self.heights.iter().map(|h| h + offset.z).collect(),
            voxels: self.voxels.as_ref().map(|v| v.translated(offset)),
            ..self.clone()
        }
    }

    /// The ground's height at (`x`, `y`): the columns' surface ([`Voxels::surface_at`]) once
    /// it has been edited, else the height field's ([`Terrain::height_at`]).
    pub fn ground_at(&self, x: f64, y: f64) -> Option<f64> {
        match &self.voxels {
            Some(v) => v.surface_at(x, y),
            None => self.height_at(x, y),
        }
    }

    /// How steep the ground is at (`x`, `y`): its rise over its run up the slope (0.05 is 5 %,
    /// 1 in 20), across the meter around it, or as much of that as is on the site.
    pub fn slope_at(&self, x: f64, y: f64) -> Option<f64> {
        const REACH: f64 = 0.5;
        let here = self.ground_at(x, y)?;
        let along = |dx: f64, dy: f64| {
            let side = |k: f64| {
                self.ground_at(x + k * dx, y + k * dy)
                    .map_or((0.0, here), |h| (REACH, h))
            };
            let ((back, low), (ahead, high)) = (side(-REACH), side(REACH));
            if back + ahead > 0.0 {
                (high - low) / (back + ahead)
            } else {
                0.0
            }
        };
        Some(along(1.0, 0.0).hypot(along(0.0, 1.0)))
    }

    /// Distance along `ray` to the ground, as it is drawn and as [`Terrain::ground_at`] has it.
    pub fn raycast_ground(&self, ray: &Ray) -> Option<f64> {
        match &self.voxels {
            Some(v) => v.raycast(ray).map(|h| h.t),
            None => self.raycast(ray),
        }
    }

    /// The height field as columns [`VOXEL_SIZE`](crate::voxels::VOXEL_SIZE) wide, of the site's
    /// board (the first of the [default materials](crate::voxels::default_materials)). How the
    /// ground is first drawn, and what the terrain tools start from.
    pub fn voxelized(&self) -> Voxels {
        Voxels::from_height_field(
            self,
            crate::voxels::VOXEL_SIZE,
            crate::voxels::default_materials(),
            0,
        )
    }

    /// The cell holding (`x`, `y`) and where in it (0..=1 east and north), or `None` outside
    /// the grid.
    fn locate(&self, x: f64, y: f64) -> Option<(u32, u32, f64, f64)> {
        // Grid coordinates; within a billionth of a node they are that node (at survey-scale
        // coordinates, `origin + cell - origin` isn't exactly `cell`).
        let grid = |p: f64, o: f64| {
            let f = (p - o) / self.cell;
            if (f - f.round()).abs() < 1e-9 {
                f.round()
            } else {
                f
            }
        };
        let (fx, fy) = (grid(x, self.origin[0]), grid(y, self.origin[1]));
        let (max_c, max_r) = (f64::from(self.columns - 1), f64::from(self.rows - 1));
        if !(0.0..=max_c).contains(&fx) || !(0.0..=max_r).contains(&fy) {
            return None;
        }
        // The last row and column belong to the cell before them.
        let c = (fx.floor() as u32).min(self.columns - 2);
        let r = (fy.floor() as u32).min(self.rows - 2);
        Some((c, r, fx - f64::from(c), fy - f64::from(r)))
    }

    /// The surface height at (`x`, `y`), or `None` outside the grid: linear across each of a
    /// cell's two triangles, so it is exact at nodes and continuous everywhere.
    pub fn height_at(&self, x: f64, y: f64) -> Option<f64> {
        let (c, r, u, v) = self.locate(x, y)?;
        let (h00, h10) = (self.height(c, r), self.height(c + 1, r));
        let (h01, h11) = (self.height(c, r + 1), self.height(c + 1, r + 1));
        // Barycentric weights, exactly 0 or 1 at the corners, so nodes come out exact.
        Some(if u >= v {
            // South-east triangle: (0, 0), (1, 0), (1, 1).
            (1.0 - u) * h00 + (u - v) * h10 + v * h11
        } else {
            // North-west triangle: (0, 0), (1, 1), (0, 1).
            (1.0 - v) * h00 + (v - u) * h01 + u * h11
        })
    }

    /// The triangles of cell (`c`, `r`), counter-clockwise seen from above.
    fn triangles(&self, c: u32, r: u32) -> [[Vec3; 3]; 2] {
        let (p00, p10) = (self.node(c, r), self.node(c + 1, r));
        let (p01, p11) = (self.node(c, r + 1), self.node(c + 1, r + 1));
        [[p00, p10, p11], [p00, p11, p01]]
    }

    /// Distance along `ray` to where it first meets the surface, if it does. Walks the cells
    /// under the ray's path in order (so it stops at the first hit) and tests each cell's two
    /// triangles exactly.
    pub fn raycast(&self, ray: &Ray) -> Option<f64> {
        let (t0, t1) = self.bounds_span(ray)?;
        let (cols, rows) = (self.columns - 1, self.rows - 1);
        let cell_of = |p: Vec3| {
            let fx = ((p.x - self.origin[0]) / self.cell).clamp(0.0, f64::from(cols) - 1e-9);
            let fy = ((p.y - self.origin[1]) / self.cell).clamp(0.0, f64::from(rows) - 1e-9);
            (fx.floor() as i64, fy.floor() as i64)
        };
        let (mut c, mut r) = cell_of(ray.at(t0));
        let (last_c, last_r) = cell_of(ray.at(t1));
        // Amanatides–Woo traversal of the grid along the ray's horizontal path.
        let step = |d: f64| if d > 0.0 { 1 } else { -1 };
        let (sx, sy) = (step(ray.dir.x), step(ray.dir.y));
        let next_edge = |i: i64, s: i64, o: f64| o + (i + i64::from(s > 0)) as f64 * self.cell;
        let span = |edge: f64, from: f64, d: f64| {
            if d.abs() < 1e-15 {
                f64::INFINITY
            } else {
                (edge - from) / d
            }
        };
        let mut t_x = span(next_edge(c, sx, self.origin[0]), ray.origin.x, ray.dir.x);
        let mut t_y = span(next_edge(r, sy, self.origin[1]), ray.origin.y, ray.dir.y);
        let dt_x = span(self.cell, 0.0, ray.dir.x.abs());
        let dt_y = span(self.cell, 0.0, ray.dir.y.abs());
        let steps = (u64::from(cols) + u64::from(rows) + 2) as usize;
        for _ in 0..steps {
            if (0..i64::from(cols)).contains(&c) && (0..i64::from(rows)).contains(&r) {
                let hit = self
                    .triangles(c as u32, r as u32)
                    .iter()
                    .filter_map(|tri| hit_triangle(ray, tri))
                    .filter(|t| *t >= 0.0)
                    .min_by(f64::total_cmp);
                if hit.is_some() {
                    return hit;
                }
            }
            if (c, r) == (last_c, last_r) {
                break;
            }
            if t_x < t_y {
                c += sx;
                t_x += dt_x;
            } else {
                r += sy;
                t_y += dt_y;
            }
        }
        None
    }

    /// The part of `ray` inside the terrain's bounding box, as distances along it.
    fn bounds_span(&self, ray: &Ray) -> Option<(f64, f64)> {
        let b = self.bounds();
        let (mut lo, mut hi) = (0.0f64, f64::INFINITY);
        for i in 0..3 {
            let (o, d) = (ray.origin[i], ray.dir[i]);
            if d.abs() < 1e-15 {
                if o < b.min[i] || o > b.max[i] {
                    return None;
                }
                continue;
            }
            let (a, z) = ((b.min[i] - o) / d, (b.max[i] - o) / d);
            lo = lo.max(a.min(z));
            hi = hi.min(a.max(z));
        }
        (lo <= hi).then_some((lo, hi))
    }
}

/// Distance along `ray` to triangle `tri` (Möller–Trumbore), either side facing.
fn hit_triangle(ray: &Ray, tri: &[Vec3; 3]) -> Option<f64> {
    let (e1, e2) = (tri[1] - tri[0], tri[2] - tri[0]);
    let p = ray.dir.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-14 {
        return None;
    }
    let s = ray.origin - tri[0];
    let u = s.dot(p) / det;
    if !(-1e-12..=1.0 + 1e-12).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = ray.dir.dot(q) / det;
    if v < -1e-12 || u + v > 1.0 + 1e-12 {
        return None;
    }
    Some(e2.dot(q) / det)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hills() -> Terrain {
        Terrain::from_fn([-20.0, -10.0], 2.0, 21, 16, |x, y| {
            0.3 * x + 0.1 * y + (x * 0.4).sin() * (y * 0.3).cos()
        })
    }

    #[test]
    fn heights_are_exact_at_nodes_and_continuous_between() {
        let t = hills();
        assert!(t.is_valid());
        for r in 0..t.rows {
            for c in 0..t.columns {
                let n = t.node(c, r);
                assert_eq!(t.height_at(n.x, n.y), Some(n.z), "node ({c}, {r})");
            }
        }
        // Either side of a cell edge and of the diagonal, the surface agrees.
        for (x, y) in [(-17.0, -9.0), (-15.0 + 1e-9, -6.5), (-14.5, -8.5)] {
            let a = t.height_at(x - 1e-9, y).unwrap();
            let b = t.height_at(x + 1e-9, y).unwrap();
            assert!((a - b).abs() < 1e-8, "{a} vs {b}");
        }
        assert_eq!(t.height_at(-20.1, 0.0), None, "outside");
        assert_eq!(t.extent(), [-20.0, -10.0, 20.0, 20.0]);
    }

    #[test]
    fn rays_meet_the_surface_where_it_is() {
        let t = hills();
        for (x, y) in [(0.0, 0.0), (-13.3, 7.7), (19.0, -9.0), (5.5, 15.25)] {
            let target = Vec3::new(x, y, t.height_at(x, y).unwrap());
            for from in [
                Vec3::new(x + 30.0, y - 40.0, 60.0),
                Vec3::new(x, y, 50.0),
                Vec3::new(x - 25.0, y + 5.0, 12.0),
            ] {
                let ray = Ray::new(from, target - from);
                let d = t.raycast(&ray).expect("hits");
                let hit = ray.at(d);
                let on = t.height_at(hit.x, hit.y).unwrap();
                assert!((hit.z - on).abs() < 1e-9, "on the surface: {hit:?} vs {on}");
                assert!(
                    d <= (target - from).length() + 1e-9,
                    "not past the point aimed at"
                );
            }
        }
        // Pointing away, or passing over, misses.
        assert_eq!(
            t.raycast(&Ray::new(Vec3::new(0.0, 0.0, 50.0), Vec3::Z)),
            None
        );
        assert_eq!(
            t.raycast(&Ray::new(Vec3::new(-50.0, 0.0, 50.0), Vec3::X)),
            None
        );
    }

    #[test]
    fn invalid_grids_are_rejected() {
        let t = hills();
        assert!(
            !Terrain {
                heights: vec![0.0; 3],
                ..t.clone()
            }
            .is_valid()
        );
        assert!(
            !Terrain {
                cell: 0.0,
                ..t.clone()
            }
            .is_valid()
        );
        assert!(
            !Terrain {
                columns: 1,
                ..t.clone()
            }
            .is_valid()
        );
        let mut nan = t.clone();
        nan.heights[5] = f64::NAN;
        assert!(!nan.is_valid());
        let moved = t.translated(Vec3::new(5.0e6, 4.0e6, 120.0));
        let (far, near) = (
            moved.height_at(5.0e6, 4.0e6 + 3.0).unwrap(),
            t.height_at(0.0, 3.0).unwrap() + 120.0,
        );
        assert!((far - near).abs() < 1e-9, "{far} vs {near}");
    }

    #[test]
    fn voxels_are_the_ground_once_there_are_some() {
        let mut t = Terrain::from_fn([0.0, 0.0], 1.0, 11, 11, |x, _| 1.0 + 0.1 * x);
        assert_eq!(t.ground_at(5.25, 5.25), t.height_at(5.25, 5.25));
        let v = Voxels::from_height_field(&t, 0.5, crate::voxels::default_materials(), 0);
        t.voxels = Some(v);
        assert!(t.is_valid());
        // The same ground, to the millimetre.
        let (g, h) = (
            t.ground_at(5.25, 5.25).unwrap(),
            t.height_at(5.25, 5.25).unwrap(),
        );
        assert!((g - h).abs() <= 0.0005 + 1e-9, "{g} vs {h}");
        let down = Ray::new(Vec3::new(5.25, 5.25, 10.0), -Vec3::Z);
        assert!((t.raycast_ground(&down).unwrap() - (10.0 - g)).abs() < 1e-9);
        let moved = t.translated(Vec3::new(100.0, 0.0, 2.0));
        assert!((moved.ground_at(105.25, 5.25).unwrap() - (g + 2.0)).abs() < 1e-9);
        let json = serde_json::to_string(&t).unwrap();
        assert_eq!(serde_json::from_str::<Terrain>(&json).unwrap(), t);
        // 1 in 10, in the middle and at the edges (level the other way), before and after.
        let plain = Terrain {
            voxels: None,
            ..t.clone()
        };
        for g in [&t, &plain] {
            for (x, y) in [(5.25, 5.25), (9.0, 0.0)] {
                assert!((g.slope_at(x, y).unwrap() - 0.1).abs() < 2e-3, "{x}, {y}");
            }
            assert_eq!(g.slope_at(-1.0, 5.0), None);
        }
        // Without voxels, a terrain serializes as it always did.
        let plain = Terrain::from_fn([0.0, 0.0], 1.0, 2, 2, |_, _| 0.0);
        assert!(!serde_json::to_string(&plain).unwrap().contains("voxels"));
    }
}
