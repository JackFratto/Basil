//! Changing the site's ground, and how it is drawn.
//!
//! Every terrain tool's edits (the pads of [`crate::draw::terrain`] and the brushes of
//! [`crate::brush`]) are gathered in a [`VoxelChange`]: it remembers each column before its
//! first change, becomes one undo step that puts back just those, and knows the
//! [`Earthwork`] it took.

use crate::{Session, describe};
use basil_core::voxels::{self, ColumnEdit, Material, Outlines, Run, Voxels};
use basil_core::{Command, EngineError, Terrain, Vec3};
use basil_render::{GroundStyle, TerrainMesh};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Ground moved (cubic meters, as it lies): what an edit takes away, and what it adds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Earthwork {
    pub cut: f64,
    pub fill: f64,
}

impl Earthwork {
    /// What has to be brought to the site (or taken off it, below zero) when what was cut is
    /// used as fill.
    pub fn net(&self) -> f64 {
        self.fill - self.cut
    }

    /// "cut 12 m\u{b3} \u{b7} fill 3.4 m\u{b3}", or just the one there is.
    pub fn label(&self) -> String {
        [("cut", self.cut), ("fill", self.fill)]
            .into_iter()
            .filter(|(_, v)| *v >= 0.05)
            .map(|(name, v)| format!("{name} {}", format_volume(v)))
            .collect::<Vec<_>>()
            .join(" \u{b7} ")
    }
}

/// "3.4 m\u{b3}", "1,240 m\u{b3}".
pub fn format_volume(m3: f64) -> String {
    if m3.abs() < 9.95 {
        format!("{m3:.1} m\u{b3}")
    } else {
        format!("{} m\u{b3}", describe::thousands(m3))
    }
}

/// A slope as its rise over its run: "4.2%", "33%".
pub fn format_slope(slope: f64) -> String {
    let percent = slope * 100.0;
    if percent < 9.95 {
        format!("{percent:.1}%")
    } else {
        format!("{percent:.0}%")
    }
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

/// Edits to the ground being gathered into one undo step.
#[derive(Debug)]
pub(crate) struct VoxelChange {
    label: String,
    terrain_before: Before,
    /// Each changed column's runs and outlines before its first change.
    before: BTreeMap<u32, (Vec<Run>, Outlines)>,
    /// The materials before this change added one, if it did.
    materials_before: Option<Vec<Material>>,
}

impl VoxelChange {
    /// The ground moved so far, `v` being the ground now; none if its shape is as it was.
    pub(crate) fn earthwork(&self, v: &Voxels) -> Option<Earthwork> {
        let mut mm = [0i64; 2];
        for (index, (runs, _)) in &self.before {
            let now = v.runs.get(*index as usize).map_or(0, |r| voxels::solid(r));
            let more = now - voxels::solid(runs);
            mm[usize::from(more > 0)] += more.abs();
        }
        let volume = |mm: i64| mm as f64 / 1000.0 * v.size * v.size;
        let [cut, fill] = mm.map(volume);
        (cut + fill > 0.0).then_some(Earthwork { cut, fill })
    }

    /// Column `index` of `v` as it was before this change.
    pub(crate) fn was<'a>(&'a self, v: &'a Voxels, index: u32) -> (&'a [Run], Outlines) {
        match self.before.get(&index) {
            Some((runs, edges)) => (runs, *edges),
            None => (
                v.runs.get(index as usize).map_or(&[], Vec::as_slice),
                v.edges.get(&index).copied().unwrap_or_default(),
            ),
        }
    }
}

