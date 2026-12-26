//! Terrain brushes: drag over the ground to shape it under a round, soft brush, whose effect
//! fades from its middle to nothing at its ring.
//!
//! - **Raise** and **Lower** move the ground by the brush's strength at its middle with every
//!   dab: a click is one, and a drag leaves them close enough to overlap into an even ridge.
//! - **Smooth** relaxes the ground toward the average around it.
//! - **Flatten** pulls it toward the level where the stroke started.
//! - **Paint** recolors it, up to the ring.
//!
//! While the ground is drawn as card, Raise, Lower and Flatten work as you would on the model: a
//! stroke lays one more sheet over all of the ground it passes, takes one away, or cuts the ground
//! level with the sheet where it started, with a clean edge along the ring.
//!
//! `[` and `]` change the brush's size, and with Shift its strength. A stroke is one undo step.
//! The ground becomes columns at the first edit (the site's height field, to the millimetre),
//! within that same step.

use crate::ground::{Earthwork, VoxelChange, format_slope};
use crate::{GizmoReadout, Session};
use basil_core::input::PointerButton;
use basil_core::sketch::{Pen, rgba};
use basil_core::voxels::{self, ColumnEdit, EDGE_REACH, Edge, Outlines, Rim, Run, Voxels};
use basil_core::{EngineError, InputEvent, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use ts_rs::TS;

/// The smallest and largest brush radius (meters).
pub const BRUSH_RADIUS: (f64, f64) = (0.5, 25.0);
/// A new brush's radius (meters).
pub const DEFAULT_BRUSH_RADIUS: f64 = 2.0;
/// The strengths a brush steps through, from gentle to strong: `(mm Raise and Lower move the
/// ground by, how much of the way Smooth and Flatten go, in percent)`, each with every dab.
pub const BRUSH_STRENGTHS: [(u32, u32); 7] = [
    (5, 10),
    (10, 20),
    (20, 35),
    (50, 50),
    (100, 70),
    (200, 85),
    (500, 100),
];
/// A new brush's strength, in [`BRUSH_STRENGTHS`].
pub const DEFAULT_BRUSH_STRENGTH: usize = 3;
/// sRGB of the brush's ring.
const BRUSH_COLOR: [f32; 3] = [0.0, 0.50, 0.80];

/// What a brush does to the ground under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum BrushKind {
    Paint,
    Raise,
    Lower,
    Smooth,
    Flatten,
}

impl BrushKind {
    pub const ALL: [BrushKind; 5] = [
        BrushKind::Paint,
        BrushKind::Raise,
        BrushKind::Lower,
        BrushKind::Smooth,
        BrushKind::Flatten,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BrushKind::Paint => "Paint",
            BrushKind::Raise => "Raise",
            BrushKind::Lower => "Lower",
            BrushKind::Smooth => "Smooth",
            BrushKind::Flatten => "Flatten",
        }
    }

    /// `"paint"`, `"raise"`, ...
    pub fn id(self) -> &'static str {
        match self {
            BrushKind::Paint => "paint",
            BrushKind::Raise => "raise",
            BrushKind::Lower => "lower",
            BrushKind::Smooth => "smooth",
            BrushKind::Flatten => "flatten",
        }
    }
}

/// The brush as hosts show it ([`Session::brush_state`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushState {
    pub kind: BrushKind,
    /// Meters.
    pub radius: f64,
    /// `(mm, percent)`: see [`BRUSH_STRENGTHS`].
    pub strength: (u32, u32),
    /// Where it is on the ground, if over it.
    pub at: Option<Vec3>,
    /// How steep the ground is there (rise over run).
    pub slope: Option<f64>,
    /// A stroke is under way.
    pub stroking: bool,
    /// What Paint paints with (sRGB).
    pub color: [f32; 3],
    /// It lays, takes away or cuts whole sheets of card.
    pub sheets: bool,
}

