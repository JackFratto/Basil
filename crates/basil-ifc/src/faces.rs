//! Which side of each face is out. Revit writes ceilings, roofs and joists as loose faces, some of
//! them backwards. Drawn as glass or a ghost, a solid with such a face has a hole in it.

/// One side of a triangle.
struct Side {
    /// Its corners, the lower number first.
    ends: (u32, u32),
    /// Whether the triangle goes from the first to the second.
    forward: bool,
    triangle: usize,
}

/// Triangles that are connected by edges where two meet.
struct Solid {
    /// Whether it is closed and has an outside.
    sound: bool,
    /// Whether two of its faces disagree on which side that is.
    disagrees: bool,
    /// Six times its volume, or less than zero if its first triangle faces in.
    volume: f64,
}

/// Turns the backwards faces of closed solids, so that they all face out. Solids that agree on it
/// already, and surfaces that aren't closed, stay as they are.
pub fn face_out(points: &[[i64; 3]], triangles: &mut [[u32; 3]]) {
    let mut sides: Vec<Side> = triangles.iter().enumerate().flat_map(sides_of).collect();
    sides.sort_unstable_by_key(|side| (side.ends, side.triangle));
    if !edges(&sides).any(disagree) {
        return;
    }
    let (places, mut solids) = solids(points, triangles, &neighbors(&sides, triangles.len()));
    // Solids can touch along an edge, themselves or another. As many of each one's own faces must go
    // along it each way.
    for edge in edges(&sides).filter(|edge| edge.len() != 2) {
        for side in edge {
            let (solid, _) = places[side.triangle];
            let own = edge
                .iter()
                .map(|other| (other.forward, places[other.triangle]));
            let balance: i32 = own
                .filter(|(_, (other, _))| *other == solid)
                .map(|(forward, (_, turned))| if forward == turned { -1 } else { 1 })
                .sum();
            solids[solid].sound &= balance == 0;
        }
    }
    for (triangle, (solid, turned)) in triangles.iter_mut().zip(places) {
        let solid = &solids[solid];
        if solid.sound && solid.disagrees && turned != (solid.volume < 0.0) {
            triangle.swap(1, 2);
        }
    }
}

fn sides_of((triangle, &[a, b, c]): (usize, &[u32; 3])) -> [Side; 3] {
    [(a, b), (b, c), (c, a)].map(|(from, to)| Side {
        ends: (from.min(to), from.max(to)),
        forward: from < to,
        triangle,
    })
}

/// The sides at each edge.
fn edges(sides: &[Side]) -> impl Iterator<Item = &[Side]> {
    sides.chunk_by(|a, b| a.ends == b.ends)
}

/// Whether two faces meet at an edge and go along it the same way. If both faced out, they would
/// go in opposite directions.
fn disagree(edge: &[Side]) -> bool {
    matches!(edge, [a, b] if a.forward == b.forward)
}

/// Each triangle's neighbors, where two meet, and whether they disagree with it.
fn neighbors(sides: &[Side], triangles: usize) -> Vec<Vec<(usize, bool)>> {
    let mut neighbors = vec![Vec::new(); triangles];
    for edge in edges(sides) {
        if let [a, b] = edge {
            neighbors[a.triangle].push((b.triangle, disagree(edge)));
            neighbors[b.triangle].push((a.triangle, disagree(edge)));
        }
    }
    neighbors
}

/// The solid that each triangle belongs to, and whether to turn it to agree with that solid's
/// first; and the solids.
fn solids(
    points: &[[i64; 3]],
    triangles: &[[u32; 3]],
    neighbors: &[Vec<(usize, bool)>],
) -> (Vec<(usize, bool)>, Vec<Solid>) {
    let mut solids: Vec<Solid> = Vec::new();
    let mut places: Vec<Option<(usize, bool)>> = vec![None; triangles.len()];
    for first in 0..triangles.len() {
        if places[first].is_some() {
            continue;
        }
        let number = solids.len();
        let mut solid = Solid {
            sound: true,
            disagrees: false,
            volume: 0.0,
        };
        places[first] = Some((number, false));
        let mut next = vec![(first, false)];
        while let Some((triangle, turned)) = next.pop() {
            let volume = volume(points, triangles[triangle]);
            solid.volume += if turned { -volume } else { volume };
            for (neighbor, disagrees) in &neighbors[triangle] {
                solid.disagrees |= disagrees;
                let turned = turned != *disagrees;
                match places[*neighbor] {
                    // They don't agree on a strip with half a twist, which has no outside.
                    Some((_, already)) => solid.sound &= already == turned,
                    None => {
                        places[*neighbor] = Some((number, turned));
                        next.push((*neighbor, turned));
                    }
                }
            }
        }
        solids.push(solid);
    }
    (places.into_iter().flatten().collect(), solids)
}

