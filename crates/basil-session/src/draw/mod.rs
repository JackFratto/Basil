//! The Draw tool: shape a new element in three clicks, like a build mode in a game. The first
//! click sets a corner on whatever is under the pointer (an element, the terrain or the ground),
//! the second the opposite corner of the footprint on that level, the third the height.
//!
//! Points go where the pointer is. With snapping on
//! ([`Session::set_snapping`]), they click onto other elements' corners, edge midpoints and face
//! centers within [`SNAP_PX`](basil_core::snap::SNAP_PX), else onto a grid drawn around the
//! pointer. The grid's cell is the smallest of [`GRID_STEPS`] that is at least [`GRID_PX`] wide on
//! screen there, so zooming in draws finer; it is fixed for the rest of the draw at the first
//! click, and lines up with that corner. Esc cancels at any step.
//!
//! A footprint drawn as a line takes the element's minimum width, its thinnest standard side
//! (a wall's 200 mm, a slab's 250 mm), centered on the line; one drawn as a point takes that
//! width both ways (a 400 × 400 column); and a height left at zero takes its standard height (a
//! slab's thickness). The outline always shows what a click would make.
//!
//! A pad on the terrain ([`DrawKind::Terrain`], see [`terrain`]) is drawn the same way in two
//! steps: an outline of as many points as it takes, a smooth curve through them, then its level.

pub mod terrain;

use crate::catalog::{self, Asset};
use crate::{GizmoReadout, Session, signed_length, surface_normal};
use basil_core::camera::{CameraObservation, Viewport};
use basil_core::geom::Ray;
use basil_core::manipulator::MIN_SIZE;
use basil_core::sketch::{FlatTri, Pen, Sketch, rgba};
use basil_core::snap::{self, Freedom, Snap, SnapKind, SnapPoint};
use basil_core::{Aabb, EngineError, EntityId, Pose, Vec3};

/// Grid cells (meters) the Draw tool snaps to, finest first.
pub const GRID_STEPS: [f64; 7] = [0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0];
/// A footprint's grid cell is at least this wide on screen (px).
pub const GRID_PX: f64 = 14.0;
/// A height is one drag along a line, so its steps can be finer: at least this tall (px).
pub const HEIGHT_PX: f64 = 8.0;
/// Drawn freely, a side (or height) shorter than this on screen (px) counts as none: nobody
/// draws a line perfectly straight by hand.
const FLAT_PX: f64 = 5.0;
/// How many cells the grid reaches out from the pointer, fading away.
const GRID_REACH: i32 = 6;
/// The width of an outline being drawn (px).
const STROKE: f64 = 1.5;
/// The radius of a point on it (px).
const POINT_PX: f64 = 3.0;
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

/// What the Draw tool makes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DrawKind {
    /// A catalog element, drawn to size as a box in three clicks.
    Element(&'static Asset),
    /// Ground in this color (sRGB): a curved outline raised to a level.
    Terrain { color: [f32; 3] },
}

impl DrawKind {
    /// The steps, in order.
    pub fn steps(self) -> &'static [DrawStep] {
        match self {
            DrawKind::Element(_) => &[DrawStep::Corner, DrawStep::Footprint, DrawStep::Height],
            DrawKind::Terrain { .. } => &[DrawStep::Outline, DrawStep::Level],
        }
    }

    /// The element it draws, if it draws one.
    pub fn asset(self) -> Option<&'static Asset> {
        match self {
            DrawKind::Element(a) => Some(a),
            DrawKind::Terrain { .. } => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            DrawKind::Element(a) => a.name,
            DrawKind::Terrain { .. } => "Terrain",
        }
    }
}

/// Which click the Draw tool is waiting for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DrawStep {
    /// The first corner.
    Corner,
    /// The opposite corner of the footprint.
    Footprint,
    /// The height.
    Height,
    /// Terrain: the outline's points, until it closes.
    Outline,
    /// Terrain: its level.
    Level,
}

