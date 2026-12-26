//! The engine: a deterministic reducer over [`Command`]s.
//!
//! `dispatch(command)` either rejects the command (state untouched) or applies it and returns
//! the [`Event`]s describing what changed. A command that changes nothing emits no events and
//! requests no redraw (ENG-001), which is what makes render-on-demand work.

use crate::camera::{
    CameraCommand, CameraError, CameraModel, CameraObservation, TurntableCamera, Viewport,
};
use crate::coords::{Vec3, is_finite_vec};
use crate::geom::Aabb;
use crate::input::{DragMode, InputBindings, InputContext, InputEvent, InputMapper};
use crate::scene::{
    Entity, EntityId, EntityPatch, Group, GroupId, GroupLink, Pose, Predecessor, ProjectInfo,
    Route, Scene, System, group_links_are_valid, groups_form_forest, systems_are_valid,
};
use crate::schedule::{self, DEFAULT_LAG};
use crate::time::Timestamp;
use glam::DQuat;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Every way to change engine state. Serializable, so commands can be logged, replayed, sent
/// over the wire, or stored as test fixtures.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Command {
    Camera {
        command: CameraCommand,
    },
    /// Set the 4D evaluation time.
    SetTime {
        time: Timestamp,
    },
    /// Resize the viewport (logical pixels).
    SetViewport {
        width: f64,
        height: f64,
    },
    /// Frame everything that exists at the current time (or the whole scene if nothing does),
    /// in the part of the view no host window covers ([`Insets`]).
    FrameAll,
    /// Frame `bounds` in the part of the view no host window covers ([`Insets`]).
    FrameBounds {
        bounds: Aabb,
    },
    /// Which edges of the viewport host UI floats over (logical px), so framing fits what
    /// it frames in the part you can see. View state: nothing redraws.
    SetInsets {
        insets: Insets,
    },
    /// Set the site's ground, or clear it with `None`.
    SetTerrain {
        terrain: Option<crate::terrain::Terrain>,
    },
    /// Replace columns of the terrain's voxels (and, if given, its materials), all or nothing.
    /// The terrain must have voxels; each column's runs must be in order and use known
    /// materials.
    EditVoxels {
        columns: Vec<crate::voxels::ColumnEdit>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        materials: Option<Vec<crate::voxels::Material>>,
    },
    /// Insert or replace entities by id. Predecessors must exist (here or in the scene) and
    /// links must not form a cycle; dates are then pushed to satisfy them (SCH-001).
    UpsertEntities {
        entities: Vec<Entity>,
    },
    /// Restore a snapshot containing explicitly missing route targets, e.g. on undo.
    /// Ordinary edits use `UpsertEntities` and cannot create dangling attachments. With `groups`,
    /// every group is replaced in the same step, so no date is pushed by a mix of old and new.
    RestoreEntities {
        entities: Vec<Entity>,
        missing: Vec<EntityId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        groups: Option<Vec<Group>>,
    },
    /// Delete entities, and every install link to them (other dates stay where they are).
    /// Unknown ids are ignored.
    RemoveEntities {
        ids: Vec<EntityId>,
    },
    /// Remove every entity and group.
    ClearScene,
    /// Change an entity's details: name, color, dates, properties.
    UpdateEntity {
        id: EntityId,
        patch: EntityPatch,
    },
    /// Replace the run's local path or clear it with null, leaving dates and geometry alone.
    SetRoute {
        id: EntityId,
        route: Option<Route>,
    },
    /// Inclusive gap limit for explicit service contacts in this scene.
    SetConnectionTolerance {
        metres: f64,
    },
    /// What the project's drawings say about it.
    SetProjectInfo {
        info: ProjectInfo,
    },
    /// Install logic: `to` installs after `from`, at least `lag` seconds later (default one
    /// day). Re-linking changes the lag. Rejected if it would close a cycle (SCH-002). Dates
    /// downstream are pushed later as needed.
    Link {
        from: EntityId,
        to: EntityId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number")]
        lag: Option<i64>,
    },
    /// Remove a link. Dates stay where they are.
    Unlink {
        from: EntityId,
        to: EntityId,
    },
    /// Install logic between groups: everything in `to` installs after everything in `from`, at
    /// least `lag` seconds later (default one day). Otherwise as `Link`.
    LinkGroups {
        from: GroupId,
        to: GroupId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number")]
        lag: Option<i64>,
    },
    /// Remove a link between groups. Dates stay where they are.
    UnlinkGroups {
        from: GroupId,
        to: GroupId,
    },
    /// Insert or replace groups by id. Parents must exist and groups must form a forest
    /// (GRP-001). Dates are pushed to satisfy the links between them.
    UpsertGroups {
        groups: Vec<Group>,
    },
    /// Replace every group (for example to restore a snapshot).
    SetGroups {
        groups: Vec<Group>,
    },
    /// Add building systems, or recolor existing ones (matched by name, ignoring case; the
    /// existing spelling is kept). Names must be non-blank and colors within 0..1 (SYS-001).
    UpsertSystems {
        systems: Vec<System>,
    },
    /// Replace every building system (for example to restore a snapshot).
    SetSystems {
        systems: Vec<System>,
    },
    /// Delete groups, and every link to them. Their entities and child groups move up to the
    /// nearest surviving ancestor (or become ungrouped). Dates stay where they are.
    RemoveGroups {
        ids: Vec<GroupId>,
    },
    /// Hide or show entities. Hidden entities aren't drawn, picked or framed; the scene itself
    /// doesn't change (VIS-001).
    SetHidden {
        ids: Vec<EntityId>,
        hidden: bool,
    },
    /// Show every hidden entity.
    ShowAll,
    /// Move entities into a group (`None`: ungrouped). The group's links can push their dates;
    /// rejected if they would then form a cycle.
    SetGroup {
        ids: Vec<EntityId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        group: Option<GroupId>,
    },
    /// Set an entity's position, orientation and size exactly. Edit tools use this: they
    /// compute the target pose from where a drag started, so nothing accumulates.
    SetPose {
        id: EntityId,
        pose: Pose,
    },
    /// Set many entities' poses in one step, exactly: all of them, or (if any pose is invalid
    /// or any entity unknown) none. Edit tools moving a selection use this, once per pointer
    /// move.
    SetPoses {
        poses: Vec<EntityPose>,
    },
    /// Translate entities by `delta` (world axes, meters).
    MoveEntities {
        ids: Vec<EntityId>,
        #[ts(type = "[number, number, number]")]
        delta: Vec3,
    },
    /// Rotate entities by `angle` radians about `axis` through `pivot` (right-hand rule).
    RotateEntities {
        ids: Vec<EntityId>,
        #[ts(type = "[number, number, number]")]
        axis: Vec3,
        angle: f64,
        #[ts(type = "[number, number, number]")]
        pivot: Vec3,
    },
    /// Multiply each entity's size along its own local axes; centers stay put.
    ScaleEntities {
        ids: Vec<EntityId>,
        #[ts(type = "[number, number, number]")]
        factors: Vec3,
    },
}

/// One entity's pose, for [`Command::SetPoses`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EntityPose {
    pub id: EntityId,
    pub pose: Pose,
}

