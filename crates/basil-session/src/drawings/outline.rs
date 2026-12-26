//! Outlines of elements from above: where a level cut goes through one, and what shows of it below
//! the cut. Boxes, routes and meshes all go through the same triangles.

use basil_core::outline::signed_area2;
use basil_core::{Entity, Geometry, Vec3};
use std::collections::HashMap;

/// A point in plan (m from the drawing's origin).
pub type P2 = [f64; 2];
pub type Triangle = [Vec3; 3];

/// Points nearer than this are one point (m).
const WELD: f64 = 1e-4;

/// An element's surface as triangles, in meters from `origin`.
pub fn triangles(e: &Entity, origin: Vec3) -> Vec<Triangle> {
    let place = e.origin - origin;
    match &e.geometry {
        Geometry::Mesh(mesh) => {
            let at = |i: u32| {
                let p = mesh.positions()[i as usize].map(f64::from);
                place + e.rotation * Vec3::from(p)
            };
            mesh.triangles().iter().map(|t| t.map(at)).collect()
        }
        Geometry::Box { .. } => e
            .solids()
            .flat_map(|solid| box_triangles(&solid.world_corners(), origin))
            .collect(),
    }
}

/// The twelve triangles of a box whose corners are numbered by which end of x, y and z they are
/// at. Each goes around as seen from outside.
fn box_triangles(corners: &[Vec3; 8], origin: Vec3) -> Vec<Triangle> {
    let center = corners.iter().sum::<Vec3>() / 8.0;
    let mut found = Vec::with_capacity(12);
    for axis in 0..3 {
        let [step, u, v] = [0, 1, 2].map(|i| 1 << ((axis + i) % 3));
        for end in [0, step] {
            let mut quad = [end, end + u, end + u + v, end + v].map(|i| corners[i]);
            let outward = (quad[1] - quad[0]).cross(quad[3] - quad[0]);
            if outward.dot(quad[0] - center) < 0.0 {
                quad.swap(1, 3);
            }
            for t in [[0, 1, 2], [0, 2, 3]] {
                found.push(t.map(|i| quad[i] - origin));
            }
        }
    }
    found
}

fn key(p: P2) -> (i64, i64) {
    ((p[0] / WELD).round() as i64, (p[1] / WELD).round() as i64)
}

const SIDES: [(usize, usize); 3] = [(0, 1), (1, 2), (2, 0)];

/// The outline of a cut through `triangles` at height `z`: closed loops, solid inside.
pub fn cut(triangles: &[Triangle], z: f64) -> Vec<Vec<P2>> {
    let mut edges = Vec::new();
    for t in triangles {
        let mut ends: Vec<P2> = Vec::with_capacity(2);
        for (a, b) in SIDES.map(|(i, j)| (t[i], t[j])) {
            if (a.z >= z) != (b.z >= z) {
                let k = (z - a.z) / (b.z - a.z);
                ends.push([a.x + (b.x - a.x) * k, a.y + (b.y - a.y) * k]);
            }
        }
        if let [a, b] = ends[..] {
            // With the solid on the left: the triangle faces away from it.
            let n = (t[1] - t[0]).cross(t[2] - t[0]);
            let along = (b[0] - a[0]) * -n.y + (b[1] - a[1]) * n.x;
            edges.push(if along >= 0.0 { (a, b) } else { (b, a) });
        }
    }
    chain(edges)
}

/// The outline of what `triangles` cover from above, counting only what is below `z`.
pub fn seen(triangles: &[Triangle], z: f64) -> Vec<Vec<P2>> {
    let (mut up, mut down) = (Faces::default(), Faces::default());
    for t in triangles {
        let mut kept: Vec<P2> = Vec::with_capacity(4);
        for (a, b) in SIDES.map(|(i, j)| (t[i], t[j])) {
            if a.z <= z {
                kept.push([a.x, a.y]);
            }
            if (a.z <= z) != (b.z <= z) {
                let p = a + (b - a) * ((z - a.z) / (b.z - a.z));
                kept.push([p.x, p.y]);
            }
        }
        let area = signed_area2(&kept);
        if area > 0.0 {
            up.add(&kept, area);
        } else if area < 0.0 {
            kept.reverse();
            down.add(&kept, -area);
        }
    }
    // A closed shape's top covers the same ground as its bottom, until the cut takes the top off.
    // The side that covers more has the whole outline.
    let fuller = if down.area > up.area * 1.001 {
        down
    } else {
        up
    };
    chain(fuller.edges.into_values().flatten().collect())
}

/// An edge, as its ends to the nearest grid point, so faces that share it find each other.
type Edge = [(i64, i64); 2];

/// Faces side by side, as the edges that only one of them has.
#[derive(Default)]
struct Faces {
    area: f64,
    edges: HashMap<Edge, Vec<(P2, P2)>>,
}

