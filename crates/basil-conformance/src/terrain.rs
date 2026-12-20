//! Terrain (TER) conformance: the site's ground is an exact, continuous surface that picking
//! lands on, and validated scene data.

use crate::fail;
use crate::strategies::check;
use basil_core::{CameraCommand, CameraModel, Command, Engine, Event, Terrain};
use glam::DVec3;
use proptest::prelude::*;

/// Terrains of 2..12 × 2..12 nodes, 0.5..10 m apart, heights within ±20 m, at offsets up to
/// survey scale.
pub fn terrains() -> impl Strategy<Value = Terrain> {
    (
        2u32..12,
        2u32..12,
        0.5..10.0f64,
        prop_oneof![Just(0.0), -5.0e6..5.0e6f64],
        prop_oneof![Just(0.0), -5.0e6..5.0e6f64],
        proptest::collection::vec(-20.0..20.0f64, 144),
    )
        .prop_map(|(columns, rows, cell, ox, oy, h)| Terrain {
            landforms: Vec::new(),
            origin: [ox, oy],
            cell,
            columns,
            rows,
            heights: h[..(columns * rows) as usize].to_vec(),
        })
}

/// A point inside the terrain's extent, from fractions 0..1 of its width and depth.
fn inside(t: &Terrain, u: f64, v: f64) -> (f64, f64) {
    let [x0, y0, x1, y1] = t.extent();
    (x0 + (x1 - x0) * u, y0 + (y1 - y0) * v)
}

/// TER-001: the surface is exact at every node, continuous across every cell edge and
/// diagonal, and between a cell's corners (never above or below all of them).
pub fn ter_001<M: CameraModel + Clone>(_m: &M) {
    check(
        (terrains(), 0.0..1.0f64, 0.0..1.0f64),
        |(t, u, v)| -> Result<(), TestCaseError> {
            prop_assert!(t.is_valid());
            for r in 0..t.rows {
                for c in 0..t.columns {
                    let n = t.node(c, r);
                    prop_assert_eq!(t.height_at(n.x, n.y), Some(n.z), "node ({}, {})", c, r);
                }
            }
            let (x, y) = inside(&t, u, v);
            let h = t
                .height_at(x, y)
                .ok_or_else(|| fail("no height inside the extent"))?;
            // Between the corners of the cell holding it.
            let c = (((x - t.origin[0]) / t.cell).floor() as u32).min(t.columns - 2);
            let r = (((y - t.origin[1]) / t.cell).floor() as u32).min(t.rows - 2);
            let corners = [
                t.height(c, r),
                t.height(c + 1, r),
                t.height(c, r + 1),
                t.height(c + 1, r + 1),
            ];
            let lo = corners.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = corners.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            prop_assert!(h >= lo - 1e-9 && h <= hi + 1e-9, "{h} outside [{lo}, {hi}]");
            // Continuous: a step of a billionth of a cell changes it by at most the steepest
            // slope times that step (plus rounding at survey scale).
            let step = t.cell * 1e-9;
            let steep = corners
                .iter()
                .map(|a| corners.iter().map(|b| (a - b).abs()).fold(0.0, f64::max))
                .fold(0.0, f64::max)
                / t.cell;
            let slack = 1e-6;
            for (dx, dy) in [(step, 0.0), (0.0, step), (step, step), (-step, step)] {
                if let Some(h2) = t.height_at(x + dx, y + dy) {
                    prop_assert!(
                        (h2 - h).abs() <= steep * 2.0 * step + slack,
                        "jump of {} over {step}",
                        (h2 - h).abs()
                    );
                }
            }
            Ok(())
        },
    );
}

