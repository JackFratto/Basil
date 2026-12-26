//! REN invariants: render-level contract for any `Renderer` backend, run headless against the
//! wgpu backend (Metal/Vulkan/DX12 natively; Mesa lavapipe in CI).
//!
//! Without a GPU adapter the tests skip with a message. Set `BASIL_REQUIRE_GPU=1` (as CI
//! does) to turn a missing adapter into a failure. Images are written to `tests/output/`
//! for inspection.

#![cfg(not(target_arch = "wasm32"))]
#![expect(
    clippy::panic,
    clippy::print_stderr,
    clippy::unwrap_used,
    reason = "test helpers: a panic is a failed test"
)]

use basil_core::sketch::{FlatTri, Mark, MarkShape};
use basil_core::{CameraCommand, Command, Engine, Entity, EntityId, Lifespan, Terrain, Timestamp};
use basil_render::{
    AnnotationLine, ColorBy, FrameData, FrameOptions, GroundStyle, OverlayBox, Palette,
    PixelLayout, Renderer, TerrainMesh, Theme, ViewMode, WgpuRenderer, hull_outline,
};
use glam::DVec3;
use std::cell::Cell;
use std::ops::{Deref, DerefMut};
use std::sync::{Mutex, MutexGuard};

#[path = "render_invariants/meshes.rs"]
mod meshes;

const W: u32 = 320;
const H: u32 = 200;
/// The invariants are checked on drawing paper, the theme with grain (the others are flat).
const PAPER: Palette = Theme::Paper.palette();
const BG: [f32; 3] = PAPER.paper;

/// One test on the GPU at a time. Cargo runs tests on parallel threads, each with its own
/// device, and the Vulkan loader in Ubuntu 26.04 (1.4.341, as on CI's runner) segfaults in
/// `vkSetDebugUtilsObjectNameEXT` when several threads create and use devices at once (1.3.275
/// doesn't). The tests take a few seconds in a row; the app only ever has one renderer.
static GPU: Mutex<()> = Mutex::new(());

/// A renderer that holds [`GPU`] for as long as it lives.
struct Gpu {
    // Fields drop in order: the device goes before the lock is released.
    renderer: WgpuRenderer,
    _lock: MutexGuard<'static, ()>,
}

impl Deref for Gpu {
    type Target = WgpuRenderer;
    fn deref(&self) -> &WgpuRenderer {
        &self.renderer
    }
}

impl DerefMut for Gpu {
    fn deref_mut(&mut self) -> &mut WgpuRenderer {
        &mut self.renderer
    }
}

fn renderer(w: u32, h: u32) -> Option<Gpu> {
    // A failed test poisons the lock; the GPU is still fine for the next one.
    let lock = GPU.lock().unwrap_or_else(|e| e.into_inner());
    match pollster::block_on(WgpuRenderer::offscreen(w, h)) {
        Ok(renderer) => Some(Gpu {
            renderer,
            _lock: lock,
        }),
        Err(e) if std::env::var_os("BASIL_REQUIRE_GPU").is_none() => {
            eprintln!(
                "SKIPPED: no GPU adapter available ({e}). Set BASIL_REQUIRE_GPU=1 to fail instead."
            );
            None
        }
        Err(e) => panic!("GPU required but unavailable: {e}"),
    }
}

fn entity(id: u32, origin: DVec3, size: DVec3, color: [f32; 3], lifespan: Lifespan) -> Entity {
    Entity {
        lifespan,
        ..Entity::boxed(id, format!("e{id}"), origin, size, color)
    }
}

/// A small reference scene, shifted by `offset`.
fn scene(offset: DVec3) -> Vec<Entity> {
    vec![
        entity(
            1,
            offset + DVec3::new(0.0, 0.0, 2.0),
            DVec3::new(4.0, 4.0, 4.0),
            [0.85, 0.25, 0.2],
            Lifespan::ALWAYS,
        ),
        entity(
            2,
            offset + DVec3::new(8.0, 3.0, 1.5),
            DVec3::new(3.0, 6.0, 3.0),
            [0.25, 0.55, 0.85],
            Lifespan::ALWAYS,
        ),
        entity(
            3,
            offset + DVec3::new(-6.0, 6.0, 4.0),
            DVec3::new(2.0, 2.0, 8.0),
            [0.9, 0.75, 0.3],
            Lifespan::ALWAYS,
        ),
    ]
}

thread_local! {
    /// Set by [`render_invariants_hold_in_a_parallel_view`]: every engine this thread's tests
    /// build (see [`new_engine`]) shows a parallel (axonometric) view, and images are saved
    /// with a `_parallel` suffix.
    static PARALLEL: Cell<bool> = const { Cell::new(false) };
}

/// An empty engine, in a parallel view when [`PARALLEL`] is set. Later `LookAt`s keep the
/// projection.
fn new_engine() -> Engine {
    let mut e = Engine::new();
    if PARALLEL.get() {
        e.dispatch(&Command::Camera {
            command: CameraCommand::SetProjection { parallel: true },
        })
        .unwrap();
    }
    e
}

fn engine(offset: DVec3, entities: Vec<Entity>) -> Engine {
    let mut e = new_engine();
    let cmds = [
        Command::SetViewport {
            width: W as f64,
            height: H as f64,
        },
        Command::Camera {
            command: CameraCommand::LookAt {
                eye: offset + DVec3::new(18.0, -24.0, 14.0),
                target: offset + DVec3::new(0.0, 0.0, 2.0),
            },
        },
        Command::UpsertEntities { entities },
    ];
    for c in &cmds {
        e.dispatch(c).unwrap();
    }
    e
}

fn draw(r: &mut WgpuRenderer, engine: &Engine, grid: bool) -> Vec<u8> {
    draw_mode(r, engine, ViewMode::Inspect, grid)
}

fn draw_mode(r: &mut WgpuRenderer, engine: &Engine, mode: ViewMode, grid: bool) -> Vec<u8> {
    let opts = FrameOptions {
        mode,
        show_grid: grid,
        palette: PAPER,
        ..FrameOptions::default()
    };
    draw_with(r, engine, &opts)
}

fn draw_with(r: &mut WgpuRenderer, engine: &Engine, opts: &FrameOptions) -> Vec<u8> {
    r.render(&FrameData::from_engine(engine, opts)).unwrap();
    r.read_pixels().unwrap()
}

fn luminance(p: [u8; 3]) -> f32 {
    0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32
}

fn pixel(img: &[u8], w: u32, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * w + x) * 4) as usize;
    [img[i], img[i + 1], img[i + 2]]
}

fn bg8() -> [u8; 3] {
    BG.map(|c| (c * 255.0).round() as u8)
}

fn diff(a: [u8; 3], b: [u8; 3]) -> u8 {
    (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap()
}

fn save(name: &str, img: &[u8], w: u32, h: u32) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/output");
    std::fs::create_dir_all(&dir).unwrap();
    let suffix = if PARALLEL.get() { "_parallel" } else { "" };
    let file = std::fs::File::create(dir.join(format!("{name}{suffix}.png"))).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(img).unwrap();
}

fn rgb8(c: [f32; 3]) -> [u8; 3] {
    c.map(|v| (v * 255.0).round() as u8)
}

