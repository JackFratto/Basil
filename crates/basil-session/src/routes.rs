//! Route drafts use the selected run's local frame. Only a finished path reaches history.
use crate::{Kind, Session};
use basil_core::sketch::{Inked, rgba};
use basil_core::{
    Aabb, Attachment, BrokenConnection, Command, EngineError, Entity, EntityId, Route, RouteEnd,
    RouteSide, Vec3,
};

#[derive(Clone, Debug, PartialEq)]
pub enum RouteTool {
    Start,
    Sketch {
        start: RouteEnd,
        bends: Vec<Vec3>,
        picking_end: bool,
    },
    Move {
        index: usize,
    },
    Review {
        ticket: u32,
        /// The break this repairs. A path someone asked for has none.
        warning: Option<BrokenConnection>,
        path: Box<Route>,
        moving: Option<usize>,
        modified: bool,
    },
    Repair {
        warning: BrokenConnection,
        /// New endpoint in run-local coordinates. A deleted component has no target.
        target: Option<Vec3>,
    },
}

pub(super) fn invalid(reason: &str) -> EngineError {
    EngineError::InvalidEdit {
        reason: reason.into(),
    }
}

fn world(run: &Entity, p: Vec3) -> Vec3 {
    run.origin + run.rotation * p
}

fn local(run: &Entity, p: Vec3) -> Vec3 {
    run.rotation.inverse() * (p - run.origin)
}

fn contact_and_neighbor(path: &Route, side: RouteSide) -> (RouteEnd, Vec3) {
    match side {
        RouteSide::Start => (
            path.start,
            path.bends.first().copied().unwrap_or(path.end.point),
        ),
        RouteSide::End => (
            path.end,
            path.bends.last().copied().unwrap_or(path.start.point),
        ),
    }
}

pub(super) fn target_point(run: &Entity, part: &Entity, at: Vec3) -> Vec3 {
    // Subtract the origins first to retain precision at survey coordinates.
    run.rotation.inverse() * ((part.origin - run.origin) + part.rotation * at)
}

pub(super) fn valid_segments(route: &Route) -> bool {
    let mut previous = route.start.point;
    for &p in route.bends.iter().chain(std::iter::once(&route.end.point)) {
        let length = p.distance(previous);
        if !length.is_finite() || length < 1e-8 {
            return false;
        }
        previous = p;
    }
    true
}

/// Include the existing run and every preview point if any fall outside the viewport.
fn repair_frame(
    engine: &basil_core::Engine,
    run: &Entity,
    points: impl Iterator<Item = Vec3>,
) -> Option<Command> {
    let vp = engine.viewport();
    let [l, t, r, b] = engine.insets().free(&vp);
    let obs = engine.observe();
    let mut bounds = run.world_bounds();
    let mut reframe = false;
    for point in points {
        let p = world(run, point);
        bounds = bounds.union(&Aabb::from_center_size(p, Vec3::splat(0.3)));
        reframe |= !obs
            .project_to_screen(p, &vp)
            .is_some_and(|(x, y)| x > l + 12. && x < r - 12. && y > t + 12. && y < b - 12.);
    }
    reframe.then_some(Command::FrameBounds { bounds })
}

fn path_frame(engine: &basil_core::Engine, run: &Entity, path: &Route) -> Option<Command> {
    let points = std::iter::once(path.start.point)
        .chain(path.bends.iter().copied())
        .chain([path.end.point]);
    repair_frame(engine, run, points)
}

impl Session {
    pub(super) fn review_repair(&mut self, ticket: u32) -> Result<(), EngineError> {
        let (warning, path) = self
            .broken_connections()
            .iter()
            .find_map(|w| {
                let (id, crate::agent::Proposal::Ready(path)) = self.proposal(w)? else {
                    return None;
                };
                (id == ticket).then(|| (*w, path.clone()))
            })
            .ok_or_else(|| invalid("This suggestion has expired"))?;
        if self.is_editing() || self.engine.is_hidden(warning.run) {
            return Err(invalid(
                "Finish editing and show the run before reviewing it",
            ));
        }
        let run = self
            .engine
            .scene()
            .get(warning.run)
            .ok_or_else(|| invalid("Missing run"))?;
        if let Some(frame) = path_frame(&self.engine, run, &path) {
            self.dispatch(&frame)?;
        }
        self.select(Some(warning.run));
        self.start_review(ticket, Some(warning), path);
        Ok(())
    }