impl Faces {
    fn add(&mut self, face: &[P2], area: f64) {
        self.area += area;
        for (i, a) in face.iter().enumerate() {
            let b = face[(i + 1) % face.len()];
            let (from, to) = (key(*a), key(b));
            if from == to {
                continue;
            }
            // An edge met from both sides is inside. Without the pair, the rest still winds around
            // every point as often.
            let back = self.edges.get_mut(&[to, from]).and_then(Vec::pop);
            if back.is_none() {
                self.edges.entry([from, to]).or_default().push((*a, b));
            }
        }
    }
}

/// Edges joined end to end into loops, without the points that lie on a straight line.
fn chain(mut edges: Vec<(P2, P2)>) -> Vec<Vec<P2>> {
    // The order edges come in must not change the drawing.
    edges.sort_by_key(|(a, b)| (key(*a), key(*b)));
    edges.dedup_by_key(|(a, b)| (key(*a), key(*b)));
    edges.retain(|(a, b)| key(*a) != key(*b));
    let mut leaving: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, (a, _)) in edges.iter().enumerate().rev() {
        leaving.entry(key(*a)).or_default().push(i);
    }
    let mut used = vec![false; edges.len()];
    let mut loops = Vec::new();
    for start in 0..edges.len() {
        if used[start] {
            continue;
        }
        let mut points = Vec::new();
        let mut next = Some(start);
        while let Some(i) = next {
            used[i] = true;
            points.push(edges[i].0);
            let out = leaving.get_mut(&key(edges[i].1));
            next = out.and_then(|out| {
                while out.last().is_some_and(|i| used[*i]) {
                    out.pop();
                }
                out.pop()
            });
        }
        let points = straightened(&points);
        if points.len() > 2 {
            loops.push(points);
        }
    }
    loops
}

fn straightened(points: &[P2]) -> Vec<P2> {
    let n = points.len();
    let corner = |&i: &usize| {
        let (a, b, c) = (points[(i + n - 1) % n], points[i], points[(i + 1) % n]);
        let (d, e) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
        let turn = d[0] * e[1] - d[1] * e[0];
        let onward = d[0] * e[0] + d[1] * e[1];
        turn.abs() > 1e-3 * d[0].hypot(d[1]) * e[0].hypot(e[1]) || onward < 0.0
    };
    (0..n).filter(corner).map(|i| points[i]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use basil_core::Mesh;
    use glam::DQuat;

    fn area(loops: &[Vec<P2>]) -> f64 {
        loops.iter().map(|l| signed_area2(l)).sum::<f64>() * 0.5
    }

    /// An L in plan, 3 m high, of walls 1 m thick and 4 m long: 7 m².
    fn l_wall() -> Entity {
        let corners = [[0., 0.], [4., 0.], [4., 1.], [1., 1.], [1., 4.], [0., 4.]];
        let positions: Vec<[f32; 3]> = corners
            .iter()
            .flat_map(|[x, y]| [[*x, *y, 0.0], [*x, *y, 3.0]])
            .collect();
        let mut triangles = Vec::new();
        for i in 0..6u32 {
            let (a, b) = (i * 2, (i + 1) % 6 * 2);
            triangles.extend([[a, b, b + 1], [a, b + 1, a + 1]]);
        }
        // The top, and the bottom the other way around.
        for [a, b, c] in [[0, 1, 2], [0, 2, 3], [0, 3, 4], [0, 4, 5u32]] {
            triangles.push([a * 2 + 1, b * 2 + 1, c * 2 + 1]);
            triangles.push([a * 2, c * 2, b * 2]);
        }
        Entity {
            geometry: Geometry::Mesh(Mesh::new(positions, triangles).unwrap()),
            ..Entity::boxed(1, "L", Vec3::ZERO, Vec3::ONE, [0.5; 3])
        }
    }

    #[test]
    fn a_wall_with_a_corner_cuts_to_its_own_shape() {
        let l = triangles(&l_wall(), Vec3::ZERO);
        for loops in [cut(&l, 1.2), seen(&l, 1.2), seen(&l, 10.0)] {
            assert_eq!(loops.len(), 1);
            assert_eq!(loops[0].len(), 6, "{loops:?}");
            assert!((area(&loops) - 7.0).abs() < 1e-6, "{}", area(&loops));
        }
        assert!(cut(&l, 3.5).is_empty() && seen(&l, -0.5).is_empty());
    }

    #[test]
    fn a_turned_box_far_from_the_origin_keeps_its_size() {
        let far = Vec3::new(612_300.0, 4_123_400.0, 0.0);
        let mut e = Entity::boxed(1, "Wall", far, Vec3::new(5.0, 0.2, 3.0), [0.5; 3]);
        e.rotation = DQuat::from_rotation_z(0.7);
        let shape = triangles(&e, far);
        assert_eq!(shape.len(), 12);
        for loops in [cut(&shape, 0.3), seen(&shape, 0.3), seen(&shape, 9.0)] {
            assert_eq!(loops.len(), 1);
            assert_eq!(loops[0].len(), 4);
            assert!((area(&loops) - 1.0).abs() < 1e-6, "{}", area(&loops));
        }
    }
}
