//! The terrain as one mesh of card, like an architect's site model.
//!
//! Every place on the plan has one ground ([`basil_core::Terrain::ground_at`]): the top of the
//! landform that owns it (the last drawn there), else the site's surface. The mesh is that one
//! ground and nothing else, so no two faces are ever drawn in the same place:
//!
//! - where the site owns the ground, a flat sheet for every [`LEVEL_INTERVAL`] the surface
//!   reaches, and a step one sheet tall wherever it crosses a level;
//! - where a landform owns it, its top, flat, in its color;
//! - wherever two owners meet at different heights (a landform's outline, the site's edge), one
//!   vertical face between them, in the higher one's color.
//!
//! The plan is cut into convex pieces along the grid's cells and triangles and every landform
//! outline (a slab decomposition of each cell), and each piece takes the ground of its owner.

use basil_core::outline::{self, Point};
use basil_core::{Landform, Terrain};
use bytemuck::{Pod, Zeroable};
use glam::DVec3;

/// Height between the terrain's levels (meters): the thickness of each sheet of card the
/// terrain is drawn as.
pub const LEVEL_INTERVAL: f64 = 0.5;
/// The board the site is cut from (sRGB). Drawn ground ([`Landform`]) has its own.
pub const SITE_COLOR: [f32; 3] = [0.90, 0.89, 0.86];

/// A vertex of the terrain mesh, relative to [`TerrainMesh::origin`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct TerrainVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    /// sRGB.
    pub color: [f32; 3],
    /// On a sheet's top: the surface's own height here (relative to the origin), which rises
    /// toward the next sheet's edge, so the step above can shade the sheet it stands on. On a
    /// face: its own height.
    pub ground: f32,
}

/// The terrain as triangles for the GPU, built once each time it changes and shared between
/// frames (see the [module docs](self)). Positions are relative to [`TerrainMesh::origin`] in
/// f32 (ADR 0003), so they stay exact at survey coordinates; the frame places the mesh relative
/// to the eye.
#[derive(Clone, Debug, PartialEq)]
pub struct TerrainMesh {
    /// The world position of the vertices' zero: the grid's south-west corner, at the bottom of
    /// the board the site stands on (a whole number of levels).
    pub origin: DVec3,
    /// Extent east and north from the origin (meters).
    pub size: [f32; 2],
    pub vertices: Vec<TerrainVertex>,
    pub indices: Vec<u32>,
}

/// `h` down to its level (a multiple of [`LEVEL_INTERVAL`]; exact ones stay).
fn level_of(h: f64) -> f64 {
    (h / LEVEL_INTERVAL + 1e-9).floor() * LEVEL_INTERVAL
}

/// Who owns a place on the plan.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Owner {
    Landform(usize),
    Site,
    Nothing,
}

/// A plan point with the site surface's height there.
#[derive(Clone, Copy, Debug)]
struct Node {
    x: f64,
    y: f64,
    h: f64,
}

/// The ground of every place, as the mesh draws it.
struct Ground<'a> {
    t: &'a Terrain,
    outlines: Vec<Vec<Point>>,
    /// Each outline's `[west, south, east, north]`.
    boxes: Vec<[f64; 4]>,
    /// The bottom of the board.
    board: f64,
}