    /// Review a path someone asked for on the selected run.
    pub(super) fn review_path(&mut self, ticket: u32, path: Route) -> Result<(), EngineError> {
        let run = self
            .selected_run()
            .ok_or_else(|| invalid("Select a service run"))?;
        if let Some(frame) = path_frame(&self.engine, run, &path) {
            self.dispatch(&frame)?;
        }
        self.start_review(ticket, None, Box::new(path));
        Ok(())
    }

    fn start_review(&mut self, ticket: u32, warning: Option<BrokenConnection>, path: Box<Route>) {
        self.start_route_tool(RouteTool::Review {
            ticket,
            warning,
            path,
            moving: None,
            modified: false,
        });
    }

    pub(super) fn adjust_repair(&mut self, index: usize) -> Result<(), EngineError> {
        let Some(RouteTool::Review { path, moving, .. }) = &mut self.routing else {
            return Err(invalid("Review a suggestion first"));
        };
        if index >= path.bends.len().max(1) {
            return Err(invalid("No such bend"));
        }
        *moving = Some(index);
        self.route_changed();
        Ok(())
    }

    pub(super) fn accept_repair(&mut self, ticket: u32) -> Result<(), EngineError> {
        let Some(RouteTool::Review {
            ticket: id,
            warning,
            path,
            moving: None,
            ..
        }) = &self.routing
        else {
            return Err(invalid("Finish reviewing the suggestion first"));
        };
        // An edit or a new selection closes the review, so an open one is current. A repair must
        // also still answer its warning.
        let current = warning.as_ref().is_none_or(|w| {
            self.selection() == Some(w.run)
                && matches!(self.proposal(w), Some((current, crate::agent::Proposal::Ready(_))) if current == ticket)
        });
        if ticket != *id || !current {
            return Err(invalid("This suggestion has expired"));
        }
        let label = if warning.is_some() {
            "Accept service repair"
        } else {
            "Accept service path"
        };
        self.commit_route((**path).clone(), label)?;
        self.select(None);
        Ok(())
    }

    fn adjusted_path(
        &self,
        run: &Entity,
        path: &Route,
        index: usize,
        x: f64,
        y: f64,
    ) -> Option<Box<Route>> {
        let p = path.bends.get(index).copied().unwrap_or(path.start.point);
        let point = self.bend_at(run, world(run, p).z, x, y)?;
        let mut draft = Box::new(path.clone());
        if draft.bends.is_empty() {
            draft.bends.push(point);
        } else {
            *draft.bends.get_mut(index)? = point;
        }
        valid_segments(&draft).then_some(draft)
    }

    pub fn broken_connections(&self) -> &[BrokenConnection] {
        self.breaks
            .get_or_init(|| self.engine.scene().broken_connections())
    }

    pub(super) fn preview_repair(
        &mut self,
        id: EntityId,
        side: RouteSide,
    ) -> Result<(), EngineError> {
        let warning = self
            .broken_connections()
            .iter()
            .copied()
            .find(|b| b.run == id && b.side == side)
            .ok_or_else(|| invalid("This contact is no longer broken"))?;
        let scene = self.engine.scene();
        let run = scene.get(id).ok_or_else(|| invalid("Missing run"))?;
        let path = run.route.as_ref().ok_or_else(|| invalid("Missing route"))?;
        let (end, neighbor) = contact_and_neighbor(path, side);
        let attach = end.attach.ok_or_else(|| invalid("No intended contact"))?;
        let target = scene
            .get(attach.entity)
            .map(|part| target_point(run, part, attach.at));
        let tool = RouteTool::Repair { warning, target };
        let points = [end.point, neighbor, target.unwrap_or(end.point)];
        if let Some(frame) = repair_frame(&self.engine, run, points.into_iter()) {
            self.dispatch(&frame)?;
        }
        self.select(Some(id));
        self.start_route_tool(tool);
        Ok(())
    }

    pub(super) fn reconnect_route(&mut self) -> Result<(), EngineError> {
        let Some(RouteTool::Repair {
            warning,
            target: Some(target),
        }) = &self.routing
        else {
            return Err(invalid("Preview a repair with an existing component first"));
        };
        let mut path = self
            .selected_run()
            .filter(|e| e.id == warning.run)
            .and_then(|e| e.route.as_deref())
            .ok_or_else(|| invalid("Missing route"))?
            .clone();
        match warning.side {
            RouteSide::Start => path.start.point = *target,
            RouteSide::End => path.end.point = *target,
        }
        self.commit_route(path, "Reconnect service")?;
        self.select(None);
        Ok(())
    }

