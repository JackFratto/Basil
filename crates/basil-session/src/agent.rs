//! Ephemeral personal agent state. Hosts own the transport and call the same
//! session as manual edits. A reply can only populate its matching preview.
use crate::Session;
use basil_core::{Command, EngineError, EntityId, Timestamp, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Default)]
pub(super) struct Connection {
    connected: bool,
    serial: u32,
    movement: Option<Movement>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename = "move")]
pub struct MoveRequest {
    pub id: u32,
    pub entity: EntityId,
    pub name: String,
    pub origin: Vec3,
    pub size: Vec3,
    pub start: Option<Timestamp>,
    pub end: Option<Timestamp>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveReply {
    pub id: u32,
    pub delta: Vec3,
}

struct Movement {
    request: MoveRequest,
    delta: Option<Vec3>,
}

impl Session {
    /// Reset transient state on every handoff. Never reuse a previous ticket.
    pub fn set_agent_connected(&mut self, connected: bool) {
        self.agent.connected = connected;
        self.dismiss_agent_move();
        self.request_redraw();
    }

    pub fn agent_connected(&self) -> bool {
        self.agent.connected
    }

    /// The user explicitly requested help with a single selection.
    pub fn request_agent_move(&mut self) -> Option<MoveRequest> {
        if !self.agent.connected || self.building() || self.is_editing() {
            return None;
        }
        let [id] = self.selected() else { return None };
        let part = self.engine.scene().get(*id)?;
        self.agent.serial = self.agent.serial.checked_add(1)?;
        let request = MoveRequest {
            id: self.agent.serial,
            entity: part.id,
            name: part.name.clone(),
            origin: part.origin,
            size: part.size(),
            start: part.lifespan.start,
            end: part.lifespan.end,
        };
        self.agent.movement = Some(Movement {
            request: request.clone(),
            delta: None,
        });
        Some(request)
    }

    /// Correlate both the local request and the adapter's echoed ID.
    pub fn receive_agent_move(&mut self, ticket: u32, reply: Option<MoveReply>) -> bool {
        let Some(m) = self.agent.movement.as_mut() else {
            return false;
        };
        if m.request.id != ticket || m.delta.is_some() {
            return false;
        }
        let Some(reply) = reply.filter(|r| {
            r.id == ticket
                && r.delta != Vec3::ZERO
                && r.delta.length().is_finite()
                && (m.request.origin + r.delta).is_finite()
        }) else {
            self.dismiss_agent_move();
            return false;
        };
        m.delta = Some(reply.delta);
        true
    }

    pub fn agent_move(&self) -> Option<(&MoveRequest, Option<Vec3>)> {
        let m = self.agent.movement.as_ref()?;
        Some((&m.request, m.delta))
    }

    pub fn dismiss_agent_move(&mut self) {
        self.agent.movement = None;
    }

    /// Only called by the human confirmation control. Scene edits and selection
    /// changes invalidate the ticket even when followed immediately by undo.
    pub fn confirm_agent_move(&mut self, ticket: u32) -> Result<(), EngineError> {
        let (request, delta) = self
            .agent_move()
            .filter(|(r, _)| {
                r.id == ticket
                    && self.selected() == [r.entity]
                    && !self.is_editing()
                    && !self.building()
            })
            .and_then(|(r, d)| d.map(|delta| (r, delta)))
            .ok_or_else(|| EngineError::InvalidEdit {
                reason: "Request a fresh move for this selection".into(),
            })?;
        self.edit(
            "Agent move",
            &[Command::MoveEntities {
                ids: vec![request.entity],
                delta,
            }],
        )
    }
}
