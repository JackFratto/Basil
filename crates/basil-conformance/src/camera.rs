//! Generic camera conformance checks. Each `cam_xxx` function checks one invariant from the
//! [registry](crate::registry) against any [`CameraModel`], using only commands and
//! observations.

use crate::strategies::{
    LOCAL_EXTENT, SURVEY_OFFSET, Setup, bounds, check, command_sequence, invalid_command,
    move_frame, setup, vec3,
};
use crate::{close, close_f, fail, tol};
use basil_core::input::{Modifiers, PointerButton};
use basil_core::{
    CameraCommand, CameraModel, CameraObservation, Command, Engine, InputEvent, MoveFrame, Viewport,
};
use glam::{DMat3, DVec3};
use proptest::prelude::*;
use std::f64::consts::{PI, TAU};

type R = Result<(), TestCaseError>;

/// Tolerance for unit-vector components.
const UNIT_TOL: f64 = 1e-12;

fn apply<M: CameraModel>(
    m: &M,
    s: &M::State,
    c: &CameraCommand,
    vp: &Viewport,
) -> Result<M::State, TestCaseError> {
    m.apply(s, c, vp)
        .map_err(|e| fail(format!("valid command {c:?} rejected: {e}")))
}

fn orientation_unchanged(a: &CameraObservation, b: &CameraObservation) -> R {
    close(b.forward, a.forward, UNIT_TOL, "forward")?;
    close(b.right, a.right, UNIT_TOL, "right")?;
    close(b.up, a.up, UNIT_TOL, "up")
}

// ---------------------------------------------------------------- orbit

pub fn cam_001_case<M: CameraModel>(m: &M, s: &Setup, yaw: f64) -> R {
    let vp = s.viewport;
    let st = s.build(m);
    let o0 = m.observe(&st, &vp);
    let o1 = m.observe(
        &apply(m, &st, &CameraCommand::Orbit { yaw, pitch: 0.0 }, &vp)?,
        &vp,
    );
    let t = tol(s.scale());
    close_f(o1.eye.z, o0.eye.z, t, "eye height after yaw orbit")?;
    let r0 = (o0.eye - o0.pivot).truncate().length();
    let r1 = (o1.eye - o1.pivot).truncate().length();
    close_f(r1, r0, t, "horizontal distance to pivot")
}

pub fn cam_001<M: CameraModel>(m: &M) {
    check((setup(0.0, m.limits()), -TAU..TAU), |(s, yaw)| {
        cam_001_case(m, &s, yaw)
    });
}

fn orbit_pair<M: CameraModel>(
    m: &M,
    s: &Setup,
    yaw: f64,
    pitch: f64,
) -> Result<(CameraObservation, CameraObservation), TestCaseError> {
    let vp = s.viewport;
    let st = s.build(m);
    let o0 = m.observe(&st, &vp);
    let o1 = m.observe(
        &apply(m, &st, &CameraCommand::Orbit { yaw, pitch }, &vp)?,
        &vp,
    );
    Ok((o0, o1))
}

pub fn cam_002_case<M: CameraModel>(m: &M, s: &Setup, yaw: f64, pitch: f64) -> R {
    let (o0, o1) = orbit_pair(m, s, yaw, pitch)?;
    close_f(
        o1.pivot_distance(),
        o0.pivot_distance(),
        tol(s.scale()),
        "pivot distance",
    )
}

pub fn cam_002<M: CameraModel>(m: &M) {
    check((setup(0.0, m.limits()), -TAU..TAU, -PI..PI), |(s, y, p)| {
        cam_002_case(m, &s, y, p)
    });
}

pub fn cam_003_case<M: CameraModel>(m: &M, s: &Setup, yaw: f64, pitch: f64) -> R {
    let (o0, o1) = orbit_pair(m, s, yaw, pitch)?;
    close(o1.pivot, o0.pivot, tol(s.scale()), "pivot")
}

pub fn cam_003<M: CameraModel>(m: &M) {
    check((setup(0.0, m.limits()), -TAU..TAU, -PI..PI), |(s, y, p)| {
        cam_003_case(m, &s, y, p)
    });
}

