//! Terrain brushes: drag over the ground to work the voxels ([`basil_core::Voxels`]) under a
//! round brush.
//!
//! - **Paint** recolors the top voxel of every column under it.
//! - **Raise** adds a layer, and **Lower** takes one away, once per column per stroke (so a
//!   stroke over the same place twice still moves it one layer; stroke again for more).
//! - **Smooth** ("hammer out") moves each column's surface toward the average of the columns
//!   around it, every step of the drag, so sharp steps and jagged edges even out.
//!
//! `[` and `]` change the brush's size. A stroke is one undo step. The ground becomes voxels at
//! the first edit (the site's height field, voxelized), within that same step.
//!
//! The voxel changes every terrain tool makes (the lasso too) go through [`VoxelChange`]: it
//! remembers each column's runs before its first change, and becomes one undo step that puts
//! back just those.

use crate::{GizmoReadout, Session};
use basil_core::input::PointerButton;
use basil_core::sketch::{FlatTri, Inked, rgba};
use basil_core::voxels::{self, ColumnEdit, Material, Run, Voxels};
use basil_core::{CameraObservation, Command, EngineError, InputEvent, Terrain, Vec3, Viewport};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use ts_rs::TS;

/// The smallest and largest brush radius (meters).
pub const BRUSH_RADIUS: (f64, f64) = (0.5, 25.0);
/// A new brush's radius (meters).
pub const DEFAULT_BRUSH_RADIUS: f64 = 2.0;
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
}

impl BrushKind {
    pub const ALL: [BrushKind; 4] = [
        BrushKind::Paint,
        BrushKind::Raise,
        BrushKind::Lower,
        BrushKind::Smooth,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BrushKind::Paint => "Paint",
            BrushKind::Raise => "Raise",
            BrushKind::Lower => "Lower",
            BrushKind::Smooth => "Smooth",
        }
    }

    /// `"paint"`, `"raise"`, ...
    pub fn id(self) -> &'static str {
        match self {
            BrushKind::Paint => "paint",
            BrushKind::Raise => "raise",
            BrushKind::Lower => "lower",
            BrushKind::Smooth => "smooth",
        }
    }
}

/// The brush as hosts show it ([`Session::brush_state`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrushState {
    pub kind: BrushKind,
    /// Meters.
    pub radius: f64,
    /// Where it is on the ground, if over it.
    pub at: Option<Vec3>,
    /// A stroke is under way.
    pub stroking: bool,
    /// What Paint paints with (sRGB).
    pub color: [f32; 3],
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
    /// Columns raised or lowered already this stroke.
    touched: HashSet<u32>,
    /// Where the last step of the drag was applied.
    last: Vec3,
}

/// What the ground was before a [`VoxelChange`] started.
#[derive(Debug)]
enum Before {
    /// Voxels already: the change is the columns it edits.
    Voxels,
    /// This terrain, not voxels yet: the change voxelized it.
    HeightField(Terrain),
    /// No site: the change made one.
    NoSite,
}

/// Voxel edits being gathered into one undo step.
#[derive(Debug)]
pub(crate) struct VoxelChange {
    label: String,
    terrain_before: Before,
    /// Each changed column's runs before its first change.
    before: BTreeMap<u32, Vec<Run>>,
    /// The materials before this change added one, if it did.
    materials_before: Option<Vec<Material>>,
}

impl Session {
    // ------------------------------------------------------------------ voxel changes

    /// Start a change to the voxels (one undo step, `label`): make the ground voxels first if it
    /// isn't yet, or, without a site at all, make `site` the site (voxelized).
    pub(crate) fn begin_voxel_change(
        &mut self,
        label: &str,
        site: Option<Terrain>,
    ) -> Result<VoxelChange, EngineError> {
        let current = self.engine.scene().terrain().cloned();
        let terrain_before = match (current, site) {
            (Some(t), _) if t.voxels.is_some() => Before::Voxels,
            (Some(t), _) => {
                let mut v = t.clone();
                v.voxels = Some(t.voxelized());
                self.apply(&Command::SetTerrain { terrain: Some(v) })?;
                Before::HeightField(t)
            }
            (None, Some(mut site)) => {
                site.voxels = Some(site.voxelized());
                self.apply(&Command::SetTerrain {
                    terrain: Some(site),
                })?;
                Before::NoSite
            }
            (None, None) => {
                return Err(EngineError::InvalidEdit {
                    reason: "there is no ground to edit".into(),
                });
            }
        };
        Ok(VoxelChange {
            label: label.into(),
            terrain_before,
            before: BTreeMap::new(),
            materials_before: None,
        })
    }