/// Every theme's sheet: drawing paper within its grain, the flat themes exactly.
#[test]
fn ren_001_empty_frame_is_blank_paper() {
    let Some(mut r) = renderer(W, H) else { return };
    for theme in Theme::ALL {
        let palette = theme.palette();
        let paper = rgb8(palette.paper);
        let tolerance = if palette.grain > 0.0 { 12 } else { 0 };
        for mode in ViewMode::ALL {
            let opts = FrameOptions {
                mode,
                palette,
                ..FrameOptions::default()
            };
            let img = draw_with(&mut r, &engine(DVec3::ZERO, vec![]), &opts);
            save(&format!("ren_001_{}_{mode:?}", theme.id()), &img, W, H);
            let mut sum = [0u64; 3];
            for y in 0..H {
                for x in 0..W {
                    let p = pixel(&img, W, x, y);
                    assert!(
                        diff(p, paper) <= tolerance,
                        "{theme:?} {mode:?}: pixel ({x},{y}) = {p:?} is not paper {paper:?}"
                    );
                    for i in 0..3 {
                        sum[i] += p[i] as u64;
                    }
                }
            }
            let mean = sum.map(|v| (v / (W * H) as u64) as u8);
            assert!(
                diff(mean, paper) <= 2,
                "{theme:?} {mode:?}: the grain averages to {mean:?}, not the paper color {paper:?}"
            );
        }
    }
}

/// Each theme draws the reference scene on its own sheet, in ink that reads on it, with faces
/// that keep their colors (on a dark sheet too).
#[test]
fn themes_draw_on_their_own_sheet() {
    let Some(mut r) = renderer(W, H) else { return };
    let e = engine(DVec3::ZERO, scene(DVec3::ZERO));
    for theme in Theme::ALL {
        let palette = theme.palette();
        let paper = rgb8(palette.paper);
        for mode in ViewMode::ALL {
            let opts = FrameOptions {
                mode,
                palette,
                ..FrameOptions::default()
            };
            let img = draw_with(&mut r, &e, &opts);
            save(&format!("theme_{}_{mode:?}", theme.id()), &img, W, H);
            if palette.grain == 0.0 && mode != ViewMode::Render {
                // Away from the model (render mode has a ground with shadows): the sheet itself.
                assert_eq!(
                    pixel(&img, W, 2, 2),
                    paper,
                    "{theme:?} {mode:?}: the corner"
                );
            }
            // Ink: pixels far from the paper toward the ink's side.
            let (lp, li) = (luminance(paper), luminance(rgb8(palette.ink)));
            let inked = (0..H)
                .flat_map(|y| (0..W).map(move |x| (x, y)))
                .filter(|&(x, y)| {
                    let l = luminance(pixel(&img, W, x, y));
                    (l - lp).abs() > 60.0 && (l - lp).signum() == (li - lp).signum()
                })
                .count();
            assert!(inked > 200, "{theme:?} {mode:?}: only {inked} inked pixels");
        }
        // Inspect mode: the red box at the center is still red, and clearly off the sheet.
        let opts = FrameOptions {
            palette,
            ..FrameOptions::default()
        };
        let img = draw_with(&mut r, &e, &opts);
        let c = pixel(&img, W, W / 2, H / 2);
        assert!(
            diff(c, paper) > 40,
            "{theme:?}: center {c:?} looks like paper"
        );
        assert!(
            c[0] as f32 > c[1] as f32 * 1.3 && c[0] > c[2],
            "{theme:?}: center {c:?} should be the red box"
        );
    }
}

#[test]
fn ren_002_entity_at_pivot_covers_center() {
    let Some(mut r) = renderer(W, H) else { return };
    let e = engine(DVec3::ZERO, scene(DVec3::ZERO));
    let img = draw(&mut r, &e, true);
    save("ren_002_reference_scene", &img, W, H);
    let c = pixel(&img, W, W / 2, H / 2);
    assert!(
        diff(c, bg8()) > 40,
        "center pixel {c:?} looks like background"
    );
    assert!(
        c[0] > c[1] && c[0] > c[2],
        "center pixel {c:?} should be the red box"
    );
    // Lit rendering agrees on projection too (the red box faces the camera at the center).
    let lit = draw_mode(&mut r, &e, ViewMode::Render, false);
    save("ren_002_render_mode", &lit, W, H);
    let c = pixel(&lit, W, W / 2, H / 2);
    assert!(
        c[0] > c[1] && c[0] > c[2],
        "render mode: center pixel {c:?} should be the red box"
    );
}

#[test]
fn ren_003_translation_invariant() {
    let Some(mut r) = renderer(W, H) else { return };
    for mode in ViewMode::ALL {
        // Full 3D survey-scale offset. (Render mode has a ground plane at world z = 0, so its
        // offsets stay in the plane.)
        let near = DVec3::new(0.0, 0.0, 0.0);
        let far = match mode {
            ViewMode::Render => DVec3::new(5.0e6, -5.0e6, 0.0),
            _ => DVec3::new(5.0e6, -5.0e6, 1.0e3),
        };
        let a = draw_mode(&mut r, &engine(near, scene(near)), mode, false);
        let b = draw_mode(&mut r, &engine(far, scene(far)), mode, false);
        save(&format!("ren_003_far_{mode:?}"), &b, W, H);
        assert_images_match(&a, &b, &format!("{mode:?}: scene at 5e6 m offset"));
    }
    // A parallel (axonometric) view: its clip planes reach far behind and beyond the eye, and
    // precision still holds at survey scale.
    let parallel = |offset: DVec3| {
        let mut e = engine(offset, scene(offset));
        e.dispatch(&Command::Camera {
            command: CameraCommand::SetProjection { parallel: true },
        })
        .unwrap();
        e
    };
    let near = DVec3::ZERO;
    let far = DVec3::new(5.0e6, -5.0e6, 1.0e3);
    let a = draw(&mut r, &parallel(near), false);
    let b = draw(&mut r, &parallel(far), false);
    save("ren_003_parallel_far", &b, W, H);
    assert_images_match(&a, &b, "parallel view: scene at 5e6 m offset");
    // With the ground grid: offsets along the plane, away from the world axes.
    let near = DVec3::new(2000.0, 3000.0, 0.0);
    let far = near + DVec3::new(5.0e6, 5.0e6, 0.0);
    let a = draw(&mut r, &engine(near, scene(near)), true);
    let b = draw(&mut r, &engine(far, scene(far)), true);
    save("ren_003_grid_far", &b, W, H);
    assert_images_match(&a, &b, "grid + boxes at 5e6 m offset");
}

fn assert_images_match(a: &[u8], b: &[u8], what: &str) {
    assert_eq!(a.len(), b.len());
    let bad = a
        .chunks(4)
        .zip(b.chunks(4))
        .filter(|(p, q)| (0..3).any(|i| p[i].abs_diff(q[i]) > 2))
        .count();
    let total = a.len() / 4;
    assert!(
        bad * 1000 <= total,
        "{what}: {bad} of {total} pixels differ by more than 2 levels"
    );
}

fn scheduled_box() -> Vec<Entity> {
    vec![entity(
        1,
        DVec3::new(0.0, 0.0, 2.0),
        DVec3::splat(4.0),
        [0.85, 0.25, 0.2],
        Lifespan::between(Timestamp(100), Timestamp(200)),
    )]
}

#[test]
fn ren_004_lifespan_respected() {
    // In wireframe and render modes, an entity outside its lifespan leaves no trace: the frame
    // is identical to one without the entity. (Inspect mode ghosts it instead: REN-009.)
    let Some(mut r) = renderer(W, H) else { return };
    let mut e = engine(DVec3::ZERO, scheduled_box());
    let mut empty = engine(DVec3::ZERO, vec![]);
    for mode in [ViewMode::Wireframe, ViewMode::Render] {
        for (t, present) in [(50, false), (100, true), (150, true), (200, false)] {
            for x in [&mut e, &mut empty] {
                x.dispatch(&Command::SetTime { time: Timestamp(t) })
                    .unwrap();
            }
            let with = draw_mode(&mut r, &e, mode, false);
            let without = draw_mode(&mut r, &empty, mode, false);
            let differs = with
                .chunks(4)
                .zip(without.chunks(4))
                .any(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 2));
            assert_eq!(differs, present, "{mode:?}, t = {t}");
        }
    }
}

