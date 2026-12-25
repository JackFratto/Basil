//! Triangle meshes: the shape of an element that isn't a box, such as an imported stair or roof.

use crate::coords::Vec3;
use crate::geom::Ray;
use serde::{Deserialize, Serialize, Serializer};
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use ts_rs::TS;

/// An indexed triangle mesh in its entity's own axes. Vertices are f32 offsets from the entity's
/// origin (ADR 0003).
///
/// Its bounds are the box centered on the origin that holds every vertex, so tools that work on
/// boxes work on a mesh's bounds. Center the vertices on the origin to make the bounds tight.
///
/// A mesh is checked when it is made and never changes, so every `Mesh` is valid. Copies share
/// one allocation: cloning an entity, or keeping it for undo, doesn't copy its triangles.
#[derive(Clone, Debug, Deserialize)]
#[serde(try_from = "MeshData")]
pub struct Mesh(Arc<Shape>);

#[derive(Debug)]
struct Shape {
    data: MeshData,
    half: Vec3,
}

/// How a mesh is written in files and across the JavaScript boundary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[ts(rename = "Mesh")]
pub struct MeshData {
    /// Vertices, in meters from the entity's origin along its own axes.
    pub positions: Vec<[f32; 3]>,
    /// Three indices into `positions` for each triangle.
    pub triangles: Vec<[u32; 3]>,
}

/// Why triangles don't make a mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MeshError {
    #[error("a mesh needs at least one triangle")]
    Empty,
    #[error("a mesh's vertices must be finite")]
    NonFinite,
    #[error("a triangle names a vertex the mesh doesn't have")]
    MissingVertex,
}

/// Where a ray meets a mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct MeshHit {
    pub distance: f64,
    /// Unit normal of the triangle, on the side the ray came from.
    pub normal: Vec3,
}

impl TryFrom<MeshData> for Mesh {
    type Error = MeshError;

    fn try_from(data: MeshData) -> Result<Mesh, MeshError> {
        if data.triangles.is_empty() {
            return Err(MeshError::Empty);
        }
        if !data.positions.iter().flatten().all(|c| c.is_finite()) {
            return Err(MeshError::NonFinite);
        }
        if data
            .triangles
            .iter()
            .flatten()
            .any(|i| *i as usize >= data.positions.len())
        {
            return Err(MeshError::MissingVertex);
        }
        let half = data
            .positions
            .iter()
            .fold(Vec3::ZERO, |half, p| half.max(vec(*p).abs()));
        Ok(Mesh(Arc::new(Shape { data, half })))
    }
}

impl Mesh {
    /// # Errors
    ///
    /// When there are no triangles, a vertex isn't finite, or an index is out of range.
    pub fn new(positions: Vec<[f32; 3]>, triangles: Vec<[u32; 3]>) -> Result<Mesh, MeshError> {
        MeshData {
            positions,
            triangles,
        }
        .try_into()
    }

    /// Vertices, in meters from the entity's origin along its own axes.
    pub fn positions(&self) -> &[[f32; 3]] {
        &self.0.data.positions
    }

    /// Three indices into [`Mesh::positions`] for each triangle.
    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.0.data.triangles
    }

    /// Dimensions of the bounds, which are centered on the origin.
    pub fn size(&self) -> Vec3 {
        self.0.half * 2.0
    }

    /// Whether both are the same allocation, and so equal without looking at a vertex.
    pub fn shares_data_with(&self, other: &Mesh) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// Tells shapes apart without looking at a vertex: the same for copies that share their data,
    /// and different from every other mesh for as long as one of them lives.
    pub fn data_id(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }

    /// How many copies share this data, counting this one. A cache that holds the only copy can
    /// let go of it.
    pub fn copies(&self) -> usize {
        Arc::strong_count(&self.0)
    }

    /// The nearest triangle hit by `ray`, given in the mesh's own axes. Triangles are hit from
    /// either side: exported meshes are often open or wound inconsistently.
    pub(crate) fn intersect_ray(&self, ray: &Ray) -> Option<MeshHit> {
        let vertex = |i: u32| vec(self.0.data.positions[i as usize]);
        self.triangles()
            .iter()
            .filter_map(|t| hit(t.map(vertex), ray))
            .min_by(|a, b| a.distance.total_cmp(&b.distance))
    }
}

fn vec(p: [f32; 3]) -> Vec3 {
    Vec3::from(p.map(f64::from))
}

/// How far outside a triangle (as a share of its size) still counts, so a ray at the edge two
/// triangles share can't slip between them.
const EDGE: f64 = 1e-9;

/// Möller and Trumbore's ray and triangle test.
fn hit([a, b, c]: [Vec3; 3], ray: &Ray) -> Option<MeshHit> {
    let (ab, ac) = (b - a, c - a);
    let normal = ab.cross(ac).try_normalize()?;
    let p = ray.dir.cross(ac);
    let det = ab.dot(p);
    if det == 0.0 {
        return None;
    }
    let from = ray.origin - a;
    let u = from.dot(p) / det;
    let q = from.cross(ab);
    let v = ray.dir.dot(q) / det;
    let distance = ac.dot(q) / det;
    let inside = u >= -EDGE && v >= -EDGE && u + v <= 1.0 + EDGE;
    (inside && distance >= 0.0 && distance.is_finite()).then(|| MeshHit {
        distance,
        normal: if normal.dot(ray.dir) > 0.0 {
            -normal
        } else {
            normal
        },
    })
}

impl PartialEq for Mesh {
    fn eq(&self, other: &Mesh) -> bool {
        self.shares_data_with(other) || self.0.data == other.0.data
    }
}