/// What changed as a result of a command.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Event {
    CameraChanged {
        observation: Box<CameraObservation>,
    },
    TimeChanged {
        time: Timestamp,
    },
    ViewportChanged {
        viewport: Viewport,
    },
    /// Entities were added or removed.
    SceneChanged {
        count: usize,
    },
    /// Existing entities changed (details, group, links, or dates pushed by links), and perhaps
    /// their poses too.
    EntitiesChanged {
        ids: Vec<EntityId>,
    },
    /// Only these entities' poses changed (position, orientation, size): an edit that moves,
    /// turns or resizes them, and nothing else (ENG-002). Hosts that show no geometry can skip
    /// it.
    EntitiesMoved {
        ids: Vec<EntityId>,
    },
    /// Groups were added, renamed, moved or removed.
    /// The building systems changed.
    SystemsChanged {
        count: usize,
    },
    GroupsChanged {
        count: usize,
    },
    /// Entities were hidden or shown: every hidden entity, sorted.
    VisibilityChanged {
        hidden: Vec<EntityId>,
    },
    /// The site's ground was set, changed or cleared.
    TerrainChanged {
        present: bool,
    },
    /// Columns of the terrain's voxels changed: `[west, south, east, north]` column indices,
    /// inclusive (all of them if the materials changed).
    VoxelsChanged {
        region: [u32; 4],
    },
    ConnectionToleranceChanged {
        metres: f64,
    },
    ProjectInfoChanged,
}

#[derive(Clone, Debug, PartialEq, thiserror::Error, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum EngineError {
    #[error("camera rejected command: {error}")]
    Camera { error: CameraError },
    #[error("viewport must be finite and at least 1x1")]
    InvalidViewport,
    #[error("insets must be finite and not negative")]
    InvalidInsets,
    #[error("terrain is invalid (at least 2 × 2 nodes, a positive cell, a finite height per node)")]
    InvalidTerrain,
    #[error("entity {id:?} is invalid (non-finite placement, size or color)")]
    InvalidEntity { id: EntityId },
    #[error("no entity with id {id:?}")]
    UnknownEntity { id: EntityId },
    #[error("invalid edit: {reason}")]
    InvalidEdit { reason: String },
}

fn invalid(reason: &str) -> EngineError {
    EngineError::InvalidEdit {
        reason: reason.into(),
    }
}

const LOOP: &str = "that would make the sequence loop back on itself";

fn check_groups(groups: &[Group]) -> Result<(), EngineError> {
    if !groups_form_forest(groups) {
        return Err(invalid(
            "groups need unique ids and existing parents, and can't contain themselves",
        ));
    }
    if groups
        .iter()
        .any(|g| g.elevation.is_some_and(|z| !z.is_finite()))
    {
        return Err(invalid("a group's elevation must be a finite number"));
    }
    if !group_links_are_valid(groups) {
        return Err(invalid(
            "a group can install after each other group once, with a lag that isn't negative",
        ));
    }
    Ok(())
}

/// The group `to`, to change its link from `from`. Both must exist.
fn linked_group(
    groups: &mut [Group],
    from: GroupId,
    to: GroupId,
) -> Result<&mut Group, EngineError> {
    if let Some(id) = [from, to]
        .iter()
        .find(|id| !groups.iter().any(|g| g.id == **id))
    {
        return Err(invalid(&format!("no group with id {}", id.0)));
    }
    if from == to {
        return Err(invalid(LOOP));
    }
    Ok(groups.iter_mut().find(|g| g.id == to).expect("found above"))
}

const MESH_SIZE: &str = "a mesh can be moved and turned, but not resized";

fn resizes_mesh(e: &Entity, pose: &Pose) -> bool {
    !e.is_resizable() && e.size() != pose.size
}

impl From<CameraError> for EngineError {
    fn from(error: CameraError) -> Self {
        EngineError::Camera { error }
    }
}

/// Bounds framed by [`Command::FrameAll`] when the scene is empty.
pub const DEFAULT_FRAME_BOUNDS: Aabb = Aabb {
    min: Vec3::new(-10.0, -10.0, 0.0),
    max: Vec3::new(10.0, 10.0, 5.0),
};

pub struct Engine<M: CameraModel = TurntableCamera> {
    model: M,
    camera: M::State,
    viewport: Viewport,
    scene: Scene,
    time: Timestamp,
    input: InputMapper,
    dirty: bool,
    /// View state, not scene data: entities not drawn, picked or framed.
    hidden: std::collections::BTreeSet<EntityId>,
    /// View state: the parts of the viewport host windows cover.
    insets: Insets,
}

impl Default for Engine<TurntableCamera> {
    fn default() -> Self {
        Engine::with_model(TurntableCamera::default())
    }
}

impl Engine<TurntableCamera> {
    pub fn new() -> Self {
        Self::default()
    }
}

/// How far in from each edge of the viewport host UI covers it (logical px): floating panels
/// over the 3D view. Framing fits what it frames inside the rest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct Insets {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

impl Insets {
    pub fn is_valid(&self) -> bool {
        [self.left, self.top, self.right, self.bottom]
            .iter()
            .all(|v| v.is_finite() && *v >= 0.0)
    }

    /// The uncovered part of `vp`: `[left, top, right, bottom]` (logical px). Never less than a
    /// quarter of the viewport each way, however much is covered.
    pub fn free(&self, vp: &Viewport) -> [f64; 4] {
        let fit = |lo: f64, hi: f64, size: f64| {
            let room = size - lo - hi;
            let min = size * 0.25;
            if room >= min {
                (lo, size - hi)
            } else {
                // Shrink both sides in proportion until the minimum fits.
                let k = (size - min) / (lo + hi).max(1e-9);
                (lo * k, size - hi * k)
            }
        };
        let (l, r) = fit(self.left, self.right, vp.width);
        let (t, b) = fit(self.top, self.bottom, vp.height);
        [l, t, r, b]
    }
}

/// Borrowed view of the engine handed to the input mapper.
struct Ctx<'a, M: CameraModel> {
    model: &'a M,
    camera: &'a M::State,
    viewport: Viewport,
    scene: &'a Scene,
    time: Timestamp,
    hidden: &'a std::collections::BTreeSet<EntityId>,
}

impl<M: CameraModel> Ctx<'_, M> {
    /// The nearest shown element or terrain under the pixel (no ground-plane fallback).
    fn pick_geometry(&self, x: f64, y: f64) -> Option<Vec3> {
        let ray = self
            .model
            .observe(self.camera, &self.viewport)
            .screen_ray(x, y, &self.viewport);
        let element = self
            .scene
            .raycast_where(&ray, |e| {
                e.lifespan.contains(self.time) && !self.hidden.contains(&e.id)
            })
            .map(|(_, d)| d);
        let ground = self.scene.terrain().and_then(|t| t.raycast_ground(&ray));
        let nearest = match (element, ground) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        nearest.map(|d| ray.at(d))
    }

    fn pick(&self, x: f64, y: f64) -> Option<Vec3> {
        self.pick_geometry(x, y).or_else(|| {
            let ray =
                self.model
                    .observe(self.camera, &self.viewport)
                    .screen_ray(x, y, &self.viewport);
            ray.intersect_plane_z(0.0).map(|t| ray.at(t))
        })
    }
}

