//! The Draw tool: shape a new element in three clicks, like a build mode in a game. The first
//! click sets a corner on whatever is under the pointer (an element, the terrain or the ground),
//! the second the opposite corner of the footprint on that level, the third the height.
//!
//! Every point snaps: onto other elements' corners, edge midpoints and face centers within
//! [`SNAP_PX`](basil_core::snap::SNAP_PX), else onto a grid drawn around the pointer. The grid's
//! cell is the smallest of [`GRID_STEPS`] that is at least [`GRID_PX`] wide on screen there, so
//! zooming in draws finer; it is fixed for the rest of the draw at the first click, and lines
//! up with that corner. Alt draws freely. Esc cancels at any step.
//!
//! A footprint drawn as a line takes the element's standard thickness (a wall along its
//! centerline), one drawn as a point its standard footprint (a column), and a height left at
//! zero its standard height (a slab's thickness). The outline always shows what a click would
//! make.

use crate::catalog::{self, Asset};
use crate::{GizmoReadout, Session, signed_length, surface_normal};
use basil_core::camera::{CameraObservation, Viewport};
use basil_core::geom::Ray;
use basil_core::manipulator::MIN_SIZE;
use basil_core::sketch::{FlatTri, Inked, Sketch, rgba};
use basil_core::snap::{self, Freedom, Snap, SnapKind, SnapPoint};
use basil_core::{Aabb, EngineError, EntityId, Pose, Vec3};

/// Grid cells (meters) the Draw tool snaps to, finest first.
pub const GRID_STEPS: [f64; 7] = [0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0];
/// A footprint's grid cell is at least this wide on screen (px).
pub const GRID_PX: f64 = 14.0;
/// A height is one drag along a line, so its steps can be finer: at least this tall (px).
pub const HEIGHT_PX: f64 = 8.0;
/// How many cells the grid reaches out from the pointer, fading away.
const GRID_REACH: i32 = 6;
/// sRGB of everything the Draw tool draws.
const DRAW_COLOR: [f32; 3] = [0.0, 0.50, 0.80];

/// What the Draw tool offers first, with the names hosts show for them: the catalog assets
/// for floors, roofs and structure. Any catalog asset can be drawn
/// ([`Action::DrawAsset`](crate::Action::DrawAsset)).
pub const DRAWABLE: [(&str, &str); 6] = [
    ("slab", "Floor"),
    ("roof", "Roof"),
    ("wall", "Wall"),
    ("column", "Column"),
    ("beam", "Beam"),
    ("block", "Mass"),
];

/// Which click the Draw tool is waiting for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DrawStep {
    /// The first corner.
    Corner,
    /// The opposite corner of the footprint.
    Footprint,
    /// The height.
    Height,
}

impl DrawStep {
    pub const ALL: [DrawStep; 3] = [DrawStep::Corner, DrawStep::Footprint, DrawStep::Height];

    /// 1, 2 or 3.
    pub fn number(self) -> usize {
        match self {
            DrawStep::Corner => 1,
            DrawStep::Footprint => 2,
            DrawStep::Height => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DrawStep::Corner => "Corner",
            DrawStep::Footprint => "Size",
            DrawStep::Height => "Height",
        }
    }
}

/// The Draw tool as hosts show it ([`Session::draw_state`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawState {
    /// What it draws.
    pub asset: &'static Asset,
    /// The click it is waiting for.
    pub step: DrawStep,
    /// The grid cell it snaps to now (meters): across the footprint, then up the height.
    pub grid: f64,
    /// The snapped point under the pointer: where the next click goes.
    pub point: Option<Vec3>,
    /// The box drawn so far: flat while sizing the footprint, then the element the third
    /// click would make.
    pub bounds: Option<Aabb>,
}

/// The Draw tool in progress.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Drawing {
    asset: &'static Asset,
    stage: Stage,
}

#[derive(Clone, Copy, Debug)]
enum Stage {
    /// Waiting for the first corner: where it would go now.
    Corner { at: Option<Spot> },
    /// Waiting for the opposite corner (on the start's level, with the start's grid).
    Footprint { start: Spot, corner: Option<Vec3> },
    /// Waiting for the height, measured up the vertical through `corner`.
    Height {
        start: Spot,
        footprint: Aabb,
        corner: Vec3,
        grid: f64,
        height: f64,
    },
}

/// A snapped point, what it is on, and the grid there.
#[derive(Clone, Copy, Debug)]
struct Spot {
    point: Vec3,
    host: Option<EntityId>,
    grid: f64,
}