    pub fn route_tool(&self) -> Option<&RouteTool> {
        self.routing.as_ref()
    }

    /// Any existing route, or a pipe or tray ready for its first path.
    pub fn selected_run(&self) -> Option<&Entity> {
        let e = self.engine.scene().get(self.selection()?)?;
        (e.route.is_some() || matches!(Kind::of(e), Kind::Pipe | Kind::CableTray)).then_some(e)
    }

    fn route_changed(&mut self) {
        self.outbox.changes.tool = true;
        self.outbox.changes.cursor = true;
        self.engine.request_redraw();
    }

    pub(super) fn begin_route(&mut self, bend: Option<usize>) -> Result<(), EngineError> {
        let run = self
            .selected_run()
            .ok_or_else(|| invalid("Select a service run"))?;
        let step = if let Some(index) = bend {
            if run.route.as_ref().is_none_or(|r| index >= r.bends.len()) {
                return Err(invalid("No such bend"));
            }
            RouteTool::Move { index }
        } else {
            RouteTool::Start
        };
        self.start_route_tool(step);
        Ok(())
    }

    fn start_route_tool(&mut self, step: RouteTool) {
        self.finish_drag();
        self.cancel_draw();
        self.cancel_brush();
        self.cancel_insert();
        self.set_hover(None, None);
        self.handle_hover = None;
        self.routing = Some(step);
        self.route_changed();
    }

    pub(super) fn cancel_route(&mut self) {
        if self.routing.take().is_some() {
            self.route_changed();
        }
    }

    pub(super) fn pick_route_end(&mut self) -> Result<(), EngineError> {
        let Some(RouteTool::Sketch { picking_end, .. }) = &mut self.routing else {
            return Err(invalid("Choose a starting component first"));
        };
        *picking_end = true;
        self.route_changed();
        Ok(())
    }

    // Ignore the run itself while choosing a component behind it. Existing attachment
    // points are precise even when the clicked pixel is on the other side of a fixture.
    fn contact(&self, run: &Entity, x: f64, y: f64) -> Option<RouteEnd> {
        let engine = &self.engine;
        let ray = engine.observe().screen_ray(x, y, &engine.viewport());
        let (id, t) = engine.scene().raycast_where(&ray, |part| {
            part.id != run.id
                && !engine.is_hidden(part.id)
                && (part.lifespan.contains(engine.time())
                    || self.view.mode == basil_render::ViewMode::Inspect)
        })?;
        let part = engine.scene().get(id)?;
        let at = run
            .route
            .as_ref()
            .and_then(|r| {
                [r.start.attach, r.end.attach]
                    .into_iter()
                    .flatten()
                    .find(|a| a.entity == id)
            })
            .map_or_else(|| local(part, ray.at(t)), |a| a.at);
        Some(RouteEnd {
            point: local(run, world(part, at)),
            attach: Some(Attachment { entity: id, at }),
        })
    }

    fn bend_at(&self, run: &Entity, height: f64, x: f64, y: f64) -> Option<Vec3> {
        let ray = self
            .engine
            .observe()
            .screen_ray(x, y, &self.engine.viewport());
        let p = ray.at(ray.intersect_plane_z(height)?);
        Some(local(run, p))
    }

    fn commit_route(&mut self, route: Route, label: &str) -> Result<(), EngineError> {
        let id = self
            .selected_run()
            .ok_or_else(|| invalid("Select a service run"))?
            .id;
        if !valid_segments(&route) {
            return Err(invalid("Route points must be finite and distinct"));
        }
        self.edit(
            label,
            &[Command::SetRoute {
                id,
                route: Some(route),
            }],
        )?;
        self.cancel_route();
        Ok(())
    }