impl<M: CameraModel> InputContext for Ctx<'_, M> {
    fn observation(&self) -> CameraObservation {
        self.model.observe(self.camera, &self.viewport)
    }
    fn viewport(&self) -> Viewport {
        self.viewport
    }
    fn pick(&self, x: f64, y: f64) -> Option<Vec3> {
        Ctx::pick(self, x, y)
    }

    fn pick_geometry(&self, x: f64, y: f64) -> Option<Vec3> {
        Ctx::pick_geometry(self, x, y)
    }

    fn scene_bounds(&self) -> Option<Aabb> {
        let mut shown = self
            .scene
            .entities()
            .iter()
            .filter(|e| e.lifespan.contains(self.time) && !self.hidden.contains(&e.id));
        let first = shown.next()?.world_bounds();
        Some(shown.fold(first, |b, e| b.union(&e.world_bounds())))
    }
}

impl<M: CameraModel> Engine<M> {
    pub fn with_model(model: M) -> Self {
        let camera = model.initial();
        Engine {
            model,
            camera,
            viewport: Viewport::default(),
            scene: Scene::new(),
            time: Timestamp::default(),
            input: InputMapper::default(),
            dirty: true,
            hidden: std::collections::BTreeSet::new(),
            insets: Insets::default(),
        }
    }

    pub fn model(&self) -> &M {
        &self.model
    }

    pub fn camera_state(&self) -> &M::State {
        &self.camera
    }

    pub fn observe(&self) -> CameraObservation {
        self.model.observe(&self.camera, &self.viewport)
    }

    pub fn viewport(&self) -> Viewport {
        self.viewport
    }

    pub fn time(&self) -> Timestamp {
        self.time
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    pub fn bindings(&self) -> &InputBindings {
        &self.input.bindings
    }

    pub fn set_bindings(&mut self, bindings: InputBindings) {
        self.input.bindings = bindings;
    }

    /// Entities that exist at the current time.
    pub fn visible_entities(&self) -> impl Iterator<Item = &Entity> {
        self.scene.visible_at(self.time)
    }

    /// True if state changed since the last [`Engine::mark_drawn`].
    pub fn needs_redraw(&self) -> bool {
        self.dirty
    }

    pub fn mark_drawn(&mut self) {
        self.dirty = false;
    }

    /// Force a redraw for changes the engine cannot see (for example a device-pixel-ratio
    /// change, or a renderer option toggled by the host).
    pub fn request_redraw(&mut self) {
        self.dirty = true;
    }

    /// True while held keys need continuous `Tick` events.
    pub fn wants_ticks(&self) -> bool {
        self.input.is_moving()
    }

    /// The pivot marker is shown while the user is dragging.
    /// The pivot marker shows while orbiting: the point everything turns about.
    pub fn pivot_marker_visible(&self) -> bool {
        self.input.drag_mode() == Some(DragMode::Orbit)
    }

    pub fn drag_mode(&self) -> Option<DragMode> {
        self.input.drag_mode()
    }

    /// World point under a screen pixel: the nearest shown element or the terrain, else the
    /// ground plane z = 0.
    pub fn pick(&self, x: f64, y: f64) -> Option<Vec3> {
        self.ctx().pick(x, y)
    }

    /// World point of the nearest shown element or terrain under a screen pixel (no plane).
    pub fn pick_geometry(&self, x: f64, y: f64) -> Option<Vec3> {
        self.ctx().pick_geometry(x, y)
    }

    /// Entity under a screen pixel. With `include_inactive`, entities that don't exist at the
    /// current time (for example ghosted future work) are pickable too. Hidden entities never
    /// are.
    pub fn pick_entity(&self, x: f64, y: f64, include_inactive: bool) -> Option<EntityId> {
        let ray = self.observe().screen_ray(x, y, &self.viewport);
        self.scene
            .raycast_where(&ray, |e| {
                !self.hidden.contains(&e.id) && (include_inactive || e.lifespan.contains(self.time))
            })
            .map(|(id, _)| id)
    }

    /// Hidden entities (view state: not drawn, picked or framed).
    pub fn hidden(&self) -> &std::collections::BTreeSet<EntityId> {
        &self.hidden
    }

    pub fn is_hidden(&self, id: EntityId) -> bool {
        self.hidden.contains(&id)
    }

    fn ctx(&self) -> Ctx<'_, M> {
        Ctx {
            model: &self.model,
            camera: &self.camera,
            viewport: self.viewport,
            scene: &self.scene,
            time: self.time,
            hidden: &self.hidden,
        }
    }

    /// The parts of the viewport host windows cover.
    pub fn insets(&self) -> Insets {
        self.insets
    }

    /// The camera framing `bounds` in the uncovered part of the view: framed in the whole view
    /// (CAM-013), stepped back until that fits the uncovered part, then panned so its middle is
    /// the middle of the uncovered part. All three are ordinary camera commands, so every
    /// camera invariant still holds.
    fn frame_in_view(&self, bounds: Aabb) -> Result<M::State, EngineError> {
        let vp = self.viewport;
        let next = self
            .model
            .apply(&self.camera, &CameraCommand::Frame { bounds }, &vp)?;
        if self.insets == Insets::default() {
            return Ok(next);
        }
        let [l, t, r, b] = self.insets.free(&vp);
        let (fw, fh) = (r - l, b - t);
        let factor = (vp.width / fw).max(vp.height / fh);
        let next = if factor > 1.0 + 1e-9 {
            self.model
                .apply(&next, &CameraCommand::Dolly { factor }, &vp)?
        } else {
            next
        };
        let (dx, dy) = ((l + r - vp.width) * 0.5, (t + b - vp.height) * 0.5);
        if dx == 0.0 && dy == 0.0 {
            return Ok(next);
        }
        Ok(self
            .model
            .apply(&next, &CameraCommand::Pan { dx, dy }, &vp)?)
    }

    fn camera_changed(&mut self, next: M::State) -> Vec<Event> {
        if next == self.camera {
            return vec![];
        }
        self.camera = next;
        self.dirty = true;
        vec![Event::CameraChanged {
            observation: Box::new(self.observe()),
        }]
    }

