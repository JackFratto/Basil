//! # basil-session
//!
//! An interactive editing session over the [`Engine`]: what a person does with a model, as
//! opposed to what the model is. It owns
//!
//! - **selection** (highlighted in 3D, orbit pivot moves to it) and **click-to-select**,
//! - the **transform gizmo** on the selection (move / rotate / scale drags), and arrow-key
//!   **nudges**,
//! - **snapping**, off until it is turned on (or while Ctrl or ⌘ is held): object snaps
//!   (corners, edge midpoints, face centers) and steps, for the gizmo, Insert and Draw alike,
//! - the **Insert** tool: a ready-made element from the [`catalog`] (doorway, column, strut,
//!   duct, ...) follows the pointer over surfaces until a click places it,
//! - the **Draw** tool ([`draw`]): shape a floor, roof, wall, column or mass in three clicks
//!   (a corner, the opposite corner, the height), or a pad on the terrain (a
//!   curved outline, then its level, with sides graded to meet the ground),
//! - **terrain brushes** ([`brush`]): paint, raise, lower, smooth and flatten the ground by
//!   dragging over it, and the cut and fill of every change to it ([`ground`]),
//! - **building systems**: adding and recoloring them, and coloring the model by them,
//! - **editing** with **undo/redo**: gizmo drags (one whole drag per step), details, groups and
//!   install logic, each recorded as the commands that revert and re-apply it,
//! - **4D playback** of the schedule,
//! - **view state**: mode, system colors, grid, the [`Theme`] (light, dark or paper), the ground
//!   smooth or as a card model ([`GroundStyle`]), hover highlighting,
//! - **dimensions** of the hovered entity (and of the selection while dragging the gizmo),
//! - **app actions** as data, and the [`Keymap`] that binds keys to them.
//!
//! It is platform-neutral (no browser, no windowing, no GPU). A host — `basil-web` in the
//! browser, `apps/desktop` with gpui — feeds it normalized [`InputEvent`]s and time steps,
//! renders [`Session::frame`], and drains the [`Outbox`] after each call to update its UI:
//! engine [`Event`]s, finished [`Edit`]s, and which session state [`Changes`]d.

pub mod action;
pub mod agent;
pub mod annotate;
pub mod blueprint;
pub mod brush;
pub mod catalog;
pub mod describe;
pub mod design;
pub mod draw;
pub mod drawings;
pub mod ground;
pub mod import;
pub mod kind;
pub mod phase;
pub mod project;
pub mod routes;
pub mod select;
pub mod sequence;
pub mod tools;

pub use action::{
    Action, AxonometricPreset, Coloring, KeyBinding, KeyChord, Keymap, NudgeDirection,
};
pub use annotate::{Dimension, DimensionLabel};
pub use basil_core::snap::SnapKind;
pub use brush::{BrushKind, BrushState};
pub use draw::terrain::PadSides;
pub use draw::{DrawKind, DrawState, DrawStep};
pub use ground::Earthwork;
pub use kind::Kind;
pub use select::{Marquee, SelectMode};

use basil_core::input::PointerButton;
use basil_core::manipulator::{Axis, Focus, Handle, MOVE_SNAP, Manipulator};
use basil_core::sketch::{FlatTri, Mark, MarkShape, Pen, Sketch, rgba};
use basil_core::snap::{self, Freedom, Snap, SnapPoint};
use basil_core::{
    CameraCommand, Command, Edit, Engine, EngineError, Entity, EntityId, EntityPatch, EntityPose,
    Event, Group, GroupId, InputBindings, InputEvent, Lifespan, Modifiers, Pose, ProjectInfo,
    PropertyValue, Scene, System, Timestamp, Tool, props,
};
use basil_render::{ColorBy, FrameData, FrameOptions, GroundStyle, Theme, ViewMode};
use catalog::Asset;
use std::collections::HashMap;

/// Pointer travel (CSS px) under which a press and release counts as a click, not a drag.
pub const CLICK_SLOP: f64 = 4.0;

/// The font measurements are drawn in (dimension labels, gizmo readouts): `DotGothic16`, a
/// subset under the SIL Open Font License (see `assets/fonts/README.md`). Hosts load these
/// bytes as [`MEASUREMENT_FONT_FAMILY`].
pub const MEASUREMENT_FONT: &[u8] = include_bytes!("../assets/fonts/DotGothic16.ttf");
pub const MEASUREMENT_FONT_FAMILY: &str = "DotGothic16";

/// Arrow-key nudge (meters); with Shift, [`NUDGE_LARGE`].
pub const NUDGE_STEP: f64 = 0.1;
pub const NUDGE_LARGE: f64 = 1.0;
/// The box around the point a snap caught: its sRGB color, and in logical pixels its size from
/// center to side and its line.
const SNAP_COLOR: [f32; 3] = [0.91, 0.13, 0.13];
const SNAP_HALF: f64 = 5.5;
const SNAP_LINE: f64 = 1.0;

/// Default 4D playback speed: 20 schedule days per second.
pub const DEFAULT_PLAYBACK_RATE: f64 = 20.0 * 86_400.0;

/// Which parts of the session's own state changed (engine changes arrive as [`Event`]s).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub selection: bool,
    /// The edit tool, the Insert or Draw tool starting or stopping, the Draw tool's step, or
    /// snapping turned on or off.
    pub tool: bool,
    /// View mode, system colors, grid, theme or background.
    pub view: bool,
    /// Hovered entity or its pointer position (tooltips follow the pointer), and with it the
    /// dimensions shown.
    pub hover: bool,
    pub playback: bool,
    /// Undo/redo availability.
    pub history: bool,
    /// [`Session::cursor`].
    pub cursor: bool,
    /// Entities hidden or shown.
    pub visibility: bool,
    /// [`Session::snap_indicator`].
    pub snap: bool,
    /// [`Session::marquee`]: the selection box being dragged out.
    pub marquee: bool,
}

impl Changes {
    pub fn any(&self) -> bool {
        *self != Changes::default()
    }
}

/// Everything that happened since the host last looked. See [`Session::take_outbox`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outbox {
    pub events: Vec<Event>,
    /// Gizmo drags that finished and changed an entity.
    pub edits: Vec<Edit>,
    pub changes: Changes,
}

impl Outbox {
    pub fn is_empty(&self) -> bool {
        self.events.is_empty() && self.edits.is_empty() && !self.changes.any()
    }
}

/// Whether a group's entities are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    Shown,
    /// Some shown, some hidden.
    Mixed,
    Hidden,
}

/// The pointer cursor the host should show over the viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    #[default]
    Default,
    /// Over a gizmo handle.
    Handle,
    /// Dragging a gizmo handle.
    Dragging,
    /// Placing a new element.
    Place,
}

/// An object snap the pointer is using, for the host to label ("Corner") beside its marker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapIndicator {
    pub kind: SnapKind,
    /// The snapped-to point (world).
    pub point: basil_core::Vec3,
    /// Where it is on screen (logical px).
    pub x: f64,
    pub y: f64,
}

/// What a gizmo drag has done so far ([`Session::gizmo_readout`]).
#[derive(Clone, Debug, PartialEq)]
pub struct GizmoReadout {
    pub text: String,
    /// The axis it is about (0 = X, 1 = Y, 2 = Z) for coloring, if just one.
    pub axis: Option<usize>,
    /// The pointer (logical px): show the readout beside it.
    pub x: f64,
    pub y: f64,
}

/// "+1.20 m", "\u{2212}450 mm" (a true minus sign).
fn signed_length(meters: f64) -> String {
    let sign = if meters < -5e-4 { '\u{2212}' } else { '+' };
    format!("{sign}{}", annotate::format_length(meters.abs()))
}

/// The Insert tool in progress.
#[derive(Clone, Copy, Debug)]
struct Placement {
    asset: &'static Asset,
    /// Where the new element would go now, if the pointer is over somewhere it can.
    preview: Option<Pose>,
    /// The element it would rest on.
    host: Option<EntityId>,
}

/// A gizmo drag in progress.
#[derive(Clone, Copy, Debug)]
struct Drag {
    /// The handle taken hold of.
    grabbed: Handle,
    /// What the move was locked to since.
    lock: Option<Handle>,
    /// The gizmo as it was when the drag started (drags are absolute from here: no drift).
    gizmo: Manipulator,
    from: (f64, f64),
    /// Where the pointer is now, and whether it has moved at all.
    to: (f64, f64),
    moved: bool,
    before: Pose,
}

impl Drag {
    /// What the drag moves along now.
    fn handle(&self) -> Handle {
        self.lock.unwrap_or(self.grabbed)
    }
}

#[derive(Debug, Default)]
struct Pointer {
    at: Option<(f64, f64)>,
    /// Buttons held, as a bit set.
    buttons: u8,
    /// Where a primary press that may become a click or a selection box started.
    press: Option<(f64, f64)>,
    /// Shift was held at that press (the click or box adds to the selection).
    press_shift: bool,
    /// Alt held, from the last pointer or Alt key event (shows the dimensions of the element
    /// under the pointer).
    alt: bool,
    /// Ctrl or ⌘ held, likewise (turns snapping on, or off if it is on).
    command: bool,
}

/// `KeyboardEvent.code` of either Alt (⌥) key.
fn is_alt(code: &str) -> bool {
    matches!(code, "AltLeft" | "AltRight")
}

/// `KeyboardEvent.code` of either Ctrl or ⌘ key.
fn is_command(code: &str) -> bool {
    matches!(
        code,
        "ControlLeft" | "ControlRight" | "MetaLeft" | "MetaRight"
    )
}

fn bit(button: PointerButton) -> u8 {
    match button {
        PointerButton::Primary => 1,
        PointerButton::Secondary => 2,
        PointerButton::Middle => 4,
    }
}

/// One undoable step: the commands that revert it and the commands that re-apply it.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// What the step did, for menus and tooltips ("Move Roof plant", "Edit material").
    pub label: String,
    pub undo: Vec<Command>,
    pub redo: Vec<Command>,
    /// The round of design options this step kept one from.
    design: Option<u32>,
}

impl Change {
    /// The step that turns `before` into `after`: groups replaced wholesale, changed entities
    /// restored by id, both in one command: links between groups could push dates, or be a loop,
    /// with only one of them back. `None` if nothing changed.
    fn between(label: &str, before: &Scene, after: &Scene) -> Option<Change> {
        let (mut undo, mut redo) = (Vec::new(), Vec::new());
        if before.terrain() != after.terrain() {
            undo.push(Command::SetTerrain {
                terrain: before.terrain().cloned(),
            });
            redo.push(Command::SetTerrain {
                terrain: after.terrain().cloned(),
            });
        }
        if before.connection_tolerance() != after.connection_tolerance() {
            undo.push(Command::SetConnectionTolerance {
                metres: before.connection_tolerance(),
            });
            redo.push(Command::SetConnectionTolerance {
                metres: after.connection_tolerance(),
            });
        }
        if before.info() != after.info() {
            undo.push(Command::SetProjectInfo {
                info: before.info().clone(),
            });
            redo.push(Command::SetProjectInfo {
                info: after.info().clone(),
            });
        }
        if before.systems() != after.systems() {
            undo.push(Command::SetSystems {
                systems: before.systems().to_vec(),
            });
            redo.push(Command::SetSystems {
                systems: after.systems().to_vec(),
            });
        }
        // An import adds thousands of elements in one step, too many to look for one by one.
        type ById<'a> = HashMap<EntityId, &'a Entity>;
        let by_id = |scene| -> ById<'_> {
            let entities = Scene::entities(scene).iter();
            entities.map(|e| (e.id, e)).collect()
        };
        let (old, new) = (by_id(before), by_id(after));
        let ids = |scene: &Scene, other: &ById<'_>| -> Vec<EntityId> {
            let ids = scene.entities().iter().map(|e| e.id);
            ids.filter(|id| !other.contains_key(id)).collect()
        };
        let (added, removed) = (ids(after, &old), ids(before, &new));
        let changed: Vec<EntityId> = before
            .entities()
            .iter()
            .filter(|e| new.get(&e.id).is_some_and(|a| a != e))
            .map(|e| e.id)
            .collect();
        let regrouped = before.groups() != after.groups();
        let restore = |scene: &Scene, by_id: &ById<'_>, ids: &[&[EntityId]]| {
            let entities: Vec<_> = ids
                .iter()
                .flat_map(|ids| ids.iter())
                .filter_map(|id| by_id.get(id).map(|e| Entity::clone(e)))
                .collect();
            let missing = scene.missing_route_targets(&entities);
            let groups = regrouped.then(|| scene.groups().to_vec());
            match groups {
                Some(groups) if entities.is_empty() => Command::SetGroups { groups },
                None if missing.is_empty() => Command::UpsertEntities { entities },
                groups => Command::RestoreEntities {
                    entities,
                    missing,
                    groups,
                },
            }
        };
        // Removals first, then one upsert (so restored links find their elements).
        if !added.is_empty() {
            undo.push(Command::RemoveEntities { ids: added.clone() });
        }
        if !removed.is_empty() {
            redo.push(Command::RemoveEntities {
                ids: removed.clone(),
            });
        }
        if regrouped || !changed.is_empty() || !removed.is_empty() {
            undo.push(restore(before, &old, &[&removed, &changed]));
        }
        if regrouped || !changed.is_empty() || !added.is_empty() {
            redo.push(restore(after, &new, &[&added, &changed]));
        }
        (!undo.is_empty()).then(|| Change {
            label: label.into(),
            undo,
            redo,
            design: None,
        })
    }
}

