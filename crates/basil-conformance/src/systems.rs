//! Building system (SYS) conformance: random adds, recolors and replacements, some invalid.

use crate::fail;
use crate::strategies::check;
use basil_core::{CameraModel, Command, Engine, Entity, System};
use glam::DVec3;
use proptest::prelude::*;

fn name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("HVAC"),
        Just("hvac"),
        Just("Fire protection"),
        Just("FIRE PROTECTION"),
        Just("Data"),
        Just("Structural"),
        Just(" Padded "),
        Just(""),
        Just("   "),
    ]
    .prop_map(str::to_string)
}

fn color() -> impl Strategy<Value = [f32; 3]> {
    let c =
        prop_oneof![8 => 0.0f32..=1.0, 1 => Just(1.5f32), 1 => Just(-0.2f32), 1 => Just(f32::NAN)];
    (c.clone(), c.clone(), c).prop_map(|(r, g, b)| [r, g, b])
}

fn systems() -> impl Strategy<Value = Vec<System>> {
    proptest::collection::vec((name(), color()).prop_map(|(n, c)| System::new(n, c)), 0..4)
}

/// SYS-001: the systems list always has valid, uniquely named systems. Adding with a known name
/// (ignoring case) recolors it and keeps its spelling and place; new names are appended in
/// order; invalid input is rejected and changes nothing; elements are never touched.
pub fn sys_001<M: CameraModel + Clone>(m: &M) {
    let ops = proptest::collection::vec((any::<bool>(), systems()), 1..12);
    check(ops, |ops| {
        let mut e = Engine::with_model(m.clone());
        e.dispatch(&Command::UpsertEntities {
            entities: vec![Entity::boxed(1, "e", DVec3::ZERO, DVec3::ONE, [0.5; 3])],
        })
        .map_err(|x| fail(x.to_string()))?;
        let entities = e.scene().entities().to_vec();
        let conventional = System::conventional();
        prop_assert_eq!(e.scene().systems(), conventional.as_slice());
        for (replace, input) in ops {
            let before = e.scene().systems().to_vec();
            let command = if replace {
                Command::SetSystems {
                    systems: input.clone(),
                }
            } else {
                Command::UpsertSystems {
                    systems: input.clone(),
                }
            };
            let result = e.dispatch(&command);
            let after = e.scene().systems().to_vec();
            prop_assert!(basil_core::scene::systems_are_valid(&after));
            prop_assert_eq!(
                e.scene().entities(),
                entities.as_slice(),
                "elements untouched"
            );
            let valid = basil_core::scene::systems_are_valid(&input);
            prop_assert_eq!(
                result.is_ok(),
                valid,
                "accepted exactly when valid: {:?}",
                input
            );
            if result.is_err() {
                prop_assert_eq!(&after, &before, "a rejected edit changes nothing");
                continue;
            }
            if replace {
                prop_assert_eq!(&after, &input);
                continue;
            }
            let key = |s: &str| s.to_lowercase();
            // Existing systems: same spelling and place; recolored if named in the input.
            for (i, old) in before.iter().enumerate() {
                let given = input.iter().find(|s| key(&s.name) == key(&old.name));
                prop_assert_eq!(&after[i].name, &old.name);
                prop_assert_eq!(after[i].color, given.map_or(old.color, |s| s.color));
            }
            // New names appended, in input order.
            let added: Vec<&System> = input
                .iter()
                .filter(|s| !before.iter().any(|b| key(&b.name) == key(&s.name)))
                .collect();
            prop_assert_eq!(after.len(), before.len() + added.len());
            for (s, a) in after[before.len()..].iter().zip(added) {
                prop_assert_eq!(s, a);
            }
        }
        Ok(())
    });
}
