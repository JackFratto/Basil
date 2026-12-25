//! The edges of a mesh that are worth drawing, found once per shape.
//!
//! Which of them show depends on where the viewer is, so the vertex shader decides that
//! (`edge_stroke` in `shaders.wgsl`). Nothing here runs again as the camera moves.

use crate::mesh::Face;
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use std::collections::HashMap;

/// Faces that meet at less than about 0.05° (this is its sine) are one flat face, cut into
/// triangles. A fine curve bends more than that from face to face, and rounding bends less.
const FLAT: f32 = 0.001;
/// A corner where more edges than this meet isn't searched for edges that carry on through it.
const MOST_EDGES_JOINED: usize = 64;

/// When an edge is drawn (as in `shaders.wgsl`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum EdgeKind {
    /// Across a curved surface: only where the surface turns away from the viewer.
    Curve = 0,
    /// Between two faces: whenever one of them faces the viewer.
    Crease = 1,
    /// The same, when there is no telling a face's outside from its inside: always.
    OpenCrease = 2,
    /// Where a surface ends: always, as an outline.
    Border = 3,
}

/// An edge, in the element's own axes.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct Edge {
    pub a: [f32; 3],
    pub b: [f32; 3],
    /// Square to the edge, from it to the far side of the face on each side of it (zero where
    /// there is no face). The faces' normals are `ab × across[0]` and `across[1] × ab`.
    pub across: [[f32; 3]; 2],
    /// An [`EdgeKind`].
    pub kind: f32,
    /// A random number in 0..1, for hand-drawn variation.
    pub seed: f32,
    /// Where a stroke may run past its end, as the pen does at a corner: 1 at `a`, plus 2 at `b`.
    /// It may not where another edge carries on.
    pub free_ends: f32,
    /// How many times longer the whole line is, with the edges that carry on from this one.
    pub line: f32,
}

/// A face at an edge.
#[derive(Clone, Copy)]
struct Side {
    /// The edge's points, lower number first.
    ends: (u32, u32),
    face: usize,
    /// The face's corner opposite the edge.
    opposite: usize,
    /// Whether the face goes around from the first end to the second.
    forward: bool,
}