pub fn cam_004_case<M: CameraModel>(m: &M, s: &Setup, yaw: f64, pitch: f64) -> R {
    let (o0, o1) = orbit_pair(m, s, yaw, pitch)?;
    close(
        o1.to_view(o0.pivot),
        o0.to_view(o0.pivot),
        tol(s.scale()),
        "pivot in camera space",
    )
}

pub fn cam_004<M: CameraModel>(m: &M) {
    check((setup(0.0, m.limits()), -TAU..TAU, -PI..PI), |(s, y, p)| {
        cam_004_case(m, &s, y, p)
    });
}

// ---------------------------------------------------------------- sequences

/// Replay `commands` after `s`, calling `each` with every intermediate observation.
fn walk<M: CameraModel>(
    m: &M,
    s: &Setup,
    commands: &[CameraCommand],
    mut each: impl FnMut(&CameraCommand, &CameraObservation) -> R,
) -> Result<M::State, TestCaseError> {
    let vp = s.viewport;
    let mut st = s.build(m);
    for c in commands {
        st = apply(m, &st, c, &vp)?;
        each(c, &m.observe(&st, &vp))?;
    }
    Ok(st)
}

pub fn cam_005<M: CameraModel>(m: &M) {
    let limits = m.limits();
    check(
        setup(0.0, limits).prop_flat_map(move |s| {
            let seq = command_sequence(s.offset, limits);
            (Just(s), seq)
        }),
        |(s, seq)| {
            walk(m, &s, &seq, |c, o| {
                let ctx = |what: &str| format!("{what} after {c:?}");
                close_f(o.right.z, 0.0, UNIT_TOL, &ctx("right.z (roll)"))?;
                for (v, name) in [(o.forward, "forward"), (o.right, "right"), (o.up, "up")] {
                    close_f(v.length(), 1.0, UNIT_TOL, &ctx(&format!("|{name}|")))?;
                }
                close_f(o.right.dot(o.forward), 0.0, UNIT_TOL, &ctx("right·forward"))?;
                close_f(o.right.dot(o.up), 0.0, UNIT_TOL, &ctx("right·up"))?;
                close_f(o.up.dot(o.forward), 0.0, UNIT_TOL, &ctx("up·forward"))?;
                close(
                    o.right.cross(o.forward),
                    o.up,
                    UNIT_TOL,
                    &ctx("right × forward = up"),
                )
            })
            .map(|_| ())
        },
    );
}

pub fn cam_006<M: CameraModel>(m: &M) {
    let limits = m.limits();
    check(
        setup(0.0, limits)
            .prop_flat_map(move |s| (Just(s.clone()), command_sequence(s.offset, limits))),
        |(s, seq)| {
            walk(m, &s, &seq, |c, o| {
                prop_assert!(
                    o.pitch().abs() <= limits.pitch_limit + UNIT_TOL,
                    "pitch {} exceeds limit {} after {c:?}",
                    o.pitch(),
                    limits.pitch_limit
                );
                prop_assert!(
                    o.up.z > 0.0,
                    "camera flipped (up.z = {}) after {c:?}",
                    o.up.z
                );
                Ok(())
            })
            .map(|_| ())
        },
    );
}

pub fn cam_007<M: CameraModel>(m: &M) {
    let limit = m.limits().pitch_limit;
    check(
        (setup(0.0, m.limits()), -TAU..TAU, -PI..PI),
        |(s, yaw, pitch)| {
            let vp = s.viewport;
            let st = s.build(m);
            let o0 = m.observe(&st, &vp);
            let t = tol(s.scale());
            // Full turn is the identity.
            let full = m.observe(
                &apply(
                    m,
                    &st,
                    &CameraCommand::Orbit {
                        yaw: TAU,
                        pitch: 0.0,
                    },
                    &vp,
                )?,
                &vp,
            );
            close(full.eye, o0.eye, t, "eye after 2π yaw")?;
            close(full.forward, o0.forward, UNIT_TOL, "forward after 2π yaw")?;
            // Reversibility (only meaningful if the pitch limit is not hit).
            prop_assume!((o0.pitch() + pitch).abs() < limit - 1e-6);
            let there = apply(m, &st, &CameraCommand::Orbit { yaw, pitch }, &vp)?;
            let back = m.observe(
                &apply(
                    m,
                    &there,
                    &CameraCommand::Orbit {
                        yaw: -yaw,
                        pitch: -pitch,
                    },
                    &vp,
                )?,
                &vp,
            );
            close(back.eye, o0.eye, t, "eye after orbit + inverse")?;
            close(back.pivot, o0.pivot, t, "pivot after orbit + inverse")?;
            orientation_unchanged(&o0, &back)
        },
    );
}

