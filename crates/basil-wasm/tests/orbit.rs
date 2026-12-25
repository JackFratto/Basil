//! What 20,000 mesh elements cost a frame in Chrome (MESH-10). It takes ten minutes and measures
//! the computer it runs on, so it only runs when asked for:
//!
//! ```text
//! CHROMEDRIVER=<chromedriver> WASM_BINDGEN_TEST_TIMEOUT=900 cargo test --release -p basil-wasm \
//!     --target wasm32-unknown-unknown --test orbit -- --include-ignored --nocapture
//! ```
//!
//! `cargo xtask test --browser` downloads the driver to `target/webdriver`.

#![cfg(target_arch = "wasm32")]
#![expect(clippy::unwrap_used, reason = "a panic is a failed test")]

use basil_core::{Appearance, CameraCommand, Command, Engine, Entity, EntityId, Geometry, Mesh};
use basil_render::{FrameData, FrameOptions, Renderer, ViewMode, WgpuRenderer, wgpu};
use glam::DVec3;
use std::f64::consts::TAU;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::*;

wasm_bindgen_test_configure!(run_in_browser);

const ELEMENTS: u32 = 20_000;
const SIZE: (u32, u32) = (1920, 1080);

/// A wall with a window opening: 32 triangles. Each `i` gives a slightly longer one.
fn wall(i: u32) -> Mesh {
    let (length, height, depth) = (1.5 + i as f32 * 1e-5, 1.4, 0.1);
    let ring = |scale: f32, y: f32| {
        [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]]
            .map(|[x, z]| [x * length * scale, y, z * height * scale])
    };
    let positions = [
        ring(1.0, -depth),
        ring(0.4, -depth),
        ring(1.0, depth),
        ring(0.4, depth),
    ]
    .concat();
    let triangles = (0..4)
        .flat_map(|i| {
            let j = (i + 1) % 4;
            [
                [i, j, 4 + j, 4 + i],
                [8 + j, 8 + i, 12 + i, 12 + j],
                [j, i, 8 + i, 8 + j],
                [4 + i, 4 + j, 12 + j, 12 + i],
            ]
        })
        .flat_map(|[a, b, c, d]| [[a, b, c], [a, c, d]])
        .collect();
    Mesh::new(positions, triangles).unwrap()
}

/// 20 floors of 1,000 walls, with `shapes` different shapes. One in fifty is glass.
fn building(shapes: u32) -> Engine {
    let shapes: Vec<Mesh> = (0..shapes).map(wall).collect();
    let entities = (0..ELEMENTS)
        .map(|i| {
            let (column, row, floor) = (i % 40, i / 40 % 25, i / 1000);
            let at = DVec3::new(
                f64::from(column) * 4.0,
                f64::from(row) * 5.0,
                f64::from(floor) * 3.5 + 1.5,
            );
            let mesh = &shapes[i as usize % shapes.len()];
            let mut wall = Entity::boxed(i + 1, "Wall", at, mesh.size(), [0.6, 0.5, 0.4]);
            wall.geometry = Geometry::Mesh(mesh.clone());
            wall.appearance = (i % 50 == 0).then(|| Appearance::glass([0.5, 0.6, 0.7], 0.3));
            wall
        })
        .collect();
    let mut engine = Engine::new();
    engine
        .dispatch(&Command::SetViewport {
            width: f64::from(SIZE.0),
            height: f64::from(SIZE.1),
        })
        .unwrap();
    engine
        .dispatch(&Command::UpsertEntities { entities })
        .unwrap();
    engine
}

fn now() -> f64 {
    web_sys::window().unwrap().performance().unwrap().now()
}

async fn next_frame() {
    let frame = js_sys::Promise::new(&mut |done, _| {
        web_sys::window()
            .unwrap()
            .request_animation_frame(&done)
            .unwrap();
    });
    JsFuture::from(frame).await.unwrap();
}

async fn renderer() -> WgpuRenderer {
    let document = web_sys::window().unwrap().document().unwrap();
    let canvas: web_sys::HtmlCanvasElement = document
        .create_element("canvas")
        .unwrap()
        .dyn_into()
        .unwrap();
    canvas.set_width(SIZE.0);
    canvas.set_height(SIZE.1);
    document.body().unwrap().append_child(&canvas).unwrap();
    let mut gl = wgpu::InstanceDescriptor::new_without_display_handle();
    gl.backends = wgpu::Backends::GL;
    let instance = wgpu::Instance::new(gl);
    let surface = instance
        .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
        .unwrap();
    WgpuRenderer::with_surface(&instance, surface, SIZE.0, SIZE.1)
        .await
        .unwrap()
}

/// The median and the 95th percentile, as text.
fn summary(mut times: Vec<f64>) -> String {
    times.sort_by(f64::total_cmp);
    let at = |percent: usize| times[(times.len() - 1) * percent / 100];
    format!("{:.1} / {:.1}", at(50), at(95))
}

#[wasm_bindgen_test]
#[ignore = "a ten-minute benchmark"]
async fn orbit() {
    let mut renderer = renderer().await;
    console_log!("{} on {SIZE:?}", renderer.adapter_info());
    console_log!("times are median / 95th percentile, in ms");
    for (name, shapes, all_selected) in [
        ("40 shapes", 40, false),
        ("16,000 shapes", 16_000, false),
        ("16,000 shapes, all selected", 16_000, true),
    ] {
        let mut engine = building(shapes);
        for mode in ViewMode::ALL {
            let options = FrameOptions {
                mode,
                highlight: (1..=ELEMENTS)
                    .filter(|_| all_selected)
                    .map(EntityId)
                    .collect(),
                ..FrameOptions::default()
            };
            for run in 1..=if all_selected { 1 } else { 3 } {
                let (mut whole, mut build, mut submit) = (vec![], vec![], vec![]);
                let start = now();
                let mut last = start;
                for frame in 0.. {
                    let turn = (last - start) / 30_000.0;
                    if turn >= 1.0 {
                        break;
                    }
                    let target = DVec3::new(80.0, 60.0, 30.0);
                    let (sin, cos) = (turn * TAU).sin_cos();
                    let eye = target + DVec3::new(170.0 * cos, 170.0 * sin, 60.0);
                    let command = CameraCommand::LookAt { eye, target };
                    engine.dispatch(&Command::Camera { command }).unwrap();
                    let begin = now();
                    let data = FrameData::from_engine(&engine, &options);
                    let built = now();
                    renderer.render(&data).unwrap();
                    let submitted = now();
                    next_frame().await;
                    let end = now();
                    // The first frames upload the shapes.
                    if frame >= 5 {
                        whole.push(end - last);
                        build.push(built - begin);
                        submit.push(submitted - built);
                    }
                    last = end;
                }
                console_log!(
                    "{name}, {mode:?}, run {run}: frame {}, building FrameData {}, submitting {}",
                    summary(whole),
                    summary(build),
                    summary(submit)
                );
            }
        }
    }
}
