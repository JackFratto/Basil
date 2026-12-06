//! Input mapping: normalized device events → engine [`Command`]s.
//!
//! Hosts (`basil-web` in the browser, a native shell, a test) send [`InputEvent`]s in logical pixels. The mapper
//! turns them into commands using [`InputBindings`], which are plain data and can be remapped or
//! loaded from JSON. Apart from the picking hook in [`InputContext`], mapping is pure, so all
//! navigation behavior can be tested without a browser.

use crate::camera::{CameraCommand, CameraObservation, MoveFrame, Viewport};
use crate::coords::Vec3;
use crate::engine::Command;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
pub struct Modifiers {
    #[serde(default)]
    pub shift: bool,
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default)]
    pub alt: bool,
    #[serde(default)]
    pub meta: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum PointerButton {
    Primary,
    Middle,
    Secondary,
}

/// A normalized input event. Coordinates are logical pixels relative to the viewport's top-left.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum InputEvent {
    PointerDown {
        x: f64,
        y: f64,
        button: PointerButton,
        #[serde(default)]
        modifiers: Modifiers,
    },
    PointerMove {
        x: f64,
        y: f64,
        /// Held modifiers (Shift snaps edit-tool drags).
        #[serde(default)]
        modifiers: Modifiers,
    },
    PointerUp {
        button: PointerButton,
    },
    /// `delta` is in pixels; positive means scroll down/toward the user (zoom out).
    Wheel {
        x: f64,
        y: f64,
        delta: f64,
    },
    DoubleClick {
        x: f64,
        y: f64,
    },
    /// `code` is a `KeyboardEvent.code` value, e.g. `"KeyW"`.
    KeyDown {
        code: String,
        #[serde(default)]
        modifiers: Modifiers,
    },
    KeyUp {
        code: String,
    },
    /// Frame tick for continuous motion; `dt` in seconds.
    Tick {
        dt: f64,
    },
    /// Focus lost: release all held keys and drags.
    Blur,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct KeyBindings {
    pub forward: String,
    pub back: String,
    pub left: String,
    pub right: String,
    pub up: String,
    pub down: String,
    pub turn_left: String,
    pub turn_right: String,
    pub frame_all: String,
}

impl Default for KeyBindings {
    fn default() -> Self {
        KeyBindings {
            forward: "KeyW".into(),
            back: "KeyS".into(),
            left: "KeyA".into(),
            right: "KeyD".into(),
            up: "KeyR".into(),
            down: "KeyF".into(),
            turn_left: "KeyQ".into(),
            turn_right: "KeyE".into(),
            frame_all: "Home".into(),
        }
    }
}

/// Remappable navigation bindings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct InputBindings {
    pub orbit_button: PointerButton,
    pub pan_buttons: Vec<PointerButton>,
    /// Shift + orbit button pans instead of orbiting.
    pub pan_with_shift: bool,
    /// Radians of orbit per pixel dragged.
    pub orbit_speed: f64,
    /// ln(dolly factor) per wheel pixel.
    pub wheel_speed: f64,
    /// Wheel zooms toward the point under the cursor (which becomes the pivot).
    pub zoom_to_cursor: bool,
    /// Keyboard speed in pivot-distances per second, so speed scales with zoom level.
    pub move_speed: f64,
    /// Minimum keyboard speed in meters per second.
    pub min_move_speed: f64,
    /// Speed multiplier for movement while Shift is held (turning is unaffected).
    pub fast_multiplier: f64,
    /// Keyboard turn rate in radians per second.
    pub turn_speed: f64,
    pub keys: KeyBindings,
}

impl Default for InputBindings {
    fn default() -> Self {
        InputBindings {
            orbit_button: PointerButton::Primary,
            pan_buttons: vec![PointerButton::Middle, PointerButton::Secondary],
            pan_with_shift: true,
            orbit_speed: 0.006,
            wheel_speed: 0.0015,
            zoom_to_cursor: true,
            move_speed: 0.6,
            min_move_speed: 1.0,
            fast_multiplier: 4.0,
            turn_speed: std::f64::consts::FRAC_PI_2,
            keys: KeyBindings::default(),
        }
    }
}

