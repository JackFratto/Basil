//! # basil-conformance: the migration contract
//!
//! A Basil implementation (a refactor, a new camera model, a rewrite) is **valid if and only
//! if** it passes this crate's suites and replays every fixture in `conformance/fixtures/`.
//!
//! ```ignore
//! // In your crate's tests/conformance.rs:
//! basil_conformance::camera_conformance!(my_crate::MyCamera::default());
//! basil_conformance::engine_conformance!(my_crate::MyCamera::default());
//! ```
//!
//! Each macro expands to one `#[test]` per invariant in the [`registry`], named after its ID
//! (for example `cam_001_yaw_orbit_preserves_height`). The suites only use commands and
//! observations, never internal state, so they apply to any implementation.
//!
//! Property tests are deterministic by default (fixed seed). Set `BASIL_PROPTEST_RANDOM=1`
//! to explore new cases and `PROPTEST_CASES=N` to change the case count.

#[cfg(feature = "suite")]
pub mod camera;
#[cfg(feature = "suite")]
pub mod connections;
#[cfg(feature = "suite")]
pub mod engine;
pub mod fixtures;
#[cfg(feature = "suite")]
pub mod mesh;
pub mod registry;
#[cfg(feature = "suite")]
pub mod schedule;
#[cfg(feature = "suite")]
pub mod snap;
#[cfg(feature = "suite")]
pub mod strategies;
#[cfg(feature = "suite")]
pub mod systems;
#[cfg(feature = "suite")]
pub mod terrain;
#[cfg(feature = "suite")]
pub mod visibility;

#[cfg(feature = "suite")]
pub use proptest;
#[cfg(feature = "suite")]
pub use suite_support::*;

#[cfg(feature = "suite")]
mod suite_support {
    use glam::DVec3;
    use proptest::test_runner::TestCaseError;

    /// Positional tolerance for coordinates of magnitude `scale`: 1 nm absolute plus 10⁻¹² relative.
    /// That's ~0.5 nm for a 500 m project and ~10 µm at 10⁷ m survey offsets.
    pub fn tol(scale: f64) -> f64 {
        1e-9 + 1e-12 * scale
    }

    pub fn fail(msg: impl Into<String>) -> TestCaseError {
        TestCaseError::fail(msg.into())
    }

    pub fn close(got: DVec3, want: DVec3, tol: f64, what: &str) -> Result<(), TestCaseError> {
        let d = (got - want).abs().max_element();
        if d <= tol {
            Ok(())
        } else {
            Err(fail(format!(
                "{what}: got {got:?}, want {want:?} (|Δ|∞ = {d:e} > {tol:e})"
            )))
        }
    }

    pub fn close_f(got: f64, want: f64, tol: f64, what: &str) -> Result<(), TestCaseError> {
        let d = (got - want).abs();
        if d <= tol {
            Ok(())
        } else {
            Err(fail(format!(
                "{what}: got {got}, want {want} (|Δ| = {d:e} > {tol:e})"
            )))
        }
    }
}

/// Expand to one `#[test]` per camera invariant for the given `CameraModel` expression.
#[macro_export]
macro_rules! camera_conformance {
    ($model:expr) => {
        #[test]
        fn cam_001_yaw_orbit_preserves_height() {
            $crate::camera::cam_001(&$model)
        }
        #[test]
        fn cam_002_orbit_preserves_pivot_distance() {
            $crate::camera::cam_002(&$model)
        }
        #[test]
        fn cam_003_orbit_never_moves_pivot() {
            $crate::camera::cam_003(&$model)
        }
        #[test]
        fn cam_004_orbit_keeps_pivot_screen_position() {
            $crate::camera::cam_004(&$model)
        }
        #[test]
        fn cam_005_no_roll() {
            $crate::camera::cam_005(&$model)
        }
        #[test]
        fn cam_006_pitch_limited_never_flips() {
            $crate::camera::cam_006(&$model)
        }
        #[test]
        fn cam_007_orbit_reversible() {
            $crate::camera::cam_007(&$model)
        }
        #[test]
        fn cam_008_pan_translates_in_view_plane() {
            $crate::camera::cam_008(&$model)
        }
        #[test]
        fn cam_009_pan_is_screen_accurate() {
            $crate::camera::cam_009(&$model)
        }
        #[test]
        fn cam_010_dolly_scales_distance() {
            $crate::camera::cam_010(&$model)
        }
        #[test]
        fn cam_011_translate_exact() {
            $crate::camera::cam_011(&$model)
        }
        #[test]
        fn cam_012_set_pivot_never_moves_camera() {
            $crate::camera::cam_012(&$model)
        }
        #[test]
        fn cam_013_frame_fits_bounds() {
            $crate::camera::cam_013(&$model)
        }
        #[test]
        fn cam_014_invalid_input_rejected() {
            $crate::camera::cam_014(&$model)
        }
        #[test]
        fn cam_015_deterministic() {
            $crate::camera::cam_015(&$model)
        }
        #[test]
        fn cam_016_frame_rate_independent() {
            $crate::camera::cam_016(&$model)
        }
        #[test]
        fn cam_017_survey_scale_precision() {
            $crate::camera::cam_017(&$model)
        }
        #[test]
        fn cam_018_serialization_round_trip() {
            $crate::camera::cam_018(&$model)
        }
        #[test]
        fn cam_019_turn_in_place() {
            $crate::camera::cam_019(&$model)
        }
        #[test]
        fn prj_001_rigid_view_and_depth_range() {
            $crate::camera::prj_001(&$model)
        }
    };
}

