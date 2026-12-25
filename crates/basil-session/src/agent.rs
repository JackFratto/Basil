//! Ephemeral personal agent state. Hosts own the transport and call the same
//! session as manual edits. A reply can only populate its matching preview.
use crate::Session;
use basil_core::schedule::dependents;
use basil_core::{
    BrokenConnection, Command, EngineError, EntityId, Pose, Route, RouteSide, Scene, Timestamp,
    Vec3,
};
use serde::{Deserialize, Serialize};

/// How far a reply may move a component, or place a bend from the points already sent, in
/// metres. Anything farther is an adapter mistake, and reviewing it would lose the view.
pub(super) const MAX_REACH: f64 = 1_000.0;

#[derive(Default)]
pub(super) struct Connection {
    connected: bool,
    serial: u32,
    ask: Option<Ask>,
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

/// Sent when a person asks for a new path on the selected run. Both ends stay where they are.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename = "path")]
pub struct PathRequest {
    pub id: u32,
    pub run: EntityId,
    pub name: String,
    pub start: Vec3,
    pub bends: Vec<Vec3>,
    pub end: Vec3,
}

/// Sent when a person asks which services go in before the selected part.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename = "order")]
pub struct OrderRequest {
    pub id: u32,
    pub entity: EntityId,
    pub name: String,
    pub start: Option<Timestamp>,
    pub end: Option<Timestamp>,
    pub services: Vec<Service>,
}

/// A run connected to the selected part or to another part of its group.
#[derive(Clone, Debug, Serialize)]
pub struct Service {
    pub entity: EntityId,
    pub name: String,
    pub start: Option<Timestamp>,
    pub end: Option<Timestamp>,
    /// Whether the selected part already installs after it.
    pub linked: bool,
}

/// The services to install first. The adapter can't remove a link, or set a lag or a date.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OrderReply {
    pub id: u32,
    pub after: Vec<EntityId>,
}

/// What a person last asked their agent for, until they confirm or dismiss it. A path leaves
/// here once it arrives, for the same review a repair gets.
#[derive(Debug)]
pub enum Ask {
    Move {
        request: MoveRequest,
        delta: Option<Vec3>,
    },
    Path(PathRequest),
    Order {
        request: OrderRequest,
        after: Option<Vec<EntityId>>,
    },
}

impl Ask {
    pub fn id(&self) -> u32 {
        match self {
            Ask::Move { request, .. } => request.id,
            Ask::Path(request) => request.id,
            Ask::Order { request, .. } => request.id,
        }
    }
}

