//! Drawing terrain with the lasso: the voxels ([`basil_core::Voxels`]) inside a curved outline
//! filled or cut to a level, in a material, like cutting and stacking card on a site model.
//! Afterwards they are ground like any other: the brushes ([`crate::brush`]) smooth, raise,
//! lower and repaint them.
//!
//! 1. **Outline.** Click points on whatever is under the pointer; the outline is a smooth curve
//!    through them, sharp at points clicked with Shift. They snap like the rest of the Draw tool
//!    (other elements' points, else the grid, lined up with the first point) and stay on its
//!    level. Backspace takes the last point back. Click the first point again, or press Enter,
//!    to close it (three points at least).
//! 2. **Level.** Its top starts level with the sheet it was drawn on (a flat patch of a new
//!    color: a lawn, paving, water); move up to raise it or down to cut it, in whole sheets of
//!    [`LEVEL_INTERVAL`](basil_render::LEVEL_INTERVAL) (Alt: freely). Click to make it: one
//!    undoable step, in the color chosen. Inside its outline it is the ground, over whatever was
//!    there (the site, or ground drawn before). Without a site yet, it makes one: level ground
//!    around the drawing.
//!
//! Esc cancels at any step.

use super::{
    DRAW_COLOR, DrawKind, DrawState, DrawStep, Drawing, GRID_STEPS, Spot, Stage, grid_patch,
    line_param, marker,
};
use crate::{Session, signed_length};
use basil_core::outline::{self, Point};
use basil_core::sketch::{Inked, Sketch, rgba};
use basil_core::snap::Snap;
use basil_core::voxels::{self, ColumnEdit};
use basil_core::{Aabb, EngineError, Terrain, Vec3};
use basil_render::LEVEL_INTERVAL;

/// How near the first point (logical px) a click closes the outline.
pub const CLOSE_PX: f64 = 12.0;

/// Colors hosts offer for drawn ground: `(id, name, sRGB)`. The first is the default.
pub const TERRAIN_COLORS: [(&str, &str, [f32; 3]); 6] = [
    ("grass", "Grass", [0.47, 0.64, 0.36]),
    ("earth", "Earth", [0.66, 0.52, 0.38]),
    ("sand", "Sand", [0.88, 0.81, 0.62]),
    ("water", "Water", [0.50, 0.70, 0.88]),
    ("paving", "Paving", [0.66, 0.66, 0.64]),
    ("card", "Card", [0.90, 0.89, 0.86]),
];

/// A terrain color by [`TERRAIN_COLORS`] id, or `"#rrggbb"`.
pub fn parse_color(s: &str) -> Option<[f32; 3]> {
    if let Some((_, _, rgb)) = TERRAIN_COLORS.iter().find(|(id, _, _)| *id == s) {
        return Some(*rgb);
    }
    let hex = s.strip_prefix('#').filter(|h| h.len() == 6)?;
    let channel = |i: usize| {
        u8::from_str_radix(hex.get(i..i + 2)?, 16)
            .ok()
            .map(|v| f32::from(v) / 255.0)
    };
    Some([channel(0)?, channel(2)?, channel(4)?])
}

/// The level `z` stands on: down to a multiple of [`LEVEL_INTERVAL`] (exact ones stay).
fn level_of(z: f64) -> f64 {
    (z / LEVEL_INTERVAL + 1e-9).floor() * LEVEL_INTERVAL
}

/// The plan points and corner flags of `points`.
fn plan(points: &[(Vec3, bool)]) -> (Vec<Point>, Vec<bool>) {
    points.iter().map(|(p, c)| ([p.x, p.y], *c)).unzip()
}

fn lift(poly: &[Point], z: f64) -> Vec<Vec3> {
    poly.iter().map(|p| Vec3::new(p[0], p[1], z)).collect()
}

/// The outline a click would close now: through the points so far and, unless it is closing,
/// the next point. Fewer than three: just those points.
fn preview(points: &[(Vec3, bool)], next: Option<Vec3>, closes: bool) -> (Vec<Point>, f64) {
    let mut all = points.to_vec();
    if let (Some(n), false) = (next, closes) {
        all.push((n, false));
    }
    let z = all.first().map_or(0.0, |p| p.0.z);
    let (pts, corners) = plan(&all);
    (outline::closed_curve(&pts, &corners), z)
}