/// Expand to one `#[test]` per engine/4D/input invariant for the given `CameraModel` expression.
#[macro_export]
macro_rules! engine_conformance {
    ($model:expr) => {
        #[test]
        fn time_001_visibility_follows_lifespan() {
            $crate::engine::time_001(&$model)
        }
        #[test]
        fn time_002_time_is_pure() {
            $crate::engine::time_002(&$model)
        }
        #[test]
        fn eng_001_noop_emits_nothing() {
            $crate::engine::eng_001(&$model)
        }
        #[test]
        fn inp_001_zero_input_is_noop() {
            $crate::engine::inp_001(&$model)
        }
        #[test]
        fn inp_002_orbit_turns_about_the_point_pressed() {
            $crate::engine::inp_002(&$model)
        }
        #[test]
        fn inp_003_look_drag_turns_in_place() {
            $crate::engine::inp_003(&$model)
        }
        #[test]
        fn prj_002_parallel_views_keep_lengths_and_the_pivot() {
            $crate::engine::prj_002(&$model)
        }
        #[test]
        fn ent_001_move_is_exact() {
            $crate::engine::ent_001(&$model)
        }
        #[test]
        fn ent_002_rotate_is_rigid_and_reversible() {
            $crate::engine::ent_002(&$model)
        }
        #[test]
        fn ent_003_scale_changes_only_size() {
            $crate::engine::ent_003(&$model)
        }
        #[test]
        fn ent_004_set_pose_is_exact() {
            $crate::engine::ent_004(&$model)
        }
        #[test]
        fn ent_005_picking_uses_oriented_boxes() {
            $crate::engine::ent_005(&$model)
        }
        #[test]
        fn ent_006_bounds_contain_rotated_boxes_tightly() {
            $crate::engine::ent_006(&$model)
        }
        #[test]
        fn eng_002_moves_report_entities_moved() {
            $crate::engine::eng_002(&$model)
        }
        #[test]
        fn sch_001_links_drive_dates() {
            $crate::schedule::sch_001(&$model)
        }
        #[test]
        fn sch_002_links_never_form_a_cycle() {
            $crate::schedule::sch_002(&$model)
        }
        #[test]
        fn sch_003_rescheduling_is_minimal() {
            $crate::schedule::sch_003(&$model)
        }
        #[test]
        fn sch_004_installation_order_follows_links() {
            $crate::schedule::sch_004(&$model)
        }
        #[test]
        fn sch_005_removal_removes_links() {
            $crate::schedule::sch_005(&$model)
        }
        #[test]
        fn grp_001_groups_form_a_forest() {
            $crate::schedule::grp_001(&$model)
        }
        #[test]
        fn snp_001_snaps_meet_their_target() {
            $crate::snap::snp_001(&$model)
        }
        #[test]
        fn snp_002_otherwise_moves_round_to_the_grid() {
            $crate::snap::snp_002(&$model)
        }
        #[test]
        fn scl_001_scaling_moves_one_face() {
            $crate::snap::scl_001(&$model)
        }
        #[test]
        fn msh_001_bounds_contain_every_vertex() {
            $crate::mesh::msh_001(&$model)
        }
        #[test]
        fn msh_002_editing_keeps_the_triangles() {
            $crate::mesh::msh_002(&$model)
        }
        #[test]
        fn msh_003_picking_hits_triangles() {
            $crate::mesh::msh_003(&$model)
        }
        #[test]
        fn con_001_only_broken_intended_contacts() {
            $crate::connections::con_001(&$model)
        }
        #[test]
        fn sys_001_systems_are_unique_and_valid() {
            $crate::systems::sys_001(&$model)
        }
        #[test]
        fn vis_001_hidden_entities_are_view_state() {
            $crate::visibility::vis_001(&$model)
        }
        #[test]
        fn ter_001_terrain_surface_is_exact_and_continuous() {
            $crate::terrain::ter_001(&$model)
        }
        #[test]
        fn ter_002_picks_land_on_the_terrain_surface() {
            $crate::terrain::ter_002(&$model)
        }
        #[test]
        fn ter_003_terrain_is_validated_scene_data() {
            $crate::terrain::ter_003(&$model)
        }
    };
}
