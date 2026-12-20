//! The site's ground: a height field over a regular grid of nodes, in world meters (Z-up, f64:
//! ADR 0004). Contextualism comes first (docs/vision.md): the terrain is part of the scene, so it
//! is picked, built on and drawn like the rest of the model.
//!
//! The surface is the grid's cells, each split into two triangles along its south-west to
//! north-east diagonal. [`Terrain::height_at`] and [`Terrain::raycast`] describe that surface,
//! and the renderer draws it as a model of card sheets, one per level.
//!
//! On top of it, [`Landform`]s: ground drawn by hand (the Draw tool's Terrain), each a curved
//! outline at a level, like a cut sheet of card stacked on the site. [`Terrain::ground_at`] and
//! [`Terrain::raycast_ground`] include them.

use crate::coords::Vec3;
use crate::geom::{Aabb, Ray};
use crate::outline::{self, Point};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A piece of ground drawn on the site: everything inside a closed outline raised to one level,
/// like a sheet of card cut to the outline and stacked there (a pad, a mound, a lawn, a terrace).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Landform {
    /// The outline's points in order, `[x, y]` (meters). The outline is a smooth closed curve
    /// through them ([`outline::closed_curve`]), sharp at each corner.
    pub points: Vec<Point>,
    /// Which points are sharp corners; missing ones are smooth.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<bool>>", optional)]
    pub corners: Vec<bool>,
    /// The height of its top (absolute z, meters).
    pub top: f64,
    /// sRGB, 0..1.
    pub color: [f32; 3],
}

impl Landform {
    /// At least three finite points, no more corner flags than points, a finite top and a
    /// color within 0..1.
    pub fn is_valid(&self) -> bool {
        self.points.len() >= 3
            && self.corners.len() <= self.points.len()
            && self.points.iter().flatten().all(|v| v.is_finite())
            && self.top.is_finite()
            && self.color.iter().all(|c| (0.0..=1.0).contains(c))
    }

    /// The outline as a polygon (the curve through [`Landform::points`]).
    pub fn outline(&self) -> Vec<Point> {
        outline::closed_curve(&self.points, &self.corners)
    }