impl Ground<'_> {
    fn owner(&self, x: f64, y: f64) -> Owner {
        for i in (0..self.outlines.len()).rev() {
            let b = self.boxes[i];
            if x >= b[0]
                && x <= b[2]
                && y >= b[1]
                && y <= b[3]
                && outline::contains(&self.outlines[i], [x, y])
            {
                return Owner::Landform(i);
            }
        }
        if self.t.height_at(x, y).is_some() {
            Owner::Site
        } else {
            Owner::Nothing
        }
    }

    /// The site surface's height at (`x`, `y`), clamped onto the grid.
    fn surface(&self, x: f64, y: f64) -> f64 {
        let [x0, y0, x1, y1] = self.t.extent();
        self.t
            .height_at(x.clamp(x0, x1), y.clamp(y0, y1))
            .unwrap_or(self.board)
    }

    /// The height the mesh draws at (`x`, `y`): a landform's top, the site's sheet, or the
    /// bottom of the board where there is nothing.
    fn drawn(&self, x: f64, y: f64) -> (f64, Owner) {
        let owner = self.owner(x, y);
        let z = match owner {
            Owner::Landform(i) => self.t.landforms[i].top,
            Owner::Site => level_of(self.surface(x, y)),
            Owner::Nothing => self.board,
        };
        (z, owner)
    }

    fn color(&self, owner: Owner) -> [f32; 3] {
        match owner {
            Owner::Landform(i) => self.t.landforms[i].color,
            Owner::Site | Owner::Nothing => SITE_COLOR,
        }
    }
}

struct MeshBuilder {
    origin: DVec3,
    vertices: Vec<TerrainVertex>,
    indices: Vec<u32>,
}

impl MeshBuilder {
    fn vertex(&mut self, x: f64, y: f64, z: f64, normal: DVec3, color: [f32; 3], ground: f64) {
        let o = self.origin;
        self.vertices.push(TerrainVertex {
            pos: [(x - o.x) as f32, (y - o.y) as f32, (z - o.z) as f32],
            normal: normal.as_vec3().to_array(),
            color,
            ground: (ground - o.z) as f32,
        });
    }

    /// A flat convex polygon at height `z`, each corner's surface height its `h`.
    fn top(&mut self, poly: &[Node], z: f64, color: [f32; 3]) {
        if poly.len() < 3 {
            return;
        }
        let first = self.vertices.len() as u32;
        for p in poly {
            self.vertex(p.x, p.y, z, DVec3::Z, color, p.h);
        }
        for k in 1..poly.len() as u32 - 1 {
            self.indices.extend([first, first + k, first + k + 1]);
        }
    }

    /// A vertical face from `a` to `b` (plan), between heights `z0` and `z1`, facing `out`.
    fn face(&mut self, a: Point, b: Point, z0: f64, z1: f64, out: DVec3, color: [f32; 3]) {
        if z1 - z0 < 1e-9 || (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9 {
            return;
        }
        let first = self.vertices.len() as u32;
        for (p, z) in [(a, z0), (b, z0), (b, z1), (a, z1)] {
            self.vertex(p[0], p[1], z, out, color, z);
        }
        self.indices
            .extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }
}

/// The part of convex `poly` where the surface is at `level` or above (convex, in order).
fn clip_above(poly: &[Node], level: f64) -> Vec<Node> {
    let mut out = Vec::with_capacity(poly.len() + 1);
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if a.h >= level {
            out.push(a);
        }
        if (a.h >= level) != (b.h >= level) {
            let t = (level - a.h) / (b.h - a.h);
            out.push(Node {
                x: a.x + (b.x - a.x) * t,
                y: a.y + (b.y - a.y) * t,
                h: level,
            });
        }
    }
    out
}

/// Where segments `p` and `q` cross, as the parameter along each.
fn crossing(p: (Point, Point), q: (Point, Point)) -> Option<(f64, f64)> {
    let r = [p.1[0] - p.0[0], p.1[1] - p.0[1]];
    let s = [q.1[0] - q.0[0], q.1[1] - q.0[1]];
    let den = r[0] * s[1] - r[1] * s[0];
    if den.abs() < 1e-15 {
        return None;
    }
    let w = [q.0[0] - p.0[0], q.0[1] - p.0[1]];
    let t = (w[0] * s[1] - w[1] * s[0]) / den;
    let u = (w[0] * r[1] - w[1] * r[0]) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some((t, u))
}