#[test]
fn ren_005_resize_any_size() {
    let Some(mut r) = renderer(W, H) else { return };
    let e = engine(DVec3::ZERO, scene(DVec3::ZERO));
    for (w, h) in [(1, 1), (3, 7), (257, 129), (1920, 1080), (W, H)] {
        r.resize(w, h);
        assert_eq!(r.size(), (w, h));
        let img = draw(&mut r, &e, true);
        assert_eq!(img.len(), (w * h * 4) as usize, "readback size for {w}x{h}");
    }
}

#[test]
fn ren_006_highlight_changes_only_that_entity() {
    let Some(mut r) = renderer(W, H) else { return };
    let e = engine(DVec3::ZERO, scene(DVec3::ZERO));
    let plain = draw(&mut r, &e, false);
    let (obs, vp) = (e.observe(), e.viewport());
    for ids in [vec![EntityId(1)], vec![EntityId(1), EntityId(2)]] {
        let opts = FrameOptions {
            show_grid: false,
            palette: PAPER,
            highlight: ids.clone(), // the red box at the center (and the blue one)
            ..FrameOptions::default()
        };
        r.render(&FrameData::from_engine(&e, &opts)).unwrap();
        let lit = r.read_pixels().unwrap();
        save(&format!("ren_006_highlight_{}", ids.len()), &lit, W, H);
        // Each one's convex-hull outline, on screen.
        let outline: Vec<((f64, f64), (f64, f64))> = ids
            .iter()
            .flat_map(|id| hull_outline(e.scene().get(*id).unwrap(), &obs))
            .filter_map(|(a, b)| {
                Some((
                    obs.project_to_screen(a, &vp)?,
                    obs.project_to_screen(b, &vp)?,
                ))
            })
            .collect();
        assert!(outline.len() >= 4, "a box's hull has at least 4 sides");
        // Drawn: dark ink all along it (away from the corners).
        let dark = |p: [u8; 3]| p.iter().map(|&c| u32::from(c)).sum::<u32>() < 3 * 90;
        for &((ax, ay), (bx, by)) in &outline {
            for i in 2..=8 {
                let t = f64::from(i) / 10.0;
                let (x, y) = (ax + (bx - ax) * t, ay + (by - ay) * t);
                let inked = (-1..=1).any(|dy| {
                    (-1..=1).any(|dx| {
                        let (px, py) = (x.round() as i64 + dx, y.round() as i64 + dy);
                        px >= 0
                            && py >= 0
                            && (px as u32) < W
                            && (py as u32) < H
                            && dark(pixel(&lit, W, px as u32, py as u32))
                    })
                });
                assert!(inked, "{ids:?}: no outline at ({x:.0}, {y:.0})");
            }
        }
        // Nothing else changed: every changed pixel is on the outline, and the fill keeps its
        // color.
        let near = |x: f64, y: f64| {
            outline.iter().any(|&((ax, ay), (bx, by))| {
                let (dx, dy) = (bx - ax, by - ay);
                let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy).max(1e-9))
                    .clamp(0.0, 1.0);
                (x - (ax + dx * t)).hypot(y - (ay + dy * t)) <= 3.0
            })
        };
        for y in 0..H {
            for x in 0..W {
                let (a, b) = (pixel(&plain, W, x, y), pixel(&lit, W, x, y));
                if diff(a, b) > 2 {
                    assert!(
                        near(f64::from(x) + 0.5, f64::from(y) + 0.5),
                        "{ids:?}: pixel ({x},{y}) changed away from the outline: {a:?} -> {b:?}"
                    );
                }
            }
        }
        assert_eq!(
            pixel(&plain, W, W / 2, H / 2),
            pixel(&lit, W, W / 2, H / 2),
            "the selection recolored the fill"
        );
        let magenta = |p: &[u8]| p[0] as i32 > p[1] as i32 + 60 && p[2] as i32 > p[1] as i32 + 40;
        assert!(!lit.chunks(4).any(magenta), "no colored selection wash");
    }
}

#[test]
fn ren_007_wireframe_draws_edges_not_faces() {
    let Some(mut r) = renderer(W, H) else { return };
    let e = engine(DVec3::ZERO, scene(DVec3::ZERO));
    let img = draw_mode(&mut r, &e, ViewMode::Wireframe, false);
    save("ren_007_wireframe", &img, W, H);
    let empty = draw_mode(
        &mut r,
        &engine(DVec3::ZERO, vec![]),
        ViewMode::Wireframe,
        false,
    );
    // The center lies inside the red box's front face: the paper shows through, untouched.
    let c = pixel(&img, W, W / 2, H / 2);
    let paper = pixel(&empty, W, W / 2, H / 2);
    assert!(
        diff(c, paper) <= 2,
        "face interior {c:?} should be the paper behind it {paper:?}"
    );
    let drawn = img
        .chunks(4)
        .filter(|p| diff([p[0], p[1], p[2]], bg8()) > 20)
        .count();
    let total = (W * H) as usize;
    assert!(
        drawn > 200 && drawn < total / 8,
        "{drawn} edge pixels of {total}"
    );
}

#[test]
fn ren_008_wireframe_fill_colors_by_property() {
    let Some(mut r) = renderer(W, H) else { return };
    let mut entities = scene(DVec3::ZERO);
    entities[0].properties.insert(
        "system".into(),
        basil_core::PropertyValue::text("Domestic cold water"),
    );
    let e = engine(DVec3::ZERO, entities);
    let opts = FrameOptions {
        mode: ViewMode::Wireframe,
        show_grid: false,
        palette: PAPER,
        color_by: Some(ColorBy::systems()),
        ..FrameOptions::default()
    };
    let img = draw_with(&mut r, &e, &opts);
    save("ren_008_wire_fill", &img, W, H);
    let c = pixel(&img, W, W / 2, H / 2);
    // Cold water is blue in the systems palette.
    assert!(
        c[2] > c[0] + 20 && c[2] > c[1] && diff(c, bg8()) > 15,
        "center {c:?} should be a translucent blue fill"
    );
}

#[test]
fn ren_009_inspect_ghosts_inactive_entities() {
    let Some(mut r) = renderer(W, H) else { return };
    let mut e = engine(DVec3::ZERO, scheduled_box());
    e.dispatch(&Command::SetTime {
        time: Timestamp(150),
    })
    .unwrap();
    let solid = pixel(&draw(&mut r, &e, false), W, W / 2, H / 2);
    e.dispatch(&Command::SetTime {
        time: Timestamp(50),
    })
    .unwrap();
    let img = draw(&mut r, &e, false);
    save("ren_009_ghost", &img, W, H);
    let ghost = pixel(&img, W, W / 2, H / 2);
    let (dg, ds) = (diff(ghost, bg8()), diff(solid, bg8()));
    assert!(
        dg > 3 && dg < ds / 2,
        "ghost {ghost:?} should be faint: background {:?}, solid {solid:?}",
        bg8()
    );
}