/// Every coordinate is finite, so a mesh always equals itself.
impl Eq for Mesh {}

impl Hash for Mesh {
    fn hash<H: Hasher>(&self, state: &mut H) {
        for c in self.positions().iter().flatten() {
            // 0 and -0 are equal, so they have to hash the same. Adding 0 makes both 0.
            (c + 0.0).to_bits().hash(state);
        }
        self.triangles().hash(state);
    }
}

impl Serialize for Mesh {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.data.serialize(serializer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An L in plan, 3 m high: 4 m along X and 4 m along Y, 1 m thick, meeting at the corner
    /// (-2, -2). Only its two inner walls and two outer walls, as open sheets.
    fn l_wall() -> Mesh {
        let corners = [
            [-2.0, -2.0],
            [2.0, -2.0],
            [2.0, -1.0],
            [-1.0, -1.0],
            [-1.0, 2.0],
            [-2.0, 2.0],
        ];
        let positions = corners
            .iter()
            .flat_map(|[x, y]| [[*x, *y, -1.5], [*x, *y, 1.5]])
            .collect();
        let triangles = (0..6u32)
            .flat_map(|i| {
                let (a, b) = (i * 2, (i + 1) % 6 * 2);
                [[a, b, b + 1], [a, b + 1, a + 1]]
            })
            .collect();
        Mesh::new(positions, triangles).unwrap()
    }

    #[test]
    fn equal_meshes_hash_the_same() {
        let sheet = |z: f32| {
            let positions = vec![[0.0, 0.0, z], [1.0, 0.0, z], [0.0, 1.0, z]];
            Mesh::new(positions, vec![[0, 1, 2]]).unwrap()
        };
        let known: std::collections::HashSet<Mesh> = [sheet(0.0), sheet(1.0)].into();
        assert_eq!(sheet(0.0), sheet(-0.0));
        assert!(known.contains(&sheet(-0.0)));
        assert!(!known.contains(&sheet(2.0)));
    }

    #[test]
    fn a_ray_passes_through_the_empty_corner_of_an_l() {
        let wall = l_wall();
        assert_eq!(wall.size(), Vec3::new(4.0, 4.0, 3.0));
        // Down through the notch: inside the bounds, and no wall there.
        let down = |x, y| Ray::new(Vec3::new(x, y, 10.0), -Vec3::Z);
        assert_eq!(wall.intersect_ray(&down(1.0, 1.0)), None);
        // Along X across the notch: the inner face of the far leg, not the bounds' face.
        let hit = wall
            .intersect_ray(&Ray::new(Vec3::new(10.0, 1.0, 0.0), -Vec3::X))
            .unwrap();
        assert_eq!((hit.distance, hit.normal), (11.0, Vec3::X));
        // From inside the wall, the same sheet from its other side.
        let hit = wall
            .intersect_ray(&Ray::new(Vec3::new(-1.5, 1.0, 0.0), Vec3::X))
            .unwrap();
        assert_eq!((hit.distance, hit.normal), (0.5, -Vec3::X));
    }

    #[test]
    fn rays_do_not_slip_between_triangles_or_hit_slivers() {
        let quad = Mesh::new(
            vec![
                [-1.0, -1.0, 0.0],
                [1.0, -1.0, 0.0],
                [1.0, 1.0, 0.0],
                [-1.0, 1.0, 0.0],
            ],
            vec![[0, 1, 2], [0, 2, 3]],
        )
        .unwrap();
        for i in 0..1000 {
            let s = f64::from(i) / 1000.0 * 1.8 - 0.9;
            let ray = Ray::new(
                Vec3::new(0.3, -0.2, 5.0),
                Vec3::new(s, s, 0.0) - Vec3::new(0.3, -0.2, 5.0),
            );
            assert!(quad.intersect_ray(&ray).is_some(), "slipped through at {s}");
        }
        let sliver = Mesh::new(
            vec![[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
            vec![[0, 1, 2]],
        );
        let down = Ray::new(Vec3::new(1.0, 0.0, 5.0), -Vec3::Z);
        assert_eq!(sliver.unwrap().intersect_ray(&down), None);
    }

    #[test]
    fn refuses_what_is_not_a_mesh() {
        let corner = vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        assert_eq!(Mesh::new(corner.clone(), vec![]), Err(MeshError::Empty));
        assert_eq!(
            Mesh::new(corner.clone(), vec![[0, 1, 3]]),
            Err(MeshError::MissingVertex)
        );
        let mut bad = corner;
        bad[1][2] = f32::NAN;
        assert_eq!(Mesh::new(bad, vec![[0, 1, 2]]), Err(MeshError::NonFinite));
        // Files and JavaScript go through the same check.
        let read = |json: &str| serde_json::from_str::<Mesh>(json);
        assert!(read(r#"{"positions":[[0,0,0]],"triangles":[[0,0,0]]}"#).is_ok());
        assert!(read(r#"{"positions":[[0,0,0]],"triangles":[[0,0,1]]}"#).is_err());
        assert!(read(r#"{"positions":[[1e99,0,0]],"triangles":[[0,0,0]]}"#).is_err());
    }

    #[test]
    fn copies_share_their_triangles() {
        let wall = l_wall();
        assert!(wall.clone().shares_data_with(&wall));
        assert_eq!(l_wall(), wall);
        assert!(!l_wall().shares_data_with(&wall));
        assert_eq!(wall.clone().data_id(), wall.data_id());
        assert_ne!(l_wall().data_id(), wall.data_id());
        assert_eq!(wall.copies(), 1);
        let copy = wall.clone();
        assert_eq!((wall.copies(), copy.copies()), (2, 2));
    }
}