    /// This landform moved by `offset` (its top included).
    #[must_use]
    pub fn translated(&self, offset: Vec3) -> Landform {
        Landform {
            points: self
                .points
                .iter()
                .map(|p| [p[0] + offset.x, p[1] + offset.y])
                .collect(),
            top: self.top + offset.z,
            ..self.clone()
        }
    }
}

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
    /// Ground drawn on top, in the order drawn.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<Landform>>", optional)]
    pub landforms: Vec<Landform>,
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
            landforms: Vec::new(),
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
            && self.landforms.iter().all(Landform::is_valid)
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

    /// This terrain moved by `offset` (heights and landforms included).
    #[must_use]
    pub fn translated(&self, offset: Vec3) -> Terrain {
        Terrain {
            origin: [self.origin[0] + offset.x, self.origin[1] + offset.y],
            heights: self.heights.iter().map(|h| h + offset.z).collect(),
            landforms: self
                .landforms
                .iter()
                .map(|l| l.translated(offset))
                .collect(),
            ..self.clone()
        }
    }

    /// The landform that owns (`x`, `y`): the last drawn whose outline holds it. Each place has
    /// one ground: there, that landform's top; anywhere else, the surface.
    pub fn landform_at(&self, x: f64, y: f64) -> Option<&Landform> {
        self.landforms
            .iter()
            .rev()
            .find(|l| outline::contains(&l.outline(), [x, y]))
    }

    /// The ground's height at (`x`, `y`): the top of the landform that owns it
    /// ([`Terrain::landform_at`]), raised or cut to that level, else the surface
    /// ([`Terrain::height_at`]); `None` off the grid and every landform.
    pub fn ground_at(&self, x: f64, y: f64) -> Option<f64> {
        match self.landform_at(x, y) {
            Some(l) => Some(l.top),
            None => self.height_at(x, y),
        }
    }

    /// Distance along `ray` to the ground ([`Terrain::ground_at`]): the surface where no
    /// landform owns it, a landform's top where it does, or the face where two meet at
    /// different heights, whichever comes first.
    pub fn raycast_ground(&self, ray: &Ray) -> Option<f64> {
        if self.landforms.is_empty() {
            return self.raycast(ray);
        }
        let outlines: Vec<Vec<Point>> = self.landforms.iter().map(Landform::outline).collect();
        let owner = |x: f64, y: f64| {
            (0..outlines.len())
                .rev()
                .find(|&i| outline::contains(&outlines[i], [x, y]))
        };
        let ground = |x: f64, y: f64| match owner(x, y) {
            Some(i) => Some(self.landforms[i].top),
            None => self.height_at(x, y),
        };
        let mut best: Option<f64> = None;
        let mut keep = |t: f64| {
            if t >= 0.0 && best.is_none_or(|b| t < b) {
                best = Some(t);
            }
        };
        // The surface, where no landform owns it: past any stretch a landform owns.
        let mut from = 0.0;
        for _ in 0..32 {
            let shifted = Ray::new(ray.at(from), ray.dir);
            let Some(t) = self.raycast(&shifted) else {
                break;
            };
            let p = shifted.at(t);
            if owner(p.x, p.y).is_none() {
                keep(from + t);
                break;
            }
            from += t + 1e-6;
        }
        for (i, l) in self.landforms.iter().enumerate() {
            let poly = &outlines[i];
            // Its top, where it owns the ground.
            if let Some(t) = ray.intersect_plane_z(l.top) {
                let p = ray.at(t);
                if owner(p.x, p.y) == Some(i) {
                    keep(t);
                }
            }
            // Its edge, where the ground either side of it differs.
            let (o, d) = (ray.origin, ray.dir);
            for k in 0..poly.len() {
                let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
                let e = [b[0] - a[0], b[1] - a[1]];
                let den = d.x * e[1] - d.y * e[0];
                let len = e[0].hypot(e[1]);
                if den.abs() < 1e-12 || len < 1e-12 {
                    continue;
                }
                let w = [a[0] - o.x, a[1] - o.y];
                let t = (w[0] * e[1] - w[1] * e[0]) / den;
                let s = (w[0] * d.y - w[1] * d.x) / den;
                if !(0.0..=1.0).contains(&s) {
                    continue;
                }
                let p = ray.at(t);
                let n = [e[1] / len * 1e-6, -e[0] / len * 1e-6];
                let (Some(z0), Some(z1)) = (
                    ground(p.x + n[0], p.y + n[1]),
                    ground(p.x - n[0], p.y - n[1]),
                ) else {
                    continue;
                };
                if p.z >= z0.min(z1) && p.z <= z0.max(z1) {
                    keep(t);
                }
            }
        }
        best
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

    /// Level ground at z = 1 with a 4 × 4 m pad at z = 3 drawn on it, corners sharp.
    fn with_pad() -> Terrain {
        let mut t = Terrain::from_fn([0.0, 0.0], 1.0, 11, 11, |_, _| 1.0);
        t.landforms.push(Landform {
            points: vec![[2.0, 2.0], [6.0, 2.0], [6.0, 6.0], [2.0, 6.0]],
            corners: vec![true; 4],
            top: 3.0,
            color: [0.4, 0.6, 0.3],
        });
        t
    }

    #[test]
    fn landforms_are_ground() {
        let t = with_pad();
        assert!(t.is_valid());
        assert_eq!(t.ground_at(4.0, 4.0), Some(3.0), "on the pad");
        assert_eq!(t.ground_at(8.0, 8.0), Some(1.0), "beside it");
        assert_eq!(
            t.height_at(4.0, 4.0),
            Some(1.0),
            "the surface itself is unchanged"
        );
        assert_eq!(t.ground_at(40.0, 4.0), None);
        // Picks land on the pad's top, its side, or the ground beyond it.
        let down = Ray::new(Vec3::new(4.0, 4.0, 10.0), -Vec3::Z);
        assert!((t.raycast_ground(&down).unwrap() - 7.0).abs() < 1e-9);
        let side = Ray::new(Vec3::new(-5.0, 4.0, 2.0), Vec3::X);
        assert!(
            (t.raycast_ground(&side).unwrap() - 7.0).abs() < 1e-9,
            "the west side"
        );
        let beside = Ray::new(Vec3::new(8.0, 8.0, 10.0), -Vec3::Z);
        assert!((t.raycast_ground(&beside).unwrap() - 9.0).abs() < 1e-9);
        // One ground in each place: a pad below the surface cuts it to its level, and the
        // ground beside the cut is the surface.
        let mut cut = t.clone();
        cut.landforms[0].top = 0.5;
        assert_eq!(cut.ground_at(4.0, 4.0), Some(0.5));
        assert!(
            (cut.raycast_ground(&down).unwrap() - 9.5).abs() < 1e-9,
            "down into the cut"
        );
        // Where two overlap, the one drawn last is the ground.
        let mut over = t.clone();
        over.landforms.push(Landform {
            points: vec![[4.0, 4.0], [9.0, 4.0], [9.0, 9.0], [4.0, 9.0]],
            corners: vec![true; 4],
            top: 2.0,
            color: [0.5, 0.5, 0.5],
        });
        assert_eq!(over.ground_at(5.0, 5.0), Some(2.0), "the later one");
        assert_eq!(
            over.ground_at(3.0, 3.0),
            Some(3.0),
            "the earlier one, outside the overlap"
        );
        assert_eq!(over.landform_at(5.0, 5.0).map(|l| l.top), Some(2.0));
        let into = Ray::new(Vec3::new(5.0, 5.0, 10.0), -Vec3::Z);
        assert!((over.raycast_ground(&into).unwrap() - 8.0).abs() < 1e-9);
    }

    #[test]
    fn landforms_move_validate_and_serialize_with_the_terrain() {
        let t = with_pad();
        let moved = t.translated(Vec3::new(100.0, -50.0, 2.0));
        assert_eq!(moved.ground_at(104.0, -46.0), Some(5.0));
        let mut bad = t.clone();
        bad.landforms[0].points.truncate(2);
        assert!(!bad.is_valid(), "an outline needs three points");
        let mut bad = t.clone();
        bad.landforms[0].color = [1.5, 0.0, 0.0];
        assert!(!bad.is_valid());
        let json = serde_json::to_string(&t).unwrap();
        assert_eq!(serde_json::from_str::<Terrain>(&json).unwrap(), t);
        // Without landforms, a terrain serializes as it always did.
        let plain = Terrain::from_fn([0.0, 0.0], 1.0, 2, 2, |_, _| 0.0);
        assert!(!serde_json::to_string(&plain).unwrap().contains("landforms"));
    }
}