/// The finest of [`GRID_STEPS`] at least `min_px` on screen where one pixel is `pixel` meters.
pub fn grid_step(pixel: f64, min_px: f64) -> f64 {
    GRID_STEPS
        .into_iter()
        .find(|s| *s >= pixel * min_px)
        .unwrap_or(GRID_STEPS[GRID_STEPS.len() - 1])
}

/// The flat footprint from corner `a` to `b` (on `a`'s level): a line between them takes the
/// asset's standard thickness (its thinner side), centered on the line; a point its standard
/// width and depth.
pub fn footprint(asset: &Asset, a: Vec3, b: Vec3) -> Aabb {
    let [w, d, _] = asset.size;
    let (mut lo, mut hi) = (a.min(b), a.max(b));
    lo.z = a.z;
    hi.z = a.z;
    let widen = |lo: &mut f64, hi: &mut f64, size: f64| {
        let c = (*lo + *hi) * 0.5;
        *lo = c - size * 0.5;
        *hi = c + size * 0.5;
    };
    match (hi.x - lo.x < MIN_SIZE, hi.y - lo.y < MIN_SIZE) {
        (true, true) => {
            widen(&mut lo.x, &mut hi.x, w);
            widen(&mut lo.y, &mut hi.y, d);
        }
        (true, false) => widen(&mut lo.x, &mut hi.x, w.min(d)),
        (false, true) => widen(&mut lo.y, &mut hi.y, w.min(d)),
        (false, false) => {}
    }
    Aabb::new(lo, hi)
}

/// The height a draw makes for `height` drawn: a height of zero is the asset's standard height.
pub fn height(asset: &Asset, height: f64) -> f64 {
    if height.abs() < MIN_SIZE {
        asset.size[2]
    } else {
        height
    }
}

/// `footprint` raised by [`height`] (down if negative).
pub fn extrude(asset: &Asset, footprint: Aabb, drawn: f64) -> Aabb {
    let h = height(asset, drawn);
    let z = footprint.min.z;
    let (z0, z1) = if h < 0.0 { (z + h, z) } else { (z, z + h) };
    Aabb::new(
        Vec3::new(footprint.min.x, footprint.min.y, z0),
        Vec3::new(footprint.max.x, footprint.max.y, z1),
    )
}

/// `v` rounded to the nearest multiple of `step` from `origin`.
fn round_from(v: f64, origin: f64, step: f64) -> f64 {
    origin + ((v - origin) / step).round() * step
}

/// The parameter along the line `c + t·u` (unit `u`) of its point closest to `ray`; `None`
/// when they are near parallel.
fn line_param(c: Vec3, u: Vec3, ray: &Ray) -> Option<f64> {
    let w0 = c - ray.origin;
    let b = u.dot(ray.dir);
    let denom = 1.0 - b * b;
    (denom > 0.05).then(|| (b * ray.dir.dot(w0) - u.dot(w0)) / denom)
}

impl Session {
    /// Start the Draw tool with the last element chosen (a floor slab at first).
    pub fn begin_draw(&mut self) {
        if self.drawing.is_none() {
            self.begin_draw_asset(self.last_draw.id);
        }
    }

    /// Start (or switch) the Draw tool to draw a [`catalog`] asset, from its first corner.
    /// False if there's no asset with that id.
    pub fn begin_draw_asset(&mut self, id: &str) -> bool {
        let Some(asset) = catalog::asset_by_id(id) else {
            return false;
        };
        self.cancel_route();
        self.cancel_insert();
        self.finish_drag();
        self.last_draw = asset;
        self.set_hover(None, None);
        self.handle_hover = None;
        self.drawing = Some(Drawing {
            asset,
            stage: Stage::Corner { at: None },
        });
        self.update_draw();
        self.outbox.changes.tool = true;
        self.outbox.changes.cursor = true;
        self.engine.request_redraw();
        true
    }

    /// Stop the Draw tool, dropping whatever was drawn so far.
    pub fn cancel_draw(&mut self) {
        if self.drawing.take().is_some() {
            self.set_snap(None);
            self.outbox.changes.tool = true;
            self.outbox.changes.cursor = true;
            self.engine.request_redraw();
        }
    }

    pub fn is_drawing(&self) -> bool {
        self.drawing.is_some()
    }