#[test]
fn ren_010_render_mode_casts_sun_shadows() {
    let Some(mut r) = renderer(W, H) else { return };
    let tower = || {
        vec![entity(
            1,
            DVec3::new(0.0, 0.0, 10.0),
            DVec3::new(2.0, 2.0, 20.0),
            [0.7, 0.7, 0.7],
            Lifespan::ALWAYS,
        )]
    };
    // The sun is south-west, so the tower's shadow falls north-east.
    let ground = DVec3::new(5.0, 6.0, 0.0);
    let look = |e: &mut Engine| {
        e.dispatch(&Command::Camera {
            command: CameraCommand::LookAt {
                eye: DVec3::new(30.0, -30.0, 25.0),
                target: ground,
            },
        })
        .unwrap();
    };
    let mut with = engine(DVec3::ZERO, tower());
    let mut without = engine(DVec3::ZERO, vec![]);
    look(&mut with);
    look(&mut without);
    let a = draw_mode(&mut r, &with, ViewMode::Render, false);
    let b = draw_mode(&mut r, &without, ViewMode::Render, false);
    save("ren_010_shadow", &a, W, H);
    // The look-at target is at the screen center. Average a patch: shadows are hatched.
    let patch = |img: &[u8]| {
        let mut sum = 0.0;
        for y in H / 2 - 4..=H / 2 + 4 {
            for x in W / 2 - 4..=W / 2 + 4 {
                sum += luminance(pixel(img, W, x, y));
            }
        }
        sum / 81.0
    };
    let (shadowed, lit) = (patch(&a), patch(&b));
    assert!(
        shadowed + 20.0 < lit,
        "ground in shadow (luminance {shadowed:.0}) should be darker than in sun ({lit:.0})"
    );
}

#[test]
fn ren_011_rotation_is_rendered() {
    let Some(mut r) = renderer(W, H) else { return };
    // A 12 m beam seen from above: along screen x, then, rotated 90° about Z, along screen y.
    let beam = |rotation| Entity {
        rotation,
        ..entity(
            1,
            DVec3::ZERO,
            DVec3::new(12.0, 1.0, 1.0),
            [0.85, 0.25, 0.2],
            Lifespan::ALWAYS,
        )
    };
    let from_above = |e: Entity| {
        let mut x = engine(DVec3::ZERO, vec![e]);
        x.dispatch(&Command::Camera {
            command: CameraCommand::LookAt {
                eye: DVec3::new(0.0, -0.01, 40.0),
                target: DVec3::ZERO,
            },
        })
        .unwrap();
        x
    };
    let a = draw(&mut r, &from_above(beam(glam::DQuat::IDENTITY)), false);
    let b = draw(
        &mut r,
        &from_above(beam(glam::DQuat::from_rotation_z(
            std::f64::consts::FRAC_PI_2,
        ))),
        false,
    );
    save("ren_011_rotated", &b, W, H);
    let drawn = |img: &[u8], x: u32, y: u32| diff(pixel(img, W, x, y), bg8()) > 30;
    // ~5.4 px per meter here: 20 px is inside the 6 m half-length, far outside the 0.5 m half-width.
    let (right, up) = ((W / 2 + 20, H / 2), (W / 2, H / 2 - 20));
    assert!(
        drawn(&a, right.0, right.1) && !drawn(&a, up.0, up.1),
        "unrotated beam should lie along screen x"
    );
    assert!(
        drawn(&b, up.0, up.1) && !drawn(&b, right.0, right.1),
        "rotated beam should lie along screen y"
    );
}

#[test]
fn ren_012_overlay_draws_on_top() {
    let Some(mut r) = renderer(W, H) else { return };
    let e = engine(DVec3::ZERO, scene(DVec3::ZERO));
    let o = e.observe();
    // A handle hidden behind the red box (farther along the center ray) is still drawn.
    let behind = o.pivot + o.forward * 10.0;
    let green = [0.2, 0.9, 0.3];
    for mode in ViewMode::ALL {
        let opts = FrameOptions {
            mode,
            show_grid: false,
            palette: PAPER,
            overlay: vec![OverlayBox {
                center: behind,
                size: DVec3::splat(1.5),
                rotation: glam::DQuat::IDENTITY,
                color: green,
            }],
            ..FrameOptions::default()
        };
        let img = draw_with(&mut r, &e, &opts);
        let c = pixel(&img, W, W / 2, H / 2);
        assert!(
            c[1] > c[0] + 60 && c[1] > c[2] + 60,
            "{mode:?}: center {c:?} should be the green overlay"
        );

        // Flat overlay: two squares across the center ray, both behind the box. The nearer
        // (blue) one covers the farther (green) one even though it comes first in the list.
        let square = |depth: f64, rgb: [f32; 3]| {
            let c = o.pivot + o.forward * depth;
            let (u, v) = (o.right * 0.8, o.up * 0.8);
            let q = [c - u - v, c + u - v, c + u + v, c - u + v];
            let color = [rgb[0], rgb[1], rgb[2], 1.0];
            [
                FlatTri {
                    vertices: [q[0], q[1], q[2]],
                    color,
                },
                FlatTri {
                    vertices: [q[0], q[2], q[3]],
                    color,
                },
            ]
        };
        let mut layer = square(8.0, [0.1, 0.2, 0.95]).to_vec();
        layer.extend(square(12.0, green));
        let opts = FrameOptions {
            mode,
            show_grid: false,
            palette: PAPER,
            sketch: vec![layer],
            ..FrameOptions::default()
        };
        let img = draw_with(&mut r, &e, &opts);
        let c = pixel(&img, W, W / 2, H / 2);
        assert!(
            c[2] > c[0] + 60 && c[2] > c[1] + 60,
            "{mode:?}: center {c:?} should be the nearer, blue square"
        );
    }
}