/// Six times the volume between a triangle and the first point.
fn volume(points: &[[i64; 3]], triangle: [u32; 3]) -> f64 {
    let [a, b, c] = triangle.map(|i| {
        let (point, first) = (points[i as usize], points[0]);
        glam::DVec3::from_array([0, 1, 2].map(|i| point[i] as f64 - first[i] as f64))
    });
    a.dot(b.cross(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box from `min` to `max`, facing out.
    fn cube(min: [i64; 3], max: [i64; 3], first: u32) -> (Vec<[i64; 3]>, Vec<[u32; 3]>) {
        let corner = |i: usize| [0, 1, 2].map(|axis| [min, max][i >> axis & 1][axis]);
        let faces = [
            [0, 2, 3, 1],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 6, 7, 3],
            [0, 4, 6, 2],
            [1, 3, 7, 5],
        ];
        let triangles = faces
            .iter()
            .flat_map(|f| [[f[0], f[1], f[2]], [f[0], f[2], f[3]]]);
        let triangles = triangles.map(|t| t.map(|i| first + i)).collect();
        ((0..8).map(corner).collect(), triangles)
    }

    fn turn(triangles: &[[u32; 3]], backwards: impl Fn(usize) -> bool) -> Vec<[u32; 3]> {
        let turned = triangles.iter().enumerate();
        turned
            .map(|(i, &[a, b, c])| if backwards(i) { [a, c, b] } else { [a, b, c] })
            .collect()
    }

    #[test]
    fn a_solid_faces_out_whichever_of_its_faces_are_backwards() {
        let (points, right) = cube([1, 2, 3], [4, 6, 8], 0);
        // All but the solid with every face backwards, which agrees with itself.
        for backwards in 0..(1 << right.len()) - 1 {
            let mut triangles = turn(&right, |i| backwards >> i & 1 == 1);
            face_out(&points, &mut triangles);
            for (triangle, right) in triangles.iter().zip(&right) {
                let first = triangle.iter().position(|i| *i == right[0]).unwrap_or(0);
                let next = triangle[(first + 1) % 3];
                assert_eq!(next, right[1], "{backwards:b}: {triangle:?} {right:?}");
            }
        }
    }

    #[test]
    fn two_solids_that_touch_along_an_edge_each_face_out() {
        let (mut points, mut right) = cube([0, 0, 0], [2, 2, 2], 0);
        let (more, triangles) = cube([2, 2, 0], [4, 4, 2], 8);
        points.extend(more);
        right.extend(triangles);
        // The corners they share have one number, as in a mesh.
        for corner in right.iter_mut().flatten() {
            let point = points[*corner as usize];
            let same = points.iter().position(|p| *p == point);
            *corner = same.map_or(*corner, |i| i as u32);
        }
        let mut triangles = turn(&right, |i| i % 5 == 0);
        face_out(&points, &mut triangles);
        for (triangle, right) in triangles.iter().zip(&right) {
            assert_eq!(volume(&points, *triangle), volume(&points, *right));
        }
    }

    #[test]
    fn a_surface_that_is_not_closed_stays_as_it_is() {
        let (points, right) = cube([0, 0, 0], [2, 2, 2], 0);
        let open = turn(&right[2..], |i| i % 3 == 0);
        let mut triangles = open.clone();
        face_out(&points, &mut triangles);
        assert_eq!(triangles, open);
    }
}
