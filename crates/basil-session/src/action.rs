//! App actions as data, and the keymap that binds keys to them.
//!
//! Hosts decide *where* keys are listened for (the whole page, a focused window) and skip text
//! fields; the session decides what a key does. Plugins and scripts can perform the same actions
//! directly ([`Session::perform`](crate::Session::perform)).

use basil_core::manipulator::Axis;
use basil_core::{Modifiers, Tool};
use basil_render::{Theme, ViewMode};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Something the user can do from a button, a menu, or a key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Action {
    /// Play or pause the 4D schedule (restarting from the beginning at the end).
    TogglePlayback,
    NextViewMode,
    PreviousViewMode,
    SetViewMode {
        mode: ViewMode,
    },
    /// Color by building system, or back to element colors (any view mode).
    ToggleSystemColors,
    /// How elements are colored, in every view mode.
    SetColoring {
        coloring: Coloring,
    },
    ToggleGrid,
    /// Draw in a theme's colors: light (pure white), dark, or drawing paper. Hosts restyle
    /// their UI to match (see [`Theme::id`]).
    SetTheme {
        theme: Theme,
    },
    /// Select → Move → Rotate → Scale, skipping what the selection can't use.
    NextTool,
    /// Take up a tool, putting away Insert, Draw, a brush or a route being drawn.
    SetTool {
        tool: Tool,
    },
    /// Turn snapping on or off (it starts off): onto other elements' corners, edge midpoints and
    /// face centers, else in steps. Holding Ctrl or ⌘ reverses it meanwhile.
    ToggleSnapping,
    /// Lock the move under way to an axis, or to the plane across it (`z` with `plane`: keep the
    /// height). The same lock again lets go of it. Does nothing before a drag has moved.
    LockMove {
        axis: Axis,
        plane: bool,
    },
    ClearSelection,
    /// Sketch a replacement path on the selected pipe or tray.
    SketchRoute,
    /// Finish placing bends. The next click picks the destination component.
    PickRouteEnd,
    /// Place an existing bend at a new point on its elevation.
    MoveRouteBend {
        index: usize,
    },
    /// A click in logical viewport pixels during a route edit.
    RouteClick {
        x: i32,
        y: i32,
    },
    CancelRoute,
    /// Locate a flagged contact and preview its replacement segment.
    PreviewRouteRepair {
        #[ts(type = "number")]
        run: basil_core::EntityId,
        #[ts(type = "\"start\" | \"end\"")]
        side: basil_core::RouteSide,
    },
    /// Apply the active preview to just the flagged end.
    ReconnectRoute,
    /// Compare this session's proposal with the current run.
    ReviewRepair {
        ticket: u32,
    },
    /// Place a draft bend at its current height, or add one to a straight path.
    AdjustRepair {
        index: usize,
    },
    /// Confirm the visible draft, including any manual adjustments.
    AcceptRepair {
        ticket: u32,
    },
    /// Dismiss this proposal while keeping the broken connection.
    DeclineRepair {
        ticket: u32,
    },
    /// Ask the connected agent again after a request that brought no usable suggestion.
    RetryRepair {
        ticket: u32,
    },
    /// Draw one of the agent's design options in the scene, or none to see the layout as it is.
    ShowOption {
        #[serde(default)]
        index: Option<usize>,
    },
    /// Step through the design options, and the layout as it is.
    NextOption,
    PreviousOption,
    /// Apply the design option on screen, as one undo step.
    KeepOption,
    /// Put the design options away, or stop waiting for them.
    DiscardOptions,
    /// Select elements: instead of the selection, added to it, or each toggled.
    Select {
        #[ts(type = "number[]")]
        ids: Vec<basil_core::EntityId>,
        #[serde(default)]
        mode: crate::select::SelectMode,
    },
    /// Put the groups in `group` (or the project's own) one after another: each starts `lag`
    /// seconds after the last install of the one before, and stays linked to it.
    Sequence {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        group: Option<basil_core::GroupId>,
        #[ts(type = "number")]
        lag: i64,
        #[serde(default)]
        order: crate::phase::SequenceOrder,
    },
    /// Replace the groups with one for each value of a property (`"type"`, `"system"`,
    /// `"storey"`). Dates stay; links between the old groups go.
    GroupBy {
        property: String,
    },
    /// Hide the selected elements (or everything in the selected group).
    HideSelection,
    /// Show every hidden element.
    ShowAll,
    /// Start (or cancel) the Insert tool with the last asset chosen: click in the view to
    /// place it.
    Insert,
    /// Start the Insert tool with a catalog asset (`"doorway"`, `"strut"`, ...).
    InsertAsset {
        asset: String,
    },
    /// Start (or cancel) the Draw tool with the last element chosen (a floor slab at first):
    /// click a corner, the opposite corner, then the height. Esc cancels.
    Draw,
    /// Start the Draw tool with a catalog asset (`"slab"`, `"roof"`, `"wall"`, ...).
    DrawAsset {
        asset: String,
    },
    /// Start the Draw tool on terrain: a pad, from a curved outline, then its level. In `color`, one of
    /// the [terrain colors](crate::draw::terrain::TERRAIN_COLORS) by id (`"grass"`) or any as
    /// `"#rrggbb"`, else the last one chosen; while drawing terrain, change its color.
    DrawTerrain {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        color: Option<String>,
    },
    /// Close the terrain outline being drawn (three points or more), on to its level.
    CloseOutline,
    /// Start a terrain brush (or switch to another; the same one again stops it): drag over the
    /// ground to paint, raise, lower, smooth or flatten it.
    Brush {
        brush: crate::brush::BrushKind,
    },
    /// Make the terrain brush larger or smaller.
    BrushSize {
        larger: bool,
    },
    /// Make the terrain brush a step stronger or gentler.
    BrushStrength {
        stronger: bool,
    },
    /// How the sides of the next pad meet the ground: at a slope, or straight up and down.
    PadSides {
        sides: crate::draw::terrain::PadSides,
    },
    /// Draw the ground smooth, or as a card model with a sheet every `step` mm.
    SetGroundStyle {
        style: basil_render::GroundStyle,
    },
    /// The color terrain is drawn and painted in: one of the terrain colors by id (`"grass"`)
    /// or any as `"#rrggbb"`.
    TerrainColor {
        color: String,
    },
    /// Move the selection one step (Shift: a large step).
    Nudge {
        direction: NudgeDirection,
        large: bool,
    },
    /// Delete the selected element (while drawing a terrain outline: its last point).
    DeleteSelection,
    /// Copy the selected element beside itself (and select the copy).
    DuplicateSelection,
    /// Undo the last edit-tool drag.
    Undo,
    Redo,
    FrameAll,
    /// Fit the selected entity to the view.
    FrameSelection,
    /// Switch between a perspective and a parallel (axonometric) view, keeping your place: the
    /// pivot stays where it is on screen, at the same scale.
    ToggleAxonometric,
    /// A parallel view from one of the standard axonometric angles, turned about the pivot
    /// to the nearest heading the preset allows.
    Axonometric {
        preset: AxonometricPreset,
    },
}