// ---------------------------------------------------------------- pan

pub fn cam_008_case<M: CameraModel>(m: &M, s: &Setup, dx: f64, dy: f64) -> R {
    let vp = s.viewport;
    let st = s.build(m);
    let o0 = m.observe(&st, &vp);
    let o1 = m.observe(&apply(m, &st, &CameraCommand::Pan { dx, dy }, &vp)?, &vp);
    let d_eye = o1.eye - o0.eye;
    let d_pivot = o1.pivot - o0.pivot;
    let t = tol(s.scale() + d_eye.length());
    close(d_eye, d_pivot, t, "eye and pivot moved by the same vector")?;
    close_f(
        d_eye.dot(o0.forward),
        0.0,
        t,
        "pan component along view direction",
    )?;
    orientation_unchanged(&o0, &o1)
}

pub fn cam_008<M: CameraModel>(m: &M) {
    check(
        (setup(0.0, m.limits()), -2000.0..2000.0, -2000.0..2000.0),
        |(s, dx, dy)| cam_008_case(m, &s, dx, dy),
    );
}

pub fn cam_009<M: CameraModel>(m: &M) {
    let min = m.limits().min_distance;
    check(
        (
            setup(0.0, m.limits()),
            -2000.0..2000.0,
            -2000.0..2000.0,
            -0.4..0.4,
            -0.4..0.4,
        ),
        |(s, dx, dy, a, b)| {
            let vp = s.viewport;
            let st = s.build(m);
            let o0 = m.observe(&st, &vp);
            let depth = (o0.pivot - o0.eye).dot(o0.forward);
            prop_assume!(depth > 2.0 * min);
            let p = o0.eye + o0.forward * depth + o0.right * (a * depth) + o0.up * (b * depth);
            let o1 = m.observe(&apply(m, &st, &CameraCommand::Pan { dx, dy }, &vp)?, &vp);
            let s0 = o0
                .project_to_screen(p, &vp)
                .ok_or_else(|| fail("point behind camera"))?;
            let s1 = o1
                .project_to_screen(p, &vp)
                .ok_or_else(|| fail("point behind camera after pan"))?;
            close_f(s1.0 - s0.0, dx, 1e-6, "screen x moved by dx")?;
            close_f(s1.1 - s0.1, dy, 1e-6, "screen y moved by dy")
        },
    );
}

// ---------------------------------------------------------------- dolly

pub fn cam_010_case<M: CameraModel>(m: &M, s: &Setup, factor: f64) -> R {
    let lim = m.limits();
    let vp = s.viewport;
    let st = s.build(m);
    let o0 = m.observe(&st, &vp);
    let o1 = m.observe(&apply(m, &st, &CameraCommand::Dolly { factor }, &vp)?, &vp);
    let (d0, d1) = (o0.pivot_distance(), o1.pivot_distance());
    prop_assume!(d0 > 1e-6);
    let t = tol(s.scale() + d0 * factor);
    close(o1.pivot, o0.pivot, t, "pivot")?;
    orientation_unchanged(&o0, &o1)?;
    let dir0 = (o0.eye - o0.pivot) / d0;
    let dir1 = (o1.eye - o1.pivot) / d1;
    close(
        dir1,
        dir0,
        (t / d0.min(d1)).max(UNIT_TOL),
        "direction from pivot (never crosses it)",
    )?;
    prop_assert!(
        d1 >= d0.min(lim.min_distance) - t,
        "dolly went below min distance: {d1}"
    );
    prop_assert!(
        d1 <= d0.max(lim.max_distance) + t,
        "dolly went beyond max distance: {d1}"
    );
    let target = d0 * factor;
    if (lim.min_distance..=lim.max_distance).contains(&target) {
        close_f(d1, target, t, "distance scaled by factor")?;
    }
    let k = d1 / d0;
    close(
        o1.to_view(o0.pivot),
        o0.to_view(o0.pivot) * k,
        t * (1.0 + k),
        "pivot camera-space position scales (screen position fixed)",
    )
}

