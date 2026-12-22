//! MSH invariants: triangle meshes are placed, edited and picked as exactly as boxes.

use crate::engine::rotation;
use crate::strategies::{SURVEY_OFFSET, check, vec3};
use basil_core::{
    CameraModel, Command, Engine, Entity, EntityId, EntityPose, Geometry, Mesh, Pose, Ray, Scene,
};
use glam::DVec3;
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

type R = Result<(), TestCaseError>;

fn fail(e: impl std::fmt::Display) -> TestCaseError {
    TestCaseError::fail(e.to_string())
}

/// Any triangles at all: open, folded, crossing and degenerate, as exported models have them.
pub(crate) fn mesh() -> impl Strategy<Value = Mesh> {
    (
        proptest::collection::vec([-20f32..20.0, -20f32..20.0, -20f32..20.0], 3..24),
        proptest::collection::vec(any::<[prop::sample::Index; 3]>(), 1..24),
    )
        .prop_filter_map("a valid mesh", |(positions, triangles)| {
            let n = positions.len();
            let triangles = triangles
                .iter()
                .map(|t| t.map(|i| i.index(n) as u32))
                .collect();
            Mesh::new(positions, triangles).ok()
        })
}

/// A mesh entity at any orientation, near the origin or out at survey coordinates.
pub fn mesh_entity(id: u32) -> impl Strategy<Value = Entity> {
    let far = prop_oneof![Just(DVec3::ZERO), vec3(SURVEY_OFFSET)];
    (mesh(), far, vec3(200.0), rotation()).prop_map(move |(mesh, far, near, rotation)| Entity {
        rotation,
        geometry: Geometry::Mesh(mesh),
        ..Entity::boxed(id, "mesh", far + near, DVec3::ONE, [0.6; 3])
    })
}

fn triangles(e: &Entity) -> Result<&Mesh, TestCaseError> {
    match &e.geometry {
        Geometry::Mesh(mesh) => Ok(mesh),
        Geometry::Box { .. } => Err(fail("the mesh became a box")),
    }
}

fn world(e: &Entity, vertex: [f32; 3]) -> DVec3 {
    e.origin + e.rotation * DVec3::from(vertex.map(f64::from))
}

/// Rounding at the entity's coordinates.
fn tolerance(e: &Entity) -> f64 {
    1e-9 + (e.origin.abs().max_element() + e.size().length()) * 1e-14
}

/// MSH-001: a mesh's bounds contain every vertex, at any pose and survey offset, and are no
/// larger than the vertex farthest out along each of its axes needs.
pub fn msh_001<M: CameraModel + Clone>(_m: &M) {
    check(mesh_entity(1), |e| -> R {
        let (b, t) = (e.world_bounds(), DVec3::splat(tolerance(&e)));
        let mesh = triangles(&e)?;
        let mut farthest = DVec3::ZERO;
        for v in mesh.positions() {
            let p = world(&e, *v);
            prop_assert!(
                p.cmpge(b.min - t).all() && p.cmple(b.max + t).all(),
                "vertex {p:?} outside {b:?}"
            );
            farthest = farthest.max(DVec3::from(v.map(f64::from)).abs());
        }
        prop_assert_eq!(e.size(), farthest * 2.0);
        prop_assert_eq!(e.pose().size, e.size());
        Ok(())
    });
}

/// MSH-002: moving and turning a mesh keeps its triangles, every command that would resize it is
/// refused and changes nothing (nor any other element in the command), and it survives
/// serialization exactly.
pub fn msh_002<M: CameraModel + Clone>(m: &M) {
    check(
        (mesh_entity(1), vec3(500.0), rotation(), vec3(1.0)),
        |(entity, origin, turn, grow)| -> R {
            prop_assume!(grow.abs().max_element() > 1e-3);
            let original = triangles(&entity)?.clone();
            let id = entity.id;
            let other = Entity::boxed(2, "box", DVec3::ZERO, DVec3::ONE, [0.5; 3]);
            let mut e = Engine::with_model(m.clone());
            e.dispatch(&Command::UpsertEntities {
                entities: vec![entity.clone(), other.clone()],
            })
            .map_err(fail)?;
            let pose = Pose {
                origin,
                rotation: turn,
                size: entity.size(),
            };
            for command in [
                Command::MoveEntities {
                    ids: vec![id],
                    delta: origin,
                },
                Command::RotateEntities {
                    ids: vec![id],
                    axis: DVec3::new(1.0, 2.0, 3.0),
                    angle: 0.7,
                    pivot: origin,
                },
                Command::SetPose { id, pose },
                Command::SetPoses {
                    poses: vec![EntityPose { id, pose }],
                },
            ] {
                e.dispatch(&command).map_err(fail)?;
                let now = e.scene().get(id).ok_or_else(|| fail("the mesh is gone"))?;
                prop_assert!(
                    triangles(now)?.shares_data_with(&original),
                    "{command:?} changed the triangles"
                );
            }
            let now = e.scene().get(id).ok_or_else(|| fail("the mesh is gone"))?;
            prop_assert_eq!(now.origin, origin);

            let before = e.scene().clone();
            let resized = Pose {
                size: entity.size() + grow.abs(),
                ..pose
            };
            let moved = EntityPose {
                id: other.id,
                pose: Pose {
                    origin: DVec3::X,
                    ..other.pose()
                },
            };
            for command in [
                Command::SetPose { id, pose: resized },
                Command::SetPoses {
                    poses: vec![moved, EntityPose { id, pose: resized }],
                },
                Command::ScaleEntities {
                    ids: vec![other.id, id],
                    factors: DVec3::ONE + grow.abs(),
                },
            ] {
                prop_assert!(e.dispatch(&command).is_err(), "resized by {command:?}");
                prop_assert!(*e.scene() == before, "a refused edit changed the scene");
            }

            let json = serde_json::to_string(e.scene()).map_err(fail)?;
            let back: Scene = serde_json::from_str(&json).map_err(fail)?;
            prop_assert!(back == *e.scene(), "serialization changed the mesh");
            Ok(())
        },
    );
}