fn expired() -> EngineError {
    EngineError::InvalidEdit {
        reason: "Ask again for this selection".into(),
    }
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
        self.board = crate::design::Board::default();
        self.outbox.changes.tool = true;
        self.dismiss_agent_ask();
        self.request_redraw();
    }

    pub fn agent_connected(&self) -> bool {
        self.agent.connected
    }

    pub(super) fn next_ticket(&mut self) -> Option<u32> {
        self.agent.serial = self.agent.serial.checked_add(1)?;
        Some(self.agent.serial)
    }

    /// The one selected part, when nothing else is under way.
    fn askable(&self) -> Option<EntityId> {
        if !self.agent.connected || self.building() || self.is_editing() {
            return None;
        }
        self.selection()
    }

    /// The user explicitly requested help with a single selection.
    pub fn request_agent_move(&mut self) -> Option<MoveRequest> {
        let selected = self.askable()?;
        let id = self.next_ticket()?;
        let part = self.engine.scene().get(selected)?;
        let request = MoveRequest {
            id,
            entity: part.id,
            name: part.name.clone(),
            origin: part.origin,
            size: part.size(),
            start: part.lifespan.start,
            end: part.lifespan.end,
        };
        self.agent.ask = Some(Ask::Move {
            request: request.clone(),
            delta: None,
        });
        Some(request)
    }

    /// Correlate both the local request and the adapter's echoed ID.
    pub fn receive_agent_move(&mut self, ticket: u32, reply: Option<MoveReply>) -> bool {
        let Some(Ask::Move {
            request,
            delta: delta @ None,
        }) = &mut self.agent.ask
        else {
            return false;
        };
        if request.id != ticket {
            return false;
        }
        *delta = reply
            .filter(|r| r.id == ticket && r.delta != Vec3::ZERO && r.delta.length() <= MAX_REACH)
            .map(|r| r.delta);
        let usable = delta.is_some();
        if !usable {
            self.dismiss_agent_ask();
        }
        usable
    }

    /// Whether the selection has a path to ask about.
    pub fn can_ask_path(&self) -> bool {
        self.selected_run().is_some_and(|run| run.route.is_some())
    }

    /// The user asked for a new path on the selected run, whether or not it is connected.
    pub fn request_agent_path(&mut self) -> Option<PathRequest> {
        self.askable()?;
        let id = self.next_ticket()?;
        let run = self.selected_run()?;
        let route = run.route.as_deref()?;
        let request = PathRequest {
            id,
            run: run.id,
            name: run.name.clone(),
            start: route.start.point,
            bends: route.bends.clone(),
            end: route.end.point,
        };
        self.agent.ask = Some(Ask::Path(request.clone()));
        Some(request)
    }

    /// Open the path for review. Any edit or change of selection since then dropped the ask.
    pub fn receive_agent_path(&mut self, ticket: u32, reply: Option<RepairReply>) -> bool {
        let sent = match self.agent.ask.take() {
            Some(Ask::Path(sent)) if sent.id == ticket => sent,
            other => {
                self.agent.ask = other;
                return false;
            }
        };
        if self.building() || self.is_editing() {
            return false;
        }
        let path = self
            .selected_run()
            .and_then(|run| run.route.as_deref())
            .and_then(|route| {
                let path = with_bends(route.clone(), &[sent.start, sent.end], ticket, reply?)?;
                (path.bends != route.bends).then_some(path)
            });
        path.is_some_and(|path| self.review_path(ticket, path).is_ok())
    }

    /// Runs that connect to the selected part or its group, and could install before it. A run
    /// is a service itself, so it has none.
    pub fn connected_services(&self) -> Vec<Service> {
        let scene = self.engine.scene();
        let Some(part) = self
            .selection()
            .and_then(|id| scene.get(id))
            .filter(|part| part.route.is_none())
        else {
            return vec![];
        };
        // One that installs after the part can't also go in before it.
        let later = dependents(scene.entities(), scene.groups(), part.id);
        let beside = |id: EntityId| {
            id == part.id
                || part.group.is_some() && scene.get(id).is_some_and(|e| e.group == part.group)
        };
        scene
            .entities()
            .iter()
            .filter(|run| {
                run.id != part.id
                    && run.route.as_deref().is_some_and(|r| {
                        [r.start.attach, r.end.attach]
                            .into_iter()
                            .flatten()
                            .any(|a| beside(a.entity))
                    })
                    && !later.contains(&run.id)
            })
            .map(|run| Service {
                entity: run.id,
                name: run.name.clone(),
                start: run.lifespan.start,
                end: run.lifespan.end,
                linked: part.predecessor(run.id).is_some(),
            })
            .collect()
    }

    /// The user asked which connected services go in before the selected part.
    pub fn request_agent_order(&mut self) -> Option<OrderRequest> {
        let selected = self.askable()?;
        let services = self.connected_services();
        if services.is_empty() {
            return None;
        }
        let id = self.next_ticket()?;
        let part = self.engine.scene().get(selected)?;
        let request = OrderRequest {
            id,
            entity: part.id,
            name: part.name.clone(),
            start: part.lifespan.start,
            end: part.lifespan.end,
            services,
        };
        self.agent.ask = Some(Ask::Order {
            request: request.clone(),
            after: None,
        });
        Some(request)
    }

    /// Keep a reply that adds links to services it was offered, and nothing else.
    pub fn receive_agent_order(&mut self, ticket: u32, reply: Option<OrderReply>) -> bool {
        let Some(Ask::Order {
            request,
            after: after @ None,
        }) = &mut self.agent.ask
        else {
            return false;
        };
        if request.id != ticket {
            return false;
        }
        let services = &request.services;
        *after = reply
            .filter(|r| {
                r.id == ticket
                    && r.after
                        .iter()
                        .all(|id| services.iter().any(|s| s.entity == *id))
            })
            .map(|r| {
                // In the order offered, once each, without the links already there.
                services
                    .iter()
                    .filter(|s| !s.linked && r.after.contains(&s.entity))
                    .map(|s| s.entity)
                    .collect::<Vec<_>>()
            })
            .filter(|new| !new.is_empty());
        let usable = after.is_some();
        if !usable {
            self.dismiss_agent_ask();
        }
        usable
    }

    pub fn agent_ask(&self) -> Option<&Ask> {
        self.agent.ask.as_ref()
    }

    pub fn agent_move(&self) -> Option<(&MoveRequest, Option<Vec3>)> {
        match self.agent.ask.as_ref()? {
            Ask::Move { request, delta } => Some((request, *delta)),
            _ => None,
        }
    }

    pub fn dismiss_agent_ask(&mut self) {
        self.agent.ask = None;
    }

    /// Only called by the human confirmation control. Scene edits and selection
    /// changes invalidate the ticket even when followed immediately by undo.
    pub fn confirm_agent_move(&mut self, ticket: u32) -> Result<(), EngineError> {
        let selected = self.askable();
        let (request, delta) = self
            .agent_move()
            .filter(|(r, _)| r.id == ticket && selected == Some(r.entity))
            .and_then(|(r, d)| d.map(|delta| (r, delta)))
            .ok_or_else(expired)?;
        self.edit(
            "Agent move",
            &[Command::MoveEntities {
                ids: vec![request.entity],
                delta,
            }],
        )
    }

    /// Only called by the human confirmation control, like [`Session::confirm_agent_move`].
    /// Adds the links **Installs after** would, as one undo step.
    pub fn confirm_agent_order(&mut self, ticket: u32) -> Result<(), EngineError> {
        let links: Vec<_> = match &self.agent.ask {
            Some(Ask::Order {
                request,
                after: Some(after),
            }) if request.id == ticket && self.askable() == Some(request.entity) => after
                .iter()
                .map(|from| Command::Link {
                    from: *from,
                    to: request.entity,
                    lag: None,
                })
                .collect(),
            _ => return Err(expired()),
        };
        self.edit("Agent install order", &links)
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

/// Answers a repair or a path. The adapter cannot choose the run, attachments, endpoints or
/// an action.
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
        let mut route = self.original.clone();
        match sent.side {
            RouteSide::Start => route.start.point = sent.target,
            RouteSide::End => route.end.point = sent.target,
        }
        with_bends(route, &[sent.start, sent.end, sent.target], sent.id, reply)
    }
}

/// `route` through the bends of a reply to request `id`, or nothing if it isn't usable.
/// `ends` are the endpoints the adapter was sent. `route` still has the bends it was sent.
fn with_bends(mut route: Route, ends: &[Vec3], id: u32, reply: RepairReply) -> Option<Route> {
    let near = |p: &Vec3| {
        route
            .bends
            .iter()
            .chain(ends)
            .any(|q| p.distance(*q) <= MAX_REACH)
    };
    if reply.id != id || reply.bends.len() > 64 || !reply.bends.iter().all(near) {
        return None;
    }
    route.bends = reply.bends;
    crate::routes::valid_segments(&route).then_some(route)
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
        // A path someone asked for has no warning to be declined under. It just goes.
        if let Some(entry) = self
            .agent
            .repairs
            .iter_mut()
            .find(|r| r.request.id == ticket)
        {
            entry.proposal = Proposal::Declined;
        }
        self.cancel_route();
        self.select(None);
        Ok(())
    }
}