/// Dolly factors biased toward the extremes, so the min/max distance clamps are exercised.
pub fn dolly_factor() -> impl Strategy<Value = f64> + Clone {
    prop_oneof![
        3 => 0.01..100.0,
        1 => 1e-9..0.01,
        1 => 100.0..1e9,
    ]
}

pub fn cam_010<M: CameraModel>(m: &M) {
    check((setup(0.0, m.limits()), dolly_factor()), |(s, f)| {
        cam_010_case(m, &s, f)
    });
}

// ---------------------------------------------------------------- translate

pub fn cam_011_case<M: CameraModel>(m: &M, s: &Setup, delta: DVec3, frame: MoveFrame) -> R {
    let vp = s.viewport;
    let st = s.build(m);
    let o0 = m.observe(&st, &vp);
    let o1 = m.observe(
        &apply(m, &st, &CameraCommand::Translate { delta, frame }, &vp)?,
        &vp,
    );
    let t = tol(s.scale() + delta.length());
    let d_eye = o1.eye - o0.eye;
    close(
        d_eye,
        o1.pivot - o0.pivot,
        t,
        "eye and pivot moved together",
    )?;
    let heading = DVec3::new(o0.forward.x, o0.forward.y, 0.0).normalize();
    let expected = match frame {
        MoveFrame::World => delta,
        MoveFrame::Camera => o0.right * delta.x + o0.forward * delta.y + o0.up * delta.z,
        MoveFrame::Horizontal => o0.right * delta.x + heading * delta.y + DVec3::Z * delta.z,
    };
    close(d_eye, expected, t, "translation in frame")?;
    orientation_unchanged(&o0, &o1)?;
    // Walking (Horizontal, z = 0) never changes height.
    let walk = DVec3::new(delta.x, delta.y, 0.0);
    let o2 = m.observe(
        &apply(
            m,
            &st,
            &CameraCommand::Translate {
                delta: walk,
                frame: MoveFrame::Horizontal,
            },
            &vp,
        )?,
        &vp,
    );
    close_f(o2.eye.z, o0.eye.z, t, "height after horizontal walk")
}

pub fn cam_011<M: CameraModel>(m: &M) {
    check(
        (setup(0.0, m.limits()), vec3(100.0), move_frame()),
        |(s, d, f)| cam_011_case(m, &s, d, f),
    );
}

// ---------------------------------------------------------------- pivot & frame

pub fn cam_012_case<M: CameraModel>(m: &M, s: &Setup, point: DVec3) -> R {
    let vp = s.viewport;
    let st = s.build(m);
    let o0 = m.observe(&st, &vp);
    let o1 = m.observe(
        &apply(m, &st, &CameraCommand::SetPivot { point }, &vp)?,
        &vp,
    );
    let t = tol(s.scale().max(point.abs().max_element()));
    close(o1.eye, o0.eye, t, "eye")?;
    orientation_unchanged(&o0, &o1)?;
    close(o1.pivot, point, t, "pivot set")
}

pub fn cam_012<M: CameraModel>(m: &M) {
    check(
        setup(0.0, m.limits()).prop_flat_map(|s| {
            let o = s.offset;
            (Just(s), vec3(LOCAL_EXTENT).prop_map(move |p| o + p))
        }),
        |(s, p)| cam_012_case(m, &s, p),
    );
}