    /// The Draw tool's step, grid and outline, if it is on.
    pub fn draw_state(&self) -> Option<DrawState> {
        let d = self.drawing?;
        Some(match d.stage {
            Stage::Corner { at } => DrawState {
                asset: d.asset,
                step: DrawStep::Corner,
                grid: at.map_or(GRID_STEPS[2], |s| s.grid),
                point: at.map(|s| s.point),
                bounds: None,
            },
            Stage::Footprint { start, corner } => DrawState {
                asset: d.asset,
                step: DrawStep::Footprint,
                grid: start.grid,
                point: corner,
                bounds: corner.map(|c| footprint(d.asset, start.point, c)),
            },
            Stage::Height {
                footprint,
                corner,
                grid,
                height: h,
                ..
            } => DrawState {
                asset: d.asset,
                step: DrawStep::Height,
                grid,
                point: Some(corner + Vec3::Z * height(d.asset, h)),
                bounds: Some(extrude(d.asset, footprint, h)),
            },
        })
    }

    /// A click at (`x`, `y`) with the Draw tool: set the corner, the footprint or the height.
    /// The third click adds the element (one undoable step) and selects it, and the tool
    /// starts over for the next one. Returns the new element's id after the third click.
    pub fn draw_click(&mut self, x: f64, y: f64) -> Result<Option<EntityId>, EngineError> {
        let Some(mut d) = self.drawing else {
            return Ok(None);
        };
        let snapping = !self.pointer.alt;
        match d.stage {
            Stage::Corner { .. } => {
                let Some((start, _)) = self.draw_start(x, y, snapping) else {
                    return Ok(None);
                };
                d.stage = Stage::Footprint {
                    start,
                    corner: None,
                };
            }
            Stage::Footprint { start, .. } => {
                let Some((corner, _)) = self.draw_corner(&start, x, y, snapping) else {
                    return Ok(None);
                };
                let (obs, vp) = (self.engine.observe(), self.engine.viewport());
                d.stage = Stage::Height {
                    start,
                    footprint: footprint(d.asset, start.point, corner),
                    corner,
                    grid: grid_step(obs.pixel_size(corner, &vp), HEIGHT_PX),
                    height: 0.0,
                };
            }
            Stage::Height {
                start,
                footprint,
                corner,
                grid,
                ..
            } => {
                let (height, _) = self.draw_height(corner, grid, x, y, snapping);
                let b = extrude(d.asset, footprint, height);
                let pose = Pose {
                    origin: b.center(),
                    rotation: glam::DQuat::IDENTITY,
                    size: b.size(),
                };
                let id = self.add_element(d.asset, pose, start.host, "Draw")?;
                self.select(Some(id));
                d.stage = Stage::Corner { at: None };
                self.drawing = Some(d);
                self.update_draw();
                self.outbox.changes.tool = true;
                return Ok(Some(id));
            }
        }
        self.drawing = Some(d);
        self.update_draw();
        self.outbox.changes.tool = true;
        self.engine.request_redraw();
        Ok(None)
    }

    /// Follow the pointer (or the camera under it) with the step in progress.
    pub(crate) fn update_draw(&mut self) {
        let Some(mut d) = self.drawing else {
            return;
        };
        let snapping = !self.pointer.alt;
        let at = self.pointer.at;
        let snap = match &mut d.stage {
            Stage::Corner { at: spot } => {
                let found = at.and_then(|(x, y)| self.draw_start(x, y, snapping));
                *spot = found.map(|f| f.0);
                found.and_then(|f| f.1)
            }
            Stage::Footprint { start, corner } => {
                // Off the level (looking along it), the corner stays where it was.
                match at.and_then(|(x, y)| self.draw_corner(start, x, y, snapping)) {
                    Some((c, snap)) => {
                        *corner = Some(c);
                        snap
                    }
                    None => None,
                }
            }
            Stage::Height {
                corner,
                grid,
                height,
                ..
            } => match at {
                Some((x, y)) => {
                    let (h, snap) = self.draw_height(*corner, *grid, x, y, snapping);
                    *height = h;
                    snap
                }
                None => None,
            },
        };
        self.drawing = Some(d);
        self.set_snap(snap);
        self.engine.request_redraw();
    }