/// Tool handles are drawn over everything as exact, smooth shapes, with nothing around them.
#[test]
fn marks_are_exact_and_have_no_outline() {
    let Some(mut r) = renderer(W, H) else { return };
    let e = engine(DVec3::ZERO, scene(DVec3::ZERO));
    let o = e.observe();
    let px = o.pixel_size(o.pivot, &e.viewport());
    // Behind the red box, and still on top. `x` and `y` are pixels from the middle of the view.
    let at = |x: f64, y: f64| {
        let k = 1.5;
        let c = o.eye + (o.pivot - o.eye) * k;
        c + (o.right * x - o.up * y) * (px * k)
    };
    let color = [0.1, 0.3, 0.9];
    let with = |r: &mut WgpuRenderer, shapes: &[MarkShape], opacity: f32| {
        let opts = FrameOptions {
            palette: PAPER,
            marks: shapes
                .iter()
                .map(|&shape| Mark {
                    shape,
                    color: [color[0], color[1], color[2], opacity],
                })
                .collect(),
            ..FrameOptions::default()
        };
        draw_with(r, &e, &opts)
    };
    let base = with(&mut r, &[], 1.0);
    // How much of a pixel is covered: 0 as it was, 1 in the mark's color.
    let ink = rgb8(color);
    let cover = |img: &[u8], x: i32, y: i32| {
        let (x, y) = ((W as i32 / 2 + x) as u32, (H as i32 / 2 + y) as u32);
        let (a, b) = (pixel(&base, W, x, y), pixel(img, W, x, y));
        for i in 0..3 {
            let (lo, hi) = (a[i].min(ink[i]), a[i].max(ink[i]));
            assert!(
                b[i] + 1 >= lo && b[i] <= hi.saturating_add(1),
                "({x}, {y}) is {b:?}: neither the drawing {a:?} nor the mark {ink:?}"
            );
        }
        let i = (0..3).max_by_key(|&i| a[i].abs_diff(ink[i])).unwrap();
        f32::from(a[i].abs_diff(b[i])) / f32::from(a[i].abs_diff(ink[i]))
    };

    let arrow = MarkShape::Arrow {
        a: at(-60.0, 0.0),
        b: at(60.0, 0.0),
        width: 3.0,
        head_length: 12.0,
        head_width: 9.0,
    };
    let img = with(&mut r, &[arrow], 1.0);
    save("marks_arrow", &img, W, H);
    let across = |img: &[u8], x: i32| (-20..20).map(|y| cover(img, x, y)).sum::<f32>();
    for (x, wide) in [
        (-62, 0.0),
        (-40, 3.0),
        (0, 3.0),
        (30, 3.0),
        (54, 4.1),
        (61, 0.0),
    ] {
        let drawn = across(&img, x);
        assert!(
            (drawn - wide).abs() < 0.8,
            "{drawn} px wide at {x}, not {wide}"
        );
    }

    // A ring of strokes: whole, and no darker where they meet.
    let (radius, n) = (50.0, 96);
    let on = |i: usize| {
        let (s, c) = (std::f64::consts::TAU * i as f64 / f64::from(n)).sin_cos();
        at(radius * c, radius * s)
    };
    let ring: Vec<MarkShape> = (0..n as usize)
        .map(|i| MarkShape::Line {
            a: on(i),
            b: on(i + 1),
            width: 5.0,
            before: Some(on(i + n as usize - 1)),
            after: Some(on(i + 2)),
        })
        .collect();
    let img = with(&mut r, &ring, 0.5);
    save("marks_ring", &img, W, H);
    let whole = with(
        &mut r,
        &[MarkShape::Disc {
            c: at(0.0, 0.0),
            radius: radius + 2.5,
            ring: Some(5.0),
        }],
        0.5,
    );
    save("marks_disc", &whole, W, H);
    for i in 0..720 {
        let (s, c) = (std::f64::consts::TAU * f64::from(i) / 720.0).sin_cos();
        let (x, y) = (
            (radius * c - 0.5).round() as i32,
            (radius * s - 0.5).round() as i32,
        );
        let (a, b) = (cover(&img, x, y), cover(&whole, x, y));
        assert!(
            (a - b).abs() < 0.06,
            "at ({x}, {y}) the strokes cover {a}, a whole ring {b}"
        );
    }
    assert_eq!(cover(&img, 0, 0), 0.0, "empty in the middle");

    // Squares, filled in and hollow.
    let square = |ring| MarkShape::Square {
        c: at(0.0, 0.0),
        half: 6.0,
        ring,
    };
    let solid = with(&mut r, &[square(None)], 1.0);
    let hollow = with(&mut r, &[square(Some(1.0))], 1.0);
    save("marks_square", &hollow, W, H);
    assert!((across(&solid, 0) - 12.0).abs() < 0.1);
    assert!((across(&hollow, 0) - 2.0).abs() < 0.1);
    assert_eq!(cover(&hollow, 0, 0), 0.0);
    // A thin box is sharp wherever it lands: each pixel is its color or left alone.
    let thin = |x: f64, y: f64| MarkShape::Square {
        c: at(x, y),
        half: 5.5,
        ring: Some(1.0),
    };
    for (x, y) in [(0.0, 0.0), (0.3, 0.45), (-0.62, 0.8)] {
        let img = with(&mut r, &[thin(x, y)], 1.0);
        save("marks_box", &img, W, H);
        let mut inked = 0;
        for i in -12..12 {
            for j in -12..12 {
                let c = cover(&img, i, j);
                assert!(!(0.02..=0.98).contains(&c), "({i}, {j}) is {c} covered");
                inked += i32::from(c > 0.5);
            }
        }
        assert_eq!(inked, 4 * 10, "11 px across, 1 px thick, at ({x}, {y})");
    }
}

#[test]
fn ren_013_pixel_layouts_agree() {
    let Some(mut rgba) = renderer(W, H) else {
        return;
    };
    let mut bgra = pollster::block_on(WgpuRenderer::offscreen_with_layout(
        W,
        H,
        PixelLayout::Bgra8,
    ))
    .unwrap();
    let e = engine(DVec3::ZERO, scene(DVec3::ZERO));
    for mode in ViewMode::ALL {
        let a = draw_mode(&mut rgba, &e, mode, true);
        let b = draw_mode(&mut bgra, &e, mode, true);
        assert_eq!(a.len(), b.len());
        let swapped: Vec<u8> = b
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect();
        let worst = a
            .iter()
            .zip(&swapped)
            .map(|(x, y)| x.abs_diff(*y))
            .max()
            .unwrap_or(0);
        // Same pipelines, same math: allow only MSAA resolve / rounding differences.
        assert!(
            worst <= 2,
            "{mode:?}: BGRA differs from RGBA by up to {worst}"
        );
    }
    // Resizing keeps the layout.
    bgra.resize(W / 2, H / 2);
    rgba.resize(W / 2, H / 2);
    let a = draw(&mut rgba, &e, false);
    let b = draw(&mut bgra, &e, false);
    assert_eq!(
        pixel(&a, W / 2, W / 4, H / 4)[0],
        pixel(&b, W / 2, W / 4, H / 4)[2]
    );
}

#[test]
fn ren_014_annotations_draw_on_top() {
    let Some(mut r) = renderer(W, H) else { return };
    let e = engine(DVec3::ZERO, scene(DVec3::ZERO));
    let o = e.observe();
    // A dimension line across the red box at the center of the frame.
    let line = AnnotationLine {
        a: o.pivot - o.right * 3.0,
        b: o.pivot + o.right * 3.0,
        color: PAPER.annotation,
        width: 3.0,
    };
    let ink = PAPER.annotation.map(|c| (c * 255.0).round() as u8);
    for mode in ViewMode::ALL {
        let opts = FrameOptions {
            mode,
            show_grid: false,
            annotations: vec![line],
            ..FrameOptions::default()
        };
        let img = draw_with(&mut r, &e, &opts);
        save(&format!("ren_014_{mode:?}"), &img, W, H);
        let c = pixel(&img, W, W / 2, H / 2);
        assert!(
            diff(c, ink) <= 24,
            "{mode:?}: center {c:?} should be the annotation ink {ink:?}"
        );
    }
}

/// Luminance drop of `img` against `base` at the darkest of the 3 pixels across a stroke.
fn ink_at(img: &[u8], base: &[u8], x: f64, y: f64, across: (i32, i32)) -> f32 {
    (-1..=1)
        .map(|k| {
            let px = (x.round() as i32 + across.0 * k).clamp(0, W as i32 - 1) as u32;
            let py = (y.round() as i32 + across.1 * k).clamp(0, H as i32 - 1) as u32;
            luminance(pixel(base, W, px, py)) - luminance(pixel(img, W, px, py))
        })
        .fold(f32::MIN, f32::max)
}

#[test]
fn ren_015_hidden_lines() {
    hidden_lines("ren_015", Entity::clone);
}