/// The ray passes too close to an edge, or too nearly edge-on, to say whether it hits.
struct Grazes;

/// Whether a ray crosses a triangle, worked out from the volumes the ray spans with each edge
/// (not how the core does it), and how far along.
fn crosses([a, b, c]: [DVec3; 3], ray: &Ray) -> Result<Option<f64>, Grazes> {
    let [a, b, c] = [a - ray.origin, b - ray.origin, c - ray.origin];
    let normal = (b - a).cross(c - a);
    let facing = normal.dot(ray.dir);
    let volumes = [a.cross(b), b.cross(c), c.cross(a)].map(|n| n.dot(ray.dir));
    let unsure = 1e-3 * (1.0 + normal.length());
    if facing.abs() < unsure || volumes.iter().any(|v| v.abs() < unsure) {
        return Err(Grazes);
    }
    let inside = volumes.iter().all(|v| *v > 0.0) || volumes.iter().all(|v| *v < 0.0);
    let distance = normal.dot(a) / facing;
    Ok((inside && distance >= 0.0).then_some(distance))
}

/// MSH-003: a ray hits a mesh exactly where its nearest triangle is, from either side, and
/// misses it where its bounds are empty.
pub fn msh_003<M: CameraModel + Clone>(_m: &M) {
    let aim = (any::<prop::sample::Index>(), 0.1..0.8f64, 0.1..0.8f64);
    check(
        (mesh_entity(1), aim, vec3(30.0), vec3(1.0)),
        |(e, (pick, u, v), off, dir)| -> R {
            prop_assume!(dir.length() > 1e-2);
            let mesh = triangles(&e)?;
            let corners = |t: &[u32; 3]| t.map(|i| world(&e, mesh.positions()[i as usize]));
            // Half aimed at a point on a triangle, half anywhere around the mesh.
            let target = if u + v < 1.0 {
                let [a, b, c] = corners(&mesh.triangles()[pick.index(mesh.triangles().len())]);
                a + (b - a) * u + (c - a) * v
            } else {
                e.origin + off
            };
            let dir = dir.normalize();
            let ray = Ray::new(target - dir * 100.0, dir);
            let mut expected: Option<f64> = None;
            for t in mesh.triangles() {
                let [a, b, c] = corners(t);
                if (b - a).cross(c - a).length() < 1e-6 {
                    continue; // No area: nothing to hit.
                }
                let Ok(hit) = crosses([a, b, c], &ray) else {
                    return Err(TestCaseError::reject("grazes a triangle"));
                };
                if let Some(d) = hit {
                    expected = Some(expected.map_or(d, |e| e.min(d)));
                }
            }
            let mut scene = Scene::new();
            scene.upsert(e.clone());
            match (scene.raycast_any(&ray), expected) {
                (None, None) => {}
                (Some((id, d)), Some(want)) => {
                    prop_assert_eq!(id, EntityId(1));
                    prop_assert!((d - want).abs() < 1e-4, "hit at {d}, triangle at {want}");
                    let normal = e.mesh_normal(&ray).ok_or_else(|| fail("no normal"))?;
                    prop_assert!((normal.length() - 1.0).abs() < 1e-9);
                    prop_assert!(normal.dot(ray.dir) <= 0.0, "the normal faces away");
                }
                (got, want) => {
                    return Err(fail(format!("hit {got:?}, but the triangles say {want:?}")));
                }
            }
            Ok(())
        },
    );
}