/// The edges of a mesh made of `faces`, whose corners are at `points`. Faces that meet at an
/// angle whose cosine is above `smooth` are one curved surface.
pub(crate) fn find(faces: &[Face], points: &[Vec3], smooth: f32) -> Vec<Edge> {
    let mut sides: Vec<Side> = (0..faces.len())
        .flat_map(|face| (0..3).map(move |corner| (face, corner)))
        .filter_map(|(face, corner)| {
            let [a, b] = [corner, (corner + 1) % 3].map(|c| faces[face].points[c]);
            (a != b).then(|| Side {
                ends: (a.min(b), a.max(b)),
                face,
                opposite: (corner + 2) % 3,
                forward: a < b,
            })
        })
        .collect();
    sides.sort_by_key(|s| (s.ends, s.face));
    let around: Vec<&[Side]> = sides.chunk_by(|a, b| a.ends == b.ends).collect();

    // The cosine between two faces, as if they were wound the same way.
    let cosine = |one: &Side, other: &Side| {
        let cos = faces[one.face].normal.dot(faces[other.face].normal);
        if one.forward == other.forward {
            -cos
        } else {
            cos
        }
    };
    // More exact than the cosine when the angle is small.
    let sine = |one: &Side, other: &Side| {
        let (n, m) = (faces[one.face].normal, faces[other.face].normal);
        n.cross(m).length()
    };
    let mut surfaces = Groups::new(faces.len());
    for sides in &around {
        if let [one, other] = sides
            && cosine(one, other) > smooth
        {
            surfaces.join(one.face, other.face);
        }
    }
    let surfaces = surfaces.numbers();
    let mut bounds: HashMap<usize, (Vec3, Vec3)> = HashMap::new();
    for (i, face) in faces.iter().enumerate() {
        for corner in face.corners.map(Vec3::from) {
            let (min, max) = bounds.entry(surfaces[i]).or_insert((corner, corner));
            (*min, *max) = (min.min(corner), max.max(corner));
        }
    }

    // A closed mesh has an inside, and the sign of its volume says whether the faces are wound
    // to face out of it.
    let closed = around
        .iter()
        .all(|sides| sides.iter().filter(|s| s.forward).count() * 2 == sides.len());
    let volume: f32 = faces
        .iter()
        .map(|f| f.corners.map(Vec3::from))
        .map(|[a, b, c]| a.dot(b.cross(c)))
        .sum();

    let mut edges = Vec::new();
    let mut ends = Vec::new();
    for sides in around {
        let kind = match sides {
            [_] => EdgeKind::Border,
            [one, other] => match cosine(one, other) {
                cos if cos > smooth && sine(one, other) < FLAT => continue,
                cos if cos > smooth => EdgeKind::Curve,
                _ if closed => EdgeKind::Crease,
                _ => EdgeKind::OpenCrease,
            },
            _ => EdgeKind::OpenCrease,
        };
        let (from, to) = sides[0].ends;
        let (a, b) = (points[from as usize], points[to as usize]);
        let along = (b - a).normalize_or_zero();
        let across = |side: &Side| {
            let inward = Vec3::from(faces[side.face].corners[side.opposite]) - a;
            let inward = (inward - along * inward.dot(along)).normalize_or_zero();
            // As far as the bounds of the whole surface reach that way.
            let (min, max) = bounds[&surfaces[side.face]];
            let far = Vec3::select(inward.cmpgt(Vec3::ZERO), max, min);
            inward * (far - (a + b) * 0.5).dot(inward).max(0.0)
        };
        let forward = sides.iter().position(|s| s.forward).unwrap_or(0);
        let backward = (0..sides.len()).find(|i| *i != forward);
        let across = [
            across(&sides[forward]),
            backward.map_or(Vec3::ZERO, |i| across(&sides[i])),
        ];
        // Swapping the ends turns both normals around, for faces wound to face inward.
        let ((from, a), (to, b)) = if closed && volume < 0.0 {
            ((to, b), (from, a))
        } else {
            ((from, a), (to, b))
        };
        ends.push((from, to));
        edges.push(Edge {
            a: a.to_array(),
            b: b.to_array(),
            across: across.map(|v| v.to_array()),
            kind: f32::from(kind as u8),
            seed: 0.0,
            free_ends: 0.0,
            line: 1.0,
        });
    }
    join_lines(&mut edges, &ends, points.len(), smooth);
    edges
}

/// Works out where each edge carries on as another, as around the rim of a cylinder.
fn join_lines(edges: &mut [Edge], ends: &[(u32, u32)], points: usize, smooth: f32) {
    let mut meeting: Vec<Vec<(usize, bool)>> = vec![Vec::new(); points];
    for (i, (from, to)) in ends.iter().enumerate() {
        meeting[*from as usize].push((i, true));
        meeting[*to as usize].push((i, false));
    }
    let mut lines = Groups::new(edges.len());
    // Whether the pen may run past each end.
    let mut free = vec![[true; 2]; edges.len()];
    let curve = f32::from(EdgeKind::Curve as u8);
    for here in meeting.iter().filter(|m| m.len() <= MOST_EDGES_JOINED) {
        // The edge's direction away from this point.
        let away = |(i, starts): (usize, bool)| {
            let d = (Vec3::from(edges[i].b) - Vec3::from(edges[i].a)).normalize_or_zero();
            if starts { d } else { -d }
        };
        for (n, one) in here.iter().enumerate() {
            for other in &here[n + 1..] {
                let alike = (edges[one.0].kind == curve) == (edges[other.0].kind == curve);
                if alike && away(*one).dot(away(*other)) < -smooth {
                    lines.join(one.0, other.0);
                    for (i, starts) in [*one, *other] {
                        free[i][usize::from(!starts)] = false;
                    }
                }
            }
        }
    }
    let lines = lines.numbers();
    let length = |e: &Edge| Vec3::from(e.a).distance(Vec3::from(e.b));
    let mut lengths: HashMap<usize, f32> = HashMap::new();
    for (i, edge) in edges.iter().enumerate() {
        *lengths.entry(lines[i]).or_default() += length(edge);
    }
    for (i, edge) in edges.iter_mut().enumerate() {
        let line = lines[i];
        edge.line = (lengths[&line] / length(edge).max(f32::MIN_POSITIVE)).max(1.0);
        let [a, b] = free[i].map(|f| f32::from(u8::from(f)));
        edge.free_ends = a + 2.0 * b;
        // One line, one pen. (Multiples of the golden ratio spread out evenly.)
        edge.seed = ((line % 4096) as f32 * 0.618_034).fract();
    }
}