/// Standard angles for a parallel (axonometric) view: where the view heads (relative to the
/// world axes) and how far it looks down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum AxonometricPreset {
    /// Isometric: along a diagonal, 35.26° down, so the three axes are foreshortened equally.
    Isometric,
    /// The plan turned 30° and 60° to the picture plane, seen from 30° above.
    ThirtySixty,
    /// The plan turned 45° and 45°, seen from 45° above (more of the plan, less elevation).
    FortyFive,
}

impl AxonometricPreset {
    pub const ALL: [AxonometricPreset; 3] = [
        AxonometricPreset::Isometric,
        AxonometricPreset::ThirtySixty,
        AxonometricPreset::FortyFive,
    ];

    /// The view's heading (radians about +Z, nearest `current` of those the preset allows)
    /// and pitch (radians, negative looking down).
    pub fn view(self, current: f64) -> (f64, f64) {
        use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, FRAC_PI_6, TAU};
        let (offsets, down): (&[f64], f64) = match self {
            AxonometricPreset::Isometric => (&[FRAC_PI_4], (0.5f64).sqrt().atan()),
            AxonometricPreset::ThirtySixty => (&[FRAC_PI_6, FRAC_PI_2 - FRAC_PI_6], FRAC_PI_6),
            AxonometricPreset::FortyFive => (&[FRAC_PI_4], FRAC_PI_4),
        };
        let gap =
            |a: f64| (a - current + std::f64::consts::PI).rem_euclid(TAU) - std::f64::consts::PI;
        let heading = (0..4)
            .flat_map(|k| offsets.iter().map(move |o| f64::from(k) * FRAC_PI_2 + o))
            .min_by(|a, b| gap(*a).abs().total_cmp(&gap(*b).abs()))
            .unwrap_or(FRAC_PI_4);
        (heading, -down)
    }
}