    /// The voxels being changed.
    pub(crate) fn voxels(&self) -> Option<&Voxels> {
        self.engine.scene().terrain()?.voxels.as_ref()
    }

    /// The material for `color`: one already in the palette, or a new one added to it (the
    /// palette to edit with is returned too).
    pub(crate) fn material_for(&self, color: [f32; 3]) -> (u8, Option<Vec<Material>>) {
        let Some(v) = self.voxels() else {
            return (0, None);
        };
        let near = |c: &[f32; 3]| (0..3).all(|i| (c[i] - color[i]).abs() < 2e-3);
        if let Some(i) = v.materials.iter().position(|m| near(&m.color)) {
            return (i as u8, None);
        }
        if v.materials.len() >= 256 {
            return (0, None);
        }
        let mut palette = v.materials.clone();
        let hex = |c: f32| format!("{:02x}", (c.clamp(0.0, 1.0) * 255.0).round() as u8);
        palette.push(Material::new(
            &format!("#{}{}{}", hex(color[0]), hex(color[1]), hex(color[2])),
            color,
        ));
        ((palette.len() - 1) as u8, Some(palette))
    }

    /// Apply `edits` (and a new palette) as part of `change`.
    pub(crate) fn apply_voxels(
        &mut self,
        change: &mut VoxelChange,
        edits: Vec<ColumnEdit>,
        materials: Option<Vec<Material>>,
    ) -> Result<(), EngineError> {
        let Some(v) = self.voxels() else {
            return Ok(());
        };
        let edits: Vec<ColumnEdit> = edits
            .into_iter()
            .filter(|e| {
                v.runs
                    .get(e.index as usize)
                    .is_some_and(|r| *r != voxels::normalize(&e.runs))
            })
            .collect();
        if edits.is_empty() && materials.is_none() {
            return Ok(());
        }
        for e in &edits {
            if let Some(r) = v.runs.get(e.index as usize) {
                change.before.entry(e.index).or_insert_with(|| r.clone());
            }
        }
        if materials.is_some() && change.materials_before.is_none() {
            change.materials_before = Some(v.materials.clone());
        }
        self.apply(&Command::EditVoxels {
            columns: edits,
            materials,
        })
        .map(drop)
    }

    /// Record `change` as one undo step (if it changed anything).
    pub(crate) fn finish_voxel_change(&mut self, change: VoxelChange) {
        let Some(terrain) = self.engine.scene().terrain().cloned() else {
            return;
        };
        let (undo, redo) = match change.terrain_before {
            Before::HeightField(t) => (
                vec![Command::SetTerrain { terrain: Some(t) }],
                vec![Command::SetTerrain {
                    terrain: Some(terrain),
                }],
            ),
            Before::NoSite => (
                vec![Command::SetTerrain { terrain: None }],
                vec![Command::SetTerrain {
                    terrain: Some(terrain),
                }],
            ),
            Before::Voxels => {
                let Some(v) = terrain.voxels.as_ref() else {
                    return;
                };
                if change.before.is_empty() && change.materials_before.is_none() {
                    return;
                }
                let after = change
                    .before
                    .keys()
                    .map(|&index| ColumnEdit {
                        index,
                        runs: v.runs[index as usize].clone(),
                    })
                    .collect();
                let materials_after = change
                    .materials_before
                    .as_ref()
                    .map(|_| v.materials.clone());
                let before = change
                    .before
                    .into_iter()
                    .map(|(index, runs)| ColumnEdit { index, runs })
                    .collect();
                (
                    vec![Command::EditVoxels {
                        columns: before,
                        materials: change.materials_before,
                    }],
                    vec![Command::EditVoxels {
                        columns: after,
                        materials: materials_after,
                    }],
                )
            }
        };
        self.record(crate::Change {
            label: change.label,
            undo,
            redo,
            design: None,
        });
    }