pub fn cam_013<M: CameraModel>(m: &M) {
    check(
        setup(0.0, m.limits()).prop_flat_map(|s| (Just(s.clone()), bounds(s.offset))),
        |(s, b)| {
            let vp = s.viewport;
            let st = s.build(m);
            let o = m.observe(
                &apply(m, &st, &CameraCommand::Frame { bounds: b }, &vp)?,
                &vp,
            );
            let eps = 1e-9;
            close(
                o.pivot,
                b.center(),
                tol(s.scale()),
                "pivot at bounds center",
            )?;
            for c in b.corners() {
                let ndc = o
                    .project(c)
                    .ok_or_else(|| fail(format!("corner {c:?} behind camera")))?;
                prop_assert!(
                    ndc.x.abs() <= 1.0 + eps && ndc.y.abs() <= 1.0 + eps,
                    "corner {c:?} off screen: ndc {ndc:?}"
                );
                prop_assert!(
                    (-eps..=1.0 + eps).contains(&ndc.z),
                    "corner {c:?} clipped: depth {}",
                    ndc.z
                );
            }
            Ok(())
        },
    );
}

// ---------------------------------------------------------------- robustness

fn finite_obs(o: &CameraObservation) -> bool {
    let v = [o.eye, o.pivot, o.forward, o.right, o.up];
    v.iter().all(|v| v.is_finite())
        && [o.fov_y, o.near, o.far].iter().all(|x| x.is_finite())
        && o.view.is_finite()
        && o.proj.is_finite()
}

pub fn cam_014<M: CameraModel + Clone>(m: &M) {
    let limits = m.limits();
    check((setup(0.0, limits), invalid_command(limits)), |(s, bad)| {
        let mut engine = Engine::with_model(m.clone());
        setup_engine(&mut engine, &s)?;
        let before = engine.observe();
        let r = engine.dispatch(&Command::Camera { command: bad });
        prop_assert!(r.is_err(), "invalid command accepted: {bad:?}");
        prop_assert_eq!(
            engine.observe(),
            before,
            "state changed by rejected command"
        );
        // Commands that need a viewport reject a degenerate one.
        let st = s.build(m);
        for vp in [Viewport::new(0.0, 100.0), Viewport::new(100.0, f64::NAN)] {
            let pan = CameraCommand::Pan { dx: 1.0, dy: 1.0 };
            prop_assert!(
                m.apply(&st, &pan, &vp).is_err(),
                "pan accepted with viewport {vp:?}"
            );
        }
        Ok(())
    });
    check(
        setup(0.0, limits)
            .prop_flat_map(move |s| (Just(s.clone()), command_sequence(s.offset, limits))),
        |(s, seq)| {
            walk(m, &s, &seq, |c, o| {
                prop_assert!(finite_obs(o), "non-finite observation after {c:?}: {o:?}");
                Ok(())
            })
            .map(|_| ())
        },
    );
}

pub fn cam_015<M: CameraModel>(m: &M) {
    let limits = m.limits();
    check(
        setup(0.0, limits)
            .prop_flat_map(move |s| (Just(s.clone()), command_sequence(s.offset, limits))),
        |(s, seq)| {
            let a = walk(m, &s, &seq, |_, _| Ok(()))?;
            let b = walk(m, &s, &seq, |_, _| Ok(()))?;
            let (oa, ob) = (m.observe(&a, &s.viewport), m.observe(&b, &s.viewport));
            prop_assert!(oa == ob, "replay diverged:\n{oa:?}\n{ob:?}");
            Ok(())
        },
    );
}

pub fn setup_engine<M: CameraModel>(engine: &mut Engine<M>, s: &Setup) -> R {
    let vp = s.viewport;
    engine
        .dispatch(&Command::SetViewport {
            width: vp.width,
            height: vp.height,
        })
        .map_err(|e| fail(e.to_string()))?;
    for command in s.commands() {
        engine
            .dispatch(&Command::Camera { command })
            .map_err(|e| fail(e.to_string()))?;
    }
    Ok(())
}

