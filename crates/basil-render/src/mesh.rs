//! Preparing a mesh for the GPU, once per shape.

use crate::edges::{self, Edge};
use basil_core::Mesh;
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use std::collections::HashMap;

/// Faces that meet at less than this angle are one curved surface; at more, there is an edge.
const CREASE_DEGREES: f32 = 30.0;
/// Corners this close are one point: rounding differs between the faces that meet there.
const SAME_POINT: f64 = 1e-4;
/// A corner where more faces than this meet keeps their own normals. Comparing every pair would
/// take too long at the center of a very finely divided disc.
const MOST_FACES_SMOOTHED: usize = 64;

/// A vertex of a solid: its position in the element's own axes, and the surface's normal there.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct SolidVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
}

/// A mesh's triangles with normals, and its edges.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Surface {
    pub vertices: Vec<SolidVertex>,
    pub indices: Vec<u32>,
    pub edges: Vec<Edge>,
}

impl Surface {
    /// Vertices are shared where the surface is smooth and split at its edges, however the mesh
    /// itself shares them. Triangles without an area are left out.
    pub fn build(mesh: &Mesh) -> Surface {
        let mut numbers = HashMap::new();
        let mut points = Vec::new();
        let point_of: Vec<u32> = mesh
            .positions()
            .iter()
            .map(|p| {
                let place = p.map(|c| (f64::from(c) / SAME_POINT).round() as i64);
                *numbers.entry(place).or_insert_with(|| {
                    points.push(Vec3::from(*p));
                    points.len() as u32 - 1
                })
            })
            .collect();
        let faces: Vec<Face> = mesh
            .triangles()
            .iter()
            .filter_map(|t| {
                Face::new(
                    t.map(|i| mesh.positions()[i as usize]),
                    t.map(|i| point_of[i as usize]),
                )
            })
            .collect();
        // The corners that meet at each point, as (face, corner).
        let mut meeting: Vec<Vec<(usize, usize)>> = vec![Vec::new(); points.len()];
        for (f, face) in faces.iter().enumerate() {
            for (corner, point) in face.points.iter().enumerate() {
                meeting[*point as usize].push((f, corner));
            }
        }

        let smooth = CREASE_DEGREES.to_radians().cos();
        let mut surface = Surface {
            edges: edges::find(&faces, &points, smooth),
            ..Surface::default()
        };
        let mut made = HashMap::new();
        for face in &faces {
            for (corner, point) in face.points.iter().enumerate() {
                let around = &meeting[*point as usize];
                let normal = if around.len() > MOST_FACES_SMOOTHED {
                    face.normal
                } else {
                    // Weighted by angle, so how a flat side is cut into triangles doesn't matter.
                    around
                        .iter()
                        .map(|(f, c)| (faces[*f].normal, faces[*f].angles[*c]))
                        .filter(|(normal, _)| normal.dot(face.normal) > smooth)
                        .map(|(normal, angle)| normal * angle)
                        .sum::<Vec3>()
                        .try_normalize()
                        .unwrap_or(face.normal)
                };
                // Rounding differs with the order of the sum: normals this close are the same.
                let key = (*point, (normal * 1e4).round().as_ivec3());
                let next = surface.vertices.len() as u32;
                let index = *made.entry(key).or_insert_with(|| {
                    surface.vertices.push(SolidVertex {
                        pos: face.corners[corner],
                        normal: normal.to_array(),
                    });
                    next
                });
                surface.indices.push(index);
            }
        }
        surface
    }
}

/// A triangle with an area.
pub(crate) struct Face {
    pub corners: [[f32; 3]; 3],
    /// The number of the point each corner is at.
    pub points: [u32; 3],
    pub normal: Vec3,
    /// The angle at each corner (radians).
    angles: [f32; 3],
}

impl Face {
    fn new(corners: [[f32; 3]; 3], points: [u32; 3]) -> Option<Face> {
        let [a, b, c] = corners.map(Vec3::from);
        let normal = (b - a).cross(c - a).try_normalize()?;
        Some(Face {
            corners,
            points,
            normal,
            angles: [
                (b - a).angle_between(c - a),
                (c - b).angle_between(a - b),
                (a - c).angle_between(b - c),
            ],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    #[test]
    fn a_box_keeps_flat_faces() {
        // Eight shared corners, so each face needs its own copy of them.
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
            .collect();
        let surface = Surface::build(&Mesh::new(positions, triangles).unwrap());
        assert_eq!((surface.vertices.len(), surface.indices.len()), (24, 36));
        for v in &surface.vertices {
            let (p, n) = (Vec3::from(v.pos), Vec3::from(v.normal));
            assert!((n.abs().max_element() - 1.0).abs() < 1e-6, "{n} is askew");
            assert!((p.dot(n) - 1.0).abs() < 1e-6, "{n} at {p} points inward");
        }
    }

    #[test]
    fn a_cylinder_is_round_and_its_ends_are_flat() {
        // 24 sides, 15° apart. Every triangle has its own vertices, as exporters often write.
        let ring = |i: u32, z: f32| {
            let a = (i % 24) as f32 / 24.0 * TAU;
            [a.cos(), a.sin(), z]
        };
        let mut positions = Vec::new();
        for i in 0..24 {
            let (a, b) = (ring(i, -1.0), ring(i + 1, -1.0));
            let (c, d) = (ring(i + 1, 1.0), ring(i, 1.0));
            positions.extend([a, b, c, a, c, d]);
            positions.extend([[0.0, 0.0, 1.0], d, c, [0.0, 0.0, -1.0], b, a]);
        }
        let triangles = (0..positions.len() as u32 / 3)
            .map(|t| [t * 3, t * 3 + 1, t * 3 + 2])
            .collect();
        let surface = Surface::build(&Mesh::new(positions, triangles).unwrap());
        for v in &surface.vertices {
            let (p, n) = (Vec3::from(v.pos), Vec3::from(v.normal));
            let expected = if n.z.abs() > 0.5 {
                Vec3::Z * p.z
            } else {
                p.with_z(0.0)
            };
            assert!(n.abs_diff_eq(expected, 1e-3), "{n} at {p}");
        }
        // Two rings around the side, and each end's ring and center.
        assert_eq!(surface.vertices.len(), 2 * 24 + 2 * 25);
    }

    #[test]
    fn triangles_without_an_area_are_left_out() {
        let positions = vec![[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let mesh = Mesh::new(positions, vec![[0, 1, 2], [0, 1, 3], [1, 1, 3]]).unwrap();
        assert_eq!(Surface::build(&mesh).indices.len(), 3);
    }
}