#[derive(Debug, Default)]
struct History {
    undo: Vec<Change>,
    redo: Vec<Change>,
}

#[derive(Debug)]
struct Playback {
    playing: bool,
    /// Schedule seconds per real second.
    rate: f64,
    range: Option<(Timestamp, Timestamp)>,
    /// Sub-second remainder carried between ticks.
    carry: f64,
}

/// See the [crate docs](crate).
pub struct Session {
    engine: Engine,
    agent: agent::Connection,
    board: design::Board,
    view: FrameOptions,
    /// The theme `view.palette` came from (its paper may since have been changed).
    theme: Theme,
    /// The selected elements, in the order they were picked.
    selected: Vec<EntityId>,
    /// The selection box being dragged out.
    marquee: Option<Marquee>,
    /// Each selected element's pose when the gizmo drag in progress started.
    dragging: Vec<(EntityId, Pose)>,
    /// What that drag can snap to: every other shown element's snap points, found and
    /// projected once when it first snaps (only the dragged elements move while it lasts), and
    /// again only if the camera moves.
    drag_snap: Option<snap::SnapIndex>,
    /// Whether moves, sizes, turns, Insert and Draw snap (see [`Session::set_snapping`]).
    snapping: bool,
    /// The selected group (shown as the box around its members).
    group: Option<GroupId>,
    /// The selected group's box, computed when first drawn after a change.
    hull: Option<basil_core::Hull>,
    tool: Tool,
    handle_hover: Option<Handle>,
    drag: Option<Drag>,
    pointer: Pointer,
    hover_point: Option<(f64, f64)>,
    history: History,
    /// The scene as last opened or saved, to tell whether there is unsaved work.
    saved: Scene,
    playback: Playback,
    keymap: Keymap,
    outbox: Outbox,
    /// True while applying a recorded edit (which mustn't invalidate history).
    recording: bool,
    /// The object snap in use by a drag or placement.
    snap: Option<Snap>,
    placing: Option<Placement>,
    /// The Draw tool, while it is on.
    drawing: Option<draw::Drawing>,
    routing: Option<routes::RouteTool>,
    // Derived on demand and shared between the overlay and warning list until the next edit.
    breaks: std::sync::OnceLock<Vec<basil_core::BrokenConnection>>,
    /// The elements the last undo step nudged (arrow keys), so held keys make one step.
    nudging: Option<Vec<EntityId>>,
    /// What the Insert key places (the last asset chosen).
    last_asset: &'static Asset,
    /// What the Draw key draws (the last chosen).
    last_draw: draw::DrawKind,
    /// The color terrain is drawn and painted in next.
    terrain_color: [f32; 3],
    /// The terrain brush, while it is on.
    brush: Option<brush::Brush>,
    /// Its radius (meters), kept between uses.
    brush_radius: f64,
    /// Its strength, in [`brush::BRUSH_STRENGTHS`], kept between uses.
    brush_strength: usize,
    /// How the sides of the next pad meet the ground.
    pad_sides: PadSides,
    ground_style: GroundStyle,
    /// The ground moved by the last change to it.
    earthwork: Option<Earthwork>,
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    pub fn new() -> Self {
        Self::with_engine(Engine::new())
    }

    pub fn with_engine(engine: Engine) -> Self {
        Session {
            saved: engine.scene().clone(),
            engine,
            agent: agent::Connection::default(),
            board: design::Board::default(),
            view: FrameOptions::default(),
            theme: Theme::default(),
            selected: Vec::new(),
            marquee: None,
            dragging: Vec::new(),
            drag_snap: None,
            snapping: false,
            group: None,
            hull: None,
            tool: Tool::default(),
            handle_hover: None,
            drag: None,
            pointer: Pointer::default(),
            hover_point: None,
            history: History::default(),
            playback: Playback {
                playing: false,
                rate: DEFAULT_PLAYBACK_RATE,
                range: None,
                carry: 0.0,
            },
            keymap: Keymap::default(),
            outbox: Outbox::default(),
            recording: false,
            snap: None,
            placing: None,
            drawing: None,
            routing: None,
            breaks: std::sync::OnceLock::new(),
            nudging: None,
            last_asset: catalog::block(),
            last_draw: draw::DrawKind::Element(
                catalog::asset_by_id(draw::DRAWABLE[0].0).unwrap_or(catalog::block()),
            ),
            terrain_color: draw::terrain::TERRAIN_COLORS[0].2,
            brush: None,
            brush_radius: brush::DEFAULT_BRUSH_RADIUS,
            brush_strength: brush::DEFAULT_BRUSH_STRENGTH,
            pad_sides: PadSides::default(),
            ground_style: GroundStyle::default(),
            earthwork: None,
        }
    }

    // ------------------------------------------------------------------ engine

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// Apply an engine command. On error nothing changes. Edits made this way aren't undoable
    /// and clear the undo history (it may no longer apply); use [`Session::edit`] for undoable
    /// edits.
    pub fn dispatch(&mut self, command: &Command) -> Result<Vec<Event>, EngineError> {
        let events = self.engine.dispatch(command)?;
        self.absorb(&events);
        Ok(events)
    }

    /// Dispatch as part of a recorded edit, undo or redo.
    fn apply(&mut self, command: &Command) -> Result<Vec<Event>, EngineError> {
        let was = std::mem::replace(&mut self.recording, true);
        let result = self.dispatch(command);
        self.recording = was;
        result
    }

    /// Feed input straight to camera navigation, bypassing the gizmo, selection and hover.
    /// This is the conformance-tested input path; interactive hosts use [`Session::input`].
    pub fn navigate(&mut self, event: &InputEvent) -> Result<Vec<Event>, EngineError> {
        let events = self.engine.handle_input(event)?;
        self.absorb(&events);
        Ok(events)
    }

    pub fn set_viewport(&mut self, width: f64, height: f64) -> Result<(), EngineError> {
        self.dispatch(&Command::SetViewport { width, height })
            .map(drop)
    }

    pub fn set_bindings(&mut self, bindings: InputBindings) {
        self.engine.set_bindings(bindings);
    }

    fn absorb(&mut self, events: &[Event]) {
        // The terrain's mesh is built once per change and shared by every frame after.
        if events
            .iter()
            .any(|e| matches!(e, Event::TerrainChanged { .. }))
        {
            self.build_ground();
        }
        // Whatever the last change to the ground moved, this one is another (whoever makes it
        // says what it moved once it is done).
        if self.earthwork.is_some()
            && events.iter().any(|e| {
                matches!(
                    e,
                    Event::TerrainChanged { .. } | Event::VoxelsChanged { .. }
                )
            })
        {
            self.earthwork = None;
            self.outbox.changes.tool = true;
        }
        // An edit to its columns rebuilds only the chunks of the mesh it reached.
        for e in events {
            if let Event::VoxelsChanged { region } = e
                && let (Some(mesh), Some(v)) = (
                    &self.view.terrain,
                    self.engine
                        .scene()
                        .terrain()
                        .and_then(|t| t.voxels.as_ref()),
                )
            {
                self.view.terrain = Some(std::sync::Arc::new(mesh.rebuilt(v, *region)));
            }
        }
        let edited = events.iter().any(|e| {
            matches!(
                e,
                Event::SceneChanged { .. }
                    | Event::EntitiesChanged { .. }
                    | Event::EntitiesMoved { .. }
                    | Event::GroupsChanged { .. }
                    | Event::SystemsChanged { .. }
                    | Event::TerrainChanged { .. }
                    | Event::VoxelsChanged { .. }
                    | Event::ConnectionToleranceChanged { .. }
            )
        });
        if events
            .iter()
            .any(|e| matches!(e, Event::SystemsChanged { .. }))
            && self
                .view
                .color_by
                .as_ref()
                .is_some_and(|c| c.key == props::SYSTEM)
        {
            // Coloring by system follows the systems' colors.
            self.view.color_by = Some(ColorBy::from_systems(self.engine.scene().systems()));
            self.view_changed();
        }
        let regrouped = events
            .iter()
            .any(|e| matches!(e, Event::GroupsChanged { .. }));
        if regrouped && self.coloring() == Some(Coloring::Phase) {
            self.set_coloring(Coloring::Phase);
        }
        self.outbox.events.extend_from_slice(events);
        if events
            .iter()
            .any(|e| matches!(e, Event::VisibilityChanged { .. }))
        {
            // Hidden things can't stay selected or hovered.
            if self.selected.iter().any(|id| self.engine.is_hidden(*id)) {
                self.finish_drag();
                let shown = self
                    .selected
                    .iter()
                    .copied()
                    .filter(|id| !self.engine.is_hidden(*id))
                    .collect();
                self.set_selection(shown);
            }
            if self.view.hover.is_some_and(|id| self.engine.is_hidden(id)) {
                self.set_hover(None, None);
            }
            self.outbox.changes.visibility = true;
        }
        if edited {
            self.breaks.take();
            self.agent.invalidate_repairs(self.engine.scene());
            self.board.outdate();
            self.dismiss_agent_ask();
            self.cancel_route();
            if !self.recording && (!self.history.undo.is_empty() || !self.history.redo.is_empty()) {
                self.history = History::default();
                self.outbox.changes.history = true;
            }
            self.reconcile();
        }
    }

    /// After entities changed: drop references to entities that are gone.
    fn reconcile(&mut self) {
        let gone = |s: &Self, id: Option<EntityId>| {
            id.is_some_and(|id| s.engine.scene().get(id).is_none())
        };
        if self.selected.iter().any(|id| gone(self, Some(*id))) {
            self.drag = None;
            self.dragging.clear();
            let left = self
                .selected
                .iter()
                .copied()
                .filter(|id| !gone(self, Some(*id)))
                .collect();
            self.set_selection(left);
        }
        if gone(self, self.view.hover) {
            self.set_hover(None, None);
        }
        // Members may have moved, joined or left the selected group.
        self.hull = None;
        if self
            .group
            .is_some_and(|g| self.engine.scene().group(g).is_none())
        {
            self.group = None;
            self.outbox.changes.selection = true;
        }
    }

    // ------------------------------------------------------------------ interactive input

    /// True while a construction tool or a brush is on: clicks place, draw or brush, and nothing
    /// is hovered, box-selected or dragged by the gizmo.
    fn building(&self) -> bool {
        self.placing.is_some()
            || self.drawing.is_some()
            || self.brush.is_some()
            || self.routing.is_some()
    }