/// What the mapper needs from its host.
pub trait InputContext {
    fn observation(&self) -> CameraObservation;
    fn viewport(&self) -> Viewport;
    /// World point under the given screen pixel (scene geometry, then the ground plane), if any.
    fn pick(&self, x: f64, y: f64) -> Option<Vec3>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum DragMode {
    Orbit,
    Pan,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Drag {
    mode: DragMode,
    button: PointerButton,
    x: f64,
    y: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Held {
    forward: bool,
    back: bool,
    left: bool,
    right: bool,
    up: bool,
    down: bool,
    turn_left: bool,
    turn_right: bool,
    shift: bool,
}

/// Stateful mapper. Its state is just the current drag and held keys.
#[derive(Clone, Debug, Default)]
pub struct InputMapper {
    pub bindings: InputBindings,
    drag: Option<Drag>,
    held: Held,
}

impl InputMapper {
    pub fn new(bindings: InputBindings) -> Self {
        InputMapper {
            bindings,
            drag: None,
            held: Held::default(),
        }
    }

    /// The active drag, if any (used to show the pivot marker).
    pub fn drag_mode(&self) -> Option<DragMode> {
        self.drag.map(|d| d.mode)
    }

    /// True while movement or turn keys are held, i.e. the host should keep sending `Tick`s.
    pub fn is_moving(&self) -> bool {
        let h = self.held;
        h.forward || h.back || h.left || h.right || h.up || h.down || h.turn_left || h.turn_right
    }

    pub fn map(&mut self, event: &InputEvent, ctx: &impl InputContext) -> Vec<Command> {
        let b = &self.bindings;
        match *event {
            InputEvent::PointerDown {
                x,
                y,
                button,
                modifiers,
            } => {
                if self.drag.is_some() {
                    return vec![];
                }
                let mode = if button == b.orbit_button && !(modifiers.shift && b.pan_with_shift) {
                    Some(DragMode::Orbit)
                } else if b.pan_buttons.contains(&button) || button == b.orbit_button {
                    Some(DragMode::Pan)
                } else {
                    None
                };
                self.drag = mode.map(|mode| Drag { mode, button, x, y });
                vec![]
            }
            InputEvent::PointerMove { x, y, .. } => {
                let Some(drag) = self.drag.as_mut() else {
                    return vec![];
                };
                let (dx, dy) = (x - drag.x, y - drag.y);
                drag.x = x;
                drag.y = y;
                if dx == 0.0 && dy == 0.0 || !dx.is_finite() || !dy.is_finite() {
                    return vec![];
                }
                let command = match drag.mode {
                    // Content follows the cursor: dragging right turns the model right (the
                    // camera moves left), dragging down tilts the model's top toward the viewer.
                    DragMode::Orbit => CameraCommand::Orbit {
                        yaw: -dx * b.orbit_speed,
                        pitch: -dy * b.orbit_speed,
                    },
                    DragMode::Pan => CameraCommand::Pan { dx, dy },
                };
                vec![Command::Camera { command }]
            }
            InputEvent::PointerUp { button } => {
                if self.drag.is_some_and(|d| d.button == button) {
                    self.drag = None;
                }
                vec![]
            }
            InputEvent::Wheel { x, y, delta } => {
                if delta == 0.0 || !delta.is_finite() {
                    return vec![];
                }
                let factor = (delta * b.wheel_speed).exp();
                let mut out = Vec::with_capacity(2);
                if b.zoom_to_cursor {
                    let obs = ctx.observation();
                    let point = ctx.pick(x, y).unwrap_or_else(|| {
                        ctx.observation()
                            .screen_ray(x, y, &ctx.viewport())
                            .at(obs.pivot_distance())
                    });
                    out.push(Command::Camera {
                        command: CameraCommand::SetPivot { point },
                    });
                }
                out.push(Command::Camera {
                    command: CameraCommand::Dolly { factor },
                });
                out
            }
            InputEvent::DoubleClick { x, y } => ctx
                .pick(x, y)
                .map(|point| Command::Camera {
                    command: CameraCommand::SetPivot { point },
                })
                .into_iter()
                .collect(),
            InputEvent::KeyDown {
                ref code,
                modifiers,
            } => {
                if modifiers.ctrl || modifiers.meta {
                    return vec![];
                }
                if *code == b.keys.frame_all {
                    return vec![Command::FrameAll];
                }
                self.set_key(code, true);
                vec![]
            }
            InputEvent::KeyUp { ref code } => {
                self.set_key(code, false);
                vec![]
            }
            InputEvent::Tick { dt } => self.tick(dt, ctx),
            InputEvent::Blur => {
                self.drag = None;
                self.held = Held::default();
                vec![]
            }
        }
    }

    fn set_key(&mut self, code: &str, down: bool) {
        let k = &self.bindings.keys;
        let slot = if code == k.forward {
            &mut self.held.forward
        } else if code == k.back {
            &mut self.held.back
        } else if code == k.left {
            &mut self.held.left
        } else if code == k.right {
            &mut self.held.right
        } else if code == k.up {
            &mut self.held.up
        } else if code == k.down {
            &mut self.held.down
        } else if code == k.turn_left {
            &mut self.held.turn_left
        } else if code == k.turn_right {
            &mut self.held.turn_right
        } else if code == "ShiftLeft" || code == "ShiftRight" {
            &mut self.held.shift
        } else {
            return;
        };
        *slot = down;
    }

    /// Continuous keyboard motion over `dt` seconds: walk in the heading frame and/or turn in
    /// place. Integrated in closed form, so the result does not depend on how `dt` is sliced
    /// (CAM-016), even while walking and turning at once.
    fn tick(&self, dt: f64, ctx: &impl InputContext) -> Vec<Command> {
        if dt <= 0.0 || !dt.is_finite() {
            return vec![];
        }
        let h = self.held;
        let axis = |pos: bool, neg: bool| (pos as i8 - neg as i8) as f64;
        let dir = Vec3::new(
            axis(h.right, h.left),
            axis(h.forward, h.back),
            axis(h.up, h.down),
        );
        let b = &self.bindings;
        // Positive = turn left (counterclockwise seen from above).
        let omega = axis(h.turn_left, h.turn_right) * b.turn_speed;
        let mut out = Vec::with_capacity(2);
        if dir != Vec3::ZERO {
            let obs = ctx.observation();
            let mut speed = (obs.pivot_distance() * b.move_speed).max(b.min_move_speed);
            if h.shift {
                speed *= b.fast_multiplier;
            }
            // Velocity in (right, heading, up) components.
            let v = dir.normalize() * speed;
            let delta = if omega == 0.0 {
                CameraCommand::Translate {
                    delta: v * dt,
                    frame: MoveFrame::Horizontal,
                }
            } else {
                // While turning at rate ω the horizontal velocity rotates with the heading, so
                // the path is an arc: displacement = (∫₀^dt R(ωt) dt) · v_world.
                let heading = glam::DVec2::new(obs.forward.x, obs.forward.y).normalize();
                let right = glam::DVec2::new(heading.y, -heading.x);
                let vw = right * v.x + heading * v.y;
                let (sin, cos) = (omega * dt).sin_cos();
                let disp = glam::DVec2::new(
                    (sin * vw.x + (cos - 1.0) * vw.y) / omega,
                    ((1.0 - cos) * vw.x + sin * vw.y) / omega,
                );
                CameraCommand::Translate {
                    delta: Vec3::new(disp.x, disp.y, v.z * dt),
                    frame: MoveFrame::World,
                }
            };
            out.push(Command::Camera { command: delta });
        }
        if omega != 0.0 {
            out.push(Command::Camera {
                command: CameraCommand::Turn {
                    yaw: omega * dt,
                    pitch: 0.0,
                },
            });
        }
        out
    }
}