    /// Apply one command. On error the engine state is unchanged.
    pub fn dispatch(&mut self, command: &Command) -> Result<Vec<Event>, EngineError> {
        match command {
            Command::Camera { command } => {
                let next = self.model.apply(&self.camera, command, &self.viewport)?;
                Ok(self.camera_changed(next))
            }
            Command::SetTime { time } => {
                if *time == self.time {
                    return Ok(vec![]);
                }
                self.time = *time;
                self.dirty = true;
                Ok(vec![Event::TimeChanged { time: *time }])
            }
            Command::SetViewport { width, height } => {
                let viewport = Viewport::new(*width, *height);
                if !viewport.is_valid() {
                    return Err(EngineError::InvalidViewport);
                }
                if viewport == self.viewport {
                    return Ok(vec![]);
                }
                self.viewport = viewport;
                self.dirty = true;
                Ok(vec![
                    Event::ViewportChanged { viewport },
                    Event::CameraChanged {
                        observation: Box::new(self.observe()),
                    },
                ])
            }
            Command::FrameAll => {
                // What's shown now; else everything shown at any time; else a default.
                let shown = |all_times: bool| {
                    let mut it = self.scene.entities().iter().filter(|e| {
                        !self.hidden.contains(&e.id)
                            && (all_times || e.lifespan.contains(self.time))
                    });
                    let first = it.next()?.world_bounds();
                    Some(it.fold(first, |b, e| b.union(&e.world_bounds())))
                };
                let bounds = shown(false)
                    .or_else(|| shown(true))
                    .unwrap_or(DEFAULT_FRAME_BOUNDS);
                let next = self.frame_in_view(bounds)?;
                Ok(self.camera_changed(next))
            }
            Command::FrameBounds { bounds } => {
                // The camera model checks the bounds.
                let next = self.frame_in_view(*bounds)?;
                Ok(self.camera_changed(next))
            }
            Command::SetInsets { insets } => {
                if !insets.is_valid() {
                    return Err(EngineError::InvalidInsets);
                }
                self.insets = *insets;
                Ok(vec![])
            }
            Command::SetTerrain { terrain } => {
                if terrain.as_ref().is_some_and(|t| !t.is_valid()) {
                    return Err(EngineError::InvalidTerrain);
                }
                if self.scene.terrain() == terrain.as_ref() {
                    return Ok(vec![]);
                }
                self.scene.set_terrain(terrain.clone());
                self.dirty = true;
                Ok(vec![Event::TerrainChanged {
                    present: terrain.is_some(),
                }])
            }
            Command::EditVoxels { columns, materials } => {
                let Some(voxels) = self.scene.terrain_mut().and_then(|t| t.voxels.as_mut()) else {
                    return Err(EngineError::InvalidEdit {
                        reason: "the terrain has no voxels to edit".into(),
                    });
                };
                if !voxels.apply(columns, materials.as_deref()) {
                    return Err(EngineError::InvalidEdit {
                        reason: "voxel columns out of range, out of order or of unknown materials"
                            .into(),
                    });
                }
                let all = [0, 0, voxels.columns - 1, voxels.rows - 1];
                let region = if materials.is_some() {
                    Some(all)
                } else {
                    voxels.region(columns)
                };
                self.dirty = true;
                Ok(region
                    .map(|region| vec![Event::VoxelsChanged { region }])
                    .unwrap_or_default())
            }
            Command::UpsertEntities { entities } | Command::RestoreEntities { entities, .. } => {
                if let Some(bad) = entities.iter().find(|e| !e.is_valid()) {
                    return Err(EngineError::InvalidEntity { id: bad.id });
                }
                let mut next = self.scene.entities().to_vec();
                let mut places: std::collections::HashMap<EntityId, usize> =
                    next.iter().zip(0..).map(|(e, i)| (e.id, i)).collect();
                for e in entities {
                    let place = *places.entry(e.id).or_insert(next.len());
                    match next.get_mut(place) {
                        Some(slot) => *slot = e.clone(),
                        None => next.push(e.clone()),
                    }
                }
                let ids: std::collections::HashSet<EntityId> = places.into_keys().collect();
                // Undoing deletion of a run may restore a previously broken connection.
                // Require an exact accounting of missing components in that snapshot.
                let mut groups = None;
                let restoring = if let Command::RestoreEntities {
                    missing,
                    groups: all,
                    ..
                } = command
                {
                    groups.clone_from(all);
                    if *missing != Scene::missing_targets(entities, |id| ids.contains(&id)) {
                        return Err(invalid(
                            "missing components must match the recorded attachments",
                        ));
                    }
                    true
                } else {
                    false
                };
                if let Some(bad) = entities.iter().find(|e| {
                    e.predecessors.iter().any(|p| !ids.contains(&p.id))
                        || !restoring
                            && e.route.as_ref().is_some_and(|route| {
                                let previous =
                                    self.scene.get(e.id).and_then(|old| old.route.as_deref());
                                !route.references_valid(previous, |id| ids.contains(&id))
                            })
                }) {
                    return Err(EngineError::InvalidEntity { id: bad.id });
                }
                self.commit(next, groups)
            }
            Command::RemoveEntities { ids } => {
                let gone: std::collections::HashSet<EntityId> = ids.iter().copied().collect();
                let next: Vec<Entity> = self
                    .scene
                    .entities()
                    .iter()
                    .filter(|e| !gone.contains(&e.id))
                    .map(|e| {
                        let mut e = e.clone();
                        e.predecessors.retain(|p| !gone.contains(&p.id));
                        e
                    })
                    .collect();
                self.hidden.retain(|id| !gone.contains(id));
                self.commit(next, None)
            }
            Command::ClearScene => {
                let had_terrain = self.scene.terrain().is_some();
                if self.scene.is_empty() && self.scene.groups().is_empty() && !had_terrain {
                    return Ok(vec![]);
                }
                let had_groups = !self.scene.groups().is_empty();
                self.scene.clear();
                self.dirty = true;
                let mut events = vec![Event::SceneChanged { count: 0 }];
                if had_groups {
                    events.push(Event::GroupsChanged { count: 0 });
                }
                if had_terrain {
                    events.push(Event::TerrainChanged { present: false });
                }
                if !self.hidden.is_empty() {
                    self.hidden.clear();
                    events.push(Event::VisibilityChanged { hidden: vec![] });
                }
                Ok(events)
            }
            Command::SetConnectionTolerance { metres } => {
                if !metres.is_finite() || *metres < 0.0 {
                    return Err(invalid(
                        "connection tolerance must be finite and non-negative",
                    ));
                }
                if self.scene.connection_tolerance() == *metres {
                    return Ok(vec![]);
                }
                self.scene.set_connection_tolerance(*metres);
                self.dirty = true;
                Ok(vec![Event::ConnectionToleranceChanged { metres: *metres }])
            }
            Command::SetProjectInfo { info } => {
                if self.scene.info() == info {
                    return Ok(vec![]);
                }
                self.scene.set_info(info.clone());
                Ok(vec![Event::ProjectInfoChanged])
            }
            Command::SetRoute { id, route } => {
                let run = self
                    .scene
                    .get(*id)
                    .ok_or(EngineError::UnknownEntity { id: *id })?;
                if run.route.as_deref() == route.as_ref() {
                    return Ok(vec![]);
                }
                if let Some(r) = route
                    && (!r.is_valid(*id)
                        || !r.references_valid(run.route.as_deref(), |target| {
                            self.scene.get(target).is_some()
                        }))
                {
                    return Err(invalid(
                        "route points must be finite and new attachments must name another component",
                    ));
                }
                if route.is_some() && !run.is_resizable() {
                    return Err(invalid(
                        "a mesh keeps its shape: only a box can take a path",
                    ));
                }
                let run = self.scene.get_mut(*id).expect("the run was just validated");
                run.route = route.clone().map(Box::new);
                self.dirty = true;
                Ok(vec![Event::EntitiesChanged { ids: vec![*id] }])
            }
            Command::UpdateEntity { id, patch } => {
                if !patch.is_valid() {
                    return Err(invalid(
                        "details must be finite, and removal must come after installation",
                    ));
                }
                let mut next = self.scene.entities().to_vec();
                let e = next
                    .iter_mut()
                    .find(|e| e.id == *id)
                    .ok_or(EngineError::UnknownEntity { id: *id })?;
                if !patch.apply(e) {
                    return Ok(vec![]);
                }
                self.commit(next, None)
            }
            Command::Link { from, to, lag } => {
                let lag = lag.unwrap_or(DEFAULT_LAG);
                if lag < 0 {
                    return Err(invalid("a link's lag can't be negative"));
                }
                for id in [from, to] {
                    if self.scene.get(*id).is_none() {
                        return Err(EngineError::UnknownEntity { id: *id });
                    }
                }
                if from == to {
                    return Err(invalid(LOOP));
                }
                let mut next = self.scene.entities().to_vec();
                let Some(e) = next.iter_mut().find(|e| e.id == *to) else {
                    return Err(EngineError::UnknownEntity { id: *to });
                };
                let link = Predecessor { id: *from, lag };
                match e.predecessors.iter_mut().find(|p| p.id == *from) {
                    Some(p) if *p == link => return Ok(vec![]),
                    Some(p) => *p = link,
                    None => e.predecessors.push(link),
                }
                self.commit(next, None)
            }
            Command::Unlink { from, to } => {
                let mut next = self.scene.entities().to_vec();
                let e = next
                    .iter_mut()
                    .find(|e| e.id == *to)
                    .ok_or(EngineError::UnknownEntity { id: *to })?;
                let before = e.predecessors.len();
                e.predecessors.retain(|p| p.id != *from);
                if e.predecessors.len() == before {
                    return Ok(vec![]);
                }
                self.commit(next, None)
            }
            Command::LinkGroups { from, to, lag } => {
                let link = GroupLink {
                    id: *from,
                    lag: lag.unwrap_or(DEFAULT_LAG),
                };
                let mut next = self.scene.groups().to_vec();
                let g = linked_group(&mut next, *from, *to)?;
                match g.predecessors.iter_mut().find(|p| p.id == *from) {
                    Some(p) => *p = link,
                    None => g.predecessors.push(link),
                }
                self.set_groups(next)
            }
            Command::UnlinkGroups { from, to } => {
                let mut next = self.scene.groups().to_vec();
                let g = linked_group(&mut next, *from, *to)?;
                g.predecessors.retain(|p| p.id != *from);
                self.set_groups(next)
            }
            Command::UpsertGroups { groups } => {
                let mut next = self.scene.groups().to_vec();
                for g in groups {
                    match next.iter_mut().find(|x| x.id == g.id) {
                        Some(slot) => *slot = g.clone(),
                        None => next.push(g.clone()),
                    }
                }
                self.set_groups(next)
            }
            Command::SetGroups { groups } => self.set_groups(groups.clone()),
            Command::UpsertSystems { systems } => {
                let mut next = self.scene.systems().to_vec();
                for s in systems {
                    let key = s.name.to_lowercase();
                    match next.iter_mut().find(|x| x.name.to_lowercase() == key) {
                        Some(slot) => slot.color = s.color,
                        None => next.push(s.clone()),
                    }
                }
                if !systems_are_valid(systems) {
                    return Err(invalid(
                        "systems need a name (no leading or trailing spaces, unique ignoring case) and a color within 0..1",
                    ));
                }
                self.set_systems(next)
            }
            Command::SetSystems { systems } => self.set_systems(systems.clone()),
            Command::RemoveGroups { ids } => {
                if let Some(id) = ids.iter().find(|id| self.scene.group(**id).is_none()) {
                    return Err(invalid(&format!("no group with id {}", id.0)));
                }
                if ids.is_empty() {
                    return Ok(vec![]);
                }
                // Members and children move up to the nearest ancestor that survives.
                let survivor = |mut g: Option<GroupId>| {
                    while let Some(id) = g.filter(|id| ids.contains(id)) {
                        g = self.scene.group(id).and_then(|x| x.parent);
                    }
                    g
                };
                let groups: Vec<Group> = self
                    .scene
                    .groups()
                    .iter()
                    .filter(|g| !ids.contains(&g.id))
                    .map(|g| {
                        let mut g = g.clone();
                        g.parent = survivor(g.parent);
                        g.predecessors.retain(|p| !ids.contains(&p.id));
                        g
                    })
                    .collect();
                let entities: Vec<Entity> = self
                    .scene
                    .entities()
                    .iter()
                    .map(|e| Entity {
                        group: survivor(e.group),
                        ..e.clone()
                    })
                    .collect();
                self.commit(entities, Some(groups))
            }
            Command::SetHidden { ids, hidden } => {
                if let Some(id) = ids.iter().find(|id| self.scene.get(**id).is_none()) {
                    return Err(EngineError::UnknownEntity { id: *id });
                }
                let mut next = self.hidden.clone();
                for id in ids {
                    if *hidden {
                        next.insert(*id);
                    } else {
                        next.remove(id);
                    }
                }
                Ok(self.set_hidden(next))
            }
            Command::ShowAll => Ok(self.set_hidden(std::collections::BTreeSet::new())),
            Command::SetGroup { ids, group } => {
                if let Some(id) = ids.iter().find(|id| self.scene.get(**id).is_none()) {
                    return Err(EngineError::UnknownEntity { id: *id });
                }
                if let Some(g) = group
                    && self.scene.group(*g).is_none()
                {
                    return Err(invalid(&format!("no group with id {}", g.0)));
                }
                let mut next = self.scene.entities().to_vec();
                for e in next.iter_mut().filter(|e| ids.contains(&e.id)) {
                    e.group = *group;
                }
                self.commit(next, None)
            }
            Command::SetPose { id, pose } => {
                // Normalize only when needed: re-normalizing a unit quaternion can flip its last
                // bit, which would turn a repeated SetPose into a spurious edit.
                let rotation = if (pose.rotation.length() - 1.0).abs() < 1e-12 {
                    pose.rotation
                } else {
                    pose.rotation.normalize()
                };
                let pose = Pose { rotation, ..*pose };
                if !pose.is_valid() {
                    return Err(invalid(
                        "pose must be finite, with a non-zero rotation and non-negative size",
                    ));
                }
                let e = self
                    .scene
                    .get_mut(*id)
                    .ok_or(EngineError::UnknownEntity { id: *id })?;
                if e.pose() == pose {
                    return Ok(vec![]);
                }
                if resizes_mesh(e, &pose) {
                    return Err(invalid(MESH_SIZE));
                }
                e.set_pose(pose);
                Ok(self.moved(vec![*id]))
            }
            Command::SetPoses { poses } => self.set_poses(poses),
            Command::MoveEntities { ids, delta } => {
                if !is_finite_vec(*delta) {
                    return Err(invalid("delta must be finite"));
                }
                self.edit_each(ids, *delta == Vec3::ZERO, |p| Pose {
                    origin: p.origin + *delta,
                    ..p
                })
            }
            Command::RotateEntities {
                ids,
                axis,
                angle,
                pivot,
            } => {
                if !is_finite_vec(*axis)
                    || !angle.is_finite()
                    || !is_finite_vec(*pivot)
                    || axis.length() < 1e-12
                {
                    return Err(invalid(
                        "rotation needs a finite non-zero axis, angle and pivot",
                    ));
                }
                let q = DQuat::from_axis_angle(axis.normalize(), *angle);
                self.edit_each(ids, *angle == 0.0, |p| Pose {
                    origin: *pivot + q * (p.origin - *pivot),
                    rotation: (q * p.rotation).normalize(),
                    ..p
                })
            }
            Command::ScaleEntities { ids, factors } => {
                if !is_finite_vec(*factors) || factors.cmple(Vec3::ZERO).any() {
                    return Err(invalid("scale factors must be finite and > 0"));
                }
                self.edit_each(ids, *factors == Vec3::ONE, |p| Pose {
                    size: p.size * *factors,
                    ..p
                })
            }
        }
    }