fn extent(poly: &[Vec3], z1: f64) -> Option<Aabb> {
    let first = *poly.first()?;
    let (mut lo, mut hi) = (first, first);
    for p in poly {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    hi.z = hi.z.max(z1);
    Some(Aabb::new(lo, hi))
}

/// What hosts see of a terrain draw.
pub(super) fn state(kind: DrawKind, stage: &Stage) -> Option<DrawState> {
    Some(match stage {
        Stage::Outline {
            start,
            points,
            next,
            closes,
        } => {
            let (poly, z) = preview(points, *next, *closes);
            let outline = lift(&poly, z);
            DrawState {
                kind,
                step: DrawStep::Outline,
                grid: start.map_or(GRID_STEPS[2], |s| s.grid),
                point: *next,
                bounds: (points.len() >= 2).then(|| extent(&outline, z)).flatten(),
                outline,
                points: points.len(),
            }
        }
        Stage::Level {
            start,
            points,
            corners,
            top,
        } => {
            let poly = outline::closed_curve(points, corners);
            let outline = lift(&poly, *top);
            DrawState {
                kind,
                step: DrawStep::Level,
                grid: LEVEL_INTERVAL,
                point: Some(Vec3::new(start.point.x, start.point.y, *top)),
                bounds: extent(&lift(&poly, start.point.z), *top),
                outline,
                points: points.len(),
            }
        }
        _ => return None,
    })
}

/// The readout: the grid, then the outline's area, then the height of its top above the sheet
/// it stands on.
pub(super) fn readout(stage: &Stage, state: &DrawState) -> Option<(String, Option<usize>)> {
    Some(match stage {
        Stage::Outline { points, .. } if points.len() >= 2 => {
            let plan: Vec<Point> = state.outline.iter().map(|p| [p.x, p.y]).collect();
            (format!("{:.1} m\u{b2}", outline::area(&plan)), None)
        }
        Stage::Outline { .. } => (
            format!("{} grid", crate::annotate::format_length(state.grid)),
            None,
        ),
        Stage::Level { start, top, .. } => (
            format!("H {}", signed_length(top - level_of(start.point.z))),
            Some(2),
        ),
        _ => return None,
    })
}

impl Session {
    /// A click while drawing terrain: add a point, close the outline, or set its level and make
    /// it.
    pub(super) fn terrain_click(
        &mut self,
        mut d: Drawing,
        color: [f32; 3],
        x: f64,
        y: f64,
        snapping: bool,
    ) -> Result<(), EngineError> {
        match d.stage.clone() {
            Stage::Outline {
                start,
                mut points,
                closes,
                ..
            } => {
                if closes && points.len() >= 3 {
                    d.stage = level_stage(start, &points);
                } else {
                    let found = match start {
                        Some(s) if !points.is_empty() => {
                            self.draw_corner(&s, x, y, snapping).map(|(p, _)| (s, p))
                        }
                        _ => self.draw_start(x, y, snapping).map(|(s, _)| (s, s.point)),
                    };
                    let Some((start, p)) = found else {
                        return Ok(());
                    };
                    // The same point twice adds nothing.
                    if points.last().is_some_and(|(q, _)| (*q - p).length() < 1e-6) {
                        return Ok(());
                    }
                    points.push((p, self.pointer.press_shift));
                    d.stage = Stage::Outline {
                        start: Some(start),
                        points,
                        next: None,
                        closes: false,
                    };
                }
            }
            Stage::Level {
                start,
                points,
                corners,
                ..
            } => {
                let top = self.landform_top(&start, x, y, snapping);
                self.fill_outline(&points, &corners, top, color)?;
                d.stage = Stage::Outline {
                    start: None,
                    points: Vec::new(),
                    next: None,
                    closes: false,
                };
            }
            _ => {}
        }
        self.drawing = Some(d);
        self.update_draw();
        self.outbox.changes.tool = true;
        self.engine.request_redraw();
        Ok(())
    }

    /// Close the terrain outline being drawn (Enter), if it has three points or more. True if
    /// it did.
    pub fn close_outline(&mut self) -> bool {
        let Some(d) = &mut self.drawing else {
            return false;
        };
        let Stage::Outline { start, points, .. } = &d.stage else {
            return false;
        };
        if points.len() < 3 {
            return false;
        }
        d.stage = level_stage(*start, points);
        self.update_draw();
        self.outbox.changes.tool = true;
        true
    }

    /// Take back the last point of the terrain outline (Backspace), or reopen a closed one.
    /// True if there was one.
    pub fn undo_outline_point(&mut self) -> bool {
        let Some(d) = &mut self.drawing else {
            return false;
        };
        match &mut d.stage {
            Stage::Outline { start, points, .. } if !points.is_empty() => {
                points.pop();
                if points.is_empty() {
                    *start = None;
                }
            }
            Stage::Level {
                start,
                points,
                corners,
                ..
            } => {
                let z = start.point.z;
                let reopened = points
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        (
                            Vec3::new(p[0], p[1], z),
                            corners.get(i).copied().unwrap_or(false),
                        )
                    })
                    .collect();
                d.stage = Stage::Outline {
                    start: Some(*start),
                    points: reopened,
                    next: None,
                    closes: false,
                };
            }
            _ => return false,
        }
        self.update_draw();
        self.outbox.changes.tool = true;
        true
    }

    /// Follow the pointer with the terrain step in progress.
    pub(super) fn follow_terrain(
        &self,
        stage: &mut Stage,
        at: Option<(f64, f64)>,
        snapping: bool,
    ) -> Option<Snap> {
        match stage {
            Stage::Outline {
                start,
                points,
                next,
                closes,
            } => {
                *closes = false;
                let Some((x, y)) = at else {
                    *next = None;
                    return None;
                };
                if points.is_empty() {
                    let found = self.draw_start(x, y, snapping);
                    *start = found.map(|f| f.0);
                    *next = start.map(|s| s.point);
                    return found.and_then(|f| f.1);
                }
                // Over the first point: a click closes the outline.
                let (obs, vp) = (self.engine.observe(), self.engine.viewport());
                let first = points[0].0;
                if points.len() >= 3
                    && obs
                        .project_to_screen(first, &vp)
                        .is_some_and(|(fx, fy)| (fx - x).hypot(fy - y) <= CLOSE_PX)
                {
                    *closes = true;
                    *next = Some(first);
                    return None;
                }
                let s = (*start)?;
                let (p, snap) = self.draw_corner(&s, x, y, snapping)?;
                *next = Some(p);
                snap
            }
            Stage::Level { start, top, .. } => {
                if let Some((x, y)) = at {
                    *top = self.landform_top(start, x, y, snapping);
                }
                None
            }
            _ => None,
        }
    }

    /// The top for the pointer at (`x`, `y`): up or down the vertical through the first point,
    /// from the sheet it stands on, in whole sheets (freely without `snapping`).
    fn landform_top(&self, start: &Spot, x: f64, y: f64, snapping: bool) -> f64 {
        let anchor = start.point;
        let (obs, vp) = (self.engine.observe(), self.engine.viewport());
        let ray = obs.screen_ray(x, y, &vp);
        let raw = line_param(anchor, Vec3::Z, &ray)
            .or_else(|| {
                let (_, cy) = obs.project_to_screen(anchor, &vp)?;
                Some((cy - y) * obs.pixel_size(anchor, &vp))
            })
            .unwrap_or(0.0);
        let top = level_of(anchor.z) + raw;
        if snapping {
            (top / LEVEL_INTERVAL).round() * LEVEL_INTERVAL
        } else {
            top
        }
    }

    /// Fill or cut the voxels inside the outline through `points` to `top`, in `color`, as one
    /// undoable step ("Draw terrain"); without a site, make one first: level ground at z = 0
    /// well around it.
    fn fill_outline(
        &mut self,
        points: &[Point],
        corners: &[bool],
        top: f64,
        color: [f32; 3],
    ) -> Result<(), EngineError> {
        let poly = outline::closed_curve(points, corners);
        let (lo, hi) = poly.iter().fold(
            ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
            |(lo, hi), p| {
                (
                    [lo[0].min(p[0]), lo[1].min(p[1])],
                    [hi[0].max(p[0]), hi[1].max(p[1])],
                )
            },
        );
        let site = self.engine.scene().terrain().is_none().then(|| {
            const MARGIN: f64 = 40.0;
            const CELL: f64 = 2.0;
            let origin = [
                ((lo[0] - MARGIN) / CELL).floor() * CELL,
                ((lo[1] - MARGIN) / CELL).floor() * CELL,
            ];
            let nodes = |from: f64, to: f64| ((to + MARGIN - from) / CELL).ceil() as u32 + 1;
            Terrain::from_fn(
                origin,
                CELL,
                nodes(origin[0], hi[0]),
                nodes(origin[1], hi[1]),
                |_, _| 0.0,
            )
        });
        let mut change = self.begin_voxel_change("Draw terrain", site)?;
        let (material, palette) = self.material_for(color);
        let Some(v) = self.voxels() else {
            return Ok(());
        };
        let layer = ((top - v.origin[2]) / v.size).round() as i32;
        let mut edits = Vec::new();
        for j in 0..v.rows {
            for i in 0..v.columns {
                let [x, y] = v.center(i, j);
                if x < lo[0] || x > hi[0] || y < lo[1] || y > hi[1] {
                    continue;
                }
                if outline::contains(&poly, [x, y]) {
                    edits.push(ColumnEdit {
                        index: v.index(i, j) as u32,
                        runs: voxels::with_top(v.column(i, j), layer, material),
                    });
                }
            }
        }
        self.apply_voxels(&mut change, edits, palette)?;
        self.finish_voxel_change(change);
        Ok(())
    }
}

