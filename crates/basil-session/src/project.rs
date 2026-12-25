//! Versioned scene bytes (ADR 0013). The host owns file I/O.
use crate::{History, Kind, Session};
use basil_core::{Command, EngineError, Scene, SharedShape};
use serde::{Deserialize, Serialize};

/// 2 writes each shape once (ADR 0013). 3 has links between groups (ADR 0015), which a build that
/// doesn't know them would lose.
const VERSION: u32 = 3;

#[derive(Serialize, Deserialize)]
struct Project {
    version: u32,
    /// An element with a shape is written as the box around it.
    scene: Scene,
    /// Version 1 has none: each element holds its own.
    #[serde(default)]
    shapes: Vec<SharedShape>,
}

pub fn save(session: &Session) -> Result<Vec<u8>, serde_json::Error> {
    let mut scene = session.engine().scene().clone();
    let shapes = scene.take_shapes();
    serde_json::to_vec(&Project {
        version: VERSION,
        scene,
        shapes,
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
    if !(1..=VERSION).contains(&header.version) {
        return Err(format!("Unsupported project version {}", header.version));
    }
    let Project {
        mut scene, shapes, ..
    } = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    scene.put_shapes(&shapes).map_err(|e| e.to_string())?;
    let mut session = Session::new();
    for command in contents(&scene) {
        session.dispatch(&command).map_err(|e| e.to_string())?;
    }
    // Upsert merges duplicate IDs and scheduling can push inconsistent dates.
    // Never silently replace the user's snapshot with such a normalized scene.
    if session.engine().scene() != &scene {
        return Err("Project has duplicate IDs or inconsistent install dates".into());
    }
    // What is hidden isn't saved, and the air in a room would cover what is in it.
    let rooms = scene
        .entities()
        .iter()
        .filter(|e| Kind::of(e) == Kind::Space);
    let rooms: Vec<_> = rooms.map(|e| e.id).collect();
    session
        .set_hidden(&rooms, true)
        .map_err(|e| e.to_string())?;
    session.mark_saved();
    Ok(session)
}

/// The commands that build `scene` in an empty engine: groups first, since entities name them.
pub(super) fn contents(scene: &Scene) -> [Command; 5] {
    [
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
            groups: None,
        },
    ]
}

impl Session {
    /// Replace the project with `project`'s, already validated by [`load`] or built through
    /// commands. Undo history, selection, unfinished tools, hidden elements and the old
    /// schedule range go. Drawing options, key bindings and an agent connection stay, but the
    /// agent's outstanding suggestions don't. The view frames the project on its last day, with
    /// what `project` hides hidden.
    pub fn open(&mut self, project: &Session) -> Result<(), EngineError> {
        let scene = project.engine.scene();
        self.finish_drag();
        self.cancel_insert();
        self.cancel_draw();
        self.cancel_brush();
        self.set_playing(false)?;
        self.dispatch(&Command::ClearScene)?;
        for command in contents(scene) {
            self.dispatch(&command)?;
        }
        self.set_selection(Vec::new());
        self.nudging = None;
        // Edits clear history, but replacing an empty scene with an empty one makes none.
        self.history = History::default();
        self.outbox.changes.history = true;
        self.set_agent_connected(self.agent_connected());
        self.set_schedule_range(None);
        let hidden: Vec<_> = project.engine.hidden().iter().copied().collect();
        self.set_hidden(&hidden, true)?;
        // Without a range, everything is installed on one day.
        let starts = scene.entities().iter().filter_map(|e| e.lifespan.start);
        let last = self.schedule_range().map(|(_, end)| end);
        if let Some(time) = last.or_else(|| starts.max()) {
            self.dispatch(&Command::SetTime { time })?;
        }
        self.dispatch(&Command::FrameAll)?;
        self.mark_saved();
        Ok(())
    }

    /// The project as it is now is safe in a file.
    pub fn mark_saved(&mut self) {
        self.saved = self.engine.scene().clone();
    }

    /// Whether a file saved now would differ from the one last opened or saved. Undoing back to
    /// that point counts as saved.
    pub fn has_unsaved_changes(&self) -> bool {
        self.saved != *self.engine.scene()
    }
}