    /// Apply `edit` to every entity in `ids` (all-or-nothing: unknown ids reject the command).
    fn edit_each(
        &mut self,
        ids: &[EntityId],
        noop: bool,
        edit: impl Fn(Pose) -> Pose,
    ) -> Result<Vec<Event>, EngineError> {
        let next = ids
            .iter()
            .map(|id| match self.scene.get(*id) {
                Some(e) => Ok((*id, edit(e.pose()))),
                None => Err(EngineError::UnknownEntity { id: *id }),
            })
            .collect::<Result<Vec<(EntityId, Pose)>, _>>()?;
        if next.iter().any(|(_, p)| !p.is_valid()) {
            return Err(invalid("the edit would produce a non-finite pose"));
        }
        if next
            .iter()
            .any(|(id, p)| self.scene.get(*id).is_some_and(|e| resizes_mesh(e, p)))
        {
            return Err(invalid(MESH_SIZE));
        }
        if noop || ids.is_empty() {
            return Ok(vec![]);
        }
        for (id, pose) in &next {
            if let Some(e) = self.scene.get_mut(*id) {
                e.set_pose(*pose);
            }
        }
        Ok(self.moved(ids.to_vec()))
    }

    /// [`Command::SetPoses`]: validated first, then written in one pass over the scene (no
    /// per-entity lookups). Reports the entities whose pose actually changed, in scene order.
    fn set_poses(&mut self, poses: &[EntityPose]) -> Result<Vec<Event>, EngineError> {
        let mut next = std::collections::HashMap::with_capacity(poses.len());
        for p in poses {
            // As SetPose: normalized only when needed, so a repeat is no edit.
            let rotation = if (p.pose.rotation.length() - 1.0).abs() < 1e-12 {
                p.pose.rotation
            } else {
                p.pose.rotation.normalize()
            };
            let pose = Pose { rotation, ..p.pose };
            if !pose.is_valid() {
                return Err(invalid(
                    "pose must be finite, with a non-zero rotation and non-negative size",
                ));
            }
            next.insert(p.id, pose);
        }
        let known = self
            .scene
            .entities()
            .iter()
            .filter(|e| next.contains_key(&e.id))
            .count();
        if known < next.len() {
            let unknown = next
                .keys()
                .copied()
                .filter(|id| self.scene.get(*id).is_none())
                .min()
                .unwrap_or(EntityId(0));
            return Err(EngineError::UnknownEntity { id: unknown });
        }
        if self
            .scene
            .entities()
            .iter()
            .any(|e| next.get(&e.id).is_some_and(|p| resizes_mesh(e, p)))
        {
            return Err(invalid(MESH_SIZE));
        }
        let mut changed = Vec::new();
        for e in self.scene.entities_mut() {
            if let Some(pose) = next.get(&e.id)
                && e.pose() != *pose
            {
                e.set_pose(*pose);
                changed.push(e.id);
            }
        }
        if changed.is_empty() {
            return Ok(vec![]);
        }
        Ok(self.moved(changed))
    }