impl Action {
    /// Whether holding the key down repeats the action. Toggles don't.
    pub fn repeats(&self) -> bool {
        !matches!(
            self,
            Action::TogglePlayback
                | Action::ToggleSnapping
                | Action::LockMove { .. }
                | Action::ToggleAxonometric
                | Action::Axonometric { .. }
                | Action::Insert
                | Action::InsertAsset { .. }
                | Action::Draw
                | Action::DrawAsset { .. }
                | Action::DrawTerrain { .. }
                | Action::CloseOutline
                | Action::Brush { .. }
                | Action::TerrainColor { .. }
                | Action::DeleteSelection
                | Action::DuplicateSelection
                | Action::KeepOption
                | Action::Sequence { .. }
                | Action::GroupBy { .. }
        )
    }
}

/// How elements are colored, independent of the view mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Coloring {
    /// Each mode's own: plain wireframe, each element's color, or its material.
    Element,
    /// By building system (the project's systems and colors).
    Systems,
    /// By phase: a color for each storey or other group in the sequence
    /// ([`basil_core::Scene::phases`]).
    Phase,
    /// By install status at the current time: in place, installed this week, upcoming, removed.
    Status,
}

impl Coloring {
    pub const ALL: [Coloring; 4] = [
        Coloring::Element,
        Coloring::Systems,
        Coloring::Phase,
        Coloring::Status,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Coloring::Element => "Element",
            Coloring::Systems => "Systems",
            Coloring::Phase => "Phase",
            Coloring::Status => "Install status",
        }
    }

    /// Stable identifier (`"element"`, `"systems"`, `"phase"`, `"status"`).
    pub fn id(self) -> &'static str {
        match self {
            Coloring::Element => "element",
            Coloring::Systems => "systems",
            Coloring::Phase => "phase",
            Coloring::Status => "status",
        }
    }
}

/// Which way a nudge moves, relative to the view (see
/// [`Session::nudge_direction`](crate::Session::nudge_direction)).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum NudgeDirection {
    Left,
    Right,
    /// Into the screen (up the screen when looking down).
    Away,
    Toward,
    Up,
    Down,
}

/// A key press: a DOM `KeyboardEvent.code` (`"KeyV"`, `"Digit1"`, `"Space"`, ...) plus
/// modifiers. Codes name physical keys, so bindings work on any keyboard layout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct KeyChord {
    pub code: String,
    /// Ctrl on Windows and Linux, ⌘ on macOS (either is accepted).
    #[serde(default)]
    pub command: bool,
    /// `true`/`false` require Shift to be down/up; absent matches either.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub shift: Option<bool>,
}

impl KeyChord {
    pub fn key(code: &str) -> Self {
        KeyChord {
            code: code.into(),
            command: false,
            shift: None,
        }
    }

    #[must_use]
    pub fn shift(mut self, down: bool) -> Self {
        self.shift = Some(down);
        self
    }

    #[must_use]
    pub fn command(mut self) -> Self {
        self.command = true;
        self
    }

