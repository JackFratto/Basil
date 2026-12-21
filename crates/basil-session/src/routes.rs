//! Route drafts use the selected run's local frame. Only a finished path reaches history.
use crate::{Kind, Session};
use basil_core::sketch::{Inked, rgba};
use basil_core::{Attachment, Command, EngineError, Entity, Route, RouteEnd, Vec3};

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
}

fn invalid(reason: &str) -> EngineError {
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

impl Session {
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
        self.finish_drag();
        self.cancel_draw();
        self.cancel_insert();
        self.set_hover(None, None);
        self.handle_hover = None;
        self.routing = Some(step);
        self.route_changed();
        Ok(())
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
        let mut previous = route.start.point;
        for &p in route.bends.iter().chain(std::iter::once(&route.end.point)) {
            if p.distance(previous) < 1e-8 {
                return Err(invalid("Route points must be distinct"));
            }
            previous = p;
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
        let (Some(tool), Some(run)) = (&self.routing, self.selected_run()) else {
            return;
        };
        let cursor = self.pointer.at;
        let mut points = Vec::new();
        match tool {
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