    /// Replace the entities with `next` (already validated), and the groups if given, after
    /// pushing dates to satisfy the install logic. Emits `GroupsChanged` if the groups differ,
    /// `SceneChanged` if entities were added and `EntitiesChanged` for the existing ones that
    /// differ (nothing if nothing changed). Rejected if the links would form a cycle (SCH-002).
    fn commit(
        &mut self,
        mut next: Vec<Entity>,
        groups: Option<Vec<Group>>,
    ) -> Result<Vec<Event>, EngineError> {
        let groups = groups.filter(|groups| groups != self.scene.groups());
        if let Some(groups) = &groups {
            check_groups(groups)?;
        }
        let logic = groups.as_deref().unwrap_or(self.scene.groups());
        if schedule::reschedule(&mut next, logic).is_none() {
            return Err(invalid(LOOP));
        }
        let mut events = Vec::new();
        if let Some(groups) = groups {
            events.push(Event::GroupsChanged {
                count: groups.len(),
            });
            self.scene.set_groups(groups);
            self.dirty = true;
        }
        let before: std::collections::HashMap<EntityId, &Entity> =
            self.scene.entities().iter().map(|e| (e.id, e)).collect();
        let kept = next.iter().filter(|e| before.contains_key(&e.id)).count();
        let added_or_removed = kept < next.len() || kept < before.len();
        let mut changed: Vec<EntityId> = next
            .iter()
            .filter(|e| before.get(&e.id).is_some_and(|b| *b != *e))
            .map(|e| e.id)
            .collect();
        changed.sort();
        if !added_or_removed && changed.is_empty() {
            return Ok(events);
        }
        self.scene.set_entities(next);
        self.dirty = true;
        if added_or_removed {
            events.push(Event::SceneChanged {
                count: self.scene.len(),
            });
        }
        if !changed.is_empty() {
            events.push(Event::EntitiesChanged { ids: changed });
        }
        Ok(events)
    }

    fn set_hidden(&mut self, next: std::collections::BTreeSet<EntityId>) -> Vec<Event> {
        if next == self.hidden {
            return vec![];
        }
        self.hidden = next;
        self.dirty = true;
        vec![Event::VisibilityChanged {
            hidden: self.hidden.iter().copied().collect(),
        }]
    }

    fn set_groups(&mut self, groups: Vec<Group>) -> Result<Vec<Event>, EngineError> {
        // Without a link between groups, they have no say in the dates.
        if groups.iter().any(|g| !g.predecessors.is_empty()) {
            return self.commit(self.scene.entities().to_vec(), Some(groups));
        }
        check_groups(&groups)?;
        if groups == self.scene.groups() {
            return Ok(vec![]);
        }
        self.scene.set_groups(groups);
        self.dirty = true;
        Ok(vec![Event::GroupsChanged {
            count: self.scene.groups().len(),
        }])
    }

    fn set_systems(&mut self, systems: Vec<System>) -> Result<Vec<Event>, EngineError> {
        if !systems_are_valid(&systems) {
            return Err(invalid(
                "systems need a name (no leading or trailing spaces, unique ignoring case) and a color within 0..1",
            ));
        }
        if systems == self.scene.systems() {
            return Ok(vec![]);
        }
        self.scene.set_systems(systems);
        self.dirty = true;
        Ok(vec![Event::SystemsChanged {
            count: self.scene.systems().len(),
        }])
    }

    /// Only poses changed (ENG-002).
    fn moved(&mut self, ids: Vec<EntityId>) -> Vec<Event> {
        self.dirty = true;
        vec![Event::EntitiesMoved { ids }]
    }