    /// The surface under (`x`, `y`): the nearest shown element, the terrain or the ground
    /// plane z = 0. Its point, outward normal, and the element.
    fn surface_at(&self, x: f64, y: f64) -> Option<(Vec3, Vec3, Option<EntityId>)> {
        let (obs, vp) = (self.engine.observe(), self.engine.viewport());
        let ray = obs.screen_ray(x, y, &vp);
        let (t, scene) = (self.engine.time(), self.engine.scene());
        let hit = scene
            .raycast_where(&ray, |e| {
                !self.engine.is_hidden(e.id) && e.lifespan.contains(t)
            })
            .and_then(|(id, d)| Some((scene.get(id)?, d)));
        let ground = scene.terrain().and_then(|g| g.raycast(&ray));
        match (hit, ground) {
            (Some((e, d)), g) if g.is_none_or(|g| d <= g) => {
                let p = ray.at(d);
                Some((p, surface_normal(e, &ray, p), Some(e.id)))
            }
            (_, Some(g)) => Some((ray.at(g), Vec3::Z, None)),
            _ => ray
                .intersect_plane_z(0.0)
                .map(|d| (Vec3::new(ray.at(d).x, ray.at(d).y, 0.0), Vec3::Z, None)),
        }
    }

    /// Where the first corner goes for the pointer at (`x`, `y`): onto a snap point near it,
    /// else onto the grid (across a surface facing up, keeping its level; anywhere else, in
    /// all three directions).
    fn draw_start(&self, x: f64, y: f64, snapping: bool) -> Option<(Spot, Option<Snap>)> {
        let (p, normal, host) = self.surface_at(x, y)?;
        let (obs, vp) = (self.engine.observe(), self.engine.viewport());
        let grid = grid_step(obs.pixel_size(p, &vp), GRID_PX);
        let spot = |point: Vec3, host: Option<EntityId>| Spot { point, host, grid };
        if !snapping {
            return Some((spot(p, host), None));
        }
        let source = [SnapPoint {
            point: p,
            kind: SnapKind::Corner,
        }];
        let targets = self.snap_targets(&[]);
        if let Some(s) = snap::find(&source, &targets, Freedom::Free, &obs, &vp) {
            return Some((spot(s.target.point, host.or(Some(s.entity))), Some(s)));
        }
        let r = |v: f64| round_from(v, 0.0, grid);
        let z = if normal.z > 0.7 { p.z } else { r(p.z) };
        Some((spot(Vec3::new(r(p.x), r(p.y), z), host), None))
    }

    /// Where the opposite corner goes for the pointer at (`x`, `y`): on the start's level, onto
    /// a snap point lined up with it, else onto the start's grid. `None` looking along the level.
    fn draw_corner(
        &self,
        start: &Spot,
        x: f64,
        y: f64,
        snapping: bool,
    ) -> Option<(Vec3, Option<Snap>)> {
        let (obs, vp) = (self.engine.observe(), self.engine.viewport());
        let ray = obs.screen_ray(x, y, &vp);
        let z = start.point.z;
        if ray.dir.z.abs() < 1e-9 {
            return None;
        }
        let t = (z - ray.origin.z) / ray.dir.z;
        if !(t > 0.0 && t.is_finite()) {
            return None;
        }
        let q = Vec3::new(ray.at(t).x, ray.at(t).y, z);
        if !snapping {
            return Some((q, None));
        }
        let source = [SnapPoint {
            point: q,
            kind: SnapKind::Corner,
        }];
        let targets = self.snap_targets(&[]);
        if let Some(s) = snap::find(&source, &targets, Freedom::Plane(Vec3::Z), &obs, &vp) {
            let p = q + s.offset;
            return Some((Vec3::new(p.x, p.y, z), Some(s)));
        }
        let (o, g) = (start.point, start.grid);
        Some((
            Vec3::new(round_from(q.x, o.x, g), round_from(q.y, o.y, g), z),
            None,
        ))
    }

    /// The height for the pointer at (`x`, `y`): up the vertical through `corner` to the point
    /// nearest the pointer's ray (looking nearly straight down, as far as the pointer is above
    /// the corner on screen), onto a snap point level with it, else onto the `grid`.
    fn draw_height(
        &self,
        corner: Vec3,
        grid: f64,
        x: f64,
        y: f64,
        snapping: bool,
    ) -> (f64, Option<Snap>) {
        let (obs, vp) = (self.engine.observe(), self.engine.viewport());
        let ray = obs.screen_ray(x, y, &vp);
        let raw = line_param(corner, Vec3::Z, &ray)
            .or_else(|| {
                let (_, cy) = obs.project_to_screen(corner, &vp)?;
                Some((cy - y) * obs.pixel_size(corner, &vp))
            })
            .unwrap_or(0.0);
        if !snapping {
            return (raw, None);
        }
        let source = [SnapPoint {
            point: corner + Vec3::Z * raw,
            kind: SnapKind::Corner,
        }];
        let targets = self.snap_targets(&[]);
        if let Some(s) = snap::find(&source, &targets, Freedom::Line(Vec3::Z), &obs, &vp) {
            return (raw + s.offset.z, Some(s));
        }
        (round_from(raw, 0.0, grid), None)
    }