    /// The columns whose middles are within `radius` of `p` (in plan).
    fn columns_near(v: &Voxels, p: Vec3, radius: f64) -> Vec<(u32, u32)> {
        let s = v.size;
        let lo = |c: f64, o: f64| ((c - radius - o) / s).floor().max(0.0) as u32;
        let hi =
            |c: f64, o: f64, n: u32| (((c + radius - o) / s).floor().max(0.0) as u32).min(n - 1);
        let (i0, i1) = (lo(p.x, v.origin[0]), hi(p.x, v.origin[0], v.columns));
        let (j0, j1) = (lo(p.y, v.origin[1]), hi(p.y, v.origin[1], v.rows));
        let mut out = Vec::new();
        for j in j0..=j1 {
            for i in i0..=i1 {
                let [x, y] = v.center(i, j);
                if (x - p.x).hypot(y - p.y) <= radius {
                    out.push((i, j));
                }
            }
        }
        out
    }

    // ------------------------------------------------------------------ the brush tool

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
            at: b.at,
            stroking: b.stroke.is_some(),
            color: self.terrain_color,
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
                let label = self.brush.as_ref().map_or("Paint", |b| b.kind.label());
                let change = match self.begin_voxel_change(&format!("{label} terrain"), None) {
                    Ok(c) => c,
                    Err(e) => return Some(Err(e)),
                };
                if let Some(b) = &mut self.brush {
                    b.stroke = Some(Stroke {
                        change,
                        touched: HashSet::new(),
                        last: p,
                    });
                    b.at = Some(p);
                }
                self.outbox.changes.tool = true;
                Some(self.dab(p))
            }
            InputEvent::PointerMove { x, y, .. }
                if self.brush.as_ref().is_some_and(|b| b.stroke.is_some()) =>
            {
                let p = self.ground_point(x, y)?;
                let last = self.brush.as_ref()?.stroke.as_ref()?.last;
                if let Some(b) = &mut self.brush {
                    b.at = Some(p);
                }
                // Steps a third of the brush apart along the drag, so a quick stroke leaves no
                // gaps.
                let step = (self.brush_radius / 3.0).max(0.25);
                let n = ((p - last).truncate().length() / step).floor() as usize;
                for k in 1..=n {
                    let q = last + (p - last) * (k as f64 / n as f64);
                    if let Err(e) = self.dab(q) {
                        return Some(Err(e));
                    }
                }
                if n > 0
                    && let Some(s) = self.brush.as_mut().and_then(|b| b.stroke.as_mut())
                {
                    s.last = p;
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

    /// Where the pointer at (`x`, `y`) meets the ground.
    fn ground_point(&self, x: f64, y: f64) -> Option<Vec3> {
        let (obs, vp) = (self.engine.observe(), self.engine.viewport());
        let ray = obs.screen_ray(x, y, &vp);
        let t = self.engine.scene().terrain()?.raycast_ground(&ray)?;
        Some(ray.at(t))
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

    /// One step of the stroke, centered on `p`.
    fn dab(&mut self, p: Vec3) -> Result<(), EngineError> {
        let Some(kind) = self.brush.as_ref().map(|b| b.kind) else {
            return Ok(());
        };
        let Some(v) = self.voxels() else {
            return Ok(());
        };
        let near = Self::columns_near(v, p, self.brush_radius);
        let mut materials = None;
        let edits: Vec<ColumnEdit> = match kind {
            BrushKind::Paint => {
                let (m, palette) = self.material_for(self.terrain_color);
                materials = palette;
                let Some(v) = self.voxels() else {
                    return Ok(());
                };
                near.iter()
                    .map(|&(i, j)| ColumnEdit {
                        index: v.index(i, j) as u32,
                        runs: voxels::painted(v.column(i, j), m),
                    })
                    .collect()
            }
            BrushKind::Raise | BrushKind::Lower => {
                // Once per column per stroke.
                let touched = self
                    .brush
                    .as_ref()
                    .and_then(|b| b.stroke.as_ref())
                    .map(|s| &s.touched);
                near.iter()
                    .map(|&(i, j)| (i, j, v.index(i, j) as u32))
                    .filter(|(_, _, index)| touched.is_none_or(|t| !t.contains(index)))
                    .map(|(i, j, index)| ColumnEdit {
                        index,
                        runs: voxels::stepped(v.column(i, j), kind == BrushKind::Raise),
                    })
                    .collect()
            }
            BrushKind::Smooth => smoothed(v, &near),
        };
        let Some(mut stroke) = self.brush.as_mut().and_then(|b| b.stroke.take()) else {
            return Ok(());
        };
        if matches!(kind, BrushKind::Raise | BrushKind::Lower) {
            stroke.touched.extend(edits.iter().map(|e| e.index));
        }
        let result = self.apply_voxels(&mut stroke.change, edits, materials);
        if let Some(b) = &mut self.brush {
            b.stroke = Some(stroke);
        }
        result
    }

    /// The brush's ring on the ground, and a dot at its middle.
    pub(crate) fn brush_layers(&self, obs: &CameraObservation, vp: &Viewport) -> Vec<Vec<FlatTri>> {
        let (Some(b), Some(t)) = (self.brush.as_ref(), self.engine.scene().terrain()) else {
            return Vec::new();
        };
        let Some(c) = b.at else {
            return Vec::new();
        };
        let mut pen = Inked::on(obs, vp, self.view.palette.paper);
        let r = self.brush_radius;
        let ring: Vec<Vec3> = (0..64)
            .map(|k| {
                let a = f64::from(k) * std::f64::consts::TAU / 64.0;
                let (x, y) = (c.x + r * a.cos(), c.y + r * a.sin());
                let z = t.ground_at(x, y).unwrap_or(c.z) + 0.02;
                Vec3::new(x, y, z)
            })
            .collect();
        let color = match b.kind {
            BrushKind::Paint => self.terrain_color,
            _ => BRUSH_COLOR,
        };
        pen.polyline(&ring, true, 2.4, rgba(BRUSH_COLOR, 1.0));
        pen.disc(c, 4.0, rgba(color, 1.0));
        pen.layers().into_iter().filter(|l| !l.is_empty()).collect()
    }

    /// "Paint 2.00 m" beside the pointer.
    pub(crate) fn brush_readout(&self) -> Option<GizmoReadout> {
        let b = self.brush.as_ref()?;
        let (x, y) = self.pointer.at?;
        Some(GizmoReadout {
            text: format!(
                "{} {}",
                b.kind.label(),
                crate::annotate::format_length(self.brush_radius)
            ),
            axis: None,
            x,
            y,
        })
    }
}

/// The columns `near` with their surfaces moved toward the average of the nine around each
/// (themselves included), all from the ground as it is now.
fn smoothed(v: &Voxels, near: &[(u32, u32)]) -> Vec<ColumnEdit> {
    near.iter()
        .filter_map(|&(i, j)| {
            let top = v.top(i, j)?;
            let mut sum = 0.0;
            let mut n = 0.0;
            for dj in -1i64..=1 {
                for di in -1i64..=1 {
                    let (a, b) = (i64::from(i) + di, i64::from(j) + dj);
                    if a < 0 || b < 0 || a >= i64::from(v.columns) || b >= i64::from(v.rows) {
                        continue;
                    }
                    if let Some(t) = v.top(a as u32, b as u32) {
                        sum += f64::from(t);
                        n += 1.0;
                    }
                }
            }
            let target = (sum / n).round() as i32;
            (target != top).then(|| ColumnEdit {
                index: v.index(i, j) as u32,
                runs: voxels::moved_to(v.column(i, j), target),
            })
        })
        .collect()
}