    /// Route pointer and key input: gizmo handles first, then selecting (a click, or a box
    /// dragged out with the primary button) and hover, then camera navigation. Engine events go
    /// to the [`Outbox`].
    pub fn input(&mut self, event: &InputEvent) -> Result<(), EngineError> {
        self.track_pointer(event);
        // Holding (or letting go of) the snap key takes effect at once, the pointer still.
        if matches!(event, InputEvent::KeyDown { code, .. } | InputEvent::KeyUp { code } if is_command(code))
        {
            self.follow_pointer()?;
        }
        if let InputEvent::PointerDown { .. } = event {
            self.set_hover(None, None);
        }
        if let Some(result) = self.brush_input(event) {
            return result;
        }
        if !self.building()
            && let Some(result) = self.manipulate(event)
        {
            return result;
        }
        match *event {
            InputEvent::PointerDown {
                x,
                y,
                button,
                modifiers,
            } => {
                // Alt + the primary button orbits instead, except that a click still places or
                // draws.
                let clicks =
                    button == PointerButton::Primary && (!modifiers.alt || self.building());
                self.pointer.press = clicks.then_some((x, y));
                self.pointer.press_shift = modifiers.shift;
            }
            InputEvent::PointerMove { x, y, .. }
                if self.pointer.buttons == 0 && !self.building() =>
            {
                self.hover_at(x, y);
            }
            // Past the click slop, a primary press drags out a selection box.
            InputEvent::PointerMove { x, y, .. } if !self.building() => {
                if let Some(from) = self.pointer.press
                    && (self.marquee.is_some() || (x - from.0).hypot(y - from.1) > CLICK_SLOP)
                {
                    self.marquee = Some(Marquee {
                        from,
                        to: (x, y),
                        add: self.pointer.press_shift,
                    });
                    self.outbox.changes.marquee = true;
                }
            }
            _ => {}
        }
        self.navigate(event)?;
        if let InputEvent::PointerUp {
            button: PointerButton::Primary,
        } = event
        {
            let press = self.pointer.press.take();
            let ghosts = self.view.mode == ViewMode::Inspect;
            if let Some(m) = self.marquee.take() {
                self.outbox.changes.marquee = true;
                let caught = select::caught(&self.engine, m.rect(), m.crossing(), ghosts);
                let mode = if m.add {
                    SelectMode::Add
                } else {
                    SelectMode::Replace
                };
                self.select_many(&caught, mode);
            } else if let (Some((x0, y0)), Some((x, y))) = (press, self.pointer.at)
                && (x - x0).hypot(y - y0) <= CLICK_SLOP
            {
                if self.routing.is_some() {
                    self.route_click(x, y)?;
                } else if self.placing.is_some() {
                    self.insert_at(x, y)?;
                } else if self.drawing.is_some() {
                    self.draw_click(x, y)?;
                } else if self.brush.is_some() {
                    // A click off the ground: nothing to brush.
                } else {
                    let hit = self.engine.pick_entity(x, y, ghosts);
                    match (hit, self.pointer.press_shift) {
                        // Shift + click toggles one element; Shift + a click on nothing keeps
                        // the selection.
                        (Some(id), true) => self.select_many(&[id], SelectMode::Toggle),
                        (None, true) => {}
                        (hit, false) => self.select(hit),
                    }
                }
            }
        }
        // A press cleared the hover: with every button up again, it's whatever is under the
        // pointer (so ⌥ right after a click shows that element's dimensions).
        if matches!(event, InputEvent::PointerUp { .. })
            && self.pointer.buttons == 0
            && !self.building()
            && self.drag.is_none()
            && let Some((x, y)) = self.pointer.at
        {
            self.hover_at(x, y);
        }
        // The pointer, or the camera under it, moved: follow with the placement preview or the
        // drawing.
        if self.pointer.buttons == 0 {
            self.update_placement();
            self.update_draw();
            self.update_brush();
            if self.routing.is_some() {
                self.engine.request_redraw();
            }
        }
        Ok(())
    }

    fn track_pointer(&mut self, event: &InputEvent) {
        let alt_before = self.pointer.alt;
        let p = &mut self.pointer;
        match *event {
            InputEvent::PointerDown {
                x,
                y,
                button,
                modifiers,
            } => {
                p.buttons |= bit(button);
                p.at = Some((x, y));
                p.alt = modifiers.alt;
                p.command = modifiers.ctrl || modifiers.meta;
            }
            InputEvent::PointerMove { x, y, modifiers } => {
                p.at = Some((x, y));
                p.alt = modifiers.alt;
                p.command = modifiers.ctrl || modifiers.meta;
            }
            InputEvent::PointerUp { button } => p.buttons &= !bit(button),
            InputEvent::KeyDown { ref code, .. } if is_alt(code) => p.alt = true,
            InputEvent::KeyUp { ref code } if is_alt(code) => p.alt = false,
            InputEvent::KeyDown { ref code, .. } if is_command(code) => p.command = true,
            InputEvent::KeyUp { ref code } if is_command(code) => p.command = false,
            InputEvent::Blur => {
                p.buttons = 0;
                p.press = None;
                p.alt = false;
                p.command = false;
                if self.marquee.take().is_some() {
                    self.outbox.changes.marquee = true;
                }
            }
            _ => {}
        }
        // Alt shows (or hides) the dimensions of the element under the pointer.
        if p.alt != alt_before {
            self.outbox.changes.hover = true;
            self.engine.request_redraw();
        }
    }

    /// The pointer left the viewport: clear hover highlighting.
    pub fn pointer_left(&mut self) {
        self.set_hover(None, None);
        self.pointer.at = None;
        self.update_placement();
        self.update_draw();
        self.update_brush();
        if self.handle_hover.take().is_some() {
            self.outbox.changes.cursor = true;
            self.engine.request_redraw();
        }
    }

    /// Advance continuous motion (held navigation keys) and playback by `dt` seconds.
    pub fn tick(&mut self, dt: f64) -> Result<(), EngineError> {
        if self.engine.wants_ticks() {
            self.navigate(&InputEvent::Tick { dt })?;
            self.update_placement();
            self.update_draw();
            self.update_brush();
        }
        if self.playback.playing {
            let Some((_, end)) = self.schedule_range() else {
                return self.set_playing(false);
            };
            if dt.is_finite() && dt > 0.0 {
                let advance = dt * self.playback.rate + self.playback.carry;
                let whole = advance.floor();
                self.playback.carry = advance - whole;
                let now = self.engine.time();
                let t = Timestamp(now.0.saturating_add(whole as i64).min(end.0));
                if t != now {
                    self.dispatch(&Command::SetTime { time: t })?;
                }
            }
            if self.engine.time() >= end {
                self.set_playing(false)?;
            }
        }
        Ok(())
    }

    /// True while something animates (held navigation keys, playback): call [`Session::tick`]
    /// every frame.
    pub fn wants_ticks(&self) -> bool {
        self.engine.wants_ticks() || self.playback.playing
    }

    // ------------------------------------------------------------------ selection & tools

    /// The one selected element: `None` when nothing is selected, or several are (see
    /// [`Session::selected`]). The details editor, the rotate and scale tools and the details
    /// card work on it.
    pub fn selection(&self) -> Option<EntityId> {
        match self.selected.as_slice() {
            [id] => Some(*id),
            _ => None,
        }
    }

    /// Every selected element, in the order picked.
    pub fn selected(&self) -> &[EntityId] {
        &self.selected
    }

    /// Select one entity (or clear with `None`): it is outlined, gets the gizmo, and becomes the
    /// orbit pivot. Unknown ids clear the selection.
    pub fn select(&mut self, id: Option<EntityId>) {
        self.select_many(&id.into_iter().collect::<Vec<_>>(), SelectMode::Replace);
    }

    /// Select several entities: instead of the selection, added to it, or each toggled in or
    /// out. Unknown ids are ignored. The orbit pivot moves to the middle of what is selected.
    pub fn select_many(&mut self, ids: &[EntityId], mode: SelectMode) {
        let known = |id: &EntityId| self.engine.scene().get(*id).is_some();
        let mut next = match mode {
            SelectMode::Replace => Vec::new(),
            SelectMode::Add | SelectMode::Toggle => self.selected.clone(),
        };
        for id in ids.iter().filter(|id| known(id)) {
            match next.iter().position(|s| s == id) {
                Some(i) if mode == SelectMode::Toggle => {
                    next.remove(i);
                }
                Some(_) => {}
                None => next.push(*id),
            }
        }
        if next == self.selected {
            return;
        }
        self.finish_drag();
        self.nudging = None;
        self.set_selection(next);
        if let Some(bounds) = self.selected_bounds() {
            // A finite center is always a valid pivot.
            let _ = self.dispatch(&Command::Camera {
                command: CameraCommand::SetPivot {
                    point: bounds.center(),
                },
            });
        }
    }

    /// The box around everything selected.
    fn selected_bounds(&self) -> Option<basil_core::Aabb> {
        self.selected
            .iter()
            .filter_map(|id| self.engine.scene().get(*id))
            .map(Entity::world_bounds)
            .reduce(|a, b| a.union(&b))
    }

    /// The selection box being dragged out (viewport px), for hosts to draw: solid for a window
    /// (left to right), dashed for a crossing (right to left).
    pub fn marquee(&self) -> Option<Marquee> {
        self.marquee
    }

    /// The selected group, if any. Selecting a group clears the entity selection and the
    /// other way around.
    pub fn selected_group(&self) -> Option<GroupId> {
        self.group
    }

    /// Select a group (or clear with `None`): the box around everything in it (nested groups
    /// included) is drawn over the scene, and its center becomes the orbit pivot.
    pub fn select_group(&mut self, group: Option<GroupId>) {
        let group = group.filter(|g| self.engine.scene().group(*g).is_some());
        if group == self.group {
            return;
        }
        if group.is_some() && !self.selected.is_empty() {
            self.finish_drag();
            self.set_selection(Vec::new());
        }
        self.group = group;
        self.hull = None;
        self.outbox.changes.selection = true;
        self.engine.request_redraw();
        if let Some(bounds) = group.and_then(|g| self.group_bounds(g)) {
            let _ = self.dispatch(&Command::Camera {
                command: CameraCommand::SetPivot {
                    point: bounds.center(),
                },
            });
        }
    }

    /// The blueprint sheet of a group (plan, elevations, schedule), with the selection
    /// highlighted.
    pub fn blueprint(&self, group: GroupId) -> Option<blueprint::Sheet> {
        blueprint::sheet(&self.engine, group, &self.selected)
    }

    // ------------------------------------------------------------------ visibility

    /// Hide or show entities (not drawn, picked or framed; the model is unchanged). Hiding the
    /// selection deselects it.
    pub fn set_hidden(&mut self, ids: &[EntityId], hidden: bool) -> Result<(), EngineError> {
        self.dispatch_view(&Command::SetHidden {
            ids: ids.to_vec(),
            hidden,
        })
    }

    pub fn toggle_hidden(&mut self, id: EntityId) -> Result<(), EngineError> {
        let hidden = self.engine.is_hidden(id);
        self.set_hidden(&[id], !hidden)
    }

    pub fn show_all(&mut self) -> Result<(), EngineError> {
        self.dispatch_view(&Command::ShowAll)
    }

    /// Whether a group's entities (nested groups included) are all shown, all hidden, or mixed.
    pub fn group_visibility(&self, group: GroupId) -> Visibility {
        let mut members = self.engine.scene().members(group).peekable();
        if members.peek().is_none() {
            return Visibility::Shown;
        }
        let (mut shown, mut hidden) = (false, false);
        for e in members {
            if self.engine.is_hidden(e.id) {
                hidden = true;
            } else {
                shown = true;
            }
        }
        match (shown, hidden) {
            (true, true) => Visibility::Mixed,
            (false, true) => Visibility::Hidden,
            _ => Visibility::Shown,
        }
    }

    /// Hide or show everything in a group.
    pub fn set_group_hidden(&mut self, group: GroupId, hidden: bool) -> Result<(), EngineError> {
        let ids: Vec<EntityId> = self.engine.scene().members(group).map(|e| e.id).collect();
        self.set_hidden(&ids, hidden)
    }

    /// Hide a shown group, show a (partly) hidden one.
    pub fn toggle_group_hidden(&mut self, group: GroupId) -> Result<(), EngineError> {
        let hide = self.group_visibility(group) == Visibility::Shown;
        self.set_group_hidden(group, hide)
    }

    /// View commands (visibility) are not edits: they keep the undo history.
    fn dispatch_view(&mut self, command: &Command) -> Result<(), EngineError> {
        self.apply(command).map(drop)
    }

    /// Bounds of everything in a group.
    pub fn group_bounds(&self, group: GroupId) -> Option<basil_core::Aabb> {
        let mut members = self.engine.scene().members(group);
        let first = members.next()?.world_bounds();
        Some(members.fold(first, |b, e| b.union(&e.world_bounds())))
    }

    /// The box drawn around the selected group: its members' bounds, padded slightly so it
    /// reads as a container rather than sitting on their faces.
    pub fn group_box(&self) -> Option<basil_core::Hull> {
        let b = self.group_bounds(self.group?)?;
        let pad = (b.size().length() * 0.01).clamp(0.05, 0.5);
        Some(basil_core::Hull::cuboid(&basil_core::Aabb::new(
            b.min - basil_core::Vec3::splat(pad),
            b.max + basil_core::Vec3::splat(pad),
        )))
    }

    fn set_selection(&mut self, ids: Vec<EntityId>) {
        self.dismiss_agent_ask();
        self.cancel_route();
        if !ids.is_empty() && self.group.take().is_some() {
            self.hull = None;
        }
        self.view.highlight.clone_from(&ids);
        self.selected = ids;
        self.handle_hover = None;
        self.outbox.changes.selection = true;
        self.outbox.changes.cursor = true;
        self.engine.request_redraw();
    }

    /// The tool in use: the one chosen, or Move while the selection can't use it.
    pub fn tool(&self) -> Tool {
        if self.can_use(self.tool) {
            self.tool
        } else {
            Tool::Move
        }
    }

    /// Whether `tool` works on what is selected. Rotating and scaling are for one element at a
    /// time, and a mesh can't be scaled.
    pub fn can_use(&self, tool: Tool) -> bool {
        let one = self.selected.len() <= 1;
        match tool {
            Tool::Select | Tool::Move => true,
            Tool::Rotate => one,
            Tool::Scale => {
                one && self
                    .selection()
                    .and_then(|id| self.engine.scene().get(id))
                    .is_none_or(Entity::is_resizable)
            }
        }
    }