    /// The readout beside the pointer: the grid, then the footprint's sides, then the height.
    pub(crate) fn draw_readout(&self) -> Option<GizmoReadout> {
        let d = self.drawing?;
        let state = self.draw_state()?;
        let (x, y) = self.pointer.at?;
        let len = crate::annotate::format_length;
        let (text, axis) = match (d.stage, state.bounds) {
            (Stage::Corner { .. }, _) => (format!("{} grid", len(state.grid)), None),
            (Stage::Footprint { .. }, Some(b)) => {
                let s = b.size();
                (format!("{} \u{d7} {}", len(s.x), len(s.y)), None)
            }
            (Stage::Height { height: h, .. }, _) => {
                (format!("H {}", signed_length(height(d.asset, h))), Some(2))
            }
            (Stage::Footprint { .. }, None) => return None,
        };
        Some(GizmoReadout { text, axis, x, y })
    }

    /// The Draw tool's overlay: the grid around the pointer, then the outline so far, then
    /// markers on top.
    pub(crate) fn draw_layers(&self, obs: &CameraObservation, vp: &Viewport) -> Vec<Vec<FlatTri>> {
        let (Some(d), Some(state)) = (self.drawing, self.draw_state()) else {
            return Vec::new();
        };
        let mut grid = Sketch::new(obs, vp);
        let mut fill = Sketch::new(obs, vp);
        let mut pen = Inked::new(obs, vp);
        let color = |a: f32| rgba(DRAW_COLOR, a);
        match d.stage {
            Stage::Corner { at } => {
                if let Some(s) = at {
                    grid_patch(&mut grid, s.point, s.grid);
                    marker(&mut pen, s.point);
                }
            }
            Stage::Footprint { start, corner } => {
                if let (Some(c), Some(b)) = (corner, state.bounds) {
                    grid_patch(&mut grid, c, start.grid);
                    let q = rect(&b, b.min.z);
                    fill.quad(q, color(0.16));
                    pen.polyline(&q, true, 2.2, color(1.0));
                    marker(&mut pen, c);
                }
                pen.disc(start.point, 3.5, color(1.0));
            }
            Stage::Height {
                corner, grid: g, ..
            } => {
                if let (Some(b), Some(top)) = (state.bounds, state.point) {
                    box_outline(&mut fill, &mut pen, &b);
                    // A ruler up the corner: a tick on every step.
                    let steps = ((top.z - corner.z).abs() / g).round().min(200.0) as i32;
                    let dir = if top.z < corner.z { -1.0 } else { 1.0 };
                    for k in 1..=steps {
                        let p = corner + Vec3::Z * (f64::from(k) * g * dir);
                        let w = pen.ink.pixel(p) * if k % 5 == 0 { 9.0 } else { 5.0 };
                        pen.line(p, p + obs.right * w, 1.4, color(0.9));
                    }
                    pen.line(corner, top, 1.4, color(0.9));
                    marker(&mut pen, top);
                }
            }
        }
        let [halo, ink] = pen.layers();
        [grid.tris, fill.tris, halo, ink]
            .into_iter()
            .filter(|l| !l.is_empty())
            .collect()
    }
}

/// The corners of `b`'s footprint at height `z`, in order around it.
fn rect(b: &Aabb, z: f64) -> [Vec3; 4] {
    [
        Vec3::new(b.min.x, b.min.y, z),
        Vec3::new(b.max.x, b.min.y, z),
        Vec3::new(b.max.x, b.max.y, z),
        Vec3::new(b.min.x, b.max.y, z),
    ]
}