pub fn cam_016<M: CameraModel + Clone>(m: &M) {
    let keys = proptest::sample::subsequence(
        vec![
            "KeyW",
            "KeyA",
            "KeyS",
            "KeyD",
            "KeyR",
            "KeyF",
            "KeyQ",
            "KeyE",
            "ShiftLeft",
        ],
        1..4,
    );
    check(
        (setup(0.0, m.limits()), keys, 0.001..0.5, 2usize..30),
        |(s, keys, dt, n)| {
            let mut one = Engine::with_model(m.clone());
            let mut many = Engine::with_model(m.clone());
            for e in [&mut one, &mut many] {
                setup_engine(e, &s)?;
                for k in &keys {
                    e.handle_input(&InputEvent::KeyDown {
                        code: (*k).into(),
                        modifiers: Modifiers::default(),
                    })
                    .map_err(|e| fail(e.to_string()))?;
                }
            }
            one.handle_input(&InputEvent::Tick { dt })
                .map_err(|e| fail(e.to_string()))?;
            for _ in 0..n {
                many.handle_input(&InputEvent::Tick { dt: dt / n as f64 })
                    .map_err(|e| fail(e.to_string()))?;
            }
            let (a, b) = (one.observe(), many.observe());
            let t = tol(s.scale() + (a.eye - s.offset).length()) * n as f64;
            close(a.eye, b.eye, t, "eye: 1 tick of dt vs N ticks of dt/N")?;
            close(
                a.pivot,
                b.pivot,
                t,
                "pivot: 1 tick of dt vs N ticks of dt/N",
            )
        },
    );
}

pub fn cam_017<M: CameraModel>(m: &M) {
    let limits = m.limits();
    check(
        setup(SURVEY_OFFSET, limits).prop_flat_map(move |s| {
            let o = s.offset;
            (
                Just(s),
                (-TAU..TAU, -PI..PI),
                (-2000.0..2000.0, -2000.0..2000.0),
                dolly_factor(),
                (vec3(100.0), move_frame()),
                vec3(LOCAL_EXTENT).prop_map(move |p| o + p),
            )
        }),
        |(s, (yaw, pitch), (dx, dy), factor, (delta, frame), point)| {
            cam_001_case(m, &s, yaw)?;
            cam_002_case(m, &s, yaw, pitch)?;
            cam_003_case(m, &s, yaw, pitch)?;
            cam_004_case(m, &s, yaw, pitch)?;
            cam_008_case(m, &s, dx, dy)?;
            cam_010_case(m, &s, factor)?;
            cam_011_case(m, &s, delta, frame)?;
            cam_012_case(m, &s, point)?;
            cam_019_case(m, &s, yaw, pitch)?;
            cam_019_case(m, &s, yaw, 0.0)
        },
    );
}

pub fn cam_018<M: CameraModel>(m: &M) {
    let limits = m.limits();
    check(
        setup(0.0, limits)
            .prop_flat_map(move |s| (Just(s.clone()), command_sequence(s.offset, limits))),
        |(s, seq)| {
            let st = walk(m, &s, &seq, |_, _| Ok(()))?;
            let json = serde_json::to_string(&st).map_err(|e| fail(e.to_string()))?;
            let back: M::State = serde_json::from_str(&json).map_err(|e| fail(e.to_string()))?;
            prop_assert!(back == st, "state changed through JSON: {json}");
            for c in &seq {
                let wire = Command::Camera { command: *c };
                let json = serde_json::to_string(&wire).map_err(|e| fail(e.to_string()))?;
                let back: Command = serde_json::from_str(&json).map_err(|e| fail(e.to_string()))?;
                prop_assert!(back == wire, "command changed through JSON: {json}");
            }
            Ok(())
        },
    );
}

// ---------------------------------------------------------------- turn

