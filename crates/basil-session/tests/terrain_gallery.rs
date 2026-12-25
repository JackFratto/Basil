//! Renders ground shaped with the terrain tools, in every ground style, into `target/gallery/`
//! for review: what a person sees of pads, cuts and strokes. Skips without a GPU.

#![cfg(not(target_arch = "wasm32"))]
#![expect(clippy::unwrap_used, reason = "test helpers: a panic is a failed test")]

use basil_core::{CameraCommand, Command, InputEvent, Modifiers, PointerButton, Terrain};
use basil_render::{GroundStyle, Renderer, WgpuRenderer};
use basil_session::{Action, BrushKind, PadSides, Session};
use glam::DVec3;
use std::path::Path;

const W: u32 = 1280;
const H: u32 = 800;

fn save(name: &str, img: &[u8]) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/gallery");
    std::fs::create_dir_all(&dir).unwrap();
    let file = std::fs::File::create(dir.join(format!("{name}.png"))).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), W, H);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(img).unwrap();
}

fn ground(s: &Session, x: f64, y: f64) -> DVec3 {
    let z = s.engine().scene().terrain().unwrap().ground_at(x, y);
    DVec3::new(x, y, z.unwrap())
}

fn screen(s: &Session, p: DVec3) -> (f64, f64) {
    let e = s.engine();
    e.observe().project_to_screen(p, &e.viewport()).unwrap()
}

/// Alt: no snapping; Shift: a sharp corner.
fn move_to(s: &mut Session, p: DVec3, sharp: bool) {
    let (x, y) = screen(s, p);
    let modifiers = Modifiers {
        alt: sharp,
        shift: sharp,
        ..Modifiers::default()
    };
    s.input(&InputEvent::PointerMove { x, y, modifiers })
        .unwrap();
}

fn press(s: &mut Session, p: DVec3, sharp: bool) {
    move_to(s, p, sharp);
    let (x, y) = screen(s, p);
    let modifiers = Modifiers {
        alt: sharp,
        shift: sharp,
        ..Modifiers::default()
    };
    s.input(&InputEvent::PointerDown {
        x,
        y,
        button: PointerButton::Primary,
        modifiers,
    })
    .unwrap();
}

fn release(s: &mut Session) {
    s.input(&InputEvent::PointerUp {
        button: PointerButton::Primary,
    })
    .unwrap();
}

/// A pad through `points` (sharp corners or a curve), `up` from the ground at the first.
fn pad(s: &mut Session, points: &[[f64; 2]], sharp: bool, up: f64, sides: PadSides, color: &str) {
    s.perform(&Action::PadSides { sides }).unwrap();
    s.perform(&Action::DrawTerrain {
        color: Some(color.into()),
    })
    .unwrap();
    let z = ground(s, points[0][0], points[0][1]).z;
    for [x, y] in points {
        press(s, DVec3::new(*x, *y, z), sharp);
        release(s);
    }
    s.perform(&Action::CloseOutline).unwrap();
    let top = DVec3::new(points[0][0], points[0][1], z + up);
    press(s, top, false);
    release(s);
    s.perform(&Action::ClearSelection).unwrap();
}

fn stroke(s: &mut Session, brush: BrushKind, path: &[[f64; 2]]) {
    s.perform(&Action::Brush { brush }).unwrap();
    for (k, [x, y]) in path.iter().enumerate() {
        let p = ground(s, *x, *y);
        if k == 0 {
            press(s, p, false);
        } else {
            move_to(s, p, false);
        }
    }
    release(s);
    s.perform(&Action::ClearSelection).unwrap();
}

fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64) -> Vec<[f64; 2]> {
    (0..10)
        .map(|k| {
            let a = f64::from(k) * std::f64::consts::TAU / 10.0;
            [cx + rx * a.cos(), cy + ry * a.sin()]
        })
        .collect()
}

#[test]
fn terrain_gallery() {
    let Ok(mut r) = pollster::block_on(WgpuRenderer::offscreen(W, H)) else {
        eprintln!("SKIPPED: no GPU adapter");
        return;
    };
    for (name, style) in [
        ("smooth", GroundStyle::Smooth),
        ("card", GroundStyle::Card { step: 500 }),
    ] {
        let mut s = Session::new();
        for c in [
            Command::SetViewport {
                width: W as f64,
                height: H as f64,
            },
            Command::SetTerrain {
                // Level in the middle, rising to the north and east.
                terrain: Some(Terrain::from_fn([-50.0, -50.0], 1.0, 101, 101, |x, y| {
                    let rise = |v: f64| 0.09 * (v - 6.0).max(0.0).powi(2) / (v.abs() + 12.0);
                    rise(x) * 1.4 + rise(y) * 2.0 + 0.4 * (x / 9.0).sin() * (rise(y)).min(1.0)
                })),
            },
            Command::Camera {
                command: CameraCommand::LookAt {
                    eye: DVec3::new(9.0, -34.0, 26.0),
                    target: DVec3::new(1.0, -2.0, 0.0),
                },
            },
        ] {
            s.dispatch(&c).unwrap();
        }
        s.perform(&Action::SetGroundStyle { style }).unwrap();
        // A lawn raised with graded sides, a terrace and a basin with vertical ones.
        let lawn = ellipse(-9.0, 3.0, 6.0, 4.5);
        pad(&mut s, &lawn, false, 1.5, PadSides::OneToTwo, "grass");
        let terrace = [[3.0, -4.0], [12.0, -1.5], [10.0, 5.0], [1.5, 2.5]];
        pad(&mut s, &terrace, true, 1.0, PadSides::Vertical, "paving");
        let basin = ellipse(-6.0, -9.0, 5.0, 3.0);
        pad(&mut s, &basin, false, -1.0, PadSides::Vertical, "water");
        // A ridge, from three passes with Raise, and a path painted across.
        let ridge = [[4.0, -11.0], [8.0, -10.0], [12.0, -11.5], [15.0, -10.0]];
        for _ in 0..3 {
            stroke(&mut s, BrushKind::Raise, &ridge);
        }
        s.perform(&Action::TerrainColor {
            color: "sand".into(),
        })
        .unwrap();
        let path = [
            [-1.0, -14.0],
            [0.0, -8.0],
            [-0.5, -2.0],
            [-1.5, 6.0],
            [2.0, 14.0],
        ];
        stroke(&mut s, BrushKind::Paint, &path);
        r.render(&s.frame()).unwrap();
        save(&format!("terrain-{name}"), &r.read_pixels().unwrap());
        // The same from close by, and from uphill, where the faces of the steps are out of sight.
        for (view, eye, target) in [
            (
                "close",
                DVec3::new(-1.0, -12.0, 5.0),
                DVec3::new(3.0, -2.0, 0.0),
            ),
            (
                "uphill",
                DVec3::new(12.0, 34.0, 22.0),
                DVec3::new(0.0, 2.0, 0.0),
            ),
        ] {
            let look = CameraCommand::LookAt { eye, target };
            s.dispatch(&Command::Camera { command: look }).unwrap();
            r.render(&s.frame()).unwrap();
            save(&format!("terrain-{name}-{view}"), &r.read_pixels().unwrap());
        }
        assert!(s.engine().scene().terrain().unwrap().voxels.is_some());
    }
}
