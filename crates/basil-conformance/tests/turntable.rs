//! The reference `TurntableCamera` must pass the full contract.

use basil_core::TurntableCamera;

basil_conformance::camera_conformance!(TurntableCamera::default());
basil_conformance::engine_conformance!(TurntableCamera::default());
