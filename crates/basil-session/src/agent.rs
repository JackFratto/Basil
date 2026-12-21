//! Ephemeral personal agent state. Hosts own the transport and call the same
//! session as manual edits. A reply can only populate its matching preview.
use crate::Session;
use basil_core::{
    BrokenConnection, Command, EngineError, EntityId, Pose, Route, RouteSide, Scene, Timestamp,
    Vec3,
};
use serde::{Deserialize, Serialize};

/// How far a reply may move a component, or place a bend from the points already sent, in
/// metres. Anything farther is an adapter mistake, and reviewing it would lose the view.
const MAX_REACH: f64 = 1_000.0;

#[derive(Default)]
pub(super) struct Connection {
    connected: bool,
    serial: u32,
    movement: Option<Movement>,
    repairs: Vec<Repair>,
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
        if matches!(
            self.route_tool(),
            Some(crate::routes::RouteTool::Review { .. })
        ) {
            self.cancel_route();
        }
        self.agent.connected = connected;
        self.agent.repairs.clear();
        self.outbox.changes.tool = true;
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
        let Some(reply) = reply
            .filter(|r| r.id == ticket && r.delta != Vec3::ZERO && r.delta.length() <= MAX_REACH)
        else {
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

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename = "repair")]
pub struct RepairRequest {
    pub id: u32,
    pub run: EntityId,
    pub side: RouteSide,
    pub component: EntityId,
    pub start: Vec3,
    pub bends: Vec<Vec3>,
    pub end: Vec3,
    pub target: Vec3,
}

/// The adapter cannot choose the run, attachments, endpoints or an action.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepairReply {
    pub id: u32,
    pub bends: Vec<Vec3>,
}

#[derive(Debug, PartialEq)]
pub enum Proposal {
    Waiting,
    Declined,
    Unavailable,
    Ready(Box<Route>),
}

struct Repair {
    request: RepairRequest,
    original: Route,
    run_pose: Pose,
    component_pose: Pose,
    tolerance: f64,
    proposal: Proposal,
}

impl Repair {
    fn matches(&self, warning: &BrokenConnection) -> bool {
        self.request.run == warning.run && self.request.side == warning.side
    }

    fn preview(&self, reply: RepairReply) -> Option<Route> {
        let sent = &self.request;
        let near = |p: &Vec3| {
            sent.bends
                .iter()
                .chain([&sent.start, &sent.end, &sent.target])
                .any(|q| p.distance(*q) <= MAX_REACH)
        };
        if reply.id != sent.id || reply.bends.len() > 64 || !reply.bends.iter().all(near) {
            return None;
        }
        let mut route = self.original.clone();
        route.bends = reply.bends;
        match self.request.side {
            RouteSide::Start => route.start.point = self.request.target,
            RouteSide::End => route.end.point = self.request.target,
        }
        crate::routes::valid_segments(&route).then_some(route)
    }
}

impl Connection {
    /// Invalidate at edit time, so undoing a change before the next paint
    /// cannot revive a stale reply. Other runs keep their own tickets.
    pub(super) fn invalidate_repairs(&mut self, scene: &Scene) {
        self.repairs.retain(|r| {
            scene.connection_tolerance() == r.tolerance
                && scene.get(r.request.run).is_some_and(|e| {
                    e.pose() == r.run_pose && e.route.as_deref() == Some(&r.original)
                })
                && scene
                    .get(r.request.component)
                    .is_some_and(|e| e.pose() == r.component_pose)
        });
    }
}

impl Session {
    /// Collect once after a settled edit or connection. Redraws are idempotent.
    pub fn repair_requests(&mut self) -> Vec<RepairRequest> {
        if !self.agent.connected || self.is_editing() {
            return vec![];
        }
        let mut requests = vec![];
        for warning in self.broken_connections().to_vec() {
            if self.agent.repairs.iter().any(|r| r.matches(&warning)) {
                continue;
            }
            let scene = self.engine.scene();
            let Some(run) = scene.get(warning.run) else {
                continue;
            };
            let Some(part) = scene.get(warning.component) else {
                continue;
            };
            let Some(route) = run.route.as_deref() else {
                continue;
            };
            let end = match warning.side {
                RouteSide::Start => route.start,
                RouteSide::End => route.end,
            };
            let Some(attach) = end.attach else { continue };
            let Some(id) = self.agent.serial.checked_add(1) else {
                break;
            };
            self.agent.serial = id;
            let request = RepairRequest {
                id,
                run: warning.run,
                side: warning.side,
                component: warning.component,
                start: route.start.point,
                bends: route.bends.clone(),
                end: route.end.point,
                target: crate::routes::target_point(run, part, attach.at),
            };
            self.agent.repairs.push(Repair {
                request: request.clone(),
                original: route.clone(),
                run_pose: run.pose(),
                component_pose: part.pose(),
                tolerance: scene.connection_tolerance(),
                proposal: Proposal::Waiting,
            });
            requests.push(request);
        }
        if !requests.is_empty() {
            self.outbox.changes.tool = true;
            self.request_redraw();
        }
        requests
    }

    pub fn proposal(&self, warning: &BrokenConnection) -> Option<(u32, &Proposal)> {
        self.agent
            .repairs
            .iter()
            .find(|r| r.matches(warning))
            .map(|r| (r.request.id, &r.proposal))
    }

    pub fn receive_repair(&mut self, ticket: u32, reply: Option<RepairReply>) -> bool {
        let Some(entry) = self
            .agent
            .repairs
            .iter_mut()
            .find(|r| r.request.id == ticket && r.proposal == Proposal::Waiting)
        else {
            return false;
        };
        let preview = reply.and_then(|r| entry.preview(r));
        let accepted = preview.is_some();
        entry.proposal = preview.map_or(Proposal::Unavailable, |r| Proposal::Ready(Box::new(r)));
        self.outbox.changes.tool = true;
        self.request_redraw();
        accepted
    }
}

impl Session {
    /// Forget a failed request, so the host's next `repair_requests` sends a fresh one.
    pub(super) fn retry_repair(&mut self, ticket: u32) -> Result<(), EngineError> {
        let failed = self
            .agent
            .repairs
            .iter()
            .position(|r| r.request.id == ticket && r.proposal == Proposal::Unavailable)
            .filter(|_| !self.is_editing())
            .ok_or_else(|| EngineError::InvalidEdit {
                reason: "Only a failed suggestion can be requested again, between edits".into(),
            })?;
        self.agent.repairs.remove(failed);
        self.outbox.changes.tool = true;
        self.request_redraw();
        Ok(())
    }

    pub(super) fn decline_repair(&mut self, ticket: u32) -> Result<(), EngineError> {
        if !matches!(self.route_tool(), Some(crate::routes::RouteTool::Review { ticket: id, .. }) if *id == ticket)
        {
            return Err(EngineError::InvalidEdit {
                reason: "Review this repair before declining it".into(),
            });
        }
        let entry = self
            .agent
            .repairs
            .iter_mut()
            .find(|r| r.request.id == ticket)
            .ok_or_else(|| EngineError::InvalidEdit {
                reason: "This suggestion has expired".into(),
            })?;
        entry.proposal = Proposal::Declined;
        self.cancel_route();
        self.select(None);
        Ok(())
    }
}
