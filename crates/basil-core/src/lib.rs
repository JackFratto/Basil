//! # basil-core
//!
//! The pure, deterministic heart of the Basil VDC engine. No GPU, no web, no I/O.
//!
//! Design rules (see the repository README for the full rationale):
//! - **Commands in, observations out.** Every mutation is a serializable [`engine::Command`];
//!   the engine is a deterministic reducer over those commands.
//! - **The contract is observables.** Tests and bindings inspect [`camera::CameraObservation`],
//!   never internal state, so implementations can change freely.
//! - **f64 world.** All world-space math is `f64` ([`coords::Vec3`]). Renderers receive
//!   camera-relative `f32` data, so survey-scale coordinates never jitter.
//! - **Z-up, right-handed, meters** ([`coords`]).
//! - **Time is a dimension** ([`time`]). The scene is always evaluated *at* a timestamp.

pub mod camera;
pub mod coords;
pub mod engine;
pub mod geom;
pub mod hull;
pub mod import;
pub mod input;
pub mod manipulator;
pub mod mesh;
pub mod outline;
pub mod scene;
pub mod schedule;
pub mod shapes;
pub mod sketch;
pub mod snap;
pub mod terrain;
pub mod time;
pub mod voxels;

pub use camera::{
    CameraCommand, CameraError, CameraLimits, CameraModel, CameraObservation, MoveFrame,
    TurntableCamera, TurntableState, Viewport,
};
pub use coords::{Vec3, WORLD_UP};
pub use engine::{Command, Engine, EngineError, EntityPose, Event, Insets};
pub use geom::{Aabb, Ray};
pub use hull::{Hull, convex_hull};
pub use import::{ImportIssue, ImportReport, ImportedModel};
pub use input::{InputBindings, InputEvent, Modifiers, PointerButton};
pub use manipulator::{Edit, Handle, Manipulator, Tool};
pub use mesh::{Mesh, MeshData, MeshError};
pub use scene::{
    Appearance, Attachment, BrokenConnection, Entity, EntityId, EntityPatch, Geometry, Group,
    GroupId, GroupLink, Pose, Predecessor, ProjectInfo, Properties, PropertyValue, Route, RouteEnd,
    RouteSide, Scene, System, props,
};
pub use shapes::{ShapeMismatch, SharedShape, put_shapes, take_shapes};
pub use terrain::Terrain;
pub use time::{Lifespan, Timestamp};
pub use voxels::{ColumnEdit, Edge, Material, Outlines, Rim, Run, Voxels};