impl DrawStep {
    /// Its place among its kind's [`steps`](DrawKind::steps), from 1.
    pub fn number(self) -> usize {
        match self {
            DrawStep::Corner | DrawStep::Outline => 1,
            DrawStep::Footprint | DrawStep::Level => 2,
            DrawStep::Height => 3,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            DrawStep::Corner => "Corner",
            DrawStep::Footprint => "Size",
            DrawStep::Height => "Height",
            DrawStep::Outline => "Outline",
            DrawStep::Level => "Level",
        }
    }
}

/// The Draw tool as hosts show it ([`Session::draw_state`]).
#[derive(Clone, Debug, PartialEq)]
pub struct DrawState {
    /// What it draws.
    pub kind: DrawKind,
    /// The click it is waiting for.
    pub step: DrawStep,
    /// The grid cell it snaps to now, with snapping on (meters): across the footprint or outline, then up the
    /// height (a pad's level steps by [`PAD_STEP`](terrain::PAD_STEP), or a sheet of card).
    pub grid: f64,
    /// The point under the pointer, snapped if snapping is on: where the next click goes.
    pub point: Option<Vec3>,
    /// The box drawn so far: flat while sizing the footprint, then the element the third
    /// click would make. Terrain: the outline's extent, then up to its level.
    pub bounds: Option<Aabb>,
    /// Terrain: the outline a click would close (through the points so far and the pointer),
    /// on its level, then at its top.
    pub outline: Vec<Vec3>,
    /// Terrain: the points placed so far.
    pub points: usize,
}

impl DrawState {
    /// The element it draws, if it draws one.
    pub fn asset(&self) -> Option<&'static Asset> {
        self.kind.asset()
    }
}

/// The Draw tool in progress.
#[derive(Clone, Debug)]
pub(crate) struct Drawing {
    kind: DrawKind,
    stage: Stage,
}

impl Drawing {
    pub(crate) fn kind_mut(&mut self) -> &mut DrawKind {
        &mut self.kind
    }
}