pub fn cam_019_case<M: CameraModel>(m: &M, s: &Setup, yaw: f64, pitch: f64) -> R {
    let vp = s.viewport;
    let st = s.build(m);
    let o0 = m.observe(&st, &vp);
    let o1 = m.observe(
        &apply(m, &st, &CameraCommand::Turn { yaw, pitch }, &vp)?,
        &vp,
    );
    let t = tol(s.scale());
    close(o1.eye, o0.eye, t, "eye moved during turn")?;
    close(
        o1.to_view(o1.pivot),
        o0.to_view(o0.pivot),
        t,
        "pivot camera-space position",
    )?;
    close_f(
        o1.pivot_distance(),
        o0.pivot_distance(),
        t,
        "pivot distance",
    )?;
    if pitch == 0.0 {
        close_f(
            o1.pivot.z,
            o0.pivot.z,
            t,
            "pivot height after yaw-only turn",
        )?;
    }
    Ok(())
}

pub fn cam_019<M: CameraModel>(m: &M) {
    let limit = m.limits().pitch_limit;
    check(
        (setup(0.0, m.limits()), -TAU..TAU, -PI..PI),
        |(s, yaw, pitch)| {
            cam_019_case(m, &s, yaw, pitch)?;
            cam_019_case(m, &s, yaw, 0.0)?;
            let vp = s.viewport;
            let st = s.build(m);
            let o0 = m.observe(&st, &vp);
            prop_assume!((o0.pitch() + pitch).abs() < limit - 1e-6);
            let there = apply(m, &st, &CameraCommand::Turn { yaw, pitch }, &vp)?;
            let back = m.observe(
                &apply(
                    m,
                    &there,
                    &CameraCommand::Turn {
                        yaw: -yaw,
                        pitch: -pitch,
                    },
                    &vp,
                )?,
                &vp,
            );
            let t = tol(s.scale());
            close(back.eye, o0.eye, t, "eye after turn + inverse")?;
            close(back.pivot, o0.pivot, t, "pivot after turn + inverse")?;
            orientation_unchanged(&o0, &back)
        },
    );
}

pub fn prj_001<M: CameraModel>(m: &M) {
    check(
        (setup(0.0, m.limits()), -0.99..0.99, -0.99..0.99, 0.0..1.0),
        |(s, x, y, z_frac)| {
            let vp = s.viewport;
            let o = m.observe(&s.build(m), &vp);
            let r = DMat3::from_mat4(o.view);
            prop_assert!(
                (r * r.transpose()).abs_diff_eq(DMat3::IDENTITY, 1e-12),
                "view rotation not orthonormal"
            );
            close_f(r.determinant(), 1.0, 1e-12, "view determinant")?;
            close(
                o.view.transform_vector3(o.forward),
                DVec3::NEG_Z,
                UNIT_TOL,
                "forward maps to -Z",
            )?;
            close(
                o.view.transform_point3(o.eye),
                DVec3::ZERO,
                tol(s.scale()),
                "eye maps to origin",
            )?;
            // A point inside the view volume: the frustum in perspective (spread evenly in
            // log depth), the box between the clip planes in a parallel view.
            let p = match o.projection {
                basil_core::camera::Projection::Perspective => {
                    let depth = o.near * (o.far / o.near).powf(z_frac);
                    let tan = (o.fov_y * 0.5).tan();
                    o.eye
                        + o.forward * depth
                        + o.right * (x * depth * tan * vp.aspect())
                        + o.up * (y * depth * tan)
                }
                basil_core::camera::Projection::Parallel { height } => {
                    let depth = o.near + (o.far - o.near) * z_frac;
                    o.eye
                        + o.forward * depth
                        + o.right * (x * height * 0.5 * vp.aspect())
                        + o.up * (y * height * 0.5)
                }
            };
            let ndc = o
                .project(p)
                .ok_or_else(|| fail("point in frustum projected behind camera"))?;
            prop_assert!(
                (-1e-9..=1.0 + 1e-9).contains(&ndc.z),
                "depth {} outside [0, 1]",
                ndc.z
            );
            Ok(())
        },
    );
}

// ---------------------------------------------------------------- input helpers used by engine suite

pub(crate) fn any_button() -> impl Strategy<Value = PointerButton> {
    prop_oneof![
        Just(PointerButton::Primary),
        Just(PointerButton::Middle),
        Just(PointerButton::Secondary)
    ]
}
