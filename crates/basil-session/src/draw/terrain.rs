//! Drawing on the terrain with the lasso: a **pad**, level ground inside a curved outline, in a
//! material, with sides graded to meet the ground around it. Afterwards it is ground like any
//! other: the brushes ([`crate::brush`]) smooth, raise, lower, flatten and repaint it.
//!
//! 1. **Outline.** Click points on whatever is under the pointer; the outline is a smooth curve
//!    through them, sharp at points clicked with Shift. With snapping on they click like the rest
//!    of the Draw tool's (onto other elements' points, else the grid, lined up with the first
//!    point). They stay on the first one's level. Backspace takes the last point back. Click the first point again, or press Enter,
//!    to close it (three points at least).
//! 2. **Level.** The pad starts level with the ground at its first point (a flat patch of a new
//!    color: a lawn, paving, water); move up to raise it or down to cut it: by whole
//!    sheets while the ground is drawn as card, else freely, or in steps of [`PAD_STEP`] with
//!    snapping on. Click to make it: one undoable step, in the color chosen. Without a site yet, it makes one:
//!    level ground around the drawing.
//!
//! The sides ([`PadSides`]) fall or climb from the outline at the slope chosen until they meet
//! the ground, so outside the outline the ground is never above or below the pad by more than
//! that slope allows. While choosing the level, a line shows where they will. Vertical ones are
//! cut straight up and down along the outline.
//!
//! Esc cancels at any step.

use super::{
    DRAW_COLOR, DrawKind, DrawState, DrawStep, Drawing, FLAT_PX, GRID_STEPS, POINT_PX, STROKE,
    Spot, Stage, grid_patch, line_param, marker, round_from,
};
use crate::{Session, signed_length};
use basil_core::outline::{self, Point};
use basil_core::sketch::{Pen, Sketch, rgba};
use basil_core::snap::Snap;
use basil_core::voxels::{self, ColumnEdit, EDGE_REACH, Edge, Outlines, Rim, Run, Voxels};
use basil_core::{Aabb, EngineError, Terrain, Vec3};
use basil_render::GroundStyle;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// How near the first point (logical px) a click closes the outline.
pub const CLOSE_PX: f64 = 12.0;
/// A pad's level snaps to steps of this (meters) from the ground it starts on.
pub const PAD_STEP: f64 = 0.1;

/// How the sides of a pad meet the ground around it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum PadSides {
    Vertical,
    /// One up, one across.
    OneToOne,
    /// One up, two across: about as steep as earth is usually left.
    #[default]
    OneToTwo,
    /// One up, three across: about as steep as a lawn is mown.
    OneToThree,
    OneToFour,
}

impl PadSides {
    pub const ALL: [PadSides; 5] = [
        PadSides::Vertical,
        PadSides::OneToOne,
        PadSides::OneToTwo,
        PadSides::OneToThree,
        PadSides::OneToFour,
    ];

    /// Meters across for each one up.
    pub fn run(self) -> f64 {
        match self {
            PadSides::Vertical => 0.0,
            PadSides::OneToOne => 1.0,
            PadSides::OneToTwo => 2.0,
            PadSides::OneToThree => 3.0,
            PadSides::OneToFour => 4.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PadSides::Vertical => "Vertical",
            PadSides::OneToOne => "1:1",
            PadSides::OneToTwo => "1:2",
            PadSides::OneToThree => "1:3",
            PadSides::OneToFour => "1:4",
        }
    }

    /// `"vertical"`, `"oneToTwo"`, ...
    pub fn id(self) -> &'static str {
        match self {
            PadSides::Vertical => "vertical",
            PadSides::OneToOne => "oneToOne",
            PadSides::OneToTwo => "oneToTwo",
            PadSides::OneToThree => "oneToThree",
            PadSides::OneToFour => "oneToFour",
        }
    }
}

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

/// The step a pad's level snaps to (meters).
fn level_step(style: GroundStyle) -> f64 {
    style.interval().unwrap_or(PAD_STEP)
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
pub(super) fn state(kind: DrawKind, stage: &Stage, style: GroundStyle) -> Option<DrawState> {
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
                grid: level_step(style),
                point: Some(Vec3::new(start.point.x, start.point.y, *top)),
                bounds: extent(&lift(&poly, start.point.z), *top),
                outline,
                points: points.len(),
            }
        }
        _ => return None,
    })
}