/// Checks REN-015 with each element drawn as `shape` makes it.
fn hidden_lines(name: &str, shape: fn(&Entity) -> Entity) {
    let Some(mut r) = renderer(W, H) else { return };
    // A wall facing the camera, and a block entirely hidden behind it.
    let wall = entity(
        1,
        DVec3::new(0.0, 0.0, 3.0),
        DVec3::new(8.0, 0.5, 6.0),
        [0.85, 0.85, 0.85],
        Lifespan::ALWAYS,
    );
    let block = entity(
        2,
        DVec3::new(0.0, 8.0, 3.0),
        DVec3::new(2.0, 2.0, 2.0),
        [0.25, 0.55, 0.85],
        Lifespan::ALWAYS,
    );
    let (wall, block) = (shape(&wall), shape(&block));
    let view = |entities: Vec<Entity>| {
        let mut e = engine(DVec3::ZERO, entities);
        e.dispatch(&Command::Camera {
            command: CameraCommand::LookAt {
                eye: DVec3::new(0.0, -30.0, 3.0),
                target: DVec3::new(0.0, 0.0, 3.0),
            },
        })
        .unwrap();
        e
    };
    let (both, front, empty) = (
        view(vec![wall.clone(), block.clone()]),
        view(vec![wall]),
        view(vec![]),
    );
    let (obs, vp) = (both.observe(), both.viewport());
    let screen = |p: DVec3| obs.project_to_screen(p, &vp).unwrap();
    // Sample points along an edge, away from its corners.
    let along = |a: DVec3, b: DVec3| {
        (3..=17)
            .map(|i| screen(a.lerp(b, i as f64 / 20.0)))
            .collect::<Vec<_>>()
    };
    let hidden = along(DVec3::new(-1.0, 7.0, 2.0), DVec3::new(-1.0, 7.0, 4.0));
    let visible = along(DVec3::new(-4.0, -0.25, 0.5), DVec3::new(-4.0, -0.25, 5.5));
    let vertical = (1, 0); // edges run up the screen: look across them in x

    for mode in [ViewMode::Inspect, ViewMode::Render] {
        let a = draw_mode(&mut r, &both, mode, false);
        let b = draw_mode(&mut r, &front, mode, false);
        save(&format!("{name}_{mode:?}"), &a, W, H);
        assert_images_match(
            &a,
            &b,
            &format!("{mode:?}: a fully hidden block leaves no lines"),
        );
    }
    let a = draw_mode(&mut r, &both, ViewMode::Wireframe, false);
    let b = draw_mode(&mut r, &front, ViewMode::Wireframe, false);
    save(&format!("{name}_Wireframe"), &a, W, H);
    let hidden_ink: Vec<f32> = hidden
        .iter()
        .map(|&(x, y)| ink_at(&a, &b, x, y, vertical))
        .collect();
    let inked = hidden_ink.iter().filter(|d| **d > 8.0).count();
    assert!(
        inked >= 3 && inked <= hidden.len() - 3,
        "wireframe: the hidden edge should be dashed, {inked} of {} samples inked: {hidden_ink:?}",
        hidden.len()
    );
    for mode in ViewMode::ALL {
        let img = draw_mode(&mut r, &front, mode, false);
        let base = draw_mode(&mut r, &empty, mode, false);
        let ink: Vec<f32> = visible
            .iter()
            .map(|&(x, y)| ink_at(&img, &base, x, y, vertical))
            .collect();
        assert!(
            ink.iter().all(|d| *d > 40.0),
            "{mode:?}: the visible outline should be solid ink: {ink:?}"
        );
        if mode == ViewMode::Wireframe {
            let strongest_hidden = hidden_ink.iter().copied().fold(0.0, f32::max);
            let weakest_visible = ink.iter().copied().fold(f32::MAX, f32::min);
            assert!(
                strongest_hidden < weakest_visible,
                "hidden lines ({strongest_hidden}) should be fainter than visible ones ({weakest_visible})"
            );
        }
    }
}

#[test]
fn ren_016_hidden_entities_leave_no_trace() {
    let Some(mut r) = renderer(W, H) else { return };
    let all = scene(DVec3::ZERO);
    let mut hidden = engine(DVec3::ZERO, all.clone());
    hidden
        .dispatch(&Command::SetHidden {
            ids: vec![EntityId(1), EntityId(3)],
            hidden: true,
        })
        .unwrap();
    let without = engine(
        DVec3::ZERO,
        all.into_iter().filter(|e| e.id == EntityId(2)).collect(),
    );
    for mode in ViewMode::ALL {
        let a = draw_mode(&mut r, &hidden, mode, true);
        let b = draw_mode(&mut r, &without, mode, true);
        save(&format!("ren_016_{mode:?}"), &a, W, H);
        assert_images_match(&a, &b, &format!("{mode:?}: hidden entities"));
    }
}

#[test]
fn ren_017_glass_hides_nothing_behind_it() {
    let Some(mut r) = renderer(W, H) else { return };
    // A glass block between the camera and the red box.
    let toward_eye = DVec3::new(18.0, -24.0, 12.0).normalize();
    let pane = |opacity: f32| Entity {
        appearance: Some(basil_core::Appearance {
            opacity,
            ..basil_core::Appearance::glass([0.78, 0.88, 0.92], 0.1)
        }),
        ..entity(
            9,
            DVec3::new(0.0, 0.0, 2.0) + toward_eye * 9.0,
            DVec3::splat(3.0),
            [0.78, 0.88, 0.92],
            Lifespan::ALWAYS,
        )
    };
    let with = |extra: Option<Entity>| {
        let mut s = scene(DVec3::ZERO);
        s.extend(extra);
        engine(DVec3::ZERO, s)
    };
    let (clear, glazed, solid) = (with(None), with(Some(pane(0.1))), with(Some(pane(1.0))));
    let f = FrameData::from_engine(&glazed, &FrameOptions::default());
    assert_eq!(
        (f.glass.len(), f.boxes.len()),
        (1, 3),
        "glass is drawn apart from opaque boxes"
    );
    for mode in [ViewMode::Inspect, ViewMode::Render] {
        let at = |e: &Engine, r: &mut WgpuRenderer| {
            pixel(&draw_mode(r, e, mode, false), W, W / 2, H / 2)
        };
        let (behind, through, blocked) =
            (at(&clear, &mut r), at(&glazed, &mut r), at(&solid, &mut r));
        assert!(
            behind[0] as i32 > behind[2] as i32 + 40,
            "{mode:?}: the red box is at the center ({behind:?})"
        );
        // At least half the red box's contrast survives the glass.
        let red = |p: [u8; 3]| p[0] as i32 - p[2] as i32;
        assert!(
            red(through) * 2 >= red(behind),
            "{mode:?}: the red box shows through glass ({through:?}, without glass {behind:?})"
        );
        assert!(
            (0..3)
                .map(|i| through[i].abs_diff(behind[i]) as u32)
                .sum::<u32>()
                > 6,
            "{mode:?}: the glass itself is visible ({through:?} vs {behind:?})"
        );
        assert!(
            (blocked[0] as i32) < blocked[2] as i32 + 20,
            "{mode:?}: an opaque block would hide it ({blocked:?})"
        );
    }
}