/// Segment `a`–`b` clipped to the rectangle `[x0, y0, x1, y1]` (Liang–Barsky).
fn clip_segment(a: Point, b: Point, r: [f64; 4]) -> Option<(Point, Point)> {
    let d = [b[0] - a[0], b[1] - a[1]];
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [
        (-d[0], a[0] - r[0]),
        (d[0], r[2] - a[0]),
        (-d[1], a[1] - r[1]),
        (d[1], r[3] - a[1]),
    ] {
        if p.abs() < 1e-15 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    let at = |t: f64| [a[0] + d[0] * t, a[1] + d[1] * t];
    (t1 - t0 > 1e-12).then(|| (at(t0), at(t1)))
}

/// The rectangle `r` cut along `segs` into convex pieces (counter-clockwise), none of which any
/// segment crosses: horizontal slabs at every segment end and crossing, each split between the
/// segments that span it.
fn pieces(r: [f64; 4], segs: &[(Point, Point)]) -> Vec<Vec<Point>> {
    let mut ys = vec![r[1], r[3]];
    for (i, s) in segs.iter().enumerate() {
        ys.extend([s.0[1], s.1[1]]);
        for q in &segs[i + 1..] {
            if let Some((t, _)) = crossing(*s, *q) {
                ys.push(s.0[1] + (s.1[1] - s.0[1]) * t);
            }
        }
    }
    ys.retain(|y| (r[1]..=r[3]).contains(y));
    ys.sort_by(f64::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    let mut out = Vec::new();
    for w in ys.windows(2) {
        let (ya, yb) = (w[0], w[1]);
        let ym = (ya + yb) * 0.5;
        // Every boundary across the slab: (x at its middle, at its bottom, at its top).
        let mut xs = vec![(r[0], r[0], r[0]), (r[2], r[2], r[2])];
        for (a, b) in segs {
            let (lo, hi) = (a[1].min(b[1]), a[1].max(b[1]));
            if hi - lo < 1e-12 || lo > ya + 1e-12 || hi < yb - 1e-12 {
                continue;
            }
            let x = |y: f64| a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
            xs.push((x(ym), x(ya), x(yb)));
        }
        xs.sort_by(|p, q| p.0.total_cmp(&q.0));
        for pair in xs.windows(2) {
            let (l, rt) = (pair[0], pair[1]);
            if rt.0 - l.0 < 1e-9 {
                continue;
            }
            let mut poly = vec![[l.1, ya], [rt.1, ya], [rt.2, yb], [l.2, yb]];
            poly.dedup_by(|p, q| (p[0] - q[0]).abs() < 1e-12 && (p[1] - q[1]).abs() < 1e-12);
            if poly.len() > 1
                && (poly[0][0] - poly[poly.len() - 1][0]).abs() < 1e-12
                && (poly[0][1] - poly[poly.len() - 1][1]).abs() < 1e-12
            {
                poly.pop();
            }
            if poly.len() >= 3 {
                out.push(poly);
            }
        }
    }
    out
}

impl TerrainMesh {
    pub fn build(t: &Terrain) -> TerrainMesh {
        let outlines: Vec<Vec<Point>> = t.landforms.iter().map(Landform::outline).collect();
        let boxes: Vec<[f64; 4]> = outlines
            .iter()
            .map(|o| {
                o.iter().fold(
                    [
                        f64::INFINITY,
                        f64::INFINITY,
                        f64::NEG_INFINITY,
                        f64::NEG_INFINITY,
                    ],
                    |b, p| {
                        [
                            b[0].min(p[0]),
                            b[1].min(p[1]),
                            b[2].max(p[0]),
                            b[3].max(p[1]),
                        ]
                    },
                )
            })
            .collect();
        let lowest = t
            .heights
            .iter()
            .copied()
            .chain(t.landforms.iter().map(|l| l.top))
            .fold(f64::INFINITY, f64::min);
        let board = level_of(lowest) - LEVEL_INTERVAL;
        let g = Ground {
            t,
            outlines,
            boxes,
            board,
        };
        let mut m = MeshBuilder {
            origin: DVec3::new(t.origin[0], t.origin[1], board),
            vertices: Vec::new(),
            indices: Vec::new(),
        };
        let cell = t.cell;
        let [gx0, gy0, gx1, gy1] = t.extent();
        // The cells of the grid's lattice over the site and every landform.
        let span = g.boxes.iter().fold([gx0, gy0, gx1, gy1], |s, b| {
            [
                s[0].min(b[0]),
                s[1].min(b[1]),
                s[2].max(b[2]),
                s[3].max(b[3]),
            ]
        });
        let index = |v: f64, o: f64| ((v - o) / cell).floor() as i64;
        let (c0, c1) = (index(span[0], gx0), index(span[2], gx0));
        let (r0, r1) = (index(span[1], gy0), index(span[3], gy0));
        let (cols, rows) = (i64::from(t.columns) - 1, i64::from(t.rows) - 1);
        // Every outline segment, with its landform, and the cells each one may cross.
        let segments: Vec<(usize, Point, Point)> = g
            .outlines
            .iter()
            .enumerate()
            .flat_map(|(i, o)| (0..o.len()).map(move |k| (i, o[k], o[(k + 1) % o.len()])))
            .collect();
        let mut buckets: std::collections::HashMap<(i64, i64), Vec<usize>> =
            std::collections::HashMap::new();
        for (k, (_, a, b)) in segments.iter().enumerate() {
            let (ca, cb) = (index(a[0].min(b[0]), gx0), index(a[0].max(b[0]), gx0));
            let (ra, rb) = (index(a[1].min(b[1]), gy0), index(a[1].max(b[1]), gy0));
            for r in ra..=rb {
                for c in ca..=cb {
                    buckets.entry((c, r)).or_default().push(k);
                }
            }
        }
        for r in r0..=r1 {
            for c in c0..=c1 {
                let rect = [
                    gx0 + c as f64 * cell,
                    gy0 + r as f64 * cell,
                    gx0 + (c + 1) as f64 * cell,
                    gy0 + (r + 1) as f64 * cell,
                ];
                let on_grid = (0..cols).contains(&c) && (0..rows).contains(&r);
                let mut segs: Vec<(Point, Point)> = buckets
                    .get(&(c, r))
                    .into_iter()
                    .flatten()
                    .filter_map(|&k| clip_segment(segments[k].1, segments[k].2, rect))
                    .collect();
                if on_grid {
                    // Between the cell's two triangles.
                    segs.push(([rect[0], rect[1]], [rect[2], rect[3]]));
                }
                let polys = if segs.len() <= usize::from(on_grid) {
                    // Nothing crosses the cell: its two triangles (or the whole of it).
                    let [sw, se, ne, nw] = [
                        [rect[0], rect[1]],
                        [rect[2], rect[1]],
                        [rect[2], rect[3]],
                        [rect[0], rect[3]],
                    ];
                    if on_grid {
                        vec![vec![sw, se, ne], vec![sw, ne, nw]]
                    } else {
                        vec![vec![sw, se, ne, nw]]
                    }
                } else {
                    pieces(rect, &segs)
                };
                for poly in polys {
                    let n = poly.len() as f64;
                    let mid = poly
                        .iter()
                        .fold([0.0, 0.0], |s, p| [s[0] + p[0] / n, s[1] + p[1] / n]);
                    match g.owner(mid[0], mid[1]) {
                        Owner::Landform(i) => {
                            let l = &t.landforms[i];
                            let nodes: Vec<Node> = poly
                                .iter()
                                .map(|p| Node {
                                    x: p[0],
                                    y: p[1],
                                    h: l.top,
                                })
                                .collect();
                            m.top(&nodes, l.top, l.color);
                        }
                        Owner::Site => site_piece(&mut m, &g, &poly, rect, mid),
                        Owner::Nothing => {}
                    }
                }
            }
        }
        // Where owners meet at different heights: along every outline, and the site's edge.
        let lattice = Lattice {
            origin: [gx0, gy0],
            cell,
        };
        for &(i, a, b) in &segments {
            let mut cuts = lattice.crossings(a, b);
            for &(j, p, q) in &segments {
                if j != i
                    && let Some((s, _)) = crossing((a, b), (p, q))
                {
                    cuts.push(s);
                }
            }
            faces_along(&mut m, &g, a, b, cuts);
        }
        let perimeter = [
            ([gx0, gy0], [gx1, gy0]),
            ([gx1, gy0], [gx1, gy1]),
            ([gx1, gy1], [gx0, gy1]),
            ([gx0, gy1], [gx0, gy0]),
        ];
        for (a, b) in perimeter {
            let mut cuts = lattice.crossings(a, b);
            for &(_, p, q) in &segments {
                if let Some((s, _)) = crossing((a, b), (p, q)) {
                    cuts.push(s);
                }
            }
            faces_along(&mut m, &g, a, b, cuts);
        }
        TerrainMesh {
            origin: m.origin,
            size: [(gx1 - gx0) as f32, (gy1 - gy0) as f32],
            vertices: m.vertices,
            indices: m.indices,
        }
    }
}

/// The grid's lines: its rows, columns and each cell's diagonal.
struct Lattice {
    origin: Point,
    cell: f64,
}

impl Lattice {
    /// The parameters along `a`–`b` where it crosses a grid line or diagonal, so between them
    /// it stays in one triangle of the surface.
    fn crossings(&self, a: Point, b: Point) -> Vec<f64> {
        let mut out = Vec::new();
        // In cell units: x, y and x - y (the diagonals) are whole numbers on the lines.
        let f = |p: Point| {
            let x = (p[0] - self.origin[0]) / self.cell;
            let y = (p[1] - self.origin[1]) / self.cell;
            [x, y, x - y]
        };
        let (fa, fb) = (f(a), f(b));
        for k in 0..3 {
            let (u, v) = (fa[k], fb[k]);
            if (v - u).abs() < 1e-12 {
                continue;
            }
            let (lo, hi) = (u.min(v).ceil() as i64, u.max(v).floor() as i64);
            for n in lo..=hi.min(lo + 100_000) {
                let s = (n as f64 - u) / (v - u);
                if s > 0.0 && s < 1.0 {
                    out.push(s);
                }
            }
        }
        out
    }
}

/// The faces along `a`–`b`, cut at `cuts` (parameters along it) and wherever the site's level
/// changes along it: on each stretch, one face between the ground either side, if it differs.
fn faces_along(m: &mut MeshBuilder, g: &Ground<'_>, a: Point, b: Point, mut cuts: Vec<f64>) {
    let at = |s: f64| [a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s];
    cuts.extend([0.0, 1.0]);
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|p, q| (*p - *q).abs() < 1e-12);
    // Within one triangle the surface is linear: add where it crosses each level.
    let mut all = Vec::with_capacity(cuts.len() * 2);
    for w in cuts.windows(2) {
        let (s0, s1) = (w[0], w[1]);
        all.push(s0);
        let (p0, p1) = (at(s0), at(s1));
        let (h0, h1) = (g.surface(p0[0], p0[1]), g.surface(p1[0], p1[1]));
        if (h1 - h0).abs() > 1e-12 {
            let mut level = level_of(h0.min(h1)) + LEVEL_INTERVAL;
            while level < h0.max(h1) {
                all.push(s0 + (s1 - s0) * (level - h0) / (h1 - h0));
                level += LEVEL_INTERVAL;
            }
        }
    }
    all.push(1.0);
    all.sort_by(f64::total_cmp);
    let len = (b[0] - a[0]).hypot(b[1] - a[1]);
    if len < 1e-12 {
        return;
    }
    // Right of a → b.
    let right = [(b[1] - a[1]) / len, (a[0] - b[0]) / len];
    let eps = 1e-6;
    for w in all.windows(2) {
        if w[1] - w[0] < 1e-12 {
            continue;
        }
        let mid = at((w[0] + w[1]) * 0.5);
        let (zr, or) = g.drawn(mid[0] + right[0] * eps, mid[1] + right[1] * eps);
        let (zl, ol) = g.drawn(mid[0] - right[0] * eps, mid[1] - right[1] * eps);
        if (zr - zl).abs() < 1e-9 {
            continue;
        }
        // The face belongs to the higher ground, and looks out over the lower.
        let (high, out) = if zr > zl {
            (or, DVec3::new(-right[0], -right[1], 0.0))
        } else {
            (ol, DVec3::new(right[0], right[1], 0.0))
        };
        m.face(
            at(w[0]),
            at(w[1]),
            zr.min(zl),
            zr.max(zl),
            out,
            g.color(high),
        );
    }
}

/// A piece of the site (convex, inside one triangle of cell `rect`): a sheet for every level the
/// surface reaches over it, and a step where it crosses one.
fn site_piece(m: &mut MeshBuilder, g: &Ground<'_>, poly: &[Point], rect: [f64; 4], mid: Point) {
    let nodes: Vec<Node> = poly
        .iter()
        .map(|p| Node {
            x: p[0],
            y: p[1],
            h: g.surface(p[0], p[1]),
        })
        .collect();
    // Downhill across the piece's triangle, which the middle tells.
    let (u, v) = (
        (mid[0] - rect[0]) / (rect[2] - rect[0]),
        (mid[1] - rect[1]) / (rect[3] - rect[1]),
    );
    let corner = |x: f64, y: f64| DVec3::new(x, y, g.surface(x, y));
    let (p00, p11) = (corner(rect[0], rect[1]), corner(rect[2], rect[3]));
    let third = if u >= v {
        corner(rect[2], rect[1])
    } else {
        corner(rect[0], rect[3])
    };
    let n = (third - p00).cross(p11 - p00);
    let downhill = DVec3::new(n.x, n.y, 0.0).normalize_or_zero() * n.z.signum();
    let lo = nodes.iter().map(|n| n.h).fold(f64::INFINITY, f64::min);
    let hi = nodes.iter().map(|n| n.h).fold(f64::NEG_INFINITY, f64::max);
    let mut level = level_of(lo);
    while level <= hi + 1e-9 {
        m.top(&clip_above(&nodes, level), level, SITE_COLOR);
        if lo < level && downhill != DVec3::ZERO {
            let cross: Vec<Point> = (0..nodes.len())
                .filter_map(|i| {
                    let (a, b) = (nodes[i], nodes[(i + 1) % nodes.len()]);
                    ((a.h >= level) != (b.h >= level)).then(|| {
                        let s = (level - a.h) / (b.h - a.h);
                        [a.x + (b.x - a.x) * s, a.y + (b.y - a.y) * s]
                    })
                })
                .collect();
            if let [a, b] = cross[..] {
                m.face(a, b, level - LEVEL_INTERVAL, level, downhill, SITE_COLOR);
            }
        }
        level += LEVEL_INTERVAL;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A slope rising 1 m in 10 to the east, with an outcrop drawn on it, another overlapping
    /// that, and a pad exactly at one of the site's levels (where faces used to fight).
    fn site() -> Terrain {
        let mut t = Terrain::from_fn([0.0, 0.0], 2.0, 21, 21, |x, _| 0.1 * x);
        let blob = |c: Point, r: f64| -> Vec<Point> {
            (0..6)
                .map(|k| {
                    let a = f64::from(k) * std::f64::consts::TAU / 6.0;
                    [c[0] + r * a.cos(), c[1] + r * a.sin()]
                })
                .collect()
        };
        for (c, r, top) in [
            ([12.0, 12.0], 6.0, 2.5),
            ([18.0, 14.0], 5.0, 1.0),
            ([30.0, 30.0], 4.0, 3.0),
        ] {
            t.landforms.push(Landform {
                points: blob(c, r),
                corners: Vec::new(),
                top,
                color: [0.4, 0.6, 0.3],
            });
        }
        t
    }

    /// The tops (faces facing up) of `m` over plan point `p`, as their heights.
    fn tops_over(m: &TerrainMesh, p: Point) -> Vec<f64> {
        let rel = [p[0] - m.origin.x, p[1] - m.origin.y];
        m.indices
            .chunks(3)
            .filter_map(|tri| {
                let v = [tri[0], tri[1], tri[2]].map(|i| m.vertices[i as usize]);
                if v[0].normal[2] < 0.5 {
                    return None;
                }
                let q: Vec<Point> = v
                    .iter()
                    .map(|v| [f64::from(v.pos[0]), f64::from(v.pos[1])])
                    .collect();
                let inside = (0..3).all(|i| {
                    let (a, b) = (q[i], q[(i + 1) % 3]);
                    (b[0] - a[0]) * (rel[1] - a[1]) - (b[1] - a[1]) * (rel[0] - a[0]) > 1e-9
                });
                inside.then(|| f64::from(v[0].pos[2]) + m.origin.z)
            })
            .collect()
    }

    #[test]
    fn one_ground_in_every_place() {
        let t = site();
        let m = TerrainMesh::build(&t);
        let g = Ground {
            t: &t,
            outlines: t.landforms.iter().map(Landform::outline).collect(),
            boxes: vec![
                [
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                    f64::INFINITY,
                    f64::INFINITY
                ];
                3
            ],
            board: m.origin.z,
        };
        let mut checked = 0;
        for i in 0..40 {
            for j in 0..40 {
                // Off the lattice lines and the sheets' edges (steps that share no factor with
                // them), so every point is inside one triangle.
                let p = [
                    0.3711 + f64::from(i) * 0.9731,
                    0.2137 + f64::from(j) * 0.9419,
                ];
                let tops = tops_over(&m, p);
                let (z, owner) = g.drawn(p[0], p[1]);
                if owner == Owner::Nothing {
                    assert!(tops.is_empty(), "{p:?}: {tops:?}");
                    continue;
                }
                let highest = tops.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                assert!(
                    (highest - z).abs() < 1e-4,
                    "{p:?}: drawn at {highest}, ground {z}"
                );
                // Nothing drawn twice at one height in one place.
                let mut sorted = tops.clone();
                sorted.sort_by(f64::total_cmp);
                assert!(
                    sorted.windows(2).all(|w| w[1] - w[0] > 1e-4),
                    "{p:?}: tops {sorted:?}"
                );
                // A landform's place has only its own top.
                if let Owner::Landform(_) = owner {
                    assert_eq!(tops.len(), 1, "{p:?}: {tops:?}");
                }
                checked += 1;
            }
        }
        assert!(checked > 1200);
    }

    #[test]
    fn the_ground_agrees_with_the_terrain() {
        let t = site();
        let g = Ground {
            t: &t,
            outlines: t.landforms.iter().map(Landform::outline).collect(),
            boxes: vec![
                [
                    f64::NEG_INFINITY,
                    f64::NEG_INFINITY,
                    f64::INFINITY,
                    f64::INFINITY
                ];
                3
            ],
            board: -1.0,
        };
        for p in [
            [12.0, 12.0],
            [18.0, 14.0],
            [15.5, 13.0],
            [2.0, 30.0],
            [30.0, 30.0],
        ] {
            let core = t.ground_at(p[0], p[1]).unwrap();
            let (drawn, owner) = g.drawn(p[0], p[1]);
            match owner {
                Owner::Landform(_) => assert_eq!(drawn, core, "{p:?}"),
                _ => assert_eq!(drawn, level_of(core), "{p:?}"),
            }
        }
        // The overlap belongs to the one drawn last.
        assert_eq!(g.owner(15.5, 13.0), Owner::Landform(1));
    }
}