/// TER-002: picking a pixel over the terrain lands on its surface: never under or above it,
/// and never farther than the surface point the pixel was aimed at (a nearer hill may hide
/// it).
pub fn ter_002<M: CameraModel + Clone>(m: &M) {
    check(
        (
            terrains(),
            0.05..0.95f64,
            0.05..0.95f64,
            (-1.0..1.0f64, -1.0..1.0f64, 0.3..1.0f64),
        ),
        |(t, u, v, (dx, dy, dz))| -> Result<(), TestCaseError> {
            let (x, y) = inside(&t, u, v);
            let target = DVec3::new(x, y, t.height_at(x, y).unwrap_or(0.0));
            let size = t.extent()[2] - t.extent()[0] + t.extent()[3] - t.extent()[1];
            let eye = target + DVec3::new(dx, dy, dz).normalize() * (size + 30.0);
            let mut e = Engine::with_model(m.clone());
            for c in [
                Command::SetViewport {
                    width: 800.0,
                    height: 600.0,
                },
                Command::SetTerrain {
                    terrain: Some(t.clone()),
                },
                Command::Camera {
                    command: CameraCommand::LookAt { eye, target },
                },
            ] {
                e.dispatch(&c).map_err(|x| fail(x.to_string()))?;
            }
            let o = e.observe();
            let Some((px, py)) = o.project_to_screen(target, &e.viewport()) else {
                return Ok(());
            };
            let hit = e
                .pick_geometry(px, py)
                .ok_or_else(|| fail("the pixel aimed at the terrain picks nothing"))?;
            let scale = 1.0 + hit.length() * 1e-12 + size * 1e-9;
            let ground = t
                .height_at(hit.x, hit.y)
                .ok_or_else(|| fail("picked outside the terrain"))?;
            prop_assert!(
                (hit.z - ground).abs() <= 1e-6 * scale,
                "pick {hit:?} is {} off the surface",
                hit.z - ground
            );
            prop_assert!(
                (hit - o.eye).length() <= (target - o.eye).length() * (1.0 + 1e-9) + 1e-6,
                "picked beyond the point aimed at"
            );
            Ok(())
        },
    );
}

/// TER-003: the terrain is scene data: an invalid one is refused and changes nothing; setting
/// one reports it once (setting it again reports nothing); it survives serialization exactly;
/// and clearing the scene clears it.
pub fn ter_003<M: CameraModel + Clone>(m: &M) {
    check(terrains(), |t| -> Result<(), TestCaseError> {
        let mut e = Engine::with_model(m.clone());
        let mut bad = t.clone();
        bad.heights.pop();
        let refused = e
            .dispatch(&Command::SetTerrain { terrain: Some(bad) })
            .is_err();
        prop_assert!(refused, "an invalid terrain was accepted");
        prop_assert!(e.scene().terrain().is_none());
        let set = Command::SetTerrain {
            terrain: Some(t.clone()),
        };
        let events = e.dispatch(&set).map_err(|x| fail(x.to_string()))?;
        prop_assert_eq!(events, vec![Event::TerrainChanged { present: true }]);
        prop_assert_eq!(e.scene().terrain(), Some(&t));
        prop_assert!(
            e.dispatch(&set)
                .map_err(|x| fail(x.to_string()))?
                .is_empty()
        );
        let json = serde_json::to_string(&set).map_err(|x| fail(x.to_string()))?;
        let back: Command = serde_json::from_str(&json).map_err(|x| fail(x.to_string()))?;
        prop_assert_eq!(back, set);
        let scene = serde_json::to_string(e.scene()).map_err(|x| fail(x.to_string()))?;
        let scene: basil_core::Scene =
            serde_json::from_str(&scene).map_err(|x| fail(x.to_string()))?;
        prop_assert_eq!(scene.terrain(), Some(&t));
        let cleared = e
            .dispatch(&Command::ClearScene)
            .map_err(|x| fail(x.to_string()))?;
        let gone = Event::TerrainChanged { present: false };
        prop_assert!(cleared.contains(&gone), "clearing reported {cleared:?}");
        prop_assert!(e.scene().terrain().is_none());
        Ok(())
    });
}