#[test]
fn ren_018_colorings_apply_in_every_mode() {
    let Some(mut r) = renderer(W, H) else { return };
    // The red box at the center belongs to a system colored green.
    let mut s = scene(DVec3::ZERO);
    s[0].properties.insert(
        basil_core::props::SYSTEM.into(),
        basil_core::PropertyValue::text("Green system"),
    );
    let e = engine(DVec3::ZERO, s);
    let palette = ColorBy {
        key: basil_core::props::SYSTEM.into(),
        colors: [("Green system".to_string(), [0.15, 0.75, 0.25])].into(),
        fallback: [0.5; 3],
    };
    // And it is in a phase, which has a color of its own.
    let mut phased = scene(DVec3::ZERO);
    phased[0].group = Some(basil_core::GroupId(1));
    let mut phased = engine(DVec3::ZERO, phased);
    let group = |id: u32| basil_core::Group {
        id: basil_core::GroupId(id),
        name: format!("Phase {id}"),
        parent: None,
        elevation: None,
        predecessors: vec![],
        note: String::new(),
    };
    phased
        .dispatch(&Command::SetGroups {
            groups: vec![group(1), group(2)],
        })
        .unwrap();
    for mode in ViewMode::ALL {
        let draw = |r: &mut WgpuRenderer, color_by: Option<ColorBy>| {
            let opts = FrameOptions {
                mode,
                show_grid: false,
                palette: PAPER,
                color_by,
                ..FrameOptions::default()
            };
            pixel(&draw_with(r, &e, &opts), W, W / 2, H / 2)
        };
        let (own, colored) = (draw(&mut r, None), draw(&mut r, Some(palette.clone())));
        assert!(
            colored[1] as i32 > colored[0] as i32 + 15
                && colored[1] as i32 > colored[2] as i32 + 15,
            "{mode:?}: the coloring shows ({colored:?}, own colors {own:?})"
        );
        let opts = FrameOptions {
            mode,
            show_grid: false,
            palette: PAPER,
            color_by: Some(ColorBy::phases(phased.scene())),
            ..FrameOptions::default()
        };
        let drawn = pixel(&draw_with(&mut r, &phased, &opts), W, W / 2, H / 2);
        let want = ColorBy::phase_color(basil_core::GroupId(1));
        let strongest = |c: [f32; 3]| (0..3).max_by(|a, b| c[*a].total_cmp(&c[*b]));
        let seen = [0, 1, 2].map(|i| f32::from(drawn[i]));
        assert_eq!(
            strongest(seen),
            strongest(want),
            "{mode:?}: {drawn:?}, {want:?}"
        );
    }
}

/// `e`'s terrain, drawn on paper in `style`.
fn draw_ground(r: &mut WgpuRenderer, e: &Engine, style: GroundStyle) -> Vec<u8> {
    let opts = FrameOptions {
        palette: PAPER,
        terrain: e
            .scene()
            .terrain()
            .map(|t| std::sync::Arc::new(TerrainMesh::build(t, style))),
        ..FrameOptions::default()
    };
    draw_with(r, e, &opts)
}

/// `height` (over a plan point from the middle) as a site 60 m square at `at`, seen from
/// `eye` from there.
fn site(at: DVec3, eye: DVec3, height: impl Fn(f64, f64) -> f64) -> Engine {
    let terrain = Terrain::from_fn([at.x - 30.0, at.y - 30.0], 0.5, 121, 121, |x, y| {
        at.z + height(x - at.x, y - at.y)
    });
    let mut e = new_engine();
    for c in [
        Command::SetViewport {
            width: W as f64,
            height: H as f64,
        },
        Command::SetTerrain {
            terrain: Some(terrain),
        },
        Command::Camera {
            command: CameraCommand::LookAt {
                eye: at + eye,
                target: at,
            },
        },
    ] {
        e.dispatch(&c).unwrap();
    }
    e
}

#[test]
fn ren_019_terrain_is_drawn_smooth_or_as_card() {
    let Some(mut r) = renderer(W, H) else { return };
    let above = DVec3::new(0.0, -1.0, 40.0);
    let far = DVec3::new(5.0e6, -5.0e6, 1000.0);

    // Smooth: a round hill in shaded relief. Along a line over it the shade changes
    // gently, with no line or step anywhere, and its sides toward and away from the light differ.
    let hill = |x: f64, y: f64| 3.0 * (-(x * x + y * y) / 120.0).exp();
    let e = site(DVec3::ZERO, above, hill);
    let img = draw_ground(&mut r, &e, GroundStyle::Smooth);
    save("ren_019_smooth", &img, W, H);
    let (o, vp) = (e.observe(), e.viewport());
    let shade = |img: &[u8], x: f64, y: f64| {
        let (sx, sy) = o
            .project_to_screen(DVec3::new(x, y, hill(x, y)), &vp)
            .unwrap();
        luminance(pixel(img, W, sx.round() as u32, sy.round() as u32))
    };
    let along: Vec<f32> = (0..160)
        .map(|k| shade(&img, -20.0 + 0.25 * f64::from(k), 0.0))
        .collect();
    let steepest = along
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max);
    assert!(
        steepest <= 8.0,
        "a line or a step across smooth ground: {steepest}"
    );
    let (toward, away) = (shade(&img, -6.0, 6.0), shade(&img, 6.0, -6.0));
    assert!(
        toward > away + 20.0,
        "the relief reads: {toward} toward the light, {away} away"
    );
    let smooth_far = draw_ground(&mut r, &site(far, above, hill), GroundStyle::Smooth);
    assert_images_match(&img, &smooth_far, "smooth ground at a 5e6 m offset");

    // Card: a plane rising 1 m in 10 to the east, seen from (almost) straight above: a sheet
    // for every 0.5 m, so a step every 5 m along x, each where the ground reaches the next level.
    let ramp = |x: f64, _: f64| 0.1 * x;
    let card = GroundStyle::Card { step: 500 };
    let e = site(DVec3::ZERO, above, ramp);
    let img = draw_ground(&mut r, &e, card);
    save("ren_019_card_model", &img, W, H);
    // Brightness at a world point on a sheet (the darkest pixel within one of it).
    let at = |img: &[u8], x: f64, z: f64| {
        let (sx, sy) = o.project_to_screen(DVec3::new(x, 0.0, z), &vp).unwrap();
        let (sx, sy) = (sx.round() as i64, sy.round() as i64);
        (-1..=1)
            .flat_map(|dx| (-1..=1).map(move |dy| (sx + dx, sy + dy)))
            .map(|(x, y)| luminance(pixel(img, W, x as u32, y as u32)))
            .fold(f32::MAX, f32::min)
    };
    for k in -3..=2 {
        // The sheet at level 0.5 k runs from x = 5 k to the step up at 5 (k + 1).
        let (x0, z) = (5.0 * f64::from(k), 0.5 * f64::from(k));
        let (open, near, foot) = (
            at(&img, x0 + 1.5, z),
            at(&img, x0 + 3.0, z),
            at(&img, x0 + 4.85, z),
        );
        assert!(
            (open - near).abs() <= 2.0,
            "sheet at {z} m is flat: {open} vs {near} (no lines across it)"
        );
        assert!(
            foot + 8.0 < open,
            "the step up from {z} m shades the sheet below: {foot} vs {open}"
        );
        // From up here the step's own edge is out of sight, and its rim is inked.
        let rim = at(&img, x0 + 5.02, z + 0.5);
        assert!(
            rim + 25.0 < open,
            "the rim of the sheet above {z} m: {rim} vs {open}"
        );
    }
    // Sheets of another thickness: a step every 1 m of height is one every 10 m.
    let thick = draw_ground(&mut r, &e, GroundStyle::Card { step: 1000 });
    assert!(
        at(&thick, 4.85, 0.0) + 8.0 > at(&thick, 1.5, 0.0),
        "no step at 0.5 m"
    );
    assert!(
        at(&thick, 9.85, 0.0) + 8.0 < at(&thick, 1.5, 0.0),
        "one at 1 m"
    );
    // At survey coordinates, the same drawing: the steps stay on their elevations.
    let card_far = draw_ground(&mut r, &site(far, above, ramp), card);
    save("ren_019_card_model_far", &card_far, W, H);
    assert_images_match(&img, &card_far, "terrain at a 5e6 m offset");

    // Cut along an outline, 1 m up from level ground: in either style one upright face, in shade
    // from its foot to its rim, with the ground flat right up to it on both sides.
    let level = |_: f64, _: f64| 0.0;
    let mut e = site(DVec3::ZERO, DVec3::new(0.0, -16.0, 10.0), level);
    let mut terrain = e.scene().terrain().cloned().unwrap();
    let mut v = terrain.voxelized();
    let square = [[-4.1, -4.1], [4.1, -4.1], [4.1, 4.1], [-4.1, 4.1]];
    let edits: Vec<_> = (0..v.columns * v.rows)
        .map(|index| {
            let p = v.center(index % v.columns, index / v.columns);
            let away = basil_core::outline::distance(&square, p);
            let inside = basil_core::outline::contains(&square, p);
            let runs = &v.runs[index as usize];
            basil_core::ColumnEdit {
                index,
                runs: if inside {
                    basil_core::voxels::moved_to(runs, v.mm(1.0))
                } else {
                    runs.clone()
                },
                edges: basil_core::Outlines {
                    shape: basil_core::Edge::new(
                        if inside { away } else { -away },
                        basil_core::Rim::Cut,
                    ),
                    paint: None,
                },
            }
        })
        .collect();
    assert!(v.edit(&edits));
    terrain.voxels = Some(v);
    e.dispatch(&Command::SetTerrain {
        terrain: Some(terrain),
    })
    .unwrap();
    let (o, vp) = (e.observe(), e.viewport());
    for (name, style) in [("smooth", GroundStyle::Smooth), ("card", card)] {
        let img = draw_ground(&mut r, &e, style);
        save(&format!("ren_019_cut_{name}"), &img, W, H);
        let px = |x: f64, y: f64, z: f64| {
            let (sx, sy) = o.project_to_screen(DVec3::new(x, y, z), &vp).unwrap();
            luminance(pixel(&img, W, sx.round() as u32, sy.round() as u32))
        };
        for x in [-3.0, -1.3, 0.4, 2.7] {
            let (top, ground) = (px(x, 0.0, 1.0), px(x, -8.0, 0.0));
            assert!((top - ground).abs() <= 2.0, "{name}: {top} vs {ground}");
            for z in [0.25, 0.75] {
                let face = px(x, -4.1, z);
                assert!(face + 25.0 < top, "{name}: the face at {x}, {z}: {face}");
            }
            // Level right up to it: above its rim, and in front of its foot past its shadow.
            let (above, before) = (px(x, -3.4, 1.0), px(x, -5.2, 0.0));
            assert!((above - top).abs() <= 2.0, "{name}: {above} vs {top}");
            assert!((before - top).abs() <= 2.0, "{name}: {before} vs {top}");
        }
    }
}