/// A square grid around `center` (on its level), its lines `step` apart and through `center`,
/// fading out with distance from it.
fn grid_patch(s: &mut Sketch<'_>, center: Vec3, step: f64) {
    let reach = f64::from(GRID_REACH) * step;
    let fade = |p: Vec3| {
        let d = ((p - center).truncate().length() / reach).min(1.0);
        ((1.0 - d) * (1.0 - d)) as f32
    };
    for i in -GRID_REACH..=GRID_REACH {
        for j in -GRID_REACH..GRID_REACH {
            let (i, j) = (f64::from(i) * step, f64::from(j) * step);
            for (a, b) in [
                (Vec3::new(j, i, 0.0), Vec3::new(j + step, i, 0.0)),
                (Vec3::new(i, j, 0.0), Vec3::new(i, j + step, 0.0)),
            ] {
                let (a, b) = (center + a, center + b);
                let f = fade((a + b) * 0.5);
                if f > 0.02 {
                    s.line(a, b, 1.0, rgba(DRAW_COLOR, 0.55 * f));
                }
            }
        }
    }
}

/// Where the next click goes: a dot in a ring.
fn marker(pen: &mut Inked<'_>, p: Vec3) {
    let color = rgba(DRAW_COLOR, 1.0);
    let ring = pen.ink.around(p, 8.0, 24, 0.0);
    pen.polyline(&ring, true, 2.0, color);
    pen.disc(p, 2.5, color);
}

/// A box about to be made: a tinted wash with crisp edges.
fn box_outline(fill: &mut Sketch<'_>, pen: &mut Inked<'_>, b: &Aabb) {
    let (lo, hi) = (rect(b, b.min.z), rect(b, b.max.z));
    for i in 0..4 {
        let j = (i + 1) % 4;
        fill.quad([lo[i], lo[j], hi[j], hi[i]], rgba(DRAW_COLOR, 0.10));
        pen.line(lo[i], hi[i], 2.0, rgba(DRAW_COLOR, 1.0));
    }
    fill.quad(lo, rgba(DRAW_COLOR, 0.10));
    fill.quad(hi, rgba(DRAW_COLOR, 0.16));
    pen.polyline(&lo, true, 2.0, rgba(DRAW_COLOR, 1.0));
    pen.polyline(&hi, true, 2.0, rgba(DRAW_COLOR, 1.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(id: &str) -> &'static Asset {
        catalog::asset_by_id(id).unwrap()
    }

    #[test]
    fn the_grid_is_the_finest_step_wide_enough_on_screen() {
        assert_eq!(grid_step(0.001, GRID_PX), 0.1);
        assert_eq!(grid_step(0.02, GRID_PX), 0.5, "0.28 m would be too fine");
        assert_eq!(grid_step(0.05, GRID_PX), 1.0);
        assert_eq!(
            grid_step(50.0, GRID_PX),
            10.0,
            "never coarser than the last"
        );
        assert!(grid_step(0.02, HEIGHT_PX) < grid_step(0.02, GRID_PX));
    }

    #[test]
    fn a_rectangle_is_its_own_footprint() {
        let b = footprint(
            asset("slab"),
            Vec3::new(2.0, 1.0, 3.0),
            Vec3::new(-1.0, 5.0, 3.0),
        );
        assert_eq!(b.min, Vec3::new(-1.0, 1.0, 3.0));
        assert_eq!(b.max, Vec3::new(2.0, 5.0, 3.0));
        let up = extrude(asset("slab"), b, 0.5);
        assert_eq!((up.min.z, up.max.z), (3.0, 3.5));
        let down = extrude(asset("slab"), b, -0.5);
        assert_eq!((down.min.z, down.max.z), (2.5, 3.0));
    }

    #[test]
    fn lines_points_and_zero_heights_take_the_standard_size() {
        let wall = asset("wall");
        // A wall drawn as a line along X: 200 mm thick about it.
        let b = footprint(wall, Vec3::new(0.0, 2.0, 0.0), Vec3::new(4.0, 2.0, 0.0));
        assert!((b.min.y - 1.9).abs() < 1e-12 && (b.max.y - 2.1).abs() < 1e-12);
        assert_eq!((b.min.x, b.max.x), (0.0, 4.0));
        assert_eq!(extrude(wall, b, 0.0).size().z, 3.0, "standard height");
        // A column drawn as a point: its standard 400 × 400 about it.
        let column = asset("column");
        let p = Vec3::new(1.0, 1.0, 0.0);
        let b = extrude(column, footprint(column, p, p), 0.0);
        assert!((b.size() - Vec3::new(0.4, 0.4, 3.0)).length() < 1e-12);
        assert_eq!(b.center().truncate(), p.truncate());
    }

    #[test]
    fn every_drawable_is_in_the_catalog() {
        for (id, _) in DRAWABLE {
            assert!(catalog::asset_by_id(id).is_some(), "{id}");
        }
    }
}