/// Things that belong together, joined pair by pair (union-find).
struct Groups(Vec<usize>);

impl Groups {
    fn new(count: usize) -> Groups {
        Groups((0..count).collect())
    }

    fn top(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            // Skip a step each time, so that chains stay short.
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }

    fn join(&mut self, i: usize, j: usize) {
        let (i, j) = (self.top(i), self.top(j));
        self.0[i.max(j)] = i.min(j);
    }

    /// The number of the group each thing is in.
    fn numbers(mut self) -> Vec<usize> {
        // A group's number is its lowest member, so each parent is done before its children.
        for i in 0..self.0.len() {
            self.0[i] = self.0[self.0[i]];
        }
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Surface;
    use basil_core::Mesh;
    use std::f32::consts::TAU;

    fn edges(positions: Vec<[f32; 3]>, triangles: Vec<[u32; 3]>) -> Vec<Edge> {
        Surface::build(&Mesh::new(positions, triangles).unwrap()).edges
    }

    fn of_kind(edges: &[Edge], kind: EdgeKind) -> Vec<Edge> {
        let kind = f32::from(kind as u8);
        edges.iter().filter(|e| e.kind == kind).copied().collect()
    }

    fn cube(turned_inside_out: bool) -> Vec<Edge> {
        let positions = (0..8)
            .map(|i| [1, 2, 4].map(|bit| if i & bit == 0 { -1.0 } else { 1.0 }))
            .collect();
        let quads: [[u32; 4]; 6] = [
            [0, 1, 5, 4],
            [3, 2, 6, 7],
            [2, 0, 4, 6],
            [1, 3, 7, 5],
            [2, 3, 1, 0],
            [4, 5, 7, 6],
        ];
        let triangles = quads
            .iter()
            .flat_map(|[a, b, c, d]| [[*a, *b, *c], [*a, *c, *d]])
            .map(|[a, b, c]| {
                if turned_inside_out {
                    [a, c, b]
                } else {
                    [a, b, c]
                }
            })
            .collect();
        edges(positions, triangles)
    }

    #[test]
    fn a_box_has_twelve_edges_and_no_diagonals() {
        for turned_inside_out in [false, true] {
            let all = cube(turned_inside_out);
            assert_eq!(all.len(), 12);
            for e in of_kind(&all, EdgeKind::Crease) {
                let (a, b) = (Vec3::from(e.a), Vec3::from(e.b));
                let [left, right] = e.across.map(Vec3::from);
                assert_eq!(a.distance(b), 2.0, "a diagonal: {e:?}");
                // Each face is 2 m across, and both normals point out of the box.
                assert_eq!((left.length(), right.length()), (2.0, 2.0));
                let middle = (a + b) * 0.5;
                for normal in [(b - a).cross(left), right.cross(b - a)] {
                    assert!(normal.dot(middle) > 0.0, "{normal} points into the box");
                }
                assert_eq!((e.free_ends, e.line), (3.0, 1.0));
            }
            assert_eq!(of_kind(&all, EdgeKind::Crease).len(), 12);
        }
    }

    #[test]
    fn a_cylinder_has_two_rims_and_sides_that_only_show_as_silhouettes() {
        // Every triangle has its own corners, with rounding a little different in each.
        let ring = |i: u32, z: f32, nudge: f32| {
            let a = (i % 24) as f32 / 24.0 * TAU;
            [a.cos() + nudge, a.sin(), z]
        };
        let mut positions = Vec::new();
        for i in 0..24 {
            let (a, b) = (ring(i, -1.0, 0.0), ring(i + 1, -1.0, 1e-7));
            let (c, d) = (ring(i + 1, 1.0, 1e-7), ring(i, 1.0, 0.0));
            positions.extend([a, b, c, a, c, d]);
            positions.extend([[0.0, 0.0, 1.0], d, c, [0.0, 0.0, -1.0], b, a]);
        }
        let triangles = (0..positions.len() as u32 / 3)
            .map(|t| [t * 3, t * 3 + 1, t * 3 + 2])
            .collect();
        let all = edges(positions, triangles);
        let (rims, sides) = (
            of_kind(&all, EdgeKind::Crease),
            of_kind(&all, EdgeKind::Curve),
        );
        assert_eq!((all.len(), rims.len(), sides.len()), (72, 48, 24));
        for rim in rims {
            assert_eq!(rim.free_ends, 0.0, "the pen goes on around the rim");
            assert!((rim.line - 24.0).abs() < 0.01, "a whole rim: {}", rim.line);
        }
        for side in sides {
            assert_eq!(side.a[..2], side.b[..2], "a side runs up the cylinder");
        }
    }

    #[test]
    fn a_fine_curve_has_a_silhouette_too() {
        // A quarter of a round wall, 100 m in radius, whose faces meet at 0.1°.
        let positions = (0..=900)
            .flat_map(|i| {
                let a = (i as f32 * 0.1).to_radians();
                [0.0, 3.0].map(|z| [100.0 * a.cos(), 100.0 * a.sin(), z])
            })
            .collect();
        let triangles = (0..900)
            .flat_map(|i| [[2 * i, 2 * i + 2, 2 * i + 3], [2 * i, 2 * i + 3, 2 * i + 1]])
            .collect();
        let sides = of_kind(&edges(positions, triangles), EdgeKind::Curve);
        assert_eq!(
            sides.len(),
            899,
            "one between each two faces, and no diagonals"
        );
    }

    #[test]
    fn an_open_sheet_has_its_border() {
        // Two squares side by side, in one plane, so the line between them isn't an edge.
        let positions = (0..6).map(|i| [(i % 3) as f32, 0.0, (i / 3) as f32]);
        let all = edges(
            positions.collect(),
            vec![[0, 1, 4], [0, 4, 3], [1, 2, 5], [1, 5, 4]],
        );
        assert_eq!(of_kind(&all, EdgeKind::Border).len(), 6);
        assert_eq!(all.len(), 6);
        // The bottom is one line in two pieces: the pen runs past its outer ends only.
        let bottom: Vec<_> = all
            .iter()
            .filter(|e| e.a[2] == 0.0 && e.b[2] == 0.0)
            .map(|e| (e.a[0], e.b[0], e.free_ends, e.line))
            .collect();
        assert_eq!(bottom, [(0.0, 1.0, 1.0, 2.0), (1.0, 2.0, 2.0, 2.0)]);
        // The sheet is 1 m tall, and there is nothing below it.
        let across = all[0].across.map(Vec3::from).map(Vec3::length);
        assert_eq!(across, [1.0, 0.0]);
    }

    #[test]
    fn a_fold_in_an_open_sheet_shows_from_both_sides() {
        let positions = vec![
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0],
        ];
        let all = edges(positions, vec![[0, 1, 2], [0, 1, 3]]);
        assert_eq!(of_kind(&all, EdgeKind::OpenCrease).len(), 1);
        assert_eq!(of_kind(&all, EdgeKind::Border).len(), 4);
    }
}