    /// Map an input event through the bindings and dispatch the resulting commands.
    pub fn handle_input(&mut self, event: &InputEvent) -> Result<Vec<Event>, EngineError> {
        let drag_before = self.input.drag_mode();
        let ctx = Ctx {
            model: &self.model,
            camera: &self.camera,
            viewport: self.viewport,
            scene: &self.scene,
            time: self.time,
            hidden: &self.hidden,
        };
        let commands = self.input.map(event, &ctx);
        if self.input.drag_mode() != drag_before {
            // The pivot marker appears or disappears.
            self.dirty = true;
        }
        let mut events = Vec::new();
        for command in &commands {
            events.extend(self.dispatch(command)?);
        }
        // One input, one camera report: choosing a pivot and the orbit or zoom about it are
        // one change to the view.
        let camera = |e: &Event| matches!(e, Event::CameraChanged { .. });
        if let Some(last) = events.iter().rposition(camera) {
            let mut i = 0;
            events.retain(|e| {
                i += 1;
                !camera(e) || i - 1 == last
            });
        }
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{Modifiers, PointerButton};

    #[test]
    fn noop_commands_emit_nothing() {
        let mut e = Engine::new();
        e.mark_drawn();
        let t = e.time();
        assert!(
            e.dispatch(&Command::SetTime { time: t })
                .unwrap()
                .is_empty()
        );
        let orbit = Command::Camera {
            command: CameraCommand::Orbit {
                yaw: 0.0,
                pitch: 0.0,
            },
        };
        assert!(e.dispatch(&orbit).unwrap().is_empty());
        assert!(!e.needs_redraw());
    }

    #[test]
    fn rejected_command_leaves_state() {
        let mut e = Engine::new();
        let before = *e.camera_state();
        let bad = Command::Camera {
            command: CameraCommand::Dolly { factor: -1.0 },
        };
        assert!(e.dispatch(&bad).is_err());
        assert_eq!(*e.camera_state(), before);
    }

    #[test]
    fn right_drag_turns_the_camera_in_place() {
        let mut e = boxed_scene();
        let vp = e.viewport();
        let at = (500.0, 300.0);
        let grab = e.observe().screen_ray(at.0, at.1, &vp).dir;
        let before = e.observe();
        press(&mut e, at, PointerButton::Secondary);
        assert!(!e.pivot_marker_visible(), "nothing to turn about");
        let to = (680.0, 390.0);
        let ev = drag_to(&mut e, to);
        assert_eq!(ev.len(), 1);
        let o = e.observe();
        assert_eq!(o.eye, before.eye, "the camera stays where it is");
        assert_eq!(o.right.z, 0.0, "no roll");
        assert!(
            ((o.pivot - o.eye).length() - (before.pivot - before.eye).length()).abs() < 1e-9,
            "the pivot swings with the view"
        );
        // What was grabbed is under the pointer.
        let (x, y) = o.project_to_screen(o.eye + grab * 10.0, &vp).unwrap();
        assert!(
            (x - to.0).abs() < 1e-6 && (y - to.1).abs() < 1e-6,
            "({x}, {y}) vs {to:?}"
        );
        // Back to the start, back to the same view (absolute, no drift).
        drag_to(&mut e, (612.0, 333.0));
        drag_to(&mut e, at);
        let back = e.observe();
        assert!((back.forward - before.forward).length() < 1e-9);
        release(&mut e, PointerButton::Secondary);
    }

    #[test]
    fn a_plain_left_drag_moves_no_camera() {
        // The primary button selects (a host draws a box with it); only Alt makes it orbit.
        let mut e = boxed_scene();
        let before = e.observe();
        press(&mut e, (500.0, 300.0), PointerButton::Primary);
        assert!(drag_to(&mut e, (680.0, 390.0)).is_empty());
        release(&mut e, PointerButton::Primary);
        assert_eq!(e.observe(), before);
        // Shift + the rotate button pans; the middle button pans.
        for (button, shift) in [
            (PointerButton::Secondary, true),
            (PointerButton::Middle, false),
        ] {
            let modifiers = Modifiers {
                shift,
                ..Modifiers::default()
            };
            press_with(&mut e, (500.0, 300.0), button, modifiers);
            assert_eq!(e.drag_mode(), Some(DragMode::Pan), "{button:?}");
            release(&mut e, button);
        }
    }

    /// A 4 m box at the origin, seen from up and to the side, in a 1200 × 800 view.
    fn boxed_scene() -> Engine {
        let mut e = Engine::new();
        for c in [
            Command::SetViewport {
                width: 1200.0,
                height: 800.0,
            },
            Command::UpsertEntities {
                entities: vec![Entity::boxed(
                    1,
                    "box",
                    Vec3::new(0.0, 0.0, 2.0),
                    Vec3::splat(4.0),
                    [0.6; 3],
                )],
            },
            Command::Camera {
                command: CameraCommand::LookAt {
                    eye: Vec3::new(30.0, -30.0, 18.0),
                    target: Vec3::new(-20.0, 10.0, 0.0),
                },
            },
        ] {
            e.dispatch(&c).unwrap();
        }
        e
    }

    fn press(e: &mut Engine, at: (f64, f64), button: PointerButton) {
        press_with(e, at, button, Modifiers::default());
    }

    /// Alt + primary orbits (the right button turns in place; Alt + it orbits too).
    fn press_orbit(e: &mut Engine, at: (f64, f64)) {
        let alt = Modifiers {
            alt: true,
            ..Modifiers::default()
        };
        press_with(e, at, PointerButton::Primary, alt);
    }

    fn press_with(e: &mut Engine, (x, y): (f64, f64), button: PointerButton, modifiers: Modifiers) {
        e.handle_input(&InputEvent::PointerDown {
            x,
            y,
            button,
            modifiers,
        })
        .unwrap();
    }

    fn drag_to(e: &mut Engine, (x, y): (f64, f64)) -> Vec<Event> {
        e.handle_input(&InputEvent::PointerMove {
            x,
            y,
            modifiers: Modifiers::default(),
        })
        .unwrap()
    }

    fn release(e: &mut Engine, button: PointerButton) {
        e.handle_input(&InputEvent::PointerUp { button }).unwrap();
    }

    #[test]
    fn orbit_turns_about_the_point_pressed() {
        let mut e = boxed_scene();
        let vp = e.viewport();
        let on_box = e
            .observe()
            .project_to_screen(Vec3::new(0.0, 0.0, 4.0), &vp)
            .unwrap();
        let grabbed = e.pick(on_box.0, on_box.1).unwrap();
        assert!(
            (e.observe().pivot - grabbed).length() > 1.0,
            "the pivot starts elsewhere"
        );
        // A click that doesn't drag leaves the pivot alone.
        let pivot = e.observe().pivot;
        press_orbit(&mut e, on_box);
        release(&mut e, PointerButton::Primary);
        assert_eq!(e.observe().pivot, pivot);
        // Dragging turns about the point taken hold of, which stays where it was pressed.
        press_orbit(&mut e, on_box);
        assert!(e.pivot_marker_visible());
        let eye = e.observe().eye;
        let events = drag_to(&mut e, (on_box.0 + 140.0, on_box.1 + 60.0));
        assert_eq!(events.len(), 1, "one camera report: {events:?}");
        let o = e.observe();
        assert!((o.pivot - grabbed).length() < 1e-9);
        assert!(
            ((o.eye - grabbed).length() - (eye - grabbed).length()).abs() < 1e-9,
            "distance to the grabbed point kept"
        );
        let (x, y) = o.project_to_screen(grabbed, &vp).unwrap();
        assert!(
            (x - on_box.0).abs() < 1e-6 && (y - on_box.1).abs() < 1e-6,
            "the grabbed point stays under the press: ({x}, {y}) vs {on_box:?}"
        );
        release(&mut e, PointerButton::Primary);
        assert!(!e.pivot_marker_visible());
        // Panning shows no pivot marker (nothing turns about it).
        press(&mut e, on_box, PointerButton::Secondary);
        assert!(!e.pivot_marker_visible());
        release(&mut e, PointerButton::Secondary);
    }

    #[test]
    fn orbit_pivots_are_never_out_of_reach_or_out_of_sight() {
        let mut e = boxed_scene();
        let vp = e.viewport();
        // Just under the horizon the ground is hundreds of meters out, far past the model:
        // no pivot there. The pivot (on screen) is kept.
        let horizon = (0..800)
            .map(|y| (600.0, y as f64))
            .find(|&(x, y)| {
                e.pick(x, y)
                    .is_some_and(|p| (p - e.observe().eye).length() > 300.0)
            })
            .expect("ground far out near the horizon");
        let pivot = e.observe().pivot;
        assert!(e.observe().project_to_screen(pivot, &vp).is_some());
        press_orbit(&mut e, horizon);
        drag_to(&mut e, (horizon.0 + 50.0, horizon.1));
        release(&mut e, PointerButton::Primary);
        assert!((e.observe().pivot - pivot).length() < 1e-9, "kept");
        // With the pivot off screen, pressing the sky takes the point there at the model's
        // depth: something you can see.
        e.dispatch(&Command::Camera {
            command: CameraCommand::SetPivot {
                point: e.observe().eye - e.observe().forward * 50.0,
            },
        })
        .unwrap();
        // At the model's depth along the view direction (which orbiting keeps, rigidly about
        // the pivot).
        let before = e.observe();
        let model = (Vec3::new(0.0, 0.0, 2.0) - before.eye).dot(before.forward);
        press_orbit(&mut e, (40.0, 30.0));
        drag_to(&mut e, (60.0, 30.0));
        release(&mut e, PointerButton::Primary);
        let o = e.observe();
        let (x, y) = o.project_to_screen(o.pivot, &vp).expect("in front");
        assert!((0.0..=1200.0).contains(&x) && (0.0..=800.0).contains(&y));
        let depth = (o.pivot - o.eye).dot(o.forward);
        assert!((depth - model).abs() < 1e-6, "{depth} vs {model}");
        // Double-click and zoom use the same reach.
        let pivot = e.observe().pivot;
        e.handle_input(&InputEvent::DoubleClick {
            x: horizon.0,
            y: horizon.1,
        })
        .unwrap();
        assert_eq!(e.observe().pivot, pivot, "no pivot out by the horizon");
    }

    #[test]
    fn framing_fits_the_part_of_the_view_windows_leave_uncovered() {
        let mut e = boxed_scene();
        let vp = e.viewport();
        let insets = Insets {
            left: 300.0,
            top: 0.0,
            right: 320.0,
            bottom: 260.0,
        };
        assert_eq!(
            e.dispatch(&Command::SetInsets { insets }).unwrap(),
            vec![],
            "view state: nothing to redraw"
        );
        let frames = [
            Command::FrameAll,
            Command::FrameBounds {
                bounds: Aabb::new(Vec3::new(-6.0, -1.0, 0.0), Vec3::new(9.0, 2.0, 7.0)),
            },
        ];
        for c in &frames {
            e.dispatch(c).unwrap();
            let o = e.observe();
            let bounds = match c {
                Command::FrameBounds { bounds } => *bounds,
                _ => Aabb::new(Vec3::new(-2.0, -2.0, 0.0), Vec3::new(2.0, 2.0, 4.0)),
            };
            let [l, t, r, b] = insets.free(&vp);
            let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for p in bounds.corners() {
                let (x, y) = o.project_to_screen(p, &vp).expect("in front");
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
            assert!(
                x0 >= l && x1 <= r && y0 >= t && y1 <= b,
                "{c:?}: [{x0:.0}, {y0:.0}, {x1:.0}, {y1:.0}] outside the uncovered [{l}, {t}, {r}, {b}]"
            );
            let middle = o.project_to_screen(bounds.center(), &vp).unwrap();
            assert!(
                (middle.0 - (l + r) / 2.0).abs() < 1.0 && (middle.1 - (t + b) / 2.0).abs() < 1.0,
                "{c:?}: centered in the uncovered part, at {middle:?}"
            );
        }
        // Covered almost entirely, a quarter of the view each way is still used.
        let crowded = Insets {
            left: 1000.0,
            top: 0.0,
            right: 1000.0,
            bottom: 0.0,
        };
        let [l, _, r, _] = crowded.free(&vp);
        assert!((r - l - vp.width * 0.25).abs() < 1e-9);
        assert!(
            e.dispatch(&Command::SetInsets {
                insets: Insets {
                    left: f64::NAN,
                    ..crowded
                }
            })
            .is_err()
        );
    }

    fn key(e: &mut Engine, code: &str, down: bool) {
        let ev = if down {
            InputEvent::KeyDown {
                code: code.into(),
                modifiers: Modifiers::default(),
            }
        } else {
            InputEvent::KeyUp { code: code.into() }
        };
        e.handle_input(&ev).unwrap();
    }

    #[test]
    fn walking_while_turning_traces_a_closed_circle() {
        // Holding W + Q for exactly one full turn (2π / turn_speed seconds), sliced into uneven
        // ticks, must bring the camera back to where it started: the arc is integrated exactly.
        let mut e = Engine::new();
        let start = e.observe();
        key(&mut e, "KeyW", true);
        key(&mut e, "KeyQ", true);
        let full_turn = std::f64::consts::TAU / e.bindings().turn_speed;
        let slices = [0.13, 0.5, 0.07, 1.0, 0.3];
        let total: f64 = slices.iter().sum();
        let mut t = 0.0;
        for dt in slices.iter().cycle() {
            let dt = dt * full_turn / total;
            e.handle_input(&InputEvent::Tick {
                dt: dt.min(full_turn - t),
            })
            .unwrap();
            t += dt;
            if t >= full_turn - 1e-12 {
                break;
            }
        }
        let end = e.observe();
        assert!(
            (end.eye - start.eye).length() < 1e-9,
            "{:?} vs {:?}",
            end.eye,
            start.eye
        );
        assert!((end.forward - start.forward).length() < 1e-9);
        assert_eq!(end.eye.z, start.eye.z);
    }

    #[test]
    fn r_and_f_move_vertically_q_and_e_turn() {
        let mut e = Engine::new();
        let start = e.observe();
        key(&mut e, "KeyR", true);
        e.handle_input(&InputEvent::Tick { dt: 0.5 }).unwrap();
        key(&mut e, "KeyR", false);
        let up = e.observe();
        assert!(up.eye.z > start.eye.z);
        assert_eq!((up.eye.x, up.eye.y), (start.eye.x, start.eye.y));
        key(&mut e, "KeyE", true);
        e.handle_input(&InputEvent::Tick { dt: 0.5 }).unwrap();
        let turned = e.observe();
        assert_eq!(turned.eye, up.eye, "turning moved the eye");
        assert!(
            turned.yaw() < up.yaw(),
            "E should turn right (clockwise from above)"
        );
    }

    #[test]
    fn home_frames_all() {
        let mut e = Engine::new();
        let ev = e
            .handle_input(&InputEvent::KeyDown {
                code: "Home".into(),
                modifiers: Modifiers::default(),
            })
            .unwrap();
        assert!(!ev.is_empty());
        assert!((e.observe().pivot - DEFAULT_FRAME_BOUNDS.center()).length() < 1e-9);
    }

    #[test]
    fn frame_all_on_empty_scene_uses_default_bounds() {
        let mut e = Engine::new();
        e.dispatch(&Command::FrameAll).unwrap();
        let o = e.observe();
        assert!((o.pivot - DEFAULT_FRAME_BOUNDS.center()).length() < 1e-9);
    }

    #[test]
    fn command_json_shape() {
        let c = Command::Camera {
            command: CameraCommand::Orbit {
                yaw: 0.5,
                pitch: 0.0,
            },
        };
        let json = serde_json::to_string(&c).unwrap();
        assert_eq!(
            json,
            r#"{"type":"camera","command":{"type":"orbit","yaw":0.5,"pitch":0.0}}"#
        );
    }
}
