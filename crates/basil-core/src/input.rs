//! Input mapping: normalized device events → engine [`Command`]s.
//!
//! Hosts (`basil-web` in the browser, a native shell, a test) send [`InputEvent`]s in logical pixels. The mapper
//! turns them into commands using [`InputBindings`], which are plain data and can be remapped or
//! loaded from JSON. Apart from the picking hook in [`InputContext`], mapping is pure, so all
//! navigation behavior can be tested without a browser.

use crate::camera::{CameraCommand, CameraObservation, MoveFrame, Viewport};
use crate::coords::Vec3;
use crate::engine::Command;
use crate::geom::Aabb;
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
    /// The button that rotates the view: in place ([`DragMode::Look`]) or, with Alt, orbiting
    /// the point pressed ([`DragMode::Orbit`]); see `rotate_in_place`. The secondary (right)
    /// button by default: the primary one selects (a click, or a box dragged out).
    pub orbit_button: PointerButton,
    /// With Alt held, this button orbits too (the primary one by default, for one-button mice
    /// and trackpads).
    #[serde(default = "primary")]
    pub orbit_with_alt: Option<PointerButton>,
    pub pan_buttons: Vec<PointerButton>,
    /// Shift + orbit button pans instead of orbiting.
    pub pan_with_shift: bool,
    /// Radians of orbit per pixel dragged.
    pub orbit_speed: f64,
    /// ln(dolly factor) per wheel pixel.
    pub wheel_speed: f64,
    /// Wheel zooms toward the point under the cursor (which becomes the pivot).
    pub zoom_to_cursor: bool,
    /// An orbit drag turns about the point under the press ([`orbit_pivot`]), not wherever the
    /// pivot was last left.
    #[serde(default = "yes")]
    pub orbit_around_cursor: bool,
    /// Dragging with the rotate button turns the camera in place (it stays where it is and
    /// looks around, what you grabbed staying under the pointer); with Alt it orbits instead.
    /// `false` swaps the two.
    #[serde(default = "yes")]
    pub rotate_in_place: bool,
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
            orbit_button: PointerButton::Secondary,
            orbit_with_alt: Some(PointerButton::Primary),
            pan_buttons: vec![PointerButton::Middle],
            pan_with_shift: true,
            orbit_speed: 0.006,
            wheel_speed: 0.0015,
            zoom_to_cursor: true,
            orbit_around_cursor: true,
            rotate_in_place: true,
            move_speed: 0.6,
            min_move_speed: 1.0,
            fast_multiplier: 4.0,
            turn_speed: std::f64::consts::FRAC_PI_2,
            keys: KeyBindings::default(),
        }
    }
}

fn yes() -> bool {
    true
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "serde's default for an Option field"
)]
fn primary() -> Option<PointerButton> {
    Some(PointerButton::Primary)
}

/// What the mapper needs from its host.
pub trait InputContext {
    fn observation(&self) -> CameraObservation;
    fn viewport(&self) -> Viewport;
    /// World point under the given screen pixel (scene geometry, then the ground plane), if any.
    fn pick(&self, x: f64, y: f64) -> Option<Vec3>;
    /// World point of the scene geometry (elements or terrain) under the pixel, without the
    /// ground plane. `None` by default: then only [`InputContext::pick`] is used.
    fn pick_geometry(&self, _x: f64, _y: f64) -> Option<Vec3> {
        None
    }
    /// Bounds of everything shown now, if anything is: how far a pivot pick may reach.
    fn scene_bounds(&self) -> Option<Aabb> {
        None
    }
}

/// How far from the middle of what's shown a ground point can be and still be a pivot, in
/// multiples of its radius.
pub const PIVOT_REACH: f64 = 3.0;

/// The surface point under a screen pixel to turn or zoom about: scene geometry (elements, or
/// the terrain), or the ground plane near the model (nearer than its far side, or within
/// [`PIVOT_REACH`] radii of its middle). Ground plane out toward the horizon is no pivot: it
/// would swing the view about a point kilometers away, and the near clip plane (which follows
/// the pivot distance) would cut off what's in front of you.
pub fn surface_pivot(ctx: &impl InputContext, x: f64, y: f64) -> Option<Vec3> {
    // Anything drawn (an element, or the terrain) is always a fine pivot.
    if let Some(point) = ctx.pick_geometry(x, y) {
        return Some(point);
    }
    let point = ctx.pick(x, y)?;
    let obs = ctx.observation();
    let near = match ctx.scene_bounds() {
        Some(b) => {
            let far_side = b
                .corners()
                .iter()
                .map(|c| (*c - obs.eye).length())
                .fold(0.0, f64::max);
            (point - obs.eye).length() <= far_side
                || (point - b.center()).length() <= b.radius() * PIVOT_REACH
        }
        None => (point - obs.eye).length() <= obs.pivot_distance() * 4.0,
    };
    near.then_some(point)
}