/// The closed outline, waiting for its level (level with the sheet it stands on at first).
fn level_stage(start: Option<Spot>, points: &[(Vec3, bool)]) -> Stage {
    let first = points.first().map_or(Vec3::ZERO, |p| p.0);
    let start = start.unwrap_or(Spot {
        point: first,
        host: None,
        grid: GRID_STEPS[2],
    });
    let (points, corners) = plan(points);
    Stage::Level {
        start,
        points,
        corners,
        top: level_of(start.point.z),
    }
}

/// The terrain draw's overlay: the grid, the outline so far filled in its color, its points (a
/// square at each corner, a ring on the first that fills when a click would close it), then the
/// ground raised to its level with a ruler of sheets.
pub(super) fn sketch(
    stage: &Stage,
    color: [f32; 3],
    grid: &mut Sketch<'_>,
    fill: &mut Sketch<'_>,
    pen: &mut Inked<'_>,
) {
    let ink = |a: f32| rgba(DRAW_COLOR, a);
    let area = |fill: &mut Sketch<'_>, poly: &[Point], z: f64, alpha: f32| {
        for t in outline::triangulate(poly) {
            let [a, b, c] = t.map(|i| Vec3::new(poly[i][0], poly[i][1], z));
            fill.tri(a, b, c, rgba(color, alpha));
        }
    };
    match stage {
        Stage::Outline {
            start,
            points,
            next,
            closes,
        } => {
            if let (Some(n), Some(s), false) = (next, start, closes) {
                grid_patch(grid, *n, s.grid);
            }
            let (poly, z) = preview(points, *next, *closes);
            if poly.len() >= 3 {
                area(fill, &poly, z, 0.35);
                pen.polyline(&lift(&poly, z), true, 2.2, ink(1.0));
            } else if poly.len() == 2 {
                pen.polyline(&lift(&poly, z), false, 2.2, ink(1.0));
            }
            for (i, (p, corner)) in points.iter().enumerate() {
                if *corner {
                    pen.polygon(*p, 4.0, 4, std::f64::consts::FRAC_PI_4, ink(1.0));
                } else {
                    pen.disc(*p, 3.2, ink(1.0));
                }
                if i == 0 && points.len() >= 3 {
                    let ring = pen.ink.around(*p, 9.0, 24, 0.0);
                    pen.polyline(&ring, true, if *closes { 3.0 } else { 1.6 }, ink(1.0));
                }
            }
            if let (Some(n), false) = (next, closes) {
                marker(pen, *n);
            }
        }
        Stage::Level {
            start,
            points,
            corners,
            top,
        } => {
            let poly = outline::closed_curve(points, corners);
            let base = start.point.z;
            area(fill, &poly, *top, 0.55);
            let (upper, lower) = (lift(&poly, *top), lift(&poly, base));
            pen.polyline(&upper, true, 2.2, ink(1.0));
            pen.polyline(&lower, true, 1.4, ink(0.6));
            // A few verticals around the edge, so the step reads as a solid.
            let every = (poly.len() / 12).max(1);
            for i in (0..poly.len()).step_by(every) {
                pen.line(lower[i], upper[i], 1.2, ink(0.7));
            }
            // A ruler of sheets up the first point.
            let a = start.point;
            let mut z = level_of(base) + LEVEL_INTERVAL;
            while z <= *top + 1e-9 {
                let p = Vec3::new(a.x, a.y, z);
                let w = pen.ink.pixel(p) * 6.0;
                pen.line(p, p + pen.ink.observation().right * w, 1.4, ink(0.9));
                z += LEVEL_INTERVAL;
            }
            let peak = Vec3::new(a.x, a.y, *top);
            pen.line(a, peak, 1.4, ink(0.9));
            marker(pen, peak);
        }
        _ => {}
    }
}
