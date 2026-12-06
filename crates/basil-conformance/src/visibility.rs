//! Visibility (VIS) conformance: hidden entities are view state only.

use crate::engine::entities;
use crate::fail;
use crate::strategies::check;
use basil_core::{CameraCommand, CameraModel, Command, Engine, Entity, EntityId};
use glam::DVec3;
use proptest::prelude::*;
use std::collections::BTreeSet;

fn engine<M: CameraModel + Clone>(m: &M, ents: Vec<Entity>) -> Result<Engine<M>, TestCaseError> {
    let mut e = Engine::with_model(m.clone());
    for c in [
        Command::SetViewport {
            width: 800.0,
            height: 600.0,
        },
        Command::Camera {
            command: CameraCommand::LookAt {
                eye: DVec3::new(900.0, -1100.0, 800.0),
                target: DVec3::ZERO,
            },
        },
        Command::UpsertEntities { entities: ents },
    ] {
        e.dispatch(&c).map_err(|x| fail(x.to_string()))?;
    }
    Ok(e)
}

/// VIS-001: hiding entities changes no scene data, and for picking and framing they behave
/// exactly as if they weren't there; showing them again restores everything.
pub fn vis_001<M: CameraModel + Clone>(m: &M) {
    let hide = proptest::collection::vec(any::<bool>(), 20);
    check((entities(), hide), |(ents, hide)| {
        let hidden: Vec<EntityId> = ents
            .iter()
            .zip(&hide)
            .filter(|(_, h)| **h)
            .map(|(e, _)| e.id)
            .collect();
        let mut a = engine(m, ents.clone())?;
        let scene = a.scene().clone();
        a.dispatch(&Command::SetHidden {
            ids: hidden.clone(),
            hidden: true,
        })
        .map_err(|x| fail(x.to_string()))?;
        prop_assert_eq!(a.scene(), &scene, "hiding changes no scene data");
        prop_assert_eq!(a.hidden(), &hidden.iter().copied().collect::<BTreeSet<_>>());

        // The same scene without the hidden entities.
        let shown: Vec<Entity> = ents
            .iter()
            .filter(|e| !hidden.contains(&e.id))
            .cloned()
            .collect();
        let mut b = engine(m, shown)?;
        for y in (0..600).step_by(40) {
            for x in (0..800).step_by(40) {
                let (x, y) = (x as f64 + 3.0, y as f64 + 7.0);
                for ghosts in [false, true] {
                    prop_assert_eq!(
                        a.pick_entity(x, y, ghosts),
                        b.pick_entity(x, y, ghosts),
                        "pick at ({}, {})",
                        x,
                        y
                    );
                }
                prop_assert_eq!(a.pick(x, y), b.pick(x, y));
            }
        }
        for e in [&mut a, &mut b] {
            e.dispatch(&Command::FrameAll)
                .map_err(|x| fail(x.to_string()))?;
        }
        prop_assert_eq!(
            a.observe(),
            b.observe(),
            "frame all ignores hidden entities"
        );

        a.dispatch(&Command::ShowAll)
            .map_err(|x| fail(x.to_string()))?;
        prop_assert!(a.hidden().is_empty());
        prop_assert_eq!(a.scene(), &scene);
        // Hiding nothing new emits nothing (ENG-001).
        let events = a
            .dispatch(&Command::ShowAll)
            .map_err(|x| fail(x.to_string()))?;
        prop_assert!(events.is_empty());
        Ok(())
    });
}
