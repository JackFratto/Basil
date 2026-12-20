//! Physical contact is independent of scene order, camera, and schedule.

use crate::fail;
use crate::strategies::{SURVEY_OFFSET, check};
use basil_core::{Attachment, CameraModel, Command, Engine, Entity, Route, RouteEnd, RouteSide};
use glam::{DQuat, DVec3};
use proptest::prelude::*;

/// CON-001: compare to known gaps in a rotated assembly, near and far from the origin.
pub fn con_001<M: CameraModel + Clone>(model: &M) {
    let cases = (
        -std::f64::consts::PI..std::f64::consts::PI,
        0u32..10_001,
        proptest::array::uniform4((0u32..20_001, any::<bool>(), any::<bool>())),
    );
    check(cases, |(yaw, limit, ends)| {
        let metres = f64::from(limit) * 1e-6;
        let rotation = DQuat::from_rotation_z(yaw);
        for offset in [DVec3::ZERO, DVec3::splat(SURVEY_OFFSET)] {
            let mut engine = Engine::with_model(model.clone());
            let mut entities = Vec::new();
            let mut expected = Vec::new();
            let mut removed = Vec::new();
            for (id, pair) in (1..).zip(ends.as_chunks::<2>().0) {
                let mut run = Entity::boxed(id, "run", offset, DVec3::ONE, [0.5; 3]);
                run.rotation = rotation;
                let mut contact = |side, (gap, attached, missing): (u32, bool, bool)| {
                    let point = if side == RouteSide::Start {
                        DVec3::X
                    } else {
                        -DVec3::X
                    };
                    let target = id * 2 + 1 + u32::from(side == RouteSide::End);
                    let at = DVec3::Y * 0.25;
                    let distance = f64::from(gap) * 1e-6;
                    let origin =
                        offset + rotation * (point + distance * DVec3::Y) - rotation.inverse() * at;
                    let mut part = Entity::boxed(target, "component", origin, DVec3::ONE, [0.5; 3]);
                    part.rotation = rotation.inverse();
                    if missing {
                        removed.push(part.id);
                    }
                    if attached && (missing || gap > limit) {
                        expected.push((run.id, side, part.id, (!missing).then_some(distance)));
                    }
                    let attach = attached.then_some(Attachment {
                        entity: part.id,
                        at,
                    });
                    entities.push(part);
                    RouteEnd { point, attach }
                };
                run.route = Some(Box::new(Route {
                    start: contact(RouteSide::Start, pair[0]),
                    bends: vec![],
                    end: contact(RouteSide::End, pair[1]),
                }));
                entities.push(run);
            }
            entities.reverse();
            for command in [
                Command::UpsertEntities { entities },
                Command::SetConnectionTolerance { metres },
                Command::RemoveEntities { ids: removed },
            ] {
                engine.dispatch(&command).map_err(|e| fail(e.to_string()))?;
            }
            let before = engine.scene().clone();
            let reports = engine.scene().broken_connections();
            prop_assert_eq!(engine.scene(), &before);
            prop_assert_eq!(reports.len(), expected.len());
            for (report, (run, side, component, gap)) in reports.iter().zip(expected) {
                prop_assert_eq!(
                    (report.run, report.side, report.component),
                    (run, side, component)
                );
                prop_assert_eq!(report.gap.is_none(), gap.is_none());
                if let (Some(actual), Some(want)) = (report.gap, gap) {
                    prop_assert!((actual - want).abs() < 1e-8);
                }
            }
        }
        Ok(())
    });
}