    pub fn matches(&self, code: &str, modifiers: Modifiers) -> bool {
        !modifiers.alt
            && self.code == code
            && self.command == (modifiers.ctrl || modifiers.meta)
            && self.shift.is_none_or(|s| s == modifiers.shift)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct KeyBinding {
    pub key: KeyChord,
    pub action: Action,
}

/// Key bindings for app actions. The first matching binding wins. Navigation keys (WASD, Q/E,
/// R/F, Z) are separate: they are camera input, configured in
/// [`InputBindings`](basil_core::InputBindings).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct Keymap {
    pub bindings: Vec<KeyBinding>,
}

impl Default for Keymap {
    /// 1–4 pick a tool (select, move, rotate, scale) · Space play/pause · V / Shift+V cycle view
    /// mode · Shift+1–3 pick a mode · C color by system ·
    /// O axonometric / perspective · Shift+O isometric · (Z, the display wheel, is the host's) ·
    /// G cycle edit tool · M snapping on or off · while moving, X Y Z lock to an axis and Shift+X Y Z to the plane across
    /// it · I insert · B draw (Enter closes a terrain outline) · [ ] flip through
    /// design options (with a brush on, size it; with Shift, its strength) · K keep one · arrows /
    /// Page Up / Page Down
    /// nudge the selection (Shift: 1 m) · Delete or Backspace delete it · Ctrl/⌘+D duplicate it ·
    /// Esc deselect · H hide the selection · Shift+H show all · Ctrl/⌘+Z undo · Ctrl/⌘+Shift+Z or
    /// Ctrl/⌘+Y redo.
    fn default() -> Self {
        let bind = |key: KeyChord, action: Action| KeyBinding { key, action };
        let k = KeyChord::key;
        let nudges = [
            ("ArrowLeft", NudgeDirection::Left),
            ("ArrowRight", NudgeDirection::Right),
            ("ArrowUp", NudgeDirection::Away),
            ("ArrowDown", NudgeDirection::Toward),
            ("PageUp", NudgeDirection::Up),
            ("PageDown", NudgeDirection::Down),
        ]
        .into_iter()
        .flat_map(|(code, direction)| {
            [false, true]
                .map(|large| bind(k(code).shift(large), Action::Nudge { direction, large }))
        });
        let locks = [("KeyX", Axis::X), ("KeyY", Axis::Y), ("KeyZ", Axis::Z)]
            .into_iter()
            .flat_map(|(code, axis)| {
                [false, true]
                    .map(|plane| bind(k(code).shift(plane), Action::LockMove { axis, plane }))
            });
        let digits = ["Digit1", "Digit2", "Digit3", "Digit4"];
        let tools = digits
            .into_iter()
            .zip(Tool::ALL)
            .map(|(code, tool)| bind(k(code).shift(false), Action::SetTool { tool }));
        let modes = digits
            .into_iter()
            .zip(ViewMode::ALL)
            .map(|(code, mode)| bind(k(code).shift(true), Action::SetViewMode { mode }));
        Keymap {
            bindings: vec![
                bind(k("Space"), Action::TogglePlayback),
                bind(k("KeyV").shift(false), Action::NextViewMode),
                bind(k("KeyV").shift(true), Action::PreviousViewMode),
                bind(k("KeyC"), Action::ToggleSystemColors),
                bind(k("KeyO").shift(false), Action::ToggleAxonometric),
                bind(
                    k("KeyO").shift(true),
                    Action::Axonometric {
                        preset: AxonometricPreset::Isometric,
                    },
                ),
                bind(k("KeyG"), Action::NextTool),
                bind(k("KeyM"), Action::ToggleSnapping),
                bind(k("Escape"), Action::ClearSelection),
                bind(k("KeyH").shift(false), Action::HideSelection),
                bind(k("KeyH").shift(true), Action::ShowAll),
                bind(k("KeyI"), Action::Insert),
                bind(k("BracketRight").shift(false), Action::NextOption),
                bind(k("BracketLeft").shift(false), Action::PreviousOption),
                bind(
                    k("BracketRight").shift(true),
                    Action::BrushStrength { stronger: true },
                ),
                bind(
                    k("BracketLeft").shift(true),
                    Action::BrushStrength { stronger: false },
                ),
                bind(k("KeyK"), Action::KeepOption),
                bind(k("KeyB"), Action::Draw),
                bind(k("Enter"), Action::CloseOutline),
                bind(k("Delete"), Action::DeleteSelection),
                bind(k("Backspace"), Action::DeleteSelection),
                bind(k("KeyD").command(), Action::DuplicateSelection),
                bind(k("KeyZ").command().shift(false), Action::Undo),
                bind(k("KeyZ").command().shift(true), Action::Redo),
                bind(k("KeyY").command(), Action::Redo),
            ]
            .into_iter()
            .chain(nudges)
            .chain(locks)
            .chain(tools)
            .chain(modes)
            .collect(),
        }
    }
}

impl Keymap {
    /// The action bound to a key press, if any. `repeat` is true for auto-repeated key events
    /// (key held down); non-repeating actions ignore those.
    pub fn lookup(&self, code: &str, modifiers: Modifiers, repeat: bool) -> Option<Action> {
        self.bindings
            .iter()
            .find(|b| b.key.matches(code, modifiers))
            .map(|b| b.action.clone())
            .filter(|a| !repeat || a.repeats())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Modifiers = Modifiers {
        shift: false,
        ctrl: false,
        alt: false,
        meta: false,
    };

    fn with(f: impl FnOnce(&mut Modifiers)) -> Modifiers {
        let mut m = NONE;
        f(&mut m);
        m
    }

    #[test]
    fn default_bindings() {
        let k = Keymap::default();
        assert_eq!(k.lookup("Space", NONE, false), Some(Action::TogglePlayback));
        for (code, tool) in [
            ("Digit1", Tool::Select),
            ("Digit2", Tool::Move),
            ("Digit3", Tool::Rotate),
            ("Digit4", Tool::Scale),
        ] {
            assert_eq!(k.lookup(code, NONE, false), Some(Action::SetTool { tool }));
        }
        assert_eq!(
            k.lookup("Digit3", with(|m| m.shift = true), false),
            Some(Action::SetViewMode {
                mode: ViewMode::Render
            })
        );
        assert_eq!(k.lookup("KeyV", NONE, false), Some(Action::NextViewMode));
        assert_eq!(
            k.lookup("KeyV", with(|m| m.shift = true), false),
            Some(Action::PreviousViewMode)
        );
        assert_eq!(
            k.lookup("KeyZ", with(|m| m.meta = true), false),
            Some(Action::Undo)
        );
        assert_eq!(
            k.lookup("KeyZ", with(|m| m.ctrl = true), false),
            Some(Action::Undo)
        );
        assert_eq!(
            k.lookup(
                "KeyZ",
                with(|m| {
                    m.ctrl = true;
                    m.shift = true;
                }),
                false
            ),
            Some(Action::Redo)
        );
        assert_eq!(
            k.lookup("KeyY", with(|m| m.ctrl = true), false),
            Some(Action::Redo)
        );
        // Plain Z is not undo: it locks a move (and is the host's key otherwise, which
        // `Session::key_action` sees to). Alt chords are left to the OS.
        let lock = |plane| {
            Some(Action::LockMove {
                axis: Axis::Z,
                plane,
            })
        };
        assert_eq!(k.lookup("KeyZ", NONE, false), lock(false));
        assert_eq!(
            k.lookup("KeyZ", with(|m| m.shift = true), false),
            lock(true)
        );
        assert_eq!(k.lookup("KeyV", with(|m| m.alt = true), false), None);
        // Shift-agnostic bindings accept Shift.
        assert_eq!(
            k.lookup("KeyG", with(|m| m.shift = true), false),
            Some(Action::NextTool)
        );
    }

    #[test]
    fn toggles_do_not_repeat() {
        let k = Keymap::default();
        assert_eq!(k.lookup("Space", NONE, true), None);
        assert_eq!(k.lookup("KeyV", NONE, true), Some(Action::NextViewMode));
    }

    #[test]
    fn keymaps_are_data() {
        let k = Keymap::default();
        let json = serde_json::to_string(&k).unwrap();
        assert!(json.contains(
            r#"{"key":{"code":"Space","command":false},"action":{"type":"togglePlayback"}}"#
        ));
        assert_eq!(serde_json::from_str::<Keymap>(&json).unwrap(), k);
    }
}