/// The readout: the grid (while `snapping`), then the outline's area, then the height of the pad above the ground it
/// starts on.
pub(super) fn readout(
    stage: &Stage,
    state: &DrawState,
    style: GroundStyle,
    snapping: bool,
) -> Option<(String, Option<usize>)> {
    Some(match stage {
        Stage::Outline { points, .. } if points.len() >= 2 => {
            let plan: Vec<Point> = state.outline.iter().map(|p| [p.x, p.y]).collect();
            (format!("{:.1} m\u{b2}", outline::area(&plan)), None)
        }
        Stage::Outline { .. } if snapping => (
            format!("{} grid", crate::annotate::format_length(state.grid)),
            None,
        ),
        Stage::Level { start, top, .. } => (
            format!("H {}", signed_length(top - style.drawn_at(start.point.z))),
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
    ) -> Result<(), EngineError> {
        match d.stage.clone() {
            Stage::Outline {
                start,
                mut points,
                closes,
                ..
            } => {
                if closes && points.len() >= 3 {
                    d.stage = level_stage(start, &points, self.ground_style);
                } else {
                    let found = match start {
                        Some(s) if !points.is_empty() => {
                            self.draw_corner(&s, x, y).map(|(p, _)| (s, p))
                        }
                        _ => self.pad_start(x, y).map(|(s, _)| (s, s.point)),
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
                let top = self.pad_top(&start, x, y);
                self.grade_pad(&points, &corners, top, color)?;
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
        d.stage = level_stage(*start, points, self.ground_style);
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
    pub(super) fn follow_terrain(&self, stage: &mut Stage, at: Option<(f64, f64)>) -> Option<Snap> {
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
                    let found = self.pad_start(x, y);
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
                let (p, snap) = self.draw_corner(&s, x, y)?;
                *next = Some(p);
                snap
            }
            Stage::Level { start, top, .. } => {
                if let Some((x, y)) = at {
                    *top = self.pad_top(start, x, y);
                }
                None
            }
            _ => None,
        }
    }

    /// How the sides of the next pad meet the ground.
    pub fn pad_sides(&self) -> PadSides {
        self.pad_sides
    }

    pub fn set_pad_sides(&mut self, sides: PadSides) {
        if sides != self.pad_sides {
            self.pad_sides = sides;
            self.outbox.changes.tool = true;
            self.engine.request_redraw();
        }
    }

    /// The level for the pointer at (`x`, `y`): up or down the vertical through the first point,
    /// from the ground there: in whole sheets where the ground is card (there is nothing between
    /// them to show), else in steps of [`PAD_STEP`] while snapping.
    fn pad_top(&self, start: &Spot, x: f64, y: f64) -> f64 {
        let anchor = start.point;
        let (obs, vp) = (self.engine.observe(), self.engine.viewport());
        let ray = obs.screen_ray(x, y, &vp);
        let raw = line_param(anchor, Vec3::Z, &ray)
            .or_else(|| {
                let (_, cy) = obs.project_to_screen(anchor, &vp)?;
                Some((cy - y) * obs.pixel_size(anchor, &vp))
            })
            .unwrap_or(0.0);
        let base = self.ground_style.drawn_at(anchor.z);
        let top = base + raw;
        if self.snaps() || self.ground_style.interval().is_some() {
            round_from(top, base, level_step(self.ground_style))
        } else if raw.abs() < FLAT_PX * obs.pixel_size(anchor, &vp) {
            base
        } else {
            top
        }
    }

    /// Make the pad inside the outline through `points`, at height `top` and in `color`, its
    /// sides graded to the ground around it, as one undoable step ("Draw terrain"); without a
    /// site, make one first: level ground at z = 0 well around it.
    fn grade_pad(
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
        let edits = graded(v, &poly, v.mm(top), self.pad_sides.run(), material);
        self.apply_voxels(&mut change, edits, palette)?;
        self.finish_voxel_change(change);
        Ok(())
    }
}

/// The columns a pad inside `poly` at `top` (mm) changes: level in `material` inside it, and
/// around it cut or filled, in their own materials, to stay within a slope of one up to `run`
/// across from its edge. Without a slope, the ground around it stays as it is and the pad is cut
/// straight up and down.
///
/// Columns are placed by their distance from the outline, not by whether they are in it, and those
/// beside it keep that distance, so the pad's rim follows its curve and not the grid. So does the
/// line where the sides meet the ground.
fn graded(v: &Voxels, poly: &[Point], top: i32, run: f64, material: u8) -> Vec<ColumnEdit> {
    let ends = poly.iter().fold(
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        |e, p| {
            [
                e[0].min(p[0]),
                e[1].min(p[1]),
                e[2].max(p[0]),
                e[3].max(p[1]),
            ]
        },
    );
    /// How much faster (or slower) than the way out from the outline the sides can part from ground
    /// that itself slopes.
    const STEEPEST: f64 = 4.0;
    let rim = if run > 0.0 { Rim::Slope } else { Rim::Cut };
    let ground = |runs: &[Run]| runs.last().map_or(0, Run::top);
    let mut edits = Vec::new();
    for j in 0..v.rows {
        for i in 0..v.columns {
            let [x, y] = v.center(i, j);
            let runs = v.column(i, j);
            let h = ground(runs);
            // Sides reach as far as the slope takes to close the gap: no farther than that from
            // the box around the outline, so most of a site is passed over cheaply.
            let toe = f64::from((top - h).abs()) / 1000.0 * run;
            let reach = toe + STEEPEST * EDGE_REACH;
            let (dx, dy) = (
                (ends[0] - x).max(x - ends[2]).max(0.0),
                (ends[1] - y).max(y - ends[3]).max(0.0),
            );
            if dx.max(dy) >= reach {
                continue;
            }
            let index = v.index(i, j) as u32;
            let away = outline::distance(poly, [x, y]);
            if outline::contains(poly, [x, y]) {
                edits.push(ColumnEdit {
                    index,
                    runs: voxels::with_top(runs, top, material),
                    edges: Outlines {
                        shape: Edge::new(away, rim),
                        paint: None,
                    },
                });
                continue;
            }
            if away >= reach {
                continue;
            }
            let height = if run > 0.0 {
                let within = away / run * 1000.0;
                let (top, h) = (f64::from(top), f64::from(h));
                h.clamp(top - within, top + within).round() as i32
            } else {
                h
            };
            // The line where the sides meet the ground is an outline too: where `away` is `toe`. How
            // far that is follows from how fast the two part, going across it.
            let foot = (run > 0.0 && top != h && (away - toe).abs() < STEEPEST * EDGE_REACH)
                .then(|| {
                    let rise = |a: i64, b: i64| {
                        let at = |a: i64, b: i64| {
                            let (i, j) = v.node_column(i64::from(i) + a, i64::from(j) + b);
                            f64::from(ground(v.column(i, j)))
                        };
                        (at(a, b) - at(-a, -b)) / 1000.0 / (2.0 * v.size)
                    };
                    let outward = |a: f64, b: f64| {
                        const BY: f64 = 0.05;
                        let at = |k: f64| outline::distance(poly, [x + a * k, y + b * k]);
                        (at(BY) - at(-BY)) / (2.0 * BY)
                    };
                    let climbs = if top > h { run } else { -run };
                    let parts = (outward(1.0, 0.0) + climbs * rise(1, 0))
                        .hypot(outward(0.0, 1.0) + climbs * rise(0, 1))
                        .clamp(1.0 / STEEPEST, STEEPEST);
                    Edge::new((away - toe) / parts, Rim::Slope)
                })
                .flatten();
            let was = v.edges.get(&index).copied().unwrap_or_default();
            let old = was.shape.filter(|_| height == h);
            let edges = Outlines {
                shape: Edge::nearer(Edge::nearer(Edge::new(-away, rim), foot), old),
                paint: was.paint,
            };
            if height != h || edges != was {
                edits.push(ColumnEdit {
                    index,
                    runs: if height == h {
                        runs.to_vec()
                    } else {
                        voxels::moved_to(runs, height)
                    },
                    edges,
                });
            }
        }
    }
    edits
}

/// Where a pad's side starting at `p` on its outline, at height `top`, meets `ground` (by plan
/// position): out along `away` (a unit vector) at a slope of one up to `run` across. Where the
/// ground ends first, there.
fn daylight(
    p: Point,
    away: [f64; 2],
    top: f64,
    run: f64,
    ground: impl Fn(f64, f64) -> Option<f64>,
) -> Vec3 {
    const STEP: f64 = 0.25;
    const FARTHEST: f64 = 200.0;
    let at = |d: f64| [p[0] + away[0] * d, p[1] + away[1] * d];
    let Some(h) = ground(p[0], p[1]) else {
        return Vec3::new(p[0], p[1], top);
    };
    // How far the side is above the ground (below it, for a cut), out from the outline.
    let sign = if h > top { -1.0 } else { 1.0 };
    let mut gap = (top - h) * sign;
    let mut d = 0.0;
    if run <= 0.0 || gap <= 0.0 {
        return Vec3::new(p[0], p[1], h);
    }
    while d < FARTHEST {
        let q = at(d + STEP);
        let Some(h) = ground(q[0], q[1]) else {
            break;
        };
        let next = (top - h) * sign - (d + STEP) / run;
        if next <= 0.0 {
            d += STEP * gap / (gap - next);
            break;
        }
        (d, gap) = (d + STEP, next);
    }
    let q = at(d);
    Vec3::new(q[0], q[1], top - sign * d / run)
}

/// The closed outline, waiting for its level (level with the ground it starts on at first).
fn level_stage(start: Option<Spot>, points: &[(Vec3, bool)], style: GroundStyle) -> Stage {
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
        top: style.drawn_at(start.point.z),
    }
}

/// What a pad's sketch needs to know of the ground it goes on.
pub(super) struct Ground<'a> {
    pub terrain: Option<&'a Terrain>,
    pub style: GroundStyle,
    pub sides: PadSides,
    /// Points click onto a grid, so show it.
    pub snapping: bool,
    /// The other element's point the next one has caught.
    pub caught: Option<Vec3>,
}

/// The terrain draw's overlay: the grid while snapping, the outline so far filled in its color, its points (a
/// square at each corner, a ring on the first, heavier when a click would close it), then the
/// pad at its level, its sides down (or up) to the line where they meet the ground, and a ruler
/// of its steps.
pub(super) fn sketch(
    stage: &Stage,
    color: [f32; 3],
    on: &Ground<'_>,
    grid: &mut Sketch<'_>,
    fill: &mut Sketch<'_>,
    pen: &mut Pen<'_>,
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
            if let (true, Some(n), Some(s), false) = (on.snapping, next, start, closes) {
                grid_patch(grid, *n, s.grid);
            }
            let (poly, z) = preview(points, *next, *closes);
            if poly.len() >= 3 {
                area(fill, &poly, z, 0.35);
                pen.polyline(&lift(&poly, z), true, STROKE, ink(1.0));
            } else if poly.len() == 2 {
                pen.polyline(&lift(&poly, z), false, STROKE, ink(1.0));
            }
            for (i, (p, corner)) in points.iter().enumerate() {
                if *corner {
                    pen.square(*p, POINT_PX, ink(1.0));
                } else {
                    pen.disc(*p, POINT_PX, ink(1.0));
                }
                if i == 0 && points.len() >= 3 {
                    pen.ring(*p, 9.0, if *closes { 2.5 } else { STROKE }, ink(1.0));
                }
            }
            if let (Some(n), false) = (next, closes) {
                marker(pen, *n, on.caught);
            }
        }
        Stage::Level {
            start,
            points,
            corners,
            top,
        } => {
            let poly = outline::closed_curve(points, corners);
            let base = on.style.drawn_at(start.point.z);
            area(fill, &poly, *top, 0.55);
            let upper = lift(&poly, *top);
            // Where the sides meet the ground (without a site, level ground), out from the
            // middle of the two edges at each point.
            let n = poly.len();
            let outward = if outline::signed_area2(&poly) < 0.0 {
                -1.0
            } else {
                1.0
            };
            let toe: Vec<Vec3> = (0..n)
                .map(|i| {
                    let (a, b) = (poly[(i + n - 1) % n], poly[(i + 1) % n]);
                    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                    let len = dx.hypot(dy).max(1e-9);
                    let away = [dy / len * outward, -dx / len * outward];
                    daylight(poly[i], away, *top, on.sides.run(), |x, y| {
                        match on.terrain {
                            Some(t) => t.ground_at(x, y),
                            None => Some(0.0),
                        }
                    })
                })
                .collect();
            pen.polyline(&upper, true, STROKE, ink(1.0));
            pen.polyline(&toe, true, 1.0, ink(0.7));
            // A few lines down the sides, so the pad reads as a solid.
            let every = (n / 12).max(1);
            for i in (0..n).step_by(every) {
                pen.line(toe[i], upper[i], 1.0, ink(0.5));
            }
            // A ruler of steps up (or down) the first point, longer at every fifth.
            let a = start.point;
            let step = level_step(on.style);
            let steps = ((top - base).abs() / step + 1e-6).floor().min(200.0) as i32;
            for k in 1..=steps {
                let p = Vec3::new(a.x, a.y, base + (top - base).signum() * f64::from(k) * step);
                let w = pen.pixel(p) * if k % 5 == 0 { 9.0 } else { 5.0 };
                pen.line(p, p + pen.observation().right * w, 1.0, ink(0.9));
            }
            let peak = Vec3::new(a.x, a.y, *top);
            pen.line(a, peak, 1.0, ink(0.9));
            marker(pen, peak, on.caught);
        }
        _ => {}
    }
}