impl BrushState {
    /// "50 mm" a dab, or "50%" of the way; none for one without a strength: Paint, and those
    /// that work in whole sheets.
    pub fn strength_label(&self) -> Option<String> {
        let (mm, percent) = self.strength;
        match self.kind {
            _ if self.sheets => None,
            BrushKind::Paint => None,
            BrushKind::Raise | BrushKind::Lower => Some(format!("{mm} mm")),
            BrushKind::Smooth | BrushKind::Flatten => Some(format!("{percent}%")),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Brush {
    kind: BrushKind,
    at: Option<Vec3>,
    stroke: Option<Stroke>,
}

#[derive(Debug)]
struct Stroke {
    change: VoxelChange,
    /// The height of each column this stroke has moved (mm), finer than the ground keeps it, so
    /// that many gentle dabs add up exactly.
    heights: HashMap<u32, f64>,
    /// The ground's height where it started (mm), or on card its sheet's: what Flatten pulls
    /// toward.
    level: f64,
    /// How far inside its outline each column near it is (meters; below zero, outside), for a
    /// brush that leaves one ([`outlined`]).
    inside: HashMap<u32, f64>,
    /// Where the last dab was.
    last: Vec3,
}

/// Whether a stroke of `kind` changes the ground the same all the way to its ring, and so leaves
/// an outline, with the ground drawn as card (`card`) or not.
fn outlined(kind: BrushKind, card: bool) -> bool {
    kind == BrushKind::Paint || (card && kind != BrushKind::Smooth)
}

/// How much of the brush's effect there is `distance` from its middle: all of it there, easing
/// (half a cosine) to none at its ring.
fn falloff(distance: f64, radius: f64) -> f64 {
    let t = (distance / radius).clamp(0.0, 1.0);
    0.5 + 0.5 * (t * std::f64::consts::PI).cos()
}

/// A column under the brush, and how much of its effect reaches it.
#[derive(Clone, Copy)]
struct Touched {
    column: u32,
    row: u32,
    distance: f64,
    weight: f64,
}

/// The columns whose middles are within `radius` of the way from `a` to `b` (in plan).
fn columns_near(v: &Voxels, a: Vec3, b: Vec3, radius: f64) -> Vec<Touched> {
    let s = v.size;
    let lo = |c: f64, o: f64| ((c - radius - o) / s).floor().max(0.0) as u32;
    let hi = |c: f64, o: f64, n: u32| (((c + radius - o) / s).floor().max(0.0) as u32).min(n - 1);
    let (i0, i1) = (
        lo(a.x.min(b.x), v.origin[0]),
        hi(a.x.max(b.x), v.origin[0], v.columns),
    );
    let (j0, j1) = (
        lo(a.y.min(b.y), v.origin[1]),
        hi(a.y.max(b.y), v.origin[1], v.rows),
    );
    let way = (b - a).truncate();
    let length2 = way.length_squared().max(1e-12);
    let mut out = Vec::new();
    for row in j0..=j1 {
        for column in i0..=i1 {
            let [x, y] = v.center(column, row);
            let from = Vec3::new(x, y, 0.0).truncate() - a.truncate();
            let distance = (from - way * (from.dot(way) / length2).clamp(0.0, 1.0)).length();
            if distance <= radius {
                out.push(Touched {
                    column,
                    row,
                    distance,
                    weight: falloff(distance, radius),
                });
            }
        }
    }
    out
}

/// The ground's average height (mm) in the square reaching `reach` columns around each of
/// `near`, from `height`. Sums are shared (a summed-area table), so a wide brush costs no more a
/// column than a narrow one.
fn averages(
    v: &Voxels,
    near: &[Touched],
    reach: u32,
    height: impl Fn(u32, u32) -> f64,
) -> Vec<f64> {
    let span = |f: fn(&Touched) -> u32, n: u32| {
        let (lo, hi) = near
            .iter()
            .map(f)
            .fold((u32::MAX, 0), |(lo, hi), c| (lo.min(c), hi.max(c)));
        (lo.saturating_sub(reach), (hi + reach).min(n - 1))
    };
    if near.is_empty() {
        return Vec::new();
    }
    let ((i0, i1), (j0, j1)) = (span(|t| t.column, v.columns), span(|t| t.row, v.rows));
    let wide = (i1 - i0 + 2) as usize;
    // `sums[a, b]` is the sum of everything south-west of it.
    let mut sums = vec![0.0; wide * (j1 - j0 + 2) as usize];
    for j in j0..=j1 {
        let mut along = 0.0;
        for i in i0..=i1 {
            along += height(i, j);
            let at = (j - j0 + 1) as usize * wide + (i - i0 + 1) as usize;
            sums[at] = sums[at - wide] + along;
        }
    }
    near.iter()
        .map(|t| {
            let (a0, a1) = (
                t.column.saturating_sub(reach).max(i0),
                (t.column + reach).min(i1),
            );
            let (b0, b1) = (t.row.saturating_sub(reach).max(j0), (t.row + reach).min(j1));
            let at = |a: u32, b: u32| sums[(b - j0) as usize * wide + (a - i0) as usize];
            let sum = at(a1 + 1, b1 + 1) - at(a0, b1 + 1) - at(a1 + 1, b0) + at(a0, b0);
            sum / f64::from((a1 - a0 + 1) * (b1 - b0 + 1))
        })
        .collect()
}

impl Session {
    /// Start a brush (or switch to another), or with the same one on, stop it.
    pub fn toggle_brush(&mut self, kind: BrushKind) {
        if self.brush.as_ref().is_some_and(|b| b.kind == kind) {
            self.cancel_brush();
            return;
        }
        self.cancel_brush();
        self.cancel_draw();
        self.cancel_route();
        self.cancel_insert();
        self.finish_drag();
        self.set_hover(None, None);
        self.handle_hover = None;
        self.brush = Some(Brush {
            kind,
            at: None,
            stroke: None,
        });
        self.update_brush();
        self.outbox.changes.tool = true;
        self.outbox.changes.cursor = true;
        self.engine.request_redraw();
    }

    /// Stop the brush (a stroke under way is kept, as one undo step).
    pub fn cancel_brush(&mut self) {
        self.finish_stroke();
        if self.brush.take().is_some() {
            self.outbox.changes.tool = true;
            self.outbox.changes.cursor = true;
            self.engine.request_redraw();
        }
    }

    pub fn brush_state(&self) -> Option<BrushState> {
        let b = self.brush.as_ref()?;
        Some(BrushState {
            kind: b.kind,
            radius: self.brush_radius,
            strength: BRUSH_STRENGTHS[self.brush_strength],
            at: b.at,
            slope: b
                .at
                .and_then(|p| self.engine.scene().terrain()?.slope_at(p.x, p.y)),
            stroking: b.stroke.is_some(),
            color: self.terrain_color,
            sheets: b.kind != BrushKind::Paint && outlined(b.kind, self.sheet().is_some()),
        })
    }

    /// Set the brush's radius (meters, kept within [`BRUSH_RADIUS`]).
    pub fn set_brush_radius(&mut self, radius: f64) {
        let r = radius.clamp(BRUSH_RADIUS.0, BRUSH_RADIUS.1);
        if (r - self.brush_radius).abs() > 1e-9 {
            self.brush_radius = r;
            self.outbox.changes.tool = true;
            self.engine.request_redraw();
        }
    }

    /// Make the brush a step stronger or gentler ([`BRUSH_STRENGTHS`]).
    pub fn step_brush_strength(&mut self, stronger: bool) {
        let next = if stronger {
            (self.brush_strength + 1).min(BRUSH_STRENGTHS.len() - 1)
        } else {
            self.brush_strength.saturating_sub(1)
        };
        if next != self.brush_strength {
            self.brush_strength = next;
            self.outbox.changes.tool = true;
            self.engine.request_redraw();
        }
    }

    /// The color terrain is drawn and painted in next (sRGB); while drawing terrain, its color
    /// too.
    pub fn set_terrain_color(&mut self, color: [f32; 3]) {
        self.terrain_color = color.map(|c| c.clamp(0.0, 1.0));
        if let Some(d) = &mut self.drawing
            && let crate::DrawKind::Terrain { .. } = d.kind_mut()
        {
            *d.kind_mut() = crate::DrawKind::Terrain {
                color: self.terrain_color,
            };
        }
        self.outbox.changes.tool = true;
        self.engine.request_redraw();
    }

    /// Brush input: a primary press starts a stroke, dragging carries it on, letting go ends it.
    /// `Some` if the event was the brush's.
    pub(crate) fn brush_input(&mut self, event: &InputEvent) -> Option<Result<(), EngineError>> {
        self.brush.as_ref()?;
        match *event {
            InputEvent::PointerDown {
                x,
                y,
                button: PointerButton::Primary,
                modifiers,
            } if !modifiers.alt => {
                let p = self.ground_point(x, y)?;
                let label = self.brush.as_ref()?.kind.label();
                let change = match self.begin_voxel_change(&format!("{label} terrain"), None) {
                    Ok(c) => c,
                    Err(e) => return Some(Err(e)),
                };
                let z = self.ground_style.drawn_at(p.z);
                let level = self.voxels().map_or(0.0, |v| (z - v.origin[2]) * 1000.0);
                if let Some(b) = &mut self.brush {
                    b.stroke = Some(Stroke {
                        change,
                        heights: HashMap::new(),
                        level,
                        inside: HashMap::new(),
                        last: p,
                    });
                    b.at = Some(p);
                }
                self.outbox.changes.tool = true;
                Some(self.dab(p, p))
            }
            InputEvent::PointerMove { x, y, .. }
                if self.brush.as_ref().is_some_and(|b| b.stroke.is_some()) =>
            {
                let p = self.ground_point(x, y)?;
                let brush = self.brush.as_ref()?;
                let (kind, last) = (brush.kind, brush.stroke.as_ref()?.last);
                if let Some(b) = &mut self.brush {
                    b.at = Some(p);
                }
                if outlined(kind, self.sheet().is_some()) {
                    // All the way along the drag, so the outline is as smooth as the drag is.
                    if let Err(e) = self.dab(last, p) {
                        return Some(Err(e));
                    }
                    if let Some(s) = self.brush.as_mut().and_then(|b| b.stroke.as_mut()) {
                        s.last = p;
                    }
                    self.engine.request_redraw();
                    return Some(Ok(()));
                }
                // Dabs exactly a third of the brush apart along the drag, however fast it is: at
                // that spacing their falloffs add up to an even ridge.
                let step = (self.brush_radius / 3.0).max(0.25);
                let way = p - last;
                let length = way.truncate().length();
                let mut last = last;
                for _ in 0..(length / step).floor() as usize {
                    last += way * (step / length);
                    if let Err(e) = self.dab(last, last) {
                        return Some(Err(e));
                    }
                }
                if let Some(s) = self.brush.as_mut().and_then(|b| b.stroke.as_mut()) {
                    s.last = last;
                }
                self.engine.request_redraw();
                Some(Ok(()))
            }
            InputEvent::PointerUp {
                button: PointerButton::Primary,
            } if self.brush.as_ref().is_some_and(|b| b.stroke.is_some()) => {
                self.finish_stroke();
                Some(Ok(()))
            }
            InputEvent::Blur => {
                self.finish_stroke();
                None
            }
            _ => None,
        }
    }

    fn finish_stroke(&mut self) {
        let Some(stroke) = self.brush.as_mut().and_then(|b| b.stroke.take()) else {
            return;
        };
        self.finish_voxel_change(stroke.change);
        self.outbox.changes.tool = true;
    }

    /// How much the stroke under way has raised the ground at (`x`, `y`) by a sheet of card (below
    /// zero, lowered it). It goes where the pointer is on the ground from before it, or its own
    /// edge would push it aside.
    pub(crate) fn stroke_lift(&self, x: f64, y: f64) -> f64 {
        let (Some(b), Some(sheet)) = (&self.brush, self.ground_style.interval()) else {
            return 0.0;
        };
        let by = match b.kind {
            BrushKind::Raise => sheet,
            BrushKind::Lower => -sheet,
            _ => return 0.0,
        };
        let passed = b.stroke.as_ref().is_some_and(|s| {
            self.voxels()
                .and_then(|v| Some((v, v.cell_at(x, y)?)))
                .and_then(|(v, (i, j))| s.inside.get(&(v.index(i, j) as u32)))
                .is_some_and(|inside| *inside >= 0.0)
        });
        if passed { by } else { 0.0 }
    }

    /// Follow the pointer with the brush's ring.
    pub(crate) fn update_brush(&mut self) {
        if self.brush.as_ref().is_none_or(|b| b.stroke.is_some()) {
            return;
        }
        let at = self.pointer.at.and_then(|(x, y)| self.ground_point(x, y));
        if let Some(b) = &mut self.brush
            && b.at != at
        {
            b.at = at;
            self.engine.request_redraw();
        }
    }

    /// The change the stroke under way is making.
    pub(crate) fn stroke_change(&self) -> Option<&VoxelChange> {
        Some(&self.brush.as_ref()?.stroke.as_ref()?.change)
    }

    /// The height of a sheet (mm), if the ground is drawn as card.
    fn sheet(&self) -> Option<i32> {
        let meters = self.ground_style.interval()?;
        Some((meters * 1000.0).round() as i32)
    }

    /// One dab of the stroke, on the way from `from` to `p`.
    fn dab(&mut self, from: Vec3, p: Vec3) -> Result<(), EngineError> {
        let radius = self.brush_radius;
        let sheet = self.sheet();
        let (mm, percent) = BRUSH_STRENGTHS[self.brush_strength];
        let (step, pull) = (f64::from(mm), f64::from(percent) / 100.0);
        let paint = self.material_for(self.terrain_color);
        let Some((kind, mut stroke)) = self
            .brush
            .as_mut()
            .and_then(|b| Some((b.kind, b.stroke.take()?)))
        else {
            return Ok(());
        };
        let mut edits = Vec::new();
        let mut materials = None;
        if let Some(v) = self.voxels() {
            let index = |i: u32, j: u32| v.index(i, j) as u32;
            if outlined(kind, sheet.is_some()) {
                let (material, palette) = paint;
                if kind == BrushKind::Paint {
                    materials = palette;
                }
                let change = |runs: &[Run]| {
                    let top = runs.last().map_or(0, Run::top);
                    match (kind, sheet.unwrap_or(0)) {
                        (BrushKind::Raise, sheet) => voxels::moved_to(runs, top + sheet),
                        (BrushKind::Lower, sheet) => voxels::moved_to(runs, top - sheet),
                        (BrushKind::Flatten, _) => {
                            voxels::moved_to(runs, stroke.level.round() as i32)
                        }
                        _ => voxels::painted(runs, material),
                    }
                };
                for t in columns_near(v, from, p, radius + EDGE_REACH) {
                    let index = index(t.column, t.row);
                    let inside = stroke
                        .inside
                        .entry(index)
                        .and_modify(|d| *d = d.max(radius - t.distance))
                        .or_insert(radius - t.distance);
                    let (runs, was) = stroke.change.was(v, index);
                    // Inside, what was painted, or was cut before it was made level, is gone.
                    let kept = |e: Option<Edge>, over: BrushKind| {
                        e.filter(|_| *inside < 0.0 || kind != over)
                    };
                    let edges = if kind == BrushKind::Paint {
                        let paint = Edge::new(*inside, Rim::Paint);
                        Outlines {
                            paint: Edge::nearer(paint, kept(was.paint, BrushKind::Paint)),
                            ..was
                        }
                    } else {
                        let shape = Edge::new(*inside, Rim::Cut);
                        Outlines {
                            shape: Edge::nearer(shape, kept(was.shape, BrushKind::Flatten)),
                            ..was
                        }
                    };
                    edits.push(ColumnEdit {
                        index,
                        runs: if *inside >= 0.0 {
                            change(runs)
                        } else {
                            runs.to_vec()
                        },
                        edges,
                    });
                }
            } else {
                let near = columns_near(v, p, p, radius);
                let height = |i: u32, j: u32| {
                    stroke
                        .heights
                        .get(&index(i, j))
                        .copied()
                        .unwrap_or_else(|| f64::from(v.top(i, j).unwrap_or(0)))
                };
                // Smooth looks a quarter of the brush around, so a large one irons out large
                // bumps and a small one leaves them.
                let around = if kind == BrushKind::Smooth {
                    let reach = ((radius / 4.0 / v.size).round() as u32).max(1);
                    averages(v, &near, reach, height)
                } else {
                    Vec::new()
                };
                let moved: Vec<(u32, f64)> = near
                    .iter()
                    .enumerate()
                    .map(|(k, t)| {
                        let h = height(t.column, t.row);
                        let by = match kind {
                            BrushKind::Raise => step,
                            BrushKind::Lower => -step,
                            BrushKind::Flatten => (stroke.level - h) * pull,
                            _ => (around[k] - h) * pull,
                        };
                        (index(t.column, t.row), h + by * t.weight)
                    })
                    .collect();
                for (index, h) in moved {
                    stroke.heights.insert(index, h);
                    let was = v.edges.get(&index).copied().unwrap_or_default();
                    edits.push(ColumnEdit {
                        index,
                        runs: voxels::moved_to(&v.runs[index as usize], h.round() as i32),
                        // (Smooth takes the edge off whatever it passes.)
                        edges: Outlines {
                            shape: was.shape.filter(|_| kind != BrushKind::Smooth),
                            ..was
                        },
                    });
                }
            }
        }
        let result = self.apply_voxels(&mut stroke.change, edits, materials);
        if let Some(b) = &mut self.brush {
            b.stroke = Some(stroke);
        }
        result
    }

    /// The brush's ring on the ground, and a dot at its middle. On card it lies flat on the sheet
    /// under the pointer. Elsewhere it leans with the ground around it, evenly: it doesn't follow
    /// every edge it passes over, which would tear it.
    pub(crate) fn sketch_brush(&self, pen: &mut Pen<'_>) {
        const POINTS: u32 = 64;
        let (Some(b), Some(t)) = (self.brush.as_ref(), self.engine.scene().terrain()) else {
            return;
        };
        let Some(c) = b.at else {
            return;
        };
        let around: Vec<(f64, f64)> = (0..POINTS)
            .map(|k| (f64::from(k) * std::f64::consts::TAU / f64::from(POINTS)).sin_cos())
            .collect();
        let r = self.brush_radius;
        let (mut middle, mut east, mut north) = (c.z, 0.0, 0.0);
        if self.sheet().is_none() {
            // The plane nearest to the heights around the ring.
            let share = 1.0 / f64::from(POINTS);
            middle = 0.0;
            for (sin, cos) in &around {
                let z = t.ground_at(c.x + r * cos, c.y + r * sin).unwrap_or(c.z);
                middle += z * share;
                east += 2.0 * z * cos * share;
                north += 2.0 * z * sin * share;
            }
        }
        let ring: Vec<Vec3> = around
            .iter()
            .map(|(sin, cos)| {
                let z = middle + east * cos + north * sin;
                Vec3::new(c.x + r * cos, c.y + r * sin, z)
            })
            .collect();
        let color = match b.kind {
            BrushKind::Paint => self.terrain_color,
            _ => BRUSH_COLOR,
        };
        pen.polyline(&ring, true, 1.5, rgba(BRUSH_COLOR, 1.0));
        pen.disc(c, 2.5, rgba(color, 1.0));
    }

    /// Beside the pointer: the brush and its size, and for one that shapes the ground, how steep it
    /// is there, or during a stroke the ground moved so far.
    pub(crate) fn brush_readout(&self) -> Option<GizmoReadout> {
        let b = self.brush_state()?;
        let (x, y) = self.pointer.at?;
        let size = crate::annotate::format_length(b.radius);
        let more = match b.kind {
            BrushKind::Paint => None,
            _ if b.stroking => self.earthwork().map(|e: Earthwork| e.label()),
            _ => b.slope.map(|s| format!("slope {}", format_slope(s))),
        };
        let mut text = format!("{} {size}", b.kind.label());
        if let Some(more) = more.filter(|m| !m.is_empty()) {
            text.push_str(" \u{b7} ");
            text.push_str(&more);
        }
        Some(GizmoReadout {
            text,
            axis: None,
            x,
            y,
        })
    }
}