#[derive(Clone, Debug)]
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
    /// Terrain: the outline's points so far, on the first one's level (`start`: where the first
    /// goes, until it is placed), where the next would go, and whether a click there closes it.
    Outline {
        start: Option<Spot>,
        points: Vec<(Vec3, bool)>,
        next: Option<Vec3>,
        closes: bool,
    },
    /// Terrain: the outline closed, waiting for its top, up the vertical through the first point.
    Level {
        start: Spot,
        points: Vec<[f64; 2]>,
        corners: Vec<bool>,
        top: f64,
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

/// The narrowest an element is drawn: its thinnest standard side (meters).
pub fn min_width(asset: &Asset) -> f64 {
    asset.size.into_iter().fold(f64::INFINITY, f64::min)
}

/// The flat footprint from corner `a` to `b` (on `a`'s level). Where it has no width (a line,
/// or a point), it takes the asset's [`min_width`], centered on the line or point.
pub fn footprint(asset: &Asset, a: Vec3, b: Vec3) -> Aabb {
    let thin = min_width(asset);
    let (mut lo, mut hi) = (a.min(b), a.max(b));
    lo.z = a.z;
    hi.z = a.z;
    let widen = |lo: &mut f64, hi: &mut f64, size: f64| {
        let c = (*lo + *hi) * 0.5;
        *lo = c - size * 0.5;
        *hi = c + size * 0.5;
    };
    if hi.x - lo.x < MIN_SIZE {
        widen(&mut lo.x, &mut hi.x, thin);
    }
    if hi.y - lo.y < MIN_SIZE {
        widen(&mut lo.y, &mut hi.y, thin);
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
    /// Start the Draw tool with what it drew last (a floor slab at first).
    pub fn begin_draw(&mut self) {
        if self.drawing.is_none() {
            self.start_drawing(self.last_draw);
        }
    }

    /// Start (or switch) the Draw tool to draw a [`catalog`] asset, from its first corner.
    /// False if there's no asset with that id.
    pub fn begin_draw_asset(&mut self, id: &str) -> bool {
        let Some(asset) = catalog::asset_by_id(id) else {
            return false;
        };
        self.start_drawing(DrawKind::Element(asset));
        true
    }

    /// Start (or switch) the Draw tool to draw terrain, in `color` (sRGB) or else the last one
    /// chosen.
    pub fn begin_draw_terrain(&mut self, color: Option<[f32; 3]>) {
        if let Some(c) = color {
            self.terrain_color = c.map(|v| v.clamp(0.0, 1.0));
        }
        let color = self.terrain_color;
        match &mut self.drawing {
            // Already drawing terrain: keep the outline, change its color.
            Some(d) if matches!(d.kind, DrawKind::Terrain { .. }) => {
                d.kind = DrawKind::Terrain { color };
                self.last_draw = d.kind;
                self.outbox.changes.tool = true;
                self.engine.request_redraw();
            }
            _ => self.start_drawing(DrawKind::Terrain { color }),
        }
    }

    /// The color terrain is drawn in next (sRGB).
    pub fn terrain_color(&self) -> [f32; 3] {
        self.terrain_color
    }

    fn start_drawing(&mut self, kind: DrawKind) {
        self.cancel_route();
        self.cancel_insert();
        self.cancel_brush();
        self.finish_drag();
        self.last_draw = kind;
        self.set_hover(None, None);
        self.handle_hover = None;
        let stage = match kind {
            DrawKind::Element(_) => Stage::Corner { at: None },
            DrawKind::Terrain { .. } => Stage::Outline {
                start: None,
                points: Vec::new(),
                next: None,
                closes: false,
            },
        };
        self.drawing = Some(Drawing { kind, stage });
        self.update_draw();
        self.outbox.changes.tool = true;
        self.outbox.changes.cursor = true;
        self.engine.request_redraw();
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
        let d = self.drawing.as_ref()?;
        let state = |step, grid, point, bounds| DrawState {
            kind: d.kind,
            step,
            grid,
            point,
            bounds,
            outline: Vec::new(),
            points: 0,
        };
        let asset = match d.kind {
            DrawKind::Element(a) => a,
            DrawKind::Terrain { .. } => return terrain::state(d.kind, &d.stage, self.ground_style),
        };
        Some(match d.stage {
            Stage::Corner { at } => state(
                DrawStep::Corner,
                at.map_or(GRID_STEPS[2], |s| s.grid),
                at.map(|s| s.point),
                None,
            ),
            Stage::Footprint { start, corner } => state(
                DrawStep::Footprint,
                start.grid,
                corner,
                corner.map(|c| footprint(asset, start.point, c)),
            ),
            Stage::Height {
                footprint,
                corner,
                grid,
                height: h,
                ..
            } => state(
                DrawStep::Height,
                grid,
                Some(corner + Vec3::Z * height(asset, h)),
                Some(extrude(asset, footprint, h)),
            ),
            Stage::Outline { .. } | Stage::Level { .. } => return None,
        })
    }

    /// A click at (`x`, `y`) with the Draw tool: set the corner, the footprint or the height.
    /// The third click adds the element (one undoable step) and selects it, and the tool
    /// starts over for the next one. Returns the new element's id after the third click.
    pub fn draw_click(&mut self, x: f64, y: f64) -> Result<Option<EntityId>, EngineError> {
        let Some(mut d) = self.drawing.clone() else {
            return Ok(None);
        };
        let asset = match d.kind {
            DrawKind::Element(a) => a,
            DrawKind::Terrain { color } => {
                self.terrain_click(d, color, x, y)?;
                return Ok(None);
            }
        };
        match d.stage.clone() {
            Stage::Corner { .. } => {
                let Some((start, _)) = self.draw_start(x, y) else {
                    return Ok(None);
                };
                d.stage = Stage::Footprint {
                    start,
                    corner: None,
                };
            }
            Stage::Footprint { start, .. } => {
                let Some((corner, _)) = self.draw_opposite(&start, x, y) else {
                    return Ok(None);
                };
                let (obs, vp) = (self.engine.observe(), self.engine.viewport());
                d.stage = Stage::Height {
                    start,
                    footprint: footprint(asset, start.point, corner),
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
                let (height, _) = self.draw_height(corner, grid, x, y);
                let b = extrude(asset, footprint, height);
                let pose = Pose {
                    origin: b.center(),
                    rotation: glam::DQuat::IDENTITY,
                    size: b.size(),
                };
                let id = self.add_element(asset, pose, start.host, "Draw")?;
                self.select(Some(id));
                d.stage = Stage::Corner { at: None };
                self.drawing = Some(d);
                self.update_draw();
                self.outbox.changes.tool = true;
                return Ok(Some(id));
            }
            Stage::Outline { .. } | Stage::Level { .. } => {}
        }
        self.drawing = Some(d);
        self.update_draw();
        self.outbox.changes.tool = true;
        self.engine.request_redraw();
        Ok(None)
    }

    /// Follow the pointer (or the camera under it) with the step in progress.
    pub(crate) fn update_draw(&mut self) {
        let Some(mut d) = self.drawing.clone() else {
            return;
        };
        let at = self.pointer.at;
        let snap = match &mut d.stage {
            stage @ (Stage::Outline { .. } | Stage::Level { .. }) => self.follow_terrain(stage, at),
            Stage::Corner { at: spot } => {
                let found = at.and_then(|(x, y)| self.draw_start(x, y));
                *spot = found.map(|f| f.0);
                found.and_then(|f| f.1)
            }
            Stage::Footprint { start, corner } => {
                // Off the level (looking along it), the corner stays where it was.
                match at.and_then(|(x, y)| self.draw_opposite(start, x, y)) {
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
                    let (h, snap) = self.draw_height(*corner, *grid, x, y);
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
        let ground = scene.terrain().and_then(|g| g.raycast_ground(&ray));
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
    fn draw_start(&self, x: f64, y: f64) -> Option<(Spot, Option<Snap>)> {
        Some(self.start_on(self.surface_at(x, y)?, x, y))
    }

    /// The same for the first point of a pad, which goes on the ground as it is drawn: on card, on
    /// the sheet under the pointer.
    fn pad_start(&self, x: f64, y: f64) -> Option<(Spot, Option<Snap>)> {
        let (p, normal, host) = self.surface_at(x, y)?;
        let ground = host.is_none().then(|| self.ground_point(x, y)).flatten();
        Some(self.start_on((ground.unwrap_or(p), normal, host), x, y))
    }

    /// The spot for the surface point, normal and element under the pointer at (`x`, `y`).
    fn start_on(
        &self,
        (p, normal, host): (Vec3, Vec3, Option<EntityId>),
        x: f64,
        y: f64,
    ) -> (Spot, Option<Snap>) {
        let (obs, vp) = (self.engine.observe(), self.engine.viewport());
        let grid = grid_step(obs.pixel_size(p, &vp), GRID_PX);
        let spot = |point: Vec3, host: Option<EntityId>| Spot { point, host, grid };
        if !self.snaps() {
            return (spot(p, host), None);
        }
        let facing = if normal.dot(obs.screen_ray(x, y, &vp).dir) > 0.0 {
            -normal
        } else {
            normal
        };
        let targets = self.snap_targets(&[]);
        if let Some(s) = snap::find_at_pointer(p, facing, &targets, &obs, &vp) {
            return (spot(s.target.point, host.or(Some(s.entity))), Some(s));
        }
        let r = |v: f64| round_from(v, 0.0, grid);
        let z = if normal.z > 0.7 { p.z } else { r(p.z) };
        (spot(Vec3::new(r(p.x), r(p.y), z), host), None)
    }

    /// Where the opposite corner goes for the pointer at (`x`, `y`): on the start's level, onto
    /// a snap point lined up with it, else onto the start's grid. `None` looking along the level.
    fn draw_corner(&self, start: &Spot, x: f64, y: f64) -> Option<(Vec3, Option<Snap>)> {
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
        if !self.snaps() {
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

    /// Where a footprint's opposite corner goes: [`draw_corner`](Self::draw_corner), its short side
    /// left out when it is drawn as a line by hand.
    fn draw_opposite(&self, start: &Spot, x: f64, y: f64) -> Option<(Vec3, Option<Snap>)> {
        let (mut p, snap) = self.draw_corner(start, x, y)?;
        if !self.snaps() {
            let flat = FLAT_PX * self.engine.observe().pixel_size(p, &self.engine.viewport());
            for i in 0..2 {
                if (p[i] - start.point[i]).abs() < flat {
                    p[i] = start.point[i];
                }
            }
        }
        Some((p, snap))
    }

    /// The height for the pointer at (`x`, `y`): up the vertical through `corner` to the point
    /// nearest the pointer's ray (looking nearly straight down, as far as the pointer is above
    /// the corner on screen), onto a snap point level with it, else onto the `grid`.
    fn draw_height(&self, corner: Vec3, grid: f64, x: f64, y: f64) -> (f64, Option<Snap>) {
        let (obs, vp) = (self.engine.observe(), self.engine.viewport());
        let ray = obs.screen_ray(x, y, &vp);
        let raw = line_param(corner, Vec3::Z, &ray)
            .or_else(|| {
                let (_, cy) = obs.project_to_screen(corner, &vp)?;
                Some((cy - y) * obs.pixel_size(corner, &vp))
            })
            .unwrap_or(0.0);
        if !self.snaps() {
            let flat = raw.abs() < FLAT_PX * obs.pixel_size(corner, &vp);
            return (if flat { 0.0 } else { raw }, None);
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

    /// The readout beside the pointer: the grid while snapping, then the footprint's sides, then the height.
    pub(crate) fn draw_readout(&self) -> Option<GizmoReadout> {
        let d = self.drawing.as_ref()?;
        let state = self.draw_state()?;
        let (x, y) = self.pointer.at?;
        let len = crate::annotate::format_length;
        let asset = match d.kind {
            DrawKind::Element(a) => a,
            DrawKind::Terrain { .. } => {
                let (text, axis) =
                    terrain::readout(&d.stage, &state, self.ground_style, self.snaps())?;
                return Some(GizmoReadout { text, axis, x, y });
            }
        };
        let (text, axis) = match (&d.stage, state.bounds) {
            (Stage::Corner { .. }, _) if self.snaps() => {
                (format!("{} grid", len(state.grid)), None)
            }
            (Stage::Footprint { .. }, Some(b)) => {
                let s = b.size();
                (format!("{} \u{d7} {}", len(s.x), len(s.y)), None)
            }
            (Stage::Height { height: h, .. }, _) => {
                (format!("H {}", signed_length(height(asset, *h))), Some(2))
            }
            _ => return None,
        };
        Some(GizmoReadout { text, axis, x, y })
    }

    /// The Draw tool's overlay: the grid around the pointer while snapping and washes of what is being
    /// made, and in `pen`, its outline so far with markers on top.
    pub(crate) fn draw_layers(
        &self,
        obs: &CameraObservation,
        vp: &Viewport,
        pen: &mut Pen<'_>,
    ) -> Vec<Vec<FlatTri>> {
        let (Some(d), Some(state)) = (self.drawing.as_ref(), self.draw_state()) else {
            return Vec::new();
        };
        let mut grid = Sketch::new(obs, vp);
        let mut fill = Sketch::new(obs, vp);
        let color = |a: f32| rgba(DRAW_COLOR, a);
        // The grid shows only where points would click onto it.
        let mut patch = |center, step| {
            if self.snaps() {
                grid_patch(&mut grid, center, step);
            }
        };
        // Where a point has caught another element's, the snap's box marks it instead.
        let caught = self.snap.map(|s| s.target.point);
        match d.stage.clone() {
            stage @ (Stage::Outline { .. } | Stage::Level { .. }) => {
                if let DrawKind::Terrain { color } = d.kind {
                    let on = terrain::Ground {
                        terrain: self.engine.scene().terrain(),
                        style: self.ground_style,
                        sides: self.pad_sides,
                        snapping: self.snaps(),
                        caught,
                    };
                    terrain::sketch(&stage, color, &on, &mut grid, &mut fill, pen);
                }
            }
            Stage::Corner { at } => {
                if let Some(s) = at {
                    patch(s.point, s.grid);
                    marker(pen, s.point, caught);
                }
            }
            Stage::Footprint { start, corner } => {
                if let (Some(c), Some(b)) = (corner, state.bounds) {
                    patch(c, start.grid);
                    let q = rect(&b, b.min.z);
                    fill.quad(q, color(0.16));
                    pen.polyline(&q, true, STROKE, color(1.0));
                    marker(pen, c, caught);
                }
                pen.disc(start.point, POINT_PX, color(1.0));
            }
            Stage::Height {
                corner, grid: g, ..
            } => {
                if let (Some(b), Some(top)) = (state.bounds, state.point) {
                    box_outline(&mut fill, pen, &b);
                    // A ruler up the corner: a tick on every step.
                    let steps = ((top.z - corner.z).abs() / g).round().min(200.0) as i32;
                    let dir = if top.z < corner.z { -1.0 } else { 1.0 };
                    for k in 1..=steps {
                        let p = corner + Vec3::Z * (f64::from(k) * g * dir);
                        let w = pen.pixel(p) * if k % 5 == 0 { 9.0 } else { 5.0 };
                        pen.line(p, p + obs.right * w, 1.0, color(0.9));
                    }
                    pen.line(corner, top, 1.0, color(0.9));
                    marker(pen, top, caught);
                }
            }
        }
        [grid.tris, fill.tris]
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

/// Where the next click goes: a dot in a ring, except on the point a snap `caught`.
fn marker(pen: &mut Pen<'_>, p: Vec3, caught: Option<Vec3>) {
    if caught.is_some_and(|c| c.distance(p) < 1e-6) {
        return;
    }
    let color = rgba(DRAW_COLOR, 1.0);
    pen.ring(p, 7.0, STROKE, color);
    pen.disc(p, 1.5, color);
}

/// A box about to be made: a tinted wash with crisp edges.
fn box_outline(fill: &mut Sketch<'_>, pen: &mut Pen<'_>, b: &Aabb) {
    let (lo, hi) = (rect(b, b.min.z), rect(b, b.max.z));
    for i in 0..4 {
        let j = (i + 1) % 4;
        fill.quad([lo[i], lo[j], hi[j], hi[i]], rgba(DRAW_COLOR, 0.10));
        pen.line(lo[i], hi[i], STROKE, rgba(DRAW_COLOR, 1.0));
    }
    fill.quad(lo, rgba(DRAW_COLOR, 0.10));
    fill.quad(hi, rgba(DRAW_COLOR, 0.16));
    pen.polyline(&lo, true, STROKE, rgba(DRAW_COLOR, 1.0));
    pen.polyline(&hi, true, STROKE, rgba(DRAW_COLOR, 1.0));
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
    fn lines_and_points_are_as_narrow_as_the_element_goes() {
        // A floor or a roof drawn as a line is a strip as wide as it is thick, not a 6 m slab.
        for id in ["slab", "roof", "block", "beam"] {
            let a = asset(id);
            let b = footprint(a, Vec3::ZERO, Vec3::new(0.0, 5.0, 0.0));
            assert!((b.size().x - min_width(a)).abs() < 1e-12, "{id}: {b:?}");
            assert_eq!(b.size().y, 5.0, "{id}");
            assert!(min_width(a) <= 1.0, "{id}");
            let p = footprint(a, Vec3::ZERO, Vec3::ZERO);
            assert!((p.size().x - min_width(a)).abs() < 1e-12, "{id}");
            assert!((p.size().y - min_width(a)).abs() < 1e-12, "{id}");
        }
        assert_eq!(min_width(asset("slab")), 0.25);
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
    fn steps_are_numbered_within_their_kind() {
        for kind in [
            DrawKind::Element(asset("wall")),
            DrawKind::Terrain { color: [0.0; 3] },
        ] {
            for (i, step) in kind.steps().iter().enumerate() {
                assert_eq!(step.number(), i + 1, "{step:?}");
            }
        }
    }

    #[test]
    fn every_drawable_is_in_the_catalog() {
        for (id, _) in DRAWABLE {
            assert!(catalog::asset_by_id(id).is_some(), "{id}");
        }
    }
}
