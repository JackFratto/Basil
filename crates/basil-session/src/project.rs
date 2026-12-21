//! Versioned scene bytes (ADR 0011). The host owns file I/O.
use crate::Session;
use basil_core::{Command, Scene};
use serde::{Deserialize, Serialize};

const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Project<S> {
    version: u32,
    scene: S,
}

pub fn save(session: &Session) -> Result<Vec<u8>, serde_json::Error> {
    serde_json::to_vec(&Project {
        version: VERSION,
        scene: session.engine().scene(),
    })
}

/// Validate the version before decoding its payload. A failed open leaves the
/// caller's current session, including its history, intact.
pub fn load(bytes: &[u8]) -> Result<Session, String> {
    #[derive(Deserialize)]
    struct Header {
        version: u32,
    }
    let header: Header = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if header.version != VERSION {
        return Err(format!("Unsupported project version {}", header.version));
    }
    let Project { scene, .. }: Project<Scene> =
        serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let mut session = Session::new();
    for command in [
        Command::SetGroups {
            groups: scene.groups().to_vec(),
        },
        Command::SetSystems {
            systems: scene.systems().to_vec(),
        },
        Command::SetTerrain {
            terrain: scene.terrain().cloned(),
        },
        Command::SetConnectionTolerance {
            metres: scene.connection_tolerance(),
        },
        Command::RestoreEntities {
            entities: scene.entities().to_vec(),
            missing: scene.missing_route_targets(scene.entities()),
        },
    ] {
        session.dispatch(&command).map_err(|e| e.to_string())?;
    }
    // Upsert merges duplicate IDs and scheduling can push inconsistent dates.
    // Never silently replace the user's snapshot with such a normalized scene.
    if session.engine().scene() != &scene {
        return Err("Project has duplicate IDs or inconsistent install dates".into());
    }
    Ok(session)
}