/// The pivot for an orbit drag pressed at (`x`, `y`), or `None` to keep the current one:
///
/// 1. the surface point under the press ([`surface_pivot`]), so the model turns about what you
///    took hold of, which stays put under where you pressed (CAM-004);
/// 2. pressing empty space keeps the pivot, if it is on screen;
/// 3. else the point under the press at the depth of what's shown (never a pivot you can't
///    see, which would sweep the model out of view).
///
/// Changing the pivot never moves the camera (CAM-012), so the view doesn't jump.
pub fn orbit_pivot(ctx: &impl InputContext, x: f64, y: f64) -> Option<Vec3> {
    if let Some(point) = surface_pivot(ctx, x, y) {
        return Some(point);
    }
    let (obs, vp) = (ctx.observation(), ctx.viewport());
    let on_screen = obs
        .project_to_screen(obs.pivot, &vp)
        .is_some_and(|(sx, sy)| (0.0..=vp.width).contains(&sx) && (0.0..=vp.height).contains(&sy));
    if on_screen {
        return None;
    }
    let depth = ctx.scene_bounds().map_or(obs.pivot_distance(), |b| {
        (b.center() - obs.eye).dot(obs.forward)
    });
    Some(obs.screen_point(x, y, depth.max(obs.near * 2.0), &vp))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum DragMode {
    /// Turn the camera in place: it stays put and looks around.
    Look,
    /// Swing the camera around the pivot.
    Orbit,
    Pan,
}

/// The turn (yaw and pitch deltas for [`CameraCommand::Turn`]) that brings the world direction
/// `grab` (unit) under the screen point (`x`, `y`): looking around by dragging the view, so
/// what was grabbed stays under the pointer. Exact for a level-horizon (turntable) camera; the
/// camera model clamps the pitch, past which the grabbed point lags the pointer.
pub fn look_toward(
    obs: &CameraObservation,
    vp: &Viewport,
    grab: Vec3,
    x: f64,
    y: f64,
) -> (f64, f64) {
    use std::f64::consts::{PI, TAU};
    // The screen point as a camera-space direction (right, up, forward) = (a, b, 1).
    let tan_half = (obs.fov_y * 0.5).tan();
    let a = (2.0 * x / vp.width - 1.0) * tan_half * vp.aspect();
    let b = (1.0 - 2.0 * y / vp.height) * tan_half;
    let n = (1.0 + a * a + b * b).sqrt();
    let f = obs.forward;
    let (yaw0, pitch0) = (f.y.atan2(f.x), f.z.clamp(-1.0, 1.0).asin());
    // Pitch from the direction's height: sin(p) + b·cos(p) = n·grab.z, i.e.
    // sin(p + atan b) = s. Of its two solutions, the one that is a pitch (|p| ≤ 90°; looking
    // steeply up or down it's the second), nearest the current one.
    let s = (n * grab.z / (1.0 + b * b).sqrt()).clamp(-1.0, 1.0).asin();
    let beta = b.atan();
    let pitch = [s - beta, PI - s - beta, -PI - s - beta]
        .into_iter()
        .filter(|p| p.abs() <= PI / 2.0)
        .min_by(|p, q| (p - pitch0).abs().total_cmp(&(q - pitch0).abs()))
        .unwrap_or(s - beta);
    // Yaw from its compass bearing: the camera's heading plus the screen point's offset from it.
    let yaw = grab.y.atan2(grab.x) + a.atan2(pitch.cos() - b * pitch.sin());
    ((yaw - yaw0 + PI).rem_euclid(TAU) - PI, pitch - pitch0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Drag {
    mode: DragMode,
    button: PointerButton,
    x: f64,
    y: f64,
    /// Orbit: where it was pressed, until the first motion picks the pivot there (so a click
    /// that doesn't drag leaves the pivot alone).
    pivot_at: Option<(f64, f64)>,
    /// Look: the world direction under the press, which the view keeps under the pointer.
    grab: Vec3,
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
                let mode = if modifiers.alt
                    && b.orbit_with_alt == Some(button)
                    && button != b.orbit_button
                {
                    Some(DragMode::Orbit)
                } else if button == b.orbit_button && !(modifiers.shift && b.pan_with_shift) {
                    // Alt flips between turning in place and orbiting. In a parallel
                    // (axonometric) view turning in place would only slide the drawing, so the
                    // rotate button always orbits there.
                    let parallel = ctx.observation().is_parallel();
                    Some(if parallel || b.rotate_in_place == modifiers.alt {
                        DragMode::Orbit
                    } else {
                        DragMode::Look
                    })
                } else if b.pan_buttons.contains(&button) || button == b.orbit_button {
                    Some(DragMode::Pan)
                } else {
                    None
                };
                let pivot_at =
                    (mode == Some(DragMode::Orbit) && b.orbit_around_cursor).then_some((x, y));
                let grab = ctx.observation().screen_ray(x, y, &ctx.viewport()).dir;
                self.drag = mode.map(|mode| Drag {
                    mode,
                    button,
                    x,
                    y,
                    pivot_at,
                    grab,
                });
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
                let mut out = Vec::with_capacity(2);
                if let Some((px, py)) = drag.pivot_at.take()
                    && let Some(point) = orbit_pivot(ctx, px, py)
                {
                    out.push(Command::Camera {
                        command: CameraCommand::SetPivot { point },
                    });
                }
                let command = match drag.mode {
                    // Absolute from the press (no drift): the grabbed direction stays under
                    // the pointer, like dragging a panorama around.
                    DragMode::Look => {
                        let (yaw, pitch) =
                            look_toward(&ctx.observation(), &ctx.viewport(), drag.grab, x, y);
                        CameraCommand::Turn { yaw, pitch }
                    }
                    // Content follows the cursor: dragging right turns the model right (the
                    // camera moves left), dragging down tilts the model's top toward the viewer.
                    DragMode::Orbit => CameraCommand::Orbit {
                        yaw: -dx * b.orbit_speed,
                        pitch: -dy * b.orbit_speed,
                    },
                    DragMode::Pan => CameraCommand::Pan { dx, dy },
                };
                out.push(Command::Camera { command });
                out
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
                    let point = surface_pivot(ctx, x, y).unwrap_or_else(|| {
                        let depth = (obs.pivot - obs.eye).dot(obs.forward);
                        obs.screen_point(x, y, depth, &ctx.viewport())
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
            InputEvent::DoubleClick { x, y } => surface_pivot(ctx, x, y)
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