    pub fn set_tool(&mut self, tool: Tool) {
        if tool == self.tool || !self.can_use(tool) {
            return;
        }
        self.finish_drag();
        self.tool = tool;
        self.handle_hover = None;
        self.outbox.changes.tool = true;
        self.outbox.changes.cursor = true;
        self.engine.request_redraw();
    }

    /// True while a gizmo drag is in progress.
    pub fn is_editing(&self) -> bool {
        self.drag.is_some()
    }

    pub fn cursor(&self) -> Cursor {
        if self.building() {
            Cursor::Place
        } else if self.drag.is_some() {
            Cursor::Dragging
        } else if self.handle_hover.is_some() {
            Cursor::Handle
        } else {
            Cursor::Default
        }
    }

    /// The gizmo on the selection, sized for the current camera: none with the Select tool. With
    /// several elements selected it is the move gizmo on the box around them all.
    pub fn gizmo(&self) -> Option<Manipulator> {
        let tool = self.tool();
        if tool == Tool::Select {
            return None;
        }
        Some(Manipulator::new(
            tool,
            self.selection_pose()?,
            &self.engine.observe(),
            &self.engine.viewport(),
        ))
    }

    /// The pose the gizmo works on: the one selected element's, or an upright box around all of
    /// them.
    fn selection_pose(&self) -> Option<Pose> {
        if let Some(id) = self.selection() {
            return Some(self.engine.scene().get(id)?.pose());
        }
        let b = self.selected_bounds()?;
        Some(Pose {
            origin: b.center(),
            rotation: glam::DQuat::IDENTITY,
            size: b.size(),
        })
    }

    /// Route pointer input to the gizmo. `Some` if the event was consumed (so the camera doesn't
    /// also orbit, and the press doesn't select).
    fn manipulate(&mut self, event: &InputEvent) -> Option<Result<(), EngineError>> {
        let gizmo = self.gizmo()?;
        let (obs, vp) = (self.engine.observe(), self.engine.viewport());
        match *event {
            InputEvent::PointerDown {
                x,
                y,
                button: PointerButton::Primary,
                ..
            } if self.drag.is_none() => {
                let handle = gizmo.hit_test(&obs, &vp, x, y)?;
                self.dragging = self
                    .selected
                    .iter()
                    .filter_map(|id| Some((*id, self.engine.scene().get(*id)?.pose())))
                    .collect();
                self.drag_snap = None;
                self.drag = Some(Drag {
                    grabbed: handle,
                    lock: None,
                    gizmo,
                    from: (x, y),
                    to: (x, y),
                    moved: false,
                    before: gizmo.pose,
                });
                self.handle_hover = Some(handle);
                self.pointer.press = None;
                self.outbox.changes.cursor = true;
                self.engine.request_redraw();
                Some(Ok(()))
            }
            InputEvent::PointerMove { x, y, .. } => match &mut self.drag {
                Some(d) => {
                    d.to = (x, y);
                    d.moved |= d.to != d.from;
                    Some(self.follow_pointer())
                }
                None => {
                    let handle = gizmo.hit_test(&obs, &vp, x, y);
                    if std::mem::replace(&mut self.handle_hover, handle) != handle {
                        self.outbox.changes.cursor = true;
                        self.engine.request_redraw();
                    }
                    None
                }
            },
            InputEvent::PointerUp {
                button: PointerButton::Primary,
            } if self.drag.is_some() => {
                self.finish_drag();
                Some(Ok(()))
            }
            InputEvent::Blur if self.drag.is_some() => {
                self.finish_drag();
                None
            }
            _ => None,
        }
    }

    /// Move the dragged elements to where the pointer now has them. While snapping, moves click
    /// onto other elements' snap points (else the 0.1 m grid), and rotations and sizes round to
    /// their steps. Nothing to do before the pointer has moved.
    fn follow_pointer(&mut self) -> Result<(), EngineError> {
        let Some(d) = self.drag.filter(|d| d.moved) else {
            return Ok(());
        };
        let (obs, vp) = (self.engine.observe(), self.engine.viewport());
        let snapping = self.snaps();
        if snapping && !self.drag_snap.as_ref().is_some_and(|i| i.fits(&obs, &vp)) {
            let targets = match self.drag_snap.take() {
                Some(index) => index.targets().to_vec(),
                None => {
                    let ids: Vec<EntityId> = self.dragging.iter().map(|m| m.0).collect();
                    self.snap_targets(&ids)
                }
            };
            self.drag_snap = Some(snap::SnapIndex::new(targets, &obs, &vp));
        }
        let targets = self.drag_snap.as_ref().filter(|_| snapping);
        let handle = d.handle();
        let drag = |snapping| match d.lock {
            Some(lock) => d.gizmo.drag_locked(lock, &obs, &vp, d.from, d.to),
            None => d.gizmo.drag(handle, &obs, &vp, d.from, d.to, snapping),
        };
        let (pose, snap) = match (d.gizmo.tool, targets) {
            (Tool::Move, Some(targets)) if d.gizmo.freedom(handle).is_some() => {
                snap::snap_move(&d.gizmo, handle, drag(false), targets, &obs, &vp)
            }
            // Stretching: the dragged face clicks flush onto other elements.
            (Tool::Scale, Some(targets)) => {
                snap::snap_stretch(&d.gizmo, handle, drag(false), targets, &obs, &vp)
            }
            _ => (drag(snapping), None),
        };
        self.set_snap(snap);
        self.drag_to(pose)
    }

    /// Whether a move has begun: from then on it can be locked to an axis or a plane.
    fn is_moving(&self) -> bool {
        self.drag
            .is_some_and(|d| d.moved && d.gizmo.tool == Tool::Move)
    }

    /// Lock the move under way to `axis`, or to the plane across it; the same lock again lets go
    /// of it. The element goes at once to where it would be had the drag been locked all along.
    fn lock_move(&mut self, axis: Axis, plane: bool) -> Result<(), EngineError> {
        if !self.is_moving() {
            return Ok(());
        }
        let obs = self.engine.observe();
        let Some(d) = &mut self.drag else {
            return Ok(());
        };
        let Some(lock) = d.gizmo.lock(axis, plane, &obs) else {
            return Ok(());
        };
        d.lock = (d.lock != Some(lock)).then_some(lock);
        self.engine.request_redraw();
        self.follow_pointer()
    }

    /// Put the dragged elements where the gizmo now is: the one element at `pose`, or every
    /// element moved as the box around them moved.
    fn drag_to(&mut self, pose: Pose) -> Result<(), EngineError> {
        let Some(d) = self.drag else {
            return Ok(());
        };
        // Every element in one command: one step, one event, one pass over the scene.
        let poses: Vec<EntityPose> = match self.dragging.as_slice() {
            [(id, _)] => vec![EntityPose { id: *id, pose }],
            many => {
                let delta = pose.origin - d.before.origin;
                many.iter()
                    .map(|(id, p)| EntityPose {
                        id: *id,
                        pose: Pose {
                            origin: p.origin + delta,
                            ..*p
                        },
                    })
                    .collect()
            }
        };
        self.apply(&Command::SetPoses { poses }).map(drop)
    }

    /// End a gizmo drag, recording it for undo (one step) if it changed anything.
    fn finish_drag(&mut self) {
        let Some(_) = self.drag.take() else {
            return;
        };
        self.set_snap(None);
        self.outbox.changes.cursor = true;
        self.engine.request_redraw();
        self.drag_snap = None;
        let edits: Vec<Edit> = std::mem::take(&mut self.dragging)
            .into_iter()
            .filter_map(|(id, before)| {
                let after = self.engine.scene().get(id)?.pose();
                (after != before).then_some(Edit { id, before, after })
            })
            .collect();
        let label = match edits.as_slice() {
            [] => return,
            [one] => {
                let name = self
                    .engine
                    .scene()
                    .get(one.id)
                    .map_or(String::new(), |e| e.name.clone());
                format!("{} {name}", self.tool().label())
            }
            many => format!("Move {} elements", many.len()),
        };
        let poses = |after: bool| Command::SetPoses {
            poses: edits
                .iter()
                .map(|e| EntityPose {
                    id: e.id,
                    pose: if after { e.after } else { e.before },
                })
                .collect(),
        };
        self.record(Change {
            label,
            undo: vec![poses(false)],
            redo: vec![poses(true)],
            design: None,
        });
        self.outbox.edits.extend(edits);
    }

    // ------------------------------------------------------------------ editing & history

    fn record(&mut self, change: Change) {
        self.nudging = None;
        self.history.undo.push(change);
        self.history.redo.clear();
        self.outbox.changes.history = true;
    }