impl Session {
    /// Where the pointer at (`x`, `y`) meets the ground as it is drawn: on card, the sheet it is on,
    /// which lies under the ground's surface by up to its thickness.
    pub(crate) fn ground_point(&self, x: f64, y: f64) -> Option<Vec3> {
        /// How finely the way down to a sheet is followed: so many parts of its thickness, and in
        /// plan no longer than this (meters).
        const PARTS: f64 = 8.0;
        const LONGEST: f64 = 0.1;
        let (obs, vp) = (self.engine.observe(), self.engine.viewport());
        let ray = obs.screen_ray(x, y, &vp);
        let terrain = self.engine.scene().terrain()?;
        let surface = terrain.raycast_ground(&ray)?;
        let hit = ray.at(surface);
        let down = -ray.dir.z;
        let Some(sheet) = self.ground_style.interval().filter(|_| down > 1e-3) else {
            return Some(hit);
        };
        let drawn = |t: f64| {
            let p = ray.at(t);
            let z = terrain.ground_at(p.x, p.y)? - self.stroke_lift(p.x, p.y);
            Some(self.ground_style.drawn_at(z))
        };
        let step = (sheet / PARTS / down).min(LONGEST / ray.dir.truncate().length().max(1e-9));
        // From where nothing can be in the way yet (a stroke of Lower has taken a sheet from the
        // surface), to the first sheet, or the edge of one, at or above the ray.
        let mut above = (surface - sheet / down).max(0.0);
        let mut on = None;
        for _ in 0..4000 {
            let t = above + step;
            let Some(z) = drawn(t) else {
                // Past the end of the site.
                return Some(hit);
            };
            if ray.at(t).z <= z {
                on = Some(t);
                break;
            }
            above = t;
        }
        let mut on = on?;
        for _ in 0..30 {
            let middle = 0.5 * (above + on);
            if drawn(middle).is_some_and(|z| ray.at(middle).z <= z) {
                on = middle;
            } else {
                above = middle;
            }
        }
        Some(ray.at(on).with_z(drawn(on)?))
    }

    // ------------------------------------------------------------------ how it is drawn

    /// How the ground is drawn: as a card model at first.
    pub fn ground_style(&self) -> GroundStyle {
        self.ground_style
    }

    /// Draw the ground smooth, or as a card model of sheets within [`GroundStyle::RANGE`].
    pub fn set_ground_style(&mut self, style: GroundStyle) -> Result<(), EngineError> {
        let (thinnest, thickest) = GroundStyle::RANGE;
        if let GroundStyle::Card { step } = style
            && !(thinnest..=thickest).contains(&step)
        {
            return Err(EngineError::InvalidEdit {
                reason: format!("a sheet of card is {thinnest} to {thickest} mm, not {step}"),
            });
        }
        if style != self.ground_style {
            self.ground_style = style;
            // (The tools work in whole sheets on card.)
            self.outbox.changes.tool = true;
            self.build_ground();
            self.view_changed();
        }
        Ok(())
    }

    /// Make the ground's mesh again, all of it.
    pub(crate) fn build_ground(&mut self) {
        self.view.terrain = self
            .engine
            .scene()
            .terrain()
            .map(|t| Arc::new(TerrainMesh::build(t, self.ground_style)));
    }

    // ------------------------------------------------------------------ changing it

    /// The ground moved by the brush stroke under way, else by the last change to the ground.
    /// None after a change that only colored it, or once that change is undone.
    pub fn earthwork(&self) -> Option<Earthwork> {
        match self.stroke_change() {
            Some(change) => change.earthwork(self.voxels()?),
            None => self.earthwork,
        }
    }

    /// Start a change to the ground (one undo step, `label`): make it columns first if it isn't
    /// yet, or, without a site at all, make `site` the site.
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

    /// The columns being changed.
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
                    || v.edges.get(&e.index).copied().unwrap_or_default() != e.edges
            })
            .collect();
        if edits.is_empty() && materials.is_none() {
            return Ok(());
        }
        for e in &edits {
            if let Some(r) = v.runs.get(e.index as usize) {
                change.before.entry(e.index).or_insert_with(|| {
                    (
                        r.clone(),
                        v.edges.get(&e.index).copied().unwrap_or_default(),
                    )
                });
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
        self.earthwork = terrain.voxels.as_ref().and_then(|v| change.earthwork(v));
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
                        edges: v.edges.get(&index).copied().unwrap_or_default(),
                    })
                    .collect();
                let materials_after = change
                    .materials_before
                    .as_ref()
                    .map(|_| v.materials.clone());
                let before = change
                    .before
                    .into_iter()
                    .map(|(index, (runs, edges))| ColumnEdit { index, runs, edges })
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
}