/// Ground raised and painted stands on the site in its material, its side in shade, in either
/// style.
#[test]
fn raised_ground_stands_on_the_site_in_its_material() {
    let Some(mut r) = renderer(W, H) else { return };
    let mut terrain = Terrain::from_fn([-30.0, -30.0], 2.0, 31, 31, |_, _| 0.0);
    let mut v = terrain.voxelized();
    let grass = 1;
    let edits: Vec<_> = (0..v.rows)
        .flat_map(|j| (0..v.columns).map(move |i| (i, j)))
        .filter(|&(i, j)| {
            let [x, y] = v.center(i, j);
            x.hypot(y) < 6.0
        })
        .map(|(i, j)| basil_core::ColumnEdit {
            index: v.index(i, j) as u32,
            runs: basil_core::voxels::with_top(v.column(i, j), v.top(i, j).unwrap() + 2000, grass),
            edges: basil_core::Outlines::default(),
        })
        .collect();
    assert!(v.edit(&edits));
    terrain.voxels = Some(v);
    let mut e = new_engine();
    for c in [
        Command::SetViewport {
            width: W as f64,
            height: H as f64,
        },
        Command::SetTerrain {
            terrain: Some(terrain),
        },
        Command::Camera {
            command: CameraCommand::LookAt {
                eye: DVec3::new(16.0, -22.0, 16.0),
                target: DVec3::ZERO,
            },
        },
    ] {
        e.dispatch(&c).unwrap();
    }
    let (o, vp) = (e.observe(), e.viewport());
    for (name, style) in [
        ("ground_raised_smooth", GroundStyle::Smooth),
        ("ground_raised_card", GroundStyle::Card { step: 500 }),
    ] {
        let img = draw_ground(&mut r, &e, style);
        save(name, &img, W, H);
        let px = |p: DVec3| {
            let (x, y) = o.project_to_screen(p, &vp).unwrap();
            pixel(&img, W, x.round() as u32, y.round() as u32)
        };
        let top = px(DVec3::new(0.0, 0.0, 2.0));
        assert!(
            top[1] > top[0] + 30 && top[1] > top[2] + 30,
            "{name}: the top is green: {top:?}"
        );
        // Its south side, facing the camera, just under the top: the same green, in shade.
        let side = px(DVec3::new(0.0, -5.87, 1.45));
        assert!(
            side[1] > side[0] && side[1] > side[2],
            "{name}: the side is green: {side:?}"
        );
        assert!(
            luminance(side) + 15.0 < luminance(top),
            "{name}: {side:?} vs {top:?}"
        );
        // The site around it is the board.
        let board = px(DVec3::new(-20.0, -20.0, 0.0));
        let site = rgb8(basil_render::SITE_COLOR);
        assert!(diff(board, site) <= 6, "{name}: {board:?} vs {site:?}");
    }
}

/// The render invariants again, in a parallel (axonometric) view. REN-003 checks its own
/// parallel case (its clip planes at survey scale); the rest run as they are, with every engine
/// switched to a parallel projection. None depends on perspective, so all apply.
#[test]
fn render_invariants_hold_in_a_parallel_view() {
    PARALLEL.set(true);
    let invariants: [(&str, fn()); 22] = [
        ("REN-001", ren_001_empty_frame_is_blank_paper),
        ("REN-002", ren_002_entity_at_pivot_covers_center),
        ("REN-004", ren_004_lifespan_respected),
        ("REN-005", ren_005_resize_any_size),
        ("REN-006", ren_006_highlight_changes_only_that_entity),
        ("REN-007", ren_007_wireframe_draws_edges_not_faces),
        ("REN-008", ren_008_wireframe_fill_colors_by_property),
        ("REN-009", ren_009_inspect_ghosts_inactive_entities),
        ("REN-010", ren_010_render_mode_casts_sun_shadows),
        ("REN-011", ren_011_rotation_is_rendered),
        ("REN-012", ren_012_overlay_draws_on_top),
        ("REN-013", ren_013_pixel_layouts_agree),
        ("REN-014", ren_014_annotations_draw_on_top),
        ("REN-015", ren_015_hidden_lines),
        ("REN-016", ren_016_hidden_entities_leave_no_trace),
        ("REN-017", ren_017_glass_hides_nothing_behind_it),
        ("REN-018", ren_018_colorings_apply_in_every_mode),
        ("REN-015", meshes::ren_015_hidden_lines_of_meshes),
        ("REN-016", meshes::ren_016_hidden_meshes_leave_no_trace),
        (
            "REN-018",
            meshes::ren_018_colorings_apply_to_meshes_in_every_mode,
        ),
        ("REN-020", meshes::ren_020_meshes_are_translation_invariant),
        ("REN-019", ren_019_terrain_is_drawn_smooth_or_as_card),
    ];
    let failed: Vec<&str> = invariants
        .into_iter()
        .filter(|(_, check)| std::panic::catch_unwind(check).is_err())
        .map(|(id, _)| id)
        .collect();
    PARALLEL.set(false);
    assert!(failed.is_empty(), "fail in a parallel view: {failed:?}");
}