    /// Apply `commands` as one undoable step (shown as "Undo `label`"). All or nothing: if a
    /// command is rejected, the ones before it are reverted and the error is returned.
    pub fn edit(&mut self, label: &str, commands: &[Command]) -> Result<(), EngineError> {
        self.finish_drag();
        let before = self.engine.scene().clone();
        let mut result = Ok(());
        for c in commands {
            if let Err(e) = self.apply(c) {
                result = Err(e);
                break;
            }
        }
        let change = Change::between(label, &before, self.engine.scene());
        match (result, change) {
            (Err(e), Some(change)) => {
                for c in &change.undo {
                    self.apply(c)?;
                }
                Err(e)
            }
            (Err(e), None) => Err(e),
            (Ok(()), Some(change)) => {
                self.record(change);
                Ok(())
            }
            (Ok(()), None) => Ok(()),
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.history.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.history.redo.is_empty()
    }

    /// What undo would revert, for example `"Edit material"`.
    pub fn undo_label(&self) -> Option<&str> {
        self.history.undo.last().map(|c| c.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.history.redo.last().map(|c| c.label.as_str())
    }

    /// Revert the last step. Returns false if there was nothing to undo.
    pub fn undo(&mut self) -> Result<bool, EngineError> {
        self.finish_drag();
        self.nudging = None;
        let Some(change) = self.history.undo.pop() else {
            return Ok(false);
        };
        self.outbox.changes.history = true;
        for c in &change.undo {
            self.apply(c)?;
        }
        self.board.set_kept(change.design, false);
        self.history.redo.push(change);
        Ok(true)
    }

    /// Re-apply the last undone step. Returns false if there was nothing to redo.
    pub fn redo(&mut self) -> Result<bool, EngineError> {
        self.finish_drag();
        self.nudging = None;
        let Some(change) = self.history.redo.pop() else {
            return Ok(false);
        };
        self.outbox.changes.history = true;
        for c in &change.redo {
            self.apply(c)?;
        }
        self.board.set_kept(change.design, true);
        self.history.undo.push(change);
        Ok(true)
    }

    /// Change an entity's details (name, dates, properties). Undoable.
    pub fn update_entity(&mut self, id: EntityId, patch: EntityPatch) -> Result<(), EngineError> {
        // The first two property keys tell none, exactly one, or more.
        let mut keys = patch.properties.keys();
        let label = match (&patch.name, &patch.lifespan, keys.next(), keys.next()) {
            (Some(_), None, None, _) => "Rename".to_string(),
            (None, Some(_), None, _) => "Reschedule".to_string(),
            (None, None, Some(key), None) => {
                format!("Edit {}", describe::label(key).to_lowercase())
            }
            _ => "Edit details".to_string(),
        };
        self.edit(&label, &[Command::UpdateEntity { id, patch }])
    }

    /// Move an entity's install date, keeping its duration (a removal date moves with it).
    /// Links still apply: successors are pushed later, and a date earlier than predecessors
    /// allow is pushed back. Undoable.
    pub fn set_install_date(&mut self, id: EntityId, start: Timestamp) -> Result<(), EngineError> {
        let e = self
            .engine
            .scene()
            .get(id)
            .ok_or(EngineError::UnknownEntity { id })?;
        let old = e.lifespan;
        let end = match (old.start, old.end) {
            (Some(s), Some(end)) => Some(Timestamp(end.0 + (start.0 - s.0))),
            (None, Some(end)) if end > start => Some(end),
            (None, Some(_)) | (_, None) => None,
        };
        self.edit(
            "Reschedule",
            &[Command::UpdateEntity {
                id,
                patch: EntityPatch {
                    lifespan: Some(Lifespan {
                        start: Some(start),
                        end,
                    }),
                    ..EntityPatch::default()
                },
            }],
        )
    }

    /// Install logic: `to` installs after `from` (the next day at the earliest). Undoable;
    /// rejected if it would close a loop.
    pub fn link(&mut self, from: EntityId, to: EntityId) -> Result<(), EngineError> {
        self.edit(
            "Link",
            &[Command::Link {
                from,
                to,
                lag: None,
            }],
        )
    }

    /// Change a link's lag (seconds). Undoable.
    pub fn set_lag(&mut self, from: EntityId, to: EntityId, lag: i64) -> Result<(), EngineError> {
        self.edit(
            "Change lag",
            &[Command::Link {
                from,
                to,
                lag: Some(lag),
            }],
        )
    }

    pub fn unlink(&mut self, from: EntityId, to: EntityId) -> Result<(), EngineError> {
        self.edit("Unlink", &[Command::Unlink { from, to }])
    }

    /// Create an empty group (inside `parent`, or at the top level). Undoable.
    pub fn create_group(
        &mut self,
        name: &str,
        parent: Option<GroupId>,
    ) -> Result<GroupId, EngineError> {
        let id = GroupId(
            self.engine
                .scene()
                .groups()
                .iter()
                .map(|g| g.id.0 + 1)
                .max()
                .unwrap_or(1),
        );
        self.edit(
            "New group",
            &[Command::UpsertGroups {
                groups: vec![Group {
                    id,
                    name: name.into(),
                    parent,
                    elevation: None,
                    predecessors: vec![],
                    note: String::new(),
                }],
            }],
        )?;
        Ok(id)
    }

    pub fn rename_group(&mut self, id: GroupId, name: &str) -> Result<(), EngineError> {
        let g = self.group(id)?;
        self.edit(
            "Rename group",
            &[Command::UpsertGroups {
                groups: vec![Group {
                    name: name.into(),
                    ..g
                }],
            }],
        )
    }

    /// Hide the air in each room: it would cover what is in it.
    pub fn hide_rooms(&mut self) -> Result<(), EngineError> {
        let rooms = self.engine.scene().entities().iter();
        let rooms = rooms.filter(|e| Kind::of(e) == Kind::Space);
        let rooms: Vec<_> = rooms.map(|e| e.id).collect();
        self.set_hidden(&rooms, true)
    }

    /// Say something about a group, for its sheet in the phase drawings.
    pub fn set_group_note(&mut self, id: GroupId, note: &str) -> Result<(), EngineError> {
        let g = self.group(id)?;
        let note = note.trim().to_string();
        if g.note == note {
            return Ok(());
        }
        self.edit(
            "Edit note",
            &[Command::UpsertGroups {
                groups: vec![Group { note, ..g }],
            }],
        )
    }

    /// Change what the title block of the drawings says.
    pub fn set_project_info(&mut self, info: ProjectInfo) -> Result<(), EngineError> {
        if *self.engine.scene().info() == info {
            return Ok(());
        }
        self.edit("Edit title block", &[Command::SetProjectInfo { info }])
    }

    /// Nest a group inside another (or move it to the top level). Rejected if `parent` is
    /// inside `id`.
    pub fn move_group(&mut self, id: GroupId, parent: Option<GroupId>) -> Result<(), EngineError> {
        let g = self.group(id)?;
        self.edit(
            "Move group",
            &[Command::UpsertGroups {
                groups: vec![Group { parent, ..g }],
            }],
        )
    }

    /// Delete a group; its contents move up a level. Undoable.
    pub fn delete_group(&mut self, id: GroupId) -> Result<(), EngineError> {
        self.edit("Delete group", &[Command::RemoveGroups { ids: vec![id] }])
    }

    /// Move entities into a group (`None`: ungrouped). Undoable.
    pub fn move_to_group(
        &mut self,
        ids: &[EntityId],
        group: Option<GroupId>,
    ) -> Result<(), EngineError> {
        self.edit(
            "Move to group",
            &[Command::SetGroup {
                ids: ids.to_vec(),
                group,
            }],
        )
    }

    fn group(&self, id: GroupId) -> Result<Group, EngineError> {
        self.engine
            .scene()
            .group(id)
            .cloned()
            .ok_or_else(|| EngineError::InvalidEdit {
                reason: format!("no group with id {}", id.0),
            })
    }

    // ------------------------------------------------------------------ 4D playback

    /// The schedule playback runs over: set explicitly, or else from the earliest to the latest
    /// lifespan boundary in the scene. It starts a day before anything that was already there
    /// comes out, or nobody would see it.
    pub fn schedule_range(&self) -> Option<(Timestamp, Timestamp)> {
        self.playback.range.or_else(|| {
            let entities = self.engine.scene().entities();
            let first = |e: &Entity| match (e.lifespan.start, e.lifespan.end) {
                (None, Some(end)) => {
                    Some(Timestamp(end.0.saturating_sub(basil_core::schedule::DAY)))
                }
                (start, _) => start,
            };
            let start = entities.iter().filter_map(first).min()?;
            let end = entities
                .iter()
                .flat_map(|e| [e.lifespan.start, e.lifespan.end])
                .flatten()
                .max()?;
            (end > start).then_some((start, end))
        })
    }

    pub fn set_schedule_range(&mut self, range: Option<(Timestamp, Timestamp)>) {
        self.playback.range = range.filter(|(s, e)| e > s);
    }

    pub fn playback_rate(&self) -> f64 {
        self.playback.rate
    }

    /// Schedule seconds per real second (default [`DEFAULT_PLAYBACK_RATE`]).
    pub fn set_playback_rate(&mut self, rate: f64) {
        if rate.is_finite() && rate > 0.0 {
            self.playback.rate = rate;
        }
    }

    pub fn is_playing(&self) -> bool {
        self.playback.playing
    }

    /// Start or stop playback. Starting at (or past) the end of the schedule rewinds first.
    pub fn set_playing(&mut self, playing: bool) -> Result<(), EngineError> {
        if playing == self.playback.playing {
            return Ok(());
        }
        if playing {
            let Some((start, end)) = self.schedule_range() else {
                return Ok(());
            };
            if self.engine.time() >= end {
                self.dispatch(&Command::SetTime { time: start })?;
            }
            self.playback.carry = 0.0;
        }
        self.playback.playing = playing;
        self.outbox.changes.playback = true;
        Ok(())
    }

    // ------------------------------------------------------------------ view

    pub fn view(&self) -> &FrameOptions {
        &self.view
    }

    pub fn view_mode(&self) -> ViewMode {
        self.view.mode
    }

    pub fn set_view_mode(&mut self, mode: ViewMode) {
        if mode == self.view.mode {
            return;
        }
        self.view.mode = mode;
        // Ghosts are only hoverable in inspect mode.
        if mode != ViewMode::Inspect
            && let Some(id) = self.view.hover
            && !self
                .engine
                .scene()
                .get(id)
                .is_some_and(|e| e.lifespan.contains(self.engine.time()))
        {
            self.set_hover(None, None);
        }
        self.view_changed();
    }

    pub fn color_by(&self) -> Option<&ColorBy> {
        self.view.color_by.as_ref()
    }

    /// Wireframe face coloring by an entity property (`None` = plain wireframe).
    pub fn set_color_by(&mut self, color_by: Option<ColorBy>) {
        if color_by == self.view.color_by {
            return;
        }
        self.view.color_by = color_by;
        self.view_changed();
    }

    /// Toggle between coloring by building system and element colors (any view mode).
    pub fn toggle_system_colors(&mut self) {
        let next = if self.coloring() == Some(Coloring::Systems) {
            Coloring::Element
        } else {
            Coloring::Systems
        };
        self.set_coloring(next);
    }

    /// How elements are colored now (`None` for a custom palette set with
    /// [`Session::set_color_by`]).
    pub fn coloring(&self) -> Option<Coloring> {
        match self.view.color_by.as_ref().map(|c| c.key.as_str()) {
            None => Some(Coloring::Element),
            Some(props::SYSTEM) => Some(Coloring::Systems),
            Some(ColorBy::STATUS) => Some(Coloring::Status),
            Some(ColorBy::PHASE) => Some(Coloring::Phase),
            Some(_) => None,
        }
    }

    /// Color elements by system, by phase, by install status, or by their own colors, in every mode.
    pub fn set_coloring(&mut self, coloring: Coloring) {
        self.set_color_by(match coloring {
            Coloring::Element => None,
            Coloring::Systems => Some(ColorBy::from_systems(self.engine.scene().systems())),
            Coloring::Phase => Some(ColorBy::phases(self.engine.scene())),
            Coloring::Status => Some(ColorBy::status()),
        });
    }

    pub fn show_grid(&self) -> bool {
        self.view.show_grid
    }

    pub fn set_show_grid(&mut self, show: bool) {
        if show != self.view.show_grid {
            self.view.show_grid = show;
            self.view_changed();
        }
    }

    /// Background color, sRGB components in 0..1.
    /// The theme the view is drawn in ([`Theme::Light`] at first).
    pub fn theme(&self) -> Theme {
        self.theme
    }

    /// Draw in `theme`'s colors (replacing any paper set with [`Session::set_background`]).
    /// Hosts style their own UI from [`Theme::id`] to match.
    pub fn set_theme(&mut self, theme: Theme) {
        let palette = theme.palette();
        if theme != self.theme || palette != self.view.palette {
            self.theme = theme;
            self.view.palette = palette;
            self.view_changed();
        }
    }

    /// Change the paper (sRGB) of the current theme.
    pub fn set_background(&mut self, rgb: [f32; 3]) {
        if rgb != self.view.palette.paper {
            self.view.palette.paper = rgb;
            self.view_changed();
        }
    }

    fn view_changed(&mut self) {
        self.outbox.changes.view = true;
        self.engine.request_redraw();
    }

    /// The entity under the pointer, tinted in 3D.
    pub fn hover(&self) -> Option<EntityId> {
        self.view.hover
    }

    /// Where the pointer is over the hovered entity (viewport CSS px), for tooltips.
    pub fn hover_point(&self) -> Option<(f64, f64)> {
        self.hover_point
    }

    /// Tint an entity as hovered (or nothing). Pointer hover sets this too.
    pub fn set_hover_entity(&mut self, id: Option<EntityId>) {
        self.set_hover(id, None);
    }

    /// Hover works in every view mode; inspect mode also reaches entities that don't exist at
    /// the current time (it draws them, faintly).
    fn hover_at(&mut self, x: f64, y: f64) {
        let ghosts = self.view.mode == ViewMode::Inspect;
        let id = self.engine.pick_entity(x, y, ghosts);
        self.set_hover(id, Some((x, y)));
    }

    fn set_hover(&mut self, id: Option<EntityId>, at: Option<(f64, f64)>) {
        let at = id.and(at);
        if id != self.view.hover {
            self.engine.request_redraw();
            self.outbox.changes.hover = true;
        } else if at != self.hover_point {
            self.outbox.changes.hover = true;
        }
        self.view.hover = id;
        self.hover_point = at;
    }

    // ------------------------------------------------------------------ dimensions

    /// The element whose dimensions are shown: the one under the pointer while Alt (⌥) is
    /// held, with no button down; during a gizmo drag with Alt, the element being dragged
    /// (they follow it live). Selecting alone shows none.
    pub fn dimension_target(&self) -> Option<EntityId> {
        if !self.pointer.alt || self.placing.is_some() {
            return None;
        }
        if self.drag.is_some() {
            return self.selection();
        }
        (self.pointer.buttons == 0)
            .then_some(self.view.hover)
            .flatten()
    }

    /// Width, depth and height of the [dimension target](Session::dimension_target), placed for
    /// the current camera.
    pub fn dimensions(&self) -> Vec<Dimension> {
        let Some(e) = self
            .dimension_target()
            .and_then(|id| self.engine.scene().get(id))
        else {
            return vec![];
        };
        annotate::dimensions(e, &self.engine.observe(), &self.engine.viewport())
    }

    /// The dimension texts and where to draw them (viewport logical px). Hosts draw these over
    /// the viewport after each frame; the lines themselves are part of the frame.
    pub fn dimension_labels(&self) -> Vec<DimensionLabel> {
        let (obs, vp) = (self.engine.observe(), self.engine.viewport());
        self.dimensions()
            .iter()
            .filter_map(|d| d.screen_label(&obs, &vp))
            .collect()
    }

    /// Screen-space box `[min_x, min_y, max_x, max_y]` (viewport px) around the selected
    /// element and any dimension strings, so hosts can pin its details card beside them, not on
    /// top. `None`, for no card, unless the Select tool is in use, one element is selected and
    /// some of it is in front: while it is being changed, the card would be in the way.
    pub fn details_extent(&self) -> Option<[f64; 4]> {
        if self.tool() != Tool::Select || self.building() {
            return None;
        }
        let e = self.engine.scene().get(self.selection()?)?;
        let (obs, vp) = (self.engine.observe(), self.engine.viewport());
        let mut points: Vec<(f64, f64)> = e
            .solids()
            .flat_map(Pose::world_corners)
            .filter_map(|c| obs.project_to_screen(c, &vp))
            .collect();
        // Its dimension strings, when they are shown (⌥ held over it).
        let measured = self.dimension_target() == Some(e.id);
        for d in self.dimensions().iter().filter(|_| measured) {
            for stroke in d.strokes(self.view.palette.annotation) {
                points.extend(obs.project_to_screen(stroke.a, &vp));
                points.extend(obs.project_to_screen(stroke.b, &vp));
            }
        }
        // Label text extends around its anchor.
        for l in self.dimension_labels().iter().filter(|_| measured) {
            let half = 4.0 * l.text.chars().count() as f64 + 6.0;
            points.extend([(l.x - half, l.y - half), (l.x + half, l.y + half)]);
        }
        let first = *points.first()?;
        Some(points.iter().fold(
            [first.0, first.1, first.0, first.1],
            |[x0, y0, x1, y1], &(x, y)| [x0.min(x), y0.min(y), x1.max(x), y1.max(y)],
        ))
    }

    // ------------------------------------------------------------------ actions

    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }

    pub fn set_keymap(&mut self, keymap: Keymap) {
        self.keymap = keymap;
    }

    /// The action bound to a key press. Hosts call this for keys pressed anywhere in the app
    /// (except text fields) and [`perform`](Session::perform) the result.
    pub fn key_action(&self, code: &str, modifiers: Modifiers, repeat: bool) -> Option<Action> {
        // X, Y and Z lock a move under way, whatever else is held with them: Ctrl or ⌘ to snap,
        // Alt to show dimensions.
        let moving = self.is_moving();
        let locks = |a: &Action| matches!(a, Action::LockMove { .. });
        let only_shift = Modifiers {
            shift: modifiers.shift,
            ..Modifiers::default()
        };
        self.keymap
            .lookup(code, only_shift, repeat)
            .filter(|a| moving && locks(a))
            .or_else(|| self.keymap.lookup(code, modifiers, repeat))
            .filter(|a| moving || !locks(a))
    }

    pub fn perform(&mut self, action: &Action) -> Result<(), EngineError> {
        match action {
            Action::TogglePlayback => self.set_playing(!self.playback.playing)?,
            Action::NextViewMode => self.set_view_mode(self.view.mode.next()),
            Action::PreviousViewMode => self.set_view_mode(self.view.mode.prev()),
            Action::SetViewMode { mode } => self.set_view_mode(*mode),
            Action::ToggleSystemColors => self.toggle_system_colors(),
            Action::SetColoring { coloring } => self.set_coloring(*coloring),
            Action::ToggleGrid => self.set_show_grid(!self.view.show_grid),
            Action::ToggleSnapping => self.set_snapping(!self.snapping)?,
            Action::SetTheme { theme } => self.set_theme(*theme),
            Action::SetGroundStyle { style } => self.set_ground_style(*style)?,
            Action::NextTool => {
                let mut next = self.tool().next();
                while !self.can_use(next) {
                    next = next.next();
                }
                self.set_tool(next);
            }
            Action::Select { ids, mode } => self.select_many(ids, *mode),
            Action::Sequence { group, lag, order } => self.sequence(*group, *lag, *order)?,
            Action::GroupBy { property } => self.group_by(property)?,
            Action::SetTool { tool } => {
                self.cancel_insert();
                self.cancel_draw();
                self.cancel_brush();
                self.cancel_route();
                self.set_tool(*tool);
            }
            Action::LockMove { axis, plane } => self.lock_move(*axis, *plane)?,
            Action::SketchRoute => self.begin_route(None)?,
            Action::PickRouteEnd => self.pick_route_end()?,
            Action::MoveRouteBend { index } => self.begin_route(Some(*index))?,
            Action::RouteClick { x, y } => self.route_click(f64::from(*x), f64::from(*y))?,
            Action::CancelRoute => self.cancel_route(),
            Action::PreviewRouteRepair { run, side } => self.preview_repair(*run, *side)?,
            Action::ReconnectRoute => self.reconnect_route()?,
            Action::ReviewRepair { ticket } => self.review_repair(*ticket)?,
            Action::AdjustRepair { index } => self.adjust_repair(*index)?,
            Action::AcceptRepair { ticket } => self.accept_repair(*ticket)?,
            Action::DeclineRepair { ticket } => self.decline_repair(*ticket)?,
            Action::RetryRepair { ticket } => self.retry_repair(*ticket)?,
            Action::ShowOption { index } => self.show_option(*index)?,
            // With a brush on, [ and ] size it instead.
            Action::NextOption if self.brush.is_some() => {
                self.set_brush_radius(self.brush_radius * 1.25);
            }
            Action::PreviousOption if self.brush.is_some() => {
                self.set_brush_radius(self.brush_radius * 0.8);
            }
            Action::NextOption => self.step_option(true)?,
            Action::PreviousOption => self.step_option(false)?,
            Action::KeepOption => self.keep_option()?,
            Action::DiscardOptions => self.discard_options(),
            Action::ClearSelection if self.routing.is_some() => self.cancel_route(),
            Action::ClearSelection => {
                if self.placing.is_some() {
                    self.cancel_insert();
                } else if self.drawing.is_some() {
                    self.cancel_draw();
                } else if self.brush.is_some() {
                    self.cancel_brush();
                } else if self.designs().is_some_and(|r| r.options().is_some()) {
                    self.discard_options();
                } else {
                    self.select(None);
                    self.select_group(None);
                }
            }
            Action::Insert => {
                if self.placing.is_some() {
                    self.cancel_insert();
                } else {
                    self.begin_insert();
                }
            }
            Action::InsertAsset { asset } => {
                if !self.begin_insert_asset(asset) {
                    return Err(EngineError::InvalidEdit {
                        reason: format!("no asset called {asset:?} in the catalog"),
                    });
                }
            }
            Action::Draw => {
                if self.drawing.is_some() {
                    self.cancel_draw();
                } else {
                    self.begin_draw();
                }
            }
            Action::DrawAsset { asset } => {
                if !self.begin_draw_asset(asset) {
                    return Err(EngineError::InvalidEdit {
                        reason: format!("no asset called {asset:?} in the catalog"),
                    });
                }
            }
            Action::DrawTerrain { color } => {
                let rgb = match color.as_deref() {
                    None => None,
                    Some(c) => Some(draw::terrain::parse_color(c).ok_or_else(|| {
                        EngineError::InvalidEdit {
                            reason: format!("no terrain color {c:?}: a name or \"#rrggbb\""),
                        }
                    })?),
                };
                self.begin_draw_terrain(rgb);
            }
            Action::CloseOutline => drop(self.close_outline()),
            Action::Brush { brush } => self.toggle_brush(*brush),
            Action::BrushSize { larger } => {
                let k = if *larger { 1.25 } else { 0.8 };
                self.set_brush_radius(self.brush_radius * k);
            }
            Action::BrushStrength { stronger } => self.step_brush_strength(*stronger),
            Action::PadSides { sides } => self.set_pad_sides(*sides),
            Action::TerrainColor { color } => {
                let rgb =
                    draw::terrain::parse_color(color).ok_or_else(|| EngineError::InvalidEdit {
                        reason: format!("no terrain color {color:?}: a name or \"#rrggbb\""),
                    })?;
                self.set_terrain_color(rgb);
            }
            Action::Nudge { direction, large } => self.nudge(*direction, *large)?,
            // While drawing an outline, the last point goes instead.
            Action::DeleteSelection => {
                if !self.undo_outline_point() {
                    self.delete_selection()?;
                }
            }
            Action::DuplicateSelection => drop(self.duplicate_selection()?),
            Action::Undo => drop(self.undo()?),
            Action::Redo => drop(self.redo()?),
            Action::FrameAll => drop(self.dispatch(&Command::FrameAll)?),
            Action::HideSelection => match self.group {
                _ if !self.selected.is_empty() => {
                    let ids = self.selected.clone();
                    self.set_hidden(&ids, true)?;
                }
                Some(g) => self.set_group_hidden(g, true)?,
                None => {}
            },
            Action::ShowAll => self.show_all()?,
            Action::ToggleAxonometric => {
                let parallel = !self.engine.observe().is_parallel();
                self.dispatch(&Command::Camera {
                    command: CameraCommand::SetProjection { parallel },
                })?;
            }
            Action::Axonometric { preset } => {
                self.dispatch(&Command::Camera {
                    command: CameraCommand::SetProjection { parallel: true },
                })?;
                // Turned about the pivot, which stays put.
                let o = self.engine.observe();
                let (heading, pitch) = preset.view(o.yaw());
                let wrap = |a: f64| {
                    (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
                        - std::f64::consts::PI
                };
                self.dispatch(&Command::Camera {
                    command: CameraCommand::Orbit {
                        yaw: wrap(heading - o.yaw()),
                        pitch: pitch - o.pitch(),
                    },
                })?;
            }
            Action::FrameSelection => {
                let bounds = self
                    .selected_bounds()
                    .or_else(|| self.group.and_then(|g| self.group_bounds(g)));
                if let Some(bounds) = bounds {
                    self.dispatch(&Command::FrameBounds { bounds })?;
                }
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------------ output

    /// Everything that happened since the last call: engine events, finished edits, and which
    /// session state changed.
    pub fn take_outbox(&mut self) -> Outbox {
        self.settle_designs();
        std::mem::take(&mut self.outbox)
    }

    pub fn needs_redraw(&self) -> bool {
        self.engine.needs_redraw()
    }

    pub fn request_redraw(&mut self) {
        self.engine.request_redraw();
    }

    pub fn mark_drawn(&mut self) {
        self.engine.mark_drawn();
    }

    /// What to draw now, including the gizmo, dimension lines, and the selected group's box.
    pub fn frame(&mut self) -> FrameData {
        if self.group.is_some() && self.hull.is_none() {
            self.hull = self.group_box();
        }
        self.view.hull = self
            .group
            .and(self.hull.clone())
            .map(|hull| basil_render::HullOverlay {
                hull,
                color: basil_render::GROUP_COLOR,
            });
        (self.view.sketch, self.view.marks) = self.sketch();
        self.view.marks.extend(self.handles());
        self.view.marks.extend(self.snap.map(|s| snap_box(&s)));
        self.view.annotations = self
            .dimensions()
            .iter()
            .flat_map(|d| d.strokes(self.view.palette.annotation))
            .collect();
        FrameData::from_engine(&self.engine, &self.view)
    }

    /// What the pointer is doing with the gizmo.
    fn focus(&self) -> Focus {
        match (self.drag, self.handle_hover) {
            (Some(d), _) => Focus::Drag(d.handle()),
            (None, Some(h)) => Focus::Hover(h),
            (None, None) => Focus::Idle,
        }
    }

    /// The gizmo's handles.
    fn handles(&self) -> Vec<Mark> {
        match self.gizmo() {
            Some(gizmo) if !self.building() => gizmo.marks(
                self.focus(),
                self.view.palette.ink,
                &self.engine.observe(),
                &self.engine.viewport(),
            ),
            _ => Vec::new(),
        }
    }

    /// The overlay under the handles: flat layers (placement preview or drawing, drag guide), and
    /// over them the lines and points of what is being drawn.
    fn sketch(&self) -> (Vec<Vec<FlatTri>>, Vec<Mark>) {
        let (obs, vp) = (self.engine.observe(), self.engine.viewport());
        let mut pen = Pen::new(&obs, &vp);
        let mut layers = Vec::new();
        let layer = |layers: &mut Vec<Vec<FlatTri>>, f: &dyn Fn(&mut Sketch<'_>)| {
            let mut s = Sketch::new(&obs, &vp);
            f(&mut s);
            if !s.tris.is_empty() {
                layers.push(s.tris);
            }
        };
        if let Some(pose) = self.placing.and_then(|p| p.preview) {
            let ink = self.view.palette.annotation;
            layer(&mut layers, &|s| preview_box(s, &pose, ink));
        }
        layer(&mut layers, &|s| self.sketch_designs(s));
        layers.extend(self.draw_layers(&obs, &vp, &mut pen));
        self.sketch_brush(&mut pen);
        if self.routing.is_some() || (!self.building() && !self.broken_connections().is_empty()) {
            self.sketch_route(&mut pen);
        }
        if !self.building()
            && let Some(gizmo) = self.gizmo()
        {
            let ink = self.view.palette.ink;
            layer(&mut layers, &|s| {
                // Dragging: where it started, the constraint, and what has been swept.
                if let Some(d) = self.drag {
                    d.gizmo.sketch_drag(d.handle(), &gizmo.pose, d.from, ink, s);
                }
                gizmo.sketch(self.focus(), s);
            });
        }
        (layers, pen.marks)
    }

    // ------------------------------------------------------------------ snapping

    /// Whether snapping is turned on (see [`set_snapping`](Session::set_snapping)). Holding Ctrl
    /// or ⌘ reverses it for as long as the key is down, which this doesn't show.
    pub fn snapping(&self) -> bool {
        self.snapping
    }

    /// Turn snapping on or off, for the gizmo, Insert and Draw alike. It starts off: elements go
    /// exactly where the pointer puts them. On, moves and drawn points click onto the snap points
    /// of other elements, else onto a grid, and sizes and turns go in steps. Whatever is under way
    /// follows at once.
    pub fn set_snapping(&mut self, on: bool) -> Result<(), EngineError> {
        if on == self.snapping {
            return Ok(());
        }
        self.snapping = on;
        self.outbox.changes.tool = true;
        self.engine.request_redraw();
        self.update_placement();
        self.update_draw();
        self.follow_pointer()
    }

    /// Whether things snap right now: the setting, reversed while Ctrl or ⌘ is held.
    fn snaps(&self) -> bool {
        self.snapping != self.pointer.command
    }

    /// Snap points of every element that exists now and is shown, except `exclude`.
    fn snap_targets(&self, exclude: &[EntityId]) -> Vec<(EntityId, SnapPoint)> {
        let t = self.engine.time();
        self.engine
            .scene()
            .visible_at(t)
            .filter(|e| !exclude.contains(&e.id) && !self.engine.is_hidden(e.id))
            .flat_map(|e| {
                snap::snap_points(&e.pose())
                    .into_iter()
                    .map(move |p| (e.id, p))
            })
            .collect()
    }

    fn set_snap(&mut self, snap: Option<Snap>) {
        if snap != self.snap {
            self.snap = snap;
            self.outbox.changes.snap = true;
            self.engine.request_redraw();
        }
    }

    /// What the gizmo drag in progress has done so far, as text for a readout beside the
    /// pointer: "X +1.20 m" along an arrow, both axes of a plane it is locked to, "Z +30°" around a
    /// ring, "W +450 mm" for a stretched face (W, D, H: the element's own X, Y, Z sizes). With
    /// the Draw tool, its grid ("500 mm grid"), footprint ("6.00 m × 4.50 m") or height
    /// ("H +3.00 m").
    pub fn gizmo_readout(&self) -> Option<GizmoReadout> {
        if self.drawing.is_some() {
            return self.draw_readout();
        }
        if self.brush.is_some() {
            return self.brush_readout();
        }
        let d = self.drag?;
        let now = self.selection_pose()?;
        let (x, y) = self.pointer.at?;
        let start = d.gizmo.pose;
        let moved = now.origin - start.origin;
        let along = |a: Axis| format!("{} {}", a.letter(), signed_length(moved[a.index()]));
        let (text, axis) = match (d.gizmo.tool, d.handle()) {
            (Tool::Move, Handle::Axis(a)) => (along(a), Some(a)),
            (Tool::Move, Handle::Plane(n)) => {
                let (u, v) = n.others();
                let (u, v) = if u.index() < v.index() {
                    (u, v)
                } else {
                    (v, u)
                };
                (format!("{}  {}", along(u), along(v)), None)
            }
            (Tool::Move, Handle::Center) => (Axis::ALL.map(along).join("  "), None),
            (Tool::Rotate, Handle::Axis(a)) => {
                let deg = d.gizmo.rotation_delta(a, &now).to_degrees();
                let text = if (deg - deg.round()).abs() < 0.05 {
                    format!("{deg:+.0}°")
                } else {
                    format!("{deg:+.1}°")
                };
                (
                    format!("{} {}", a.letter(), text.replace('-', "\u{2212}")),
                    Some(a),
                )
            }
            (Tool::Scale, Handle::Face { axis, .. }) => {
                let i = axis.index();
                let grew = now.size[i] - start.size[i];
                (
                    format!("{} {}", ["W", "D", "H"][i], signed_length(grew)),
                    Some(axis),
                )
            }
            _ => return None,
        };
        Some(GizmoReadout {
            text,
            axis: axis.map(Axis::index),
            x,
            y,
        })
    }

    /// The object snap a drag or placement is using right now, if any.
    pub fn snap_indicator(&self) -> Option<SnapIndicator> {
        let snap = self.snap?;
        let (x, y) = self
            .engine
            .observe()
            .project_to_screen(snap.target.point, &self.engine.viewport())?;
        Some(SnapIndicator {
            kind: snap.target.kind,
            point: snap.target.point,
            x,
            y,
        })
    }

    // ------------------------------------------------------------------ nudge, insert, delete

    /// Move the selection one step with the keyboard: left/right and away/toward along the
    /// horizontal world axes closest to the view's, up/down along Z. Held keys make one undo step.
    pub fn nudge(&mut self, direction: NudgeDirection, large: bool) -> Result<(), EngineError> {
        let before: Vec<(EntityId, Pose)> = self
            .selected
            .iter()
            .filter_map(|id| Some((*id, self.engine.scene().get(*id)?.pose())))
            .collect();
        let label = match before.as_slice() {
            [] => return Ok(()),
            [(id, _)] => format!(
                "Move {}",
                self.engine
                    .scene()
                    .get(*id)
                    .map_or(String::new(), |e| e.name.clone())
            ),
            many => format!("Move {} elements", many.len()),
        };
        let step = self.nudge_direction(direction) * if large { NUDGE_LARGE } else { NUDGE_STEP };
        let after = vec![Command::SetPoses {
            poses: before
                .iter()
                .map(|(id, p)| EntityPose {
                    id: *id,
                    pose: Pose {
                        origin: p.origin + step,
                        ..*p
                    },
                })
                .collect(),
        }];
        self.finish_drag();
        let ids: Vec<EntityId> = before.iter().map(|(id, _)| *id).collect();
        let continuing = self.nudging.as_ref() == Some(&ids)
            && self.history.undo.last().is_some_and(|c| c.label == label);
        for c in &after {
            self.apply(c)?;
        }
        match self.history.undo.last_mut() {
            Some(step) if continuing => step.redo = after,
            _ => self.record(Change {
                design: None,
                label,
                undo: vec![Command::SetPoses {
                    poses: before
                        .iter()
                        .map(|(id, pose)| EntityPose {
                            id: *id,
                            pose: *pose,
                        })
                        .collect(),
                }],
                redo: after,
            }),
        }
        self.nudging = Some(ids);
        Ok(())
    }

    /// The world direction a nudge key moves in, for the current view.
    pub fn nudge_direction(&self, direction: NudgeDirection) -> basil_core::Vec3 {
        use basil_core::Vec3;
        let obs = self.engine.observe();
        let flat = |v: Vec3| Vec3::new(v.x, v.y, 0.0);
        let r = flat(obs.right);
        let right = if r.x.abs() >= r.y.abs() {
            Vec3::X * r.x.signum()
        } else {
            Vec3::Y * r.y.signum()
        };
        // "Away" is the other horizontal axis: into the screen, or up it when looking down.
        let other = if right.x == 0.0 { Vec3::X } else { Vec3::Y };
        let hint = flat(obs.forward) + flat(obs.up);
        let away = if hint.dot(other) >= 0.0 {
            other
        } else {
            -other
        };
        match direction {
            NudgeDirection::Left => -right,
            NudgeDirection::Right => right,
            NudgeDirection::Away => away,
            NudgeDirection::Toward => -away,
            NudgeDirection::Up => Vec3::Z,
            NudgeDirection::Down => -Vec3::Z,
        }
    }

    /// Start the Insert tool with the last asset chosen (a plain block at first): it follows
    /// the pointer until a click places it.
    pub fn begin_insert(&mut self) {
        if self.placing.is_none() {
            self.begin_insert_asset(self.last_asset.id);
        }
    }

    /// Start (or switch) the Insert tool to place a [`catalog`] asset. False if there's no
    /// asset with that id.
    pub fn begin_insert_asset(&mut self, id: &str) -> bool {
        let Some(asset) = catalog::asset_by_id(id) else {
            return false;
        };
        self.last_asset = asset;
        self.cancel_route();
        self.cancel_draw();
        self.cancel_brush();
        self.finish_drag();
        self.set_hover(None, None);
        self.handle_hover = None;
        self.placing = Some(Placement {
            asset,
            preview: None,
            host: None,
        });
        self.update_placement();
        self.outbox.changes.tool = true;
        self.outbox.changes.cursor = true;
        self.engine.request_redraw();
        true
    }

    /// The asset the Insert tool is placing.
    pub fn inserting_asset(&self) -> Option<&'static Asset> {
        self.placing.map(|p| p.asset)
    }

    pub fn cancel_insert(&mut self) {
        if self.placing.take().is_some() {
            self.set_snap(None);
            self.outbox.changes.tool = true;
            self.outbox.changes.cursor = true;
            self.engine.request_redraw();
        }
    }

    pub fn is_inserting(&self) -> bool {
        self.placing.is_some()
    }

    /// Where the Insert tool would put the new element now.
    pub fn placement(&self) -> Option<Pose> {
        self.placing?.preview
    }

    fn update_placement(&mut self) {
        let Some(mut p) = self.placing else {
            return;
        };
        let found = self
            .pointer
            .at
            .and_then(|(x, y)| self.placement_at(x, y, p.asset));
        let preview = found.map(|f| f.0);
        if preview != p.preview {
            self.engine.request_redraw();
        }
        p.preview = preview;
        p.host = found.and_then(|f| f.1);
        self.placing = Some(p);
        self.set_snap(found.and_then(|f| f.2));
    }

    /// Where a new `asset` goes for the pointer at (`x`, `y`): resting on the shown element
    /// under it (on whichever face), or on the ground: upright on the terrain, its base at the
    /// highest ground under its footprint (so it never sinks into a slope), else on the plane
    /// z = 0. While snapping, it slides within that surface onto a nearby snap point, else onto
    /// the 0.1 m grid.
    fn placement_at(
        &self,
        x: f64,
        y: f64,
        asset: &Asset,
    ) -> Option<(Pose, Option<EntityId>, Option<Snap>)> {
        let (size, rotation) = (asset.size(), asset.rotation());
        use basil_core::Vec3;
        let (obs, vp) = (self.engine.observe(), self.engine.viewport());
        let ray = obs.screen_ray(x, y, &vp);
        let (t, scene) = (self.engine.time(), self.engine.scene());
        let hit = scene
            .raycast_where(&ray, |e| {
                !self.engine.is_hidden(e.id) && e.lifespan.contains(t)
            })
            .and_then(|(id, d)| Some((scene.get(id)?, d)));
        let terrain = scene
            .terrain()
            .and_then(|g| g.raycast_ground(&ray).map(|d| (g, d)));
        // On the terrain, the highest ground under the element's footprint (for `contact`).
        let on_terrain = terrain.filter(|(_, d)| hit.is_none_or(|(_, e)| *d < e));
        let ground_under = |contact: Vec3| -> f64 {
            let Some((g, _)) = on_terrain else {
                return contact.z;
            };
            let corners = (0..8).map(|i| {
                let s = |bit: usize| if i & bit != 0 { 0.5 } else { -0.5 };
                rotation * (size * Vec3::new(s(1), s(2), s(4)))
            });
            // Off the edge of the grid, the point hit.
            corners
                .filter_map(|c| g.ground_at(contact.x + c.x, contact.y + c.y))
                .chain(g.ground_at(contact.x, contact.y))
                .reduce(f64::max)
                .unwrap_or(contact.z)
        };
        let (point, normal, host) = match (hit, on_terrain) {
            (_, Some((_, d))) => (ray.at(d), Vec3::Z, None),
            (Some((e, d)), None) => {
                let p = ray.at(d);
                (p, surface_normal(e, &ray, p), Some(e.id))
            }
            (None, None) => {
                // The ground plane, z = 0.
                if ray.dir.z.abs() < 1e-9 {
                    return None;
                }
                let d = -ray.origin.z / ray.dir.z;
                if d <= 0.0 {
                    return None;
                }
                (ray.at(d), Vec3::Z, None)
            }
        };
        // How far the (possibly leaning) box reaches out along the surface normal.
        let reach = (0..3)
            .map(|i| normal.dot(rotation * Vec3::AXES[i]).abs() * size[i] * 0.5)
            .sum::<f64>();
        let rest = |contact: Vec3| {
            let contact = Vec3::new(contact.x, contact.y, ground_under(contact));
            Pose {
                origin: contact + normal * reach,
                rotation,
                size,
            }
        };
        let pose = rest(point);
        if !self.snaps() {
            return Some((pose, host, None));
        }
        let targets = self.snap_targets(&[]);
        let sources = snap::snap_points(&pose);
        if let Some(s) = snap::find(&sources, &targets, Freedom::Plane(normal), &obs, &vp) {
            let snapped = Pose {
                origin: pose.origin + s.offset,
                ..pose
            };
            return Some((snapped, host, Some(s)));
        }
        let mut contact = point;
        for i in 0..3 {
            if normal[i].abs() < 1e-9 {
                contact[i] = (contact[i] / MOVE_SNAP).round() * MOVE_SNAP;
            }
        }
        Some((rest(contact), host, None))
    }

    /// Place the Insert tool's element for a click at (`x`, `y`). Returns its id, or `None`
    /// if there is nowhere to put it there (or the tool isn't active).
    pub fn insert_at(&mut self, x: f64, y: f64) -> Result<Option<EntityId>, EngineError> {
        let Some(p) = self.placing else {
            return Ok(None);
        };
        let Some((pose, host, _)) = self.placement_at(x, y, p.asset) else {
            return Ok(None);
        };
        self.insert(p.asset, pose, host).map(Some)
    }

    /// Add a new `asset` element with `pose` as one undoable step, select it and switch to the
    /// move tool. It's numbered after the asset ("Doorway 3"), installs on the current day, and
    /// joins the selected group, or else the group of `host` (what it was placed on).
    pub fn insert(
        &mut self,
        asset: &Asset,
        pose: Pose,
        host: Option<EntityId>,
    ) -> Result<EntityId, EngineError> {
        let id = self.add_element(asset, pose, host, "Insert")?;
        self.cancel_insert();
        self.select(Some(id));
        self.set_tool(Tool::Move);
        Ok(id)
    }

    /// Add a new `asset` element with `pose` as one undoable step ("`verb` Doorway 3"): numbered
    /// after the asset, installed on the current day, in the selected group or else `host`'s.
    fn add_element(
        &mut self,
        asset: &Asset,
        pose: Pose,
        host: Option<EntityId>,
        verb: &str,
    ) -> Result<EntityId, EngineError> {
        let scene = self.engine.scene();
        let group = self
            .group
            .or_else(|| host.and_then(|h| scene.get(h)).and_then(|e| e.group));
        let e = new_element(scene, asset, pose, group, self.engine.time()).ok_or_else(|| {
            EngineError::InvalidEdit {
                reason: "no more entity IDs".into(),
            }
        })?;
        let id = e.id;
        self.edit(
            &format!("{verb} {}", e.name),
            &[Command::UpsertEntities { entities: vec![e] }],
        )?;
        Ok(id)
    }

    // ------------------------------------------------------------------ building systems

    pub fn systems(&self) -> &[System] {
        self.engine.scene().systems()
    }

    /// A color for a new system, well apart from the existing ones (golden-angle hues).
    pub fn suggest_system_color(&self) -> [f32; 3] {
        let hue = (self.systems().len() as f32 * 137.508 + 200.0) % 360.0;
        hsl(hue, 0.62, 0.52)
    }

    /// The name a new system would be stored under: an existing one with the same name
    /// (ignoring case) keeps its spelling.
    fn stored_name(&self, name: &str) -> String {
        let name = name.trim();
        self.engine
            .scene()
            .system(name)
            .map_or(name.to_string(), |s| s.name.clone())
    }

    /// Add a building system (undoable); an existing one with the same name, ignoring case, is
    /// recolored instead. Returns its name as stored.
    pub fn add_system(&mut self, name: &str, color: [f32; 3]) -> Result<String, EngineError> {
        let stored = self.stored_name(name);
        let systems = vec![System::new(name.trim(), color)];
        self.edit(
            &format!("Add system {stored}"),
            &[Command::UpsertSystems { systems }],
        )?;
        Ok(stored)
    }

    /// Recolor a building system (undoable).
    pub fn set_system_color(&mut self, name: &str, color: [f32; 3]) -> Result<(), EngineError> {
        let Some(system) = self.engine.scene().system(name).cloned() else {
            return Err(EngineError::InvalidEdit {
                reason: format!("no system called {name:?}"),
            });
        };
        let label = format!("Recolor {}", system.name);
        let systems = vec![System { color, ..system }];
        self.edit(&label, &[Command::UpsertSystems { systems }])
    }

    /// Set (or with `None`, clear) an element's building system (undoable).
    pub fn set_system(&mut self, id: EntityId, system: Option<&str>) -> Result<(), EngineError> {
        let value = system.map(|s| PropertyValue::text(s.trim()));
        let patch = EntityPatch {
            properties: [(props::SYSTEM.to_string(), value)].into(),
            ..EntityPatch::default()
        };
        self.edit("Edit system", &[Command::UpdateEntity { id, patch }])
    }

    /// Set an element's type ([`props::TYPE`]); [`Kind::Generic`] clears it.
    pub fn set_kind(&mut self, id: EntityId, kind: Kind) -> Result<(), EngineError> {
        let value = (kind != Kind::Generic).then(|| PropertyValue::text(kind.label()));
        let patch = EntityPatch {
            properties: [(props::TYPE.to_string(), value)].into(),
            ..EntityPatch::default()
        };
        self.edit("Edit type", &[Command::UpdateEntity { id, patch }])
    }

    /// Add a building system and put an element in it, as one undoable step. Returns the
    /// system's name as stored.
    pub fn add_system_for(
        &mut self,
        id: EntityId,
        name: &str,
        color: [f32; 3],
    ) -> Result<String, EngineError> {
        let stored = self.stored_name(name);
        let patch = EntityPatch {
            properties: [(
                props::SYSTEM.to_string(),
                Some(PropertyValue::text(stored.clone())),
            )]
            .into(),
            ..EntityPatch::default()
        };
        let commands = [
            Command::UpsertSystems {
                systems: vec![System::new(name.trim(), color)],
            },
            Command::UpdateEntity { id, patch },
        ];
        self.edit(&format!("Add system {stored}"), &commands)?;
        Ok(stored)
    }

    /// Copy the selected element (details, group, dates and install logic) and put the copy
    /// right beside it, flush along the view's right-hand axis; select the copy. Undoable.
    /// Copies are numbered ("Doorway 2"). Returns the copy's id.
    pub fn duplicate_selection(&mut self) -> Result<Option<EntityId>, EngineError> {
        let Some(source) = self
            .selection()
            .and_then(|id| self.engine.scene().get(id))
            .cloned()
        else {
            return Ok(None);
        };
        let scene = self.engine.scene();
        let id = scene
            .next_entity_id()
            .ok_or_else(|| EngineError::InvalidEdit {
                reason: "no more entity IDs".into(),
            })?;
        // "Doorway 1" → "Doorway 2"; "Roof plant" → "Roof plant 2".
        let base = match source.name.rsplit_once(' ') {
            Some((b, n))
                if !b.is_empty() && !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()) =>
            {
                b
            }
            _ => source.name.as_str(),
        };
        let name = (2..=scene.entities().len() + 2)
            .map(|n| format!("{base} {n}"))
            .find(|n| !scene.entities().iter().any(|e| e.name == *n))
            .unwrap_or_default();
        let step = self.nudge_direction(NudgeDirection::Right);
        let b = source.world_bounds();
        let width = (b.max - b.min).dot(step.abs());
        let copy = Entity {
            id,
            name,
            origin: source.origin + step * width,
            ..source.clone()
        };
        self.edit(
            &format!("Duplicate {}", source.name),
            &[Command::UpsertEntities {
                entities: vec![copy],
            }],
        )?;
        self.select(Some(id));
        Ok(Some(id))
    }

    /// Delete the selected element (undoable).
    pub fn delete_selection(&mut self) -> Result<(), EngineError> {
        let ids: Vec<EntityId> = self
            .selected
            .iter()
            .copied()
            .filter(|id| self.engine.scene().get(*id).is_some())
            .collect();
        let label = match ids.as_slice() {
            [] => return Ok(()),
            [id] => format!(
                "Delete {}",
                self.engine
                    .scene()
                    .get(*id)
                    .map_or(String::new(), |e| e.name.clone())
            ),
            many => format!("Delete {} elements", many.len()),
        };
        self.edit(&label, &[Command::RemoveEntities { ids }])
    }

    /// Resize an element, keeping its lowest point where it is (it stays resting on whatever
    /// it sits on). Undoable.
    pub fn set_size(&mut self, id: EntityId, size: basil_core::Vec3) -> Result<(), EngineError> {
        let Some(e) = self.engine.scene().get(id) else {
            return Err(EngineError::InvalidEntity { id });
        };
        if !(size.is_finite() && size.min_element() > 0.0) {
            return Err(EngineError::InvalidEntity { id });
        }
        if !e.is_resizable() {
            return Err(EngineError::InvalidEdit {
                reason: "a mesh can be moved and turned, but not resized".into(),
            });
        }
        let pose = resized(e, size);
        let label = format!("Resize {}", e.name);
        self.edit(&label, &[Command::SetPose { id, pose }])
    }
}

/// sRGB from hue (degrees), saturation and lightness (0..1).
fn hsl(h: f32, s: f32, l: f32) -> [f32; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match h as u32 / 60 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r + m, g + m, b + m].map(|v| v.clamp(0.0, 1.0))
}

/// The outward normal of `e`'s surface at `p`, where `ray` hit it.
fn surface_normal(e: &Entity, ray: &basil_core::Ray, p: basil_core::Vec3) -> basil_core::Vec3 {
    e.mesh_normal(ray)
        .unwrap_or_else(|| face_normal(&e.pose(), p))
}

/// The outward normal of the face of a box nearest to `p` (a point on its surface).
fn face_normal(pose: &Pose, p: basil_core::Vec3) -> basil_core::Vec3 {
    let local = pose.rotation.inverse() * (p - pose.origin);
    let h = (pose.size * 0.5).max(basil_core::Vec3::splat(1e-9));
    let r = local / h;
    let i = (0..3)
        .max_by(|&a, &b| r[a].abs().total_cmp(&r[b].abs()))
        .unwrap_or(2);
    let mut n = basil_core::Vec3::ZERO;
    n[i] = if r[i] < 0.0 { -1.0 } else { 1.0 };
    pose.rotation * n
}

/// A new `asset` element with `pose`: numbered after the asset, installed on `today`. `None` if
/// the scene has no IDs left.
fn new_element(
    scene: &Scene,
    asset: &Asset,
    pose: Pose,
    group: Option<GroupId>,
    today: Timestamp,
) -> Option<Entity> {
    let name = (1..=scene.entities().len() + 1)
        .map(|n| format!("{} {n}", asset.name))
        .find(|n| !scene.entities().iter().any(|e| e.name == *n))
        .unwrap_or_default();
    let mut e = asset.entity(scene.next_entity_id()?, &name, pose);
    e.group = group;
    e.lifespan = Lifespan {
        start: Some(Timestamp(today.0 - today.0.rem_euclid(86_400))),
        end: None,
    };
    Some(e)
}

/// `e`'s pose at another size, with its lowest point where it was.
fn resized(e: &Entity, size: basil_core::Vec3) -> Pose {
    let mut next = e.clone();
    next.set_pose(Pose { size, ..e.pose() });
    let lift = e.world_bounds().min.z - next.world_bounds().min.z;
    Pose {
        origin: next.origin + basil_core::Vec3::Z * lift,
        ..next.pose()
    }
}

/// A new element about to be placed: a light wash with crisp drafting edges, in `ink`.
fn preview_box(s: &mut Sketch<'_>, pose: &Pose, ink: [f32; 3]) {
    box_outline(s, pose, ink, 0.12, 0.95);
}

/// A box's edges in `ink`, with a wash over its faces.
fn box_outline(s: &mut Sketch<'_>, pose: &Pose, ink: [f32; 3], wash: f32, line: f32) {
    use basil_core::Vec3;
    let h = pose.size * 0.5;
    let corner = |i: usize| {
        let sign = |bit: usize| if i & bit != 0 { 1.0 } else { -1.0 };
        pose.origin + pose.rotation * (Vec3::new(sign(1), sign(2), sign(4)) * h)
    };
    let c: Vec<Vec3> = (0..8).map(corner).collect();
    for q in [
        [0, 1, 3, 2],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 3, 7, 6],
        [0, 2, 6, 4],
        [1, 3, 7, 5],
    ] {
        if wash > 0.0 {
            s.quad(q.map(|i| c[i]), rgba(ink, wash));
        }
    }
    for (a, b) in [
        (0, 1),
        (2, 3),
        (4, 5),
        (6, 7),
        (0, 2),
        (1, 3),
        (4, 6),
        (5, 7),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ] {
        s.line(c[a], c[b], 1.6, rgba(ink, line));
    }
}

/// A thin box around the point a snap caught, whatever kind of point it is (hosts name it:
/// [`Session::snap_indicator`]).
fn snap_box(snap: &Snap) -> Mark {
    Mark {
        shape: MarkShape::Square {
            c: snap.target.point,
            half: SNAP_HALF,
            ring: Some(SNAP_LINE),
        },
        color: rgba(SNAP_COLOR, 1.0),
    }
}

#[cfg(test)]
mod tests;