    pub(super) fn route_click(&mut self, x: f64, y: f64) -> Result<(), EngineError> {
        let (Some(tool), Some(run)) = (&self.routing, self.selected_run()) else {
            return Err(invalid("Start a route edit first"));
        };
        match tool {
            RouteTool::Review {
                path,
                moving: Some(index),
                ..
            } => {
                let Some(draft) = self.adjusted_path(run, path, *index, x, y) else {
                    return Ok(());
                };
                if let Some(RouteTool::Review {
                    path,
                    moving,
                    modified,
                    ..
                }) = &mut self.routing
                {
                    *path = draft;
                    *moving = None;
                    *modified = true;
                }
            }
            RouteTool::Repair { .. } | RouteTool::Review { .. } => return Ok(()),
            RouteTool::Start => {
                if let Some(start) = self.contact(run, x, y) {
                    self.routing = Some(RouteTool::Sketch {
                        start,
                        bends: vec![],
                        picking_end: false,
                    });
                }
            }
            RouteTool::Sketch {
                start,
                bends,
                picking_end: false,
            } => {
                if let Some(point) = self.bend_at(run, world(run, start.point).z, x, y)
                    && point.distance(*bends.last().unwrap_or(&start.point)) > 1e-8
                    && let Some(RouteTool::Sketch { bends, .. }) = &mut self.routing
                {
                    bends.push(point);
                }
            }
            RouteTool::Sketch {
                start,
                bends,
                picking_end: true,
            } => {
                if let Some(end) = self.contact(run, x, y)
                    && start.attach.map(|a| a.entity) != end.attach.map(|a| a.entity)
                {
                    let route = Route {
                        start: *start,
                        bends: bends.clone(),
                        end,
                    };
                    return self.commit_route(route, "Sketch service route");
                }
            }
            RouteTool::Move { index } => {
                let mut path = run
                    .route
                    .as_deref()
                    .ok_or_else(|| invalid("No path"))?
                    .clone();
                let bend = &mut path.bends[*index];
                if let Some(p) = self.bend_at(run, world(run, *bend).z, x, y) {
                    *bend = p;
                    return self.commit_route(path, "Move route bend");
                }
            }
        }
        self.route_changed();
        Ok(())
    }

    /// Draw the candidate over the unchanged run until the last click.
    pub(super) fn sketch_route(&self, pen: &mut Inked<'_>) {
        let alert = rgba([0.82, 0.22, 0.06], 1.0);
        let mark = |pen: &mut Inked<'_>, p| {
            pen.disc(p, 7., alert);
            pen.disc(p, 3., rgba([1., 1., 1.], 1.));
        };
        if matches!(self.routing, None | Some(RouteTool::Review { .. })) {
            for warning in self.broken_connections() {
                if let Some(run) = self.engine.scene().get(warning.run)
                    && !self.engine.is_hidden(run.id)
                    && (run.lifespan.contains(self.engine.time())
                        || self.view.mode == basil_render::ViewMode::Inspect)
                    && let Some(path) = &run.route
                {
                    let (end, _) = contact_and_neighbor(path, warning.side);
                    mark(pen, world(run, end.point));
                }
            }
        }
        let (Some(tool), Some(run)) = (&self.routing, self.selected_run()) else {
            return;
        };
        let cursor = self.pointer.at;
        let mut points = Vec::new();
        match tool {
            RouteTool::Review { path, moving, .. } => {
                let draft = moving
                    .and_then(|i| cursor.and_then(|(x, y)| self.adjusted_path(run, path, i, x, y)));
                let proposed = draft.as_ref().unwrap_or(path);
                points.push(proposed.start.point);
                points.extend(&proposed.bends);
                points.push(proposed.end.point);
            }
            RouteTool::Repair { warning, target } => {
                let Some(path) = &run.route else { return };
                let (end, neighbor) = contact_and_neighbor(path, warning.side);
                mark(pen, world(run, end.point));
                if let Some(p) = target {
                    points.extend([neighbor, *p]);
                }
            }
            RouteTool::Start => {
                if let Some(p) = cursor.and_then(|(x, y)| self.contact(run, x, y)) {
                    points.push(p.point);
                }
            }
            RouteTool::Sketch {
                start,
                bends,
                picking_end,
            } => {
                points.push(start.point);
                points.extend(bends);
                if let Some((x, y)) = cursor {
                    points.extend(if *picking_end {
                        self.contact(run, x, y).map(|c| c.point)
                    } else {
                        self.bend_at(run, world(run, start.point).z, x, y)
                    });
                }
            }
            RouteTool::Move { index } => {
                let Some(path) = &run.route else { return };
                points.push(path.start.point);
                points.extend(&path.bends);
                points.push(path.end.point);
                let bend = &mut points[index + 1];
                pen.disc(world(run, *bend), 6.0, rgba([0.9, 0.43, 0.05], 1.0));
                if let Some(p) =
                    cursor.and_then(|(x, y)| self.bend_at(run, world(run, *bend).z, x, y))
                {
                    *bend = p;
                }
            }
        }
        let ink = rgba([0.02, 0.42, 0.60], 1.0);
        let points: Vec<_> = points.into_iter().map(|p| world(run, p)).collect();
        for pair in points.windows(2) {
            pen.line(pair[0], pair[1], 3.0, ink);
        }
        for p in points {
            pen.disc(p, 4.5, ink);
        }
    }
}
