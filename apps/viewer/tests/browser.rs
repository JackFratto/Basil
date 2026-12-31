//! End-to-end tests: WebDriver drives the real demo app (Rust → WASM → WebGL2) in Chrome with
//! real mouse, wheel and keyboard input.
//!
//! These are `#[ignore]`d in plain `cargo test` because they need a built app and a browser.
//! Run them with `cargo xtask test` (or `--browser`), which builds `dist/` with Trunk and
//! provides a chromedriver matching the local Chrome.

#![cfg(not(target_arch = "wasm32"))]
#![expect(
    clippy::panic,
    clippy::unwrap_used,
    reason = "test helpers: a panic is a failed test"
)]

use basil_core::CameraObservation;
use glam::DVec3;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;
use thirtyfour::common::command::{Actions, Command};
use thirtyfour::manager::{BrowserKind, WebDriverManager};
use thirtyfour::prelude::*;

#[path = "browser/drawings.rs"]
mod drawings;
#[path = "browser/files.rs"]
mod files;
#[path = "browser/import.rs"]
mod import;
#[path = "browser/phase.rs"]
mod phase;
#[path = "browser/routes.rs"]
mod routes;
#[path = "browser/tools.rs"]
mod tools;

// ------------------------------------------------------------------ static file server

fn dist() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("dist")
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        Some("wasm") => "application/wasm",
        Some("css") => "text/css",
        _ => "application/octet-stream",
    }
}

fn serve(mut stream: TcpStream, root: &Path) {
    let mut line = String::new();
    if BufReader::new(&stream).read_line(&mut line).is_err() {
        return;
    }
    let path = line
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .split('?')
        .next()
        .unwrap_or("/");
    let rel = if path == "/" {
        "index.html"
    } else {
        path.trim_start_matches('/')
    };
    let file = root.join(rel);
    let ok = !rel.contains("..") && file.is_file();
    let (status, body, ty) = if ok {
        (
            "200 OK",
            std::fs::read(&file).unwrap_or_default(),
            content_type(&file),
        )
    } else {
        ("404 Not Found", b"not found".to_vec(), "text/plain")
    };
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ty}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream
        .write_all(header.as_bytes())
        .and_then(|()| stream.write_all(&body));
}

/// Serve `dist/` on a free port for the lifetime of the test process.
fn base_url() -> &'static str {
    static URL: OnceLock<String> = OnceLock::new();
    URL.get_or_init(|| {
        let root = dist();
        assert!(
            root.join("index.html").is_file(),
            "apps/viewer/dist is missing. Build it with `trunk build` (or run `cargo xtask test --browser`)."
        );
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let root = root.clone();
                std::thread::spawn(move || serve(stream, &root));
            }
        });
        format!("http://127.0.0.1:{port}/")
    })
}

// ------------------------------------------------------------------ page driver

struct Page {
    driver: WebDriver,
    /// This test's Chrome profile (see [`profiles_dir`]), removed by [`Page::close`].
    profile: PathBuf,
}

/// Where each test's Chrome keeps its profile: under target/, one folder per test, named
/// after the test process. Left to itself, Chrome makes one in the system temp folder and
/// removes it only when `ChromeDriver` shuts it down cleanly, so every test that panicked or run
/// that was interrupted leaked about 100 MB there (and sometimes the browser too).
fn profiles_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/e2e/chrome")
}

/// Once per test process: remove the profiles of test processes that are gone, stopping any
/// browser still running on one (it was orphaned when its test was killed).
fn sweep_profiles() {
    static SWEPT: OnceLock<()> = OnceLock::new();
    SWEPT.get_or_init(|| {
        let Ok(entries) = std::fs::read_dir(profiles_dir()) else {
            return;
        };
        let alive = |pid: u32| {
            pid == std::process::id()
                || std::process::Command::new("kill")
                    .args(["-0", &pid.to_string()])
                    .stderr(std::process::Stdio::null())
                    .status()
                    .is_ok_and(|s| s.success())
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let owner = name.split('-').next().and_then(|p| p.parse::<u32>().ok());
            if owner.is_some_and(alive) {
                continue;
            }
            let path = entry.path();
            let _ = std::process::Command::new("pkill")
                .arg("-f")
                .arg(format!("user-data-dir={}", path.display()))
                .status();
            let _ = std::fs::remove_dir_all(&path);
        }
    });
}

async fn open() -> Page {
    open_at("", "1280,720").await
}

async fn open_at(query: &str, size: &str) -> Page {
    sweep_profiles();
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::fs::create_dir_all(profiles_dir()).unwrap();
    let profile = std::fs::canonicalize(profiles_dir())
        .unwrap()
        .join(format!("{}-{n}", std::process::id()));
    // ChromeDriver's log (its last lines), to say why Chrome didn't start if it doesn't.
    let log = std::sync::Arc::new(std::sync::Mutex::new(std::collections::VecDeque::new()));
    let sink = log.clone();
    let mut builder = WebDriverManager::builder()
        .match_local()
        .cache_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/webdriver"))
        .driver_arg(BrowserKind::Chrome, "--verbose")
        .on_driver_log(move |l| {
            if let Ok(mut lines) = sink.lock() {
                lines.push_back(l.line.clone());
                if lines.len() > 60 {
                    lines.pop_front();
                }
            }
        });
    if let Some(path) = std::env::var_os("CHROMEDRIVER") {
        builder = builder.driver_binary(BrowserKind::Chrome, PathBuf::from(path));
    }
    let manager = builder.build();
    let mut caps = DesiredCapabilities::chrome();
    for arg in [
        "--headless=new",
        &format!("--window-size={size}"),
        "--enable-unsafe-swiftshader",
        "--ignore-gpu-blocklist",
        // On macOS, Chrome runs from a temporary "code sign clone" of its app bundle. Launched
        // in quick succession, a clone was sometimes incomplete and Chrome failed to start
        // (dyld: "Library not loaded: ... Google Chrome Framework"), and every test browser
        // that didn't exit cleanly left its clone behind. Test browsers don't need it.
        "--disable-features=MacAppCodeSignClone",
        // A desktop with a mouse, which is what these tests drive. Chrome takes `hover` and
        // `pointer` from the input devices it finds, and a headless Linux machine (CI) has none,
        // so it would match `(hover: none)` and style the page for touch.
        "--blink-settings=primaryHoverType=2,availableHoverTypes=2,primaryPointerType=4,availablePointerTypes=4",
    ] {
        caps.add_arg(arg).unwrap();
    }
    // More of Chrome's switches, such as `--use-angle=swiftshader` to draw in software as CI does.
    for arg in std::env::var("BASIL_CHROME_ARGS")
        .unwrap_or_default()
        .split_whitespace()
    {
        caps.add_arg(arg).unwrap();
    }
    caps.add_arg(&format!("--user-data-dir={}", profile.display()))
        .unwrap();
    // Chrome's download folder can't have the verbatim prefix canonicalize adds on Windows.
    let downloads = downloads_in(&profile);
    std::fs::create_dir_all(&downloads).unwrap();
    caps.add_experimental_option(
        "prefs",
        json!({"download.default_directory": downloads, "download.prompt_for_download": false}),
    )
    .unwrap();
    let driver = match manager.launch(caps).await {
        Ok(d) => d,
        Err(e) => {
            let tail: Vec<String> = log
                .lock()
                .map(|l| l.iter().cloned().collect())
                .unwrap_or_default();
            panic!(
                "could not start Chrome via chromedriver: {e}\nChromeDriver's log:\n{}",
                tail.join("\n")
            );
        }
    };
    driver.goto(format!("{}{query}", base_url())).await.unwrap();
    let page = Page { driver, profile };
    assert_eq!(
        page.js("return matchMedia('(hover: hover) and (pointer: fine)').matches")
            .await,
        json!(true),
        "the page does not see a mouse (did Chrome drop --blink-settings?)"
    );
    for _ in 0..200 {
        if page
            .js("return !!(window.__basil && window.__basil.ready)")
            .await
            == json!(true)
        {
            // Let the first frame land.
            page.frames(2).await;
            return page;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let error = page
        .js("return document.getElementById('error').textContent")
        .await;
    panic!("viewer never became ready (error panel: {error})");
}

/// Where this test's Chrome saves downloads, removed with its profile.
fn downloads_in(profile: &Path) -> PathBuf {
    let path = profile.join("downloads");
    path.to_str()
        .and_then(|p| p.strip_prefix(r"\\?\"))
        .map(PathBuf::from)
        .unwrap_or(path)
}

impl Page {
    fn downloads(&self) -> PathBuf {
        downloads_in(&self.profile)
    }

    async fn js(&self, script: &str) -> Value {
        self.driver
            .execute(script, vec![])
            .await
            .unwrap()
            .json()
            .clone()
    }

    async fn observe(&self) -> CameraObservation {
        serde_json::from_value(self.js("return window.__basil.observe()").await).unwrap()
    }

    async fn count(&self) -> usize {
        self.js("return window.__basil.visibleCount()")
            .await
            .as_u64()
            .unwrap() as usize
    }

    async fn frames_drawn(&self) -> u64 {
        self.js("return window.__basil.framesDrawn()")
            .await
            .as_u64()
            .unwrap()
    }

    /// Wait for `n` animation frames in the page.
    async fn frames(&self, n: u32) {
        let script = format!(
            "const done = arguments[0]; let n = {n}; const f = () => (--n <= 0 ? done() : requestAnimationFrame(f)); requestAnimationFrame(f);"
        );
        self.driver.execute_async(script, vec![]).await.unwrap();
    }

    /// Canvas center in viewport CSS pixels.
    /// The middle of the view the floating windows leave uncovered (client px).
    async fn center(&self) -> (i64, i64) {
        let v = self.js("const r = document.getElementById('viewport').getBoundingClientRect(); const [l, t, rt, b] = window.__basil.freeArea(); return [Math.round(r.left + (l + rt) / 2), Math.round(r.top + (t + b) / 2)]").await;
        (v[0].as_i64().unwrap(), v[1].as_i64().unwrap())
    }

    /// Perform raw W3C WebDriver input actions (pointer, wheel and key sources).
    async fn actions(&self, sources: Value) {
        self.driver
            .cmd(Command::PerformActions(Actions::from(sources)))
            .await
            .unwrap();
        self.frames(2).await;
    }

    /// The whole canvas as a screenshot (floating windows included).
    async fn canvas(&self) -> Canvas {
        let png_bytes = self
            .driver
            .find(By::Id("viewport"))
            .await
            .unwrap()
            .screenshot_as_png()
            .await
            .unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(png_bytes))
            .read_info()
            .unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        buf.truncate(info.buffer_size());
        let channels = info.color_type.samples();
        let rgba = buf
            .chunks(channels)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect();
        let css_width = self
            .js("return document.getElementById('viewport').clientWidth")
            .await;
        Canvas {
            width: info.width,
            height: info.height,
            scale: f64::from(info.width) / css_width.as_f64().unwrap(),
            rgba,
        }
    }

    async fn canvas_rgba(&self) -> (u32, u32, Vec<u8>) {
        let canvas = self.canvas().await;
        // Only the part of the view no floating window covers (the screenshot of the canvas
        // shows the windows over it too).
        let area = self.hook("freeArea()").await;
        let n = |i: usize| area[i].as_f64().unwrap();
        let px = |v: f64, max: u32| ((v * canvas.scale).round().max(0.0) as u32).min(max);
        let (x0, y0) = (px(n(0), canvas.width), px(n(1), canvas.height));
        let (x1, y1) = (px(n(2), canvas.width), px(n(3), canvas.height));
        let mut rgba = Vec::with_capacity(((x1 - x0) * (y1 - y0) * 4) as usize);
        for y in y0..y1 {
            let row = ((y * canvas.width + x0) * 4) as usize;
            rgba.extend_from_slice(&canvas.rgba[row..row + ((x1 - x0) * 4) as usize]);
        }
        (x1 - x0, y1 - y0, rgba)
    }

    async fn close(self) {
        self.driver.quit().await.unwrap();
        // Chrome may still be writing for a moment after it's told to quit.
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.profile).is_ok() || !self.profile.exists() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}

/// A screenshot of the canvas, in device pixels.
struct Canvas {
    width: u32,
    height: u32,
    /// Device pixels per CSS pixel.
    scale: f64,
    rgba: Vec<u8>,
}

impl Canvas {
    /// The color of the device pixel at a canvas point given in CSS pixels.
    fn rgb_at(&self, (x, y): (f64, f64)) -> [u8; 3] {
        let px = |v: f64, max: u32| ((v * self.scale).round().max(0.0) as u32).min(max - 1);
        let i = ((px(y, self.height) * self.width + px(x, self.width)) * 4) as usize;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2]]
    }
}

fn dist3(a: glam::DVec3, b: glam::DVec3) -> f64 {
    (a - b).length()
}

fn yaw(o: &CameraObservation) -> f64 {
    o.forward.y.atan2(o.forward.x)
}

fn angle_delta(a: f64, b: f64) -> f64 {
    (a - b).sin().atan2((a - b).cos())
}

// ------------------------------------------------------------------ tests
//
// The tests run on a multi-thread runtime. A test that panics drops its `Page` without
// `close()`, and thirtyfour then ends the session synchronously, blocking the thread it runs on.
// On a single-thread runtime nothing else can drive the WebDriver connection, so the teardown
// waits out a 120 s timeout. With spare worker threads it takes about a second.

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn boots_and_renders_a_non_blank_frame() {
    let page = open().await;
    assert!(page.frames_drawn().await >= 1, "no frame drawn");
    assert_eq!(
        page.js("return document.getElementById('error').hidden")
            .await,
        json!(true)
    );
    let (_, _, rgba) = page.canvas_rgba().await;
    let colors: std::collections::HashSet<u32> = rgba
        .chunks(4)
        .step_by(7)
        .map(|p| ((p[0] as u32 >> 3) << 10) | ((p[1] as u32 >> 3) << 5) | (p[2] as u32 >> 3))
        .collect();
    assert!(
        colors.len() > 40,
        "viewport looks blank ({} distinct colors)",
        colors.len()
    );
    // Keep a full-page screenshot as a CI artifact / for eyeballing.
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/e2e");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(
        out.join("viewer.png"),
        page.driver.screenshot_as_png().await.unwrap(),
    )
    .unwrap();
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn cafe_opens_complete_and_scrubs_back_before_installation() {
    let page = open_at("?sample=cafe", "1280,720").await;
    assert_eq!(page.count().await, 9);
    page.save_screenshot("cafe-open.png").await;
    page.select_by_click("Sink").await;
    page.frames(2).await;
    let tip = page.text("tooltip").await;
    assert!(
        tip.contains("Sink") && tip.contains("Sanitary waste"),
        "{tip}"
    );
    page.save_screenshot("cafe-sink.png").await;
    // Two days before the fixtures, both runs are installed and the counter isn't.
    let ruler = page.ruler().await;
    for _ in 0..2 {
        ruler.send_keys(Key::Left).await.unwrap();
    }
    page.frames(2).await;
    assert_eq!(page.count().await, 6);
    assert!(page.text("tooltip").await.contains("Not yet installed"));
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn cafe_move_separates_both_services_and_undo_reconnects_them() {
    let page = open_at("?sample=cafe", "1560,1100").await;
    page.press("c").await;
    page.frames(2).await;
    assert_eq!(page.hook("coloring()").await, json!("systems"));

    // DIM-003: measure only while Alt is held, over the top of the counter.
    let counter = page.pose("Service counter").await;
    let top = page
        .screen_of_point(counter.origin + DVec3::Z * counter.size.z * 0.5)
        .await;
    page.hover(top.0, top.1).await;
    page.frames(2).await;
    assert_eq!(page.dimension_labels().await, json!([]));
    page.key(ALT, true).await;
    page.frames(2).await;
    assert_eq!(
        page.dimension_labels().await,
        json!(["2.80 m", "800 mm", "900 mm"])
    );
    page.save_screenshot("cafe-dimensions.png").await;
    page.key(ALT, false).await;
    page.frames(2).await;
    assert_eq!(page.dimension_labels().await, json!([]));

    // Compare WebDriver observations on both sides of the edit. Numbers can
    // round differently across the JSON boundary than in the native sample.
    let mut original = Vec::new();
    for part in basil_sample::cafe_project(DVec3::ZERO).entities {
        let pose = page.pose(&part.name).await;
        original.push((part.name, pose));
    }
    let check_move = async |metres: f64| {
        for (name, before) in &original {
            let after = page.pose(name).await;
            if matches!(name.as_str(), "Service counter" | "Sink" | "Power outlet") {
                assert!(
                    after.origin.distance(before.origin + DVec3::X * metres) < 1e-8,
                    "{name}"
                );
                assert_eq!(after.size, before.size);
                assert_eq!(after.rotation, before.rotation);
            } else {
                assert_eq!(after, *before, "{name}");
            }
        }
        for (fixture, run) in [("Sink", "Waste run"), ("Power outlet", "Cable tray")] {
            let a = page.pose(fixture).await;
            let b = page.pose(run).await;
            let gap = (a.origin + DVec3::Y * a.size.y * 0.5)
                .distance(b.origin - DVec3::Y * b.size.y * 0.5);
            assert!((gap - metres).abs() < 1e-8, "{fixture} to {run}: {gap} m");
        }
    };
    check_move(0.0).await;
    page.save_screenshot("cafe-before.png").await;

    page.move_counter_one_metre().await;
    check_move(1.0).await;
    page.chord(&[CONTROL, "z"]).await;
    check_move(0.0).await;
    page.chord(&[CONTROL, SHIFT, "z"]).await;
    check_move(1.0).await;
    page.press(ESCAPE).await;
    page.frames(2).await;
    page.save_screenshot("cafe-after.png").await;
    page.close().await;
}

impl Page {
    /// The day of the project a part is installed on.
    async fn start_day(&self, name: &str) -> i64 {
        use basil_sample::{DAY, PROJECT_START};
        let seconds = self
            .hook(&format!("startOf('{name}')"))
            .await
            .as_i64()
            .unwrap();
        assert_eq!(
            (seconds - PROJECT_START) % DAY,
            0,
            "{name} starts at midnight"
        );
        (seconds - PROJECT_START) / DAY
    }

    /// The café's mistake: drop the counter's links and drag it ahead of both services. Leaves
    /// it selected.
    async fn install_counter_early(&self) {
        let counter = "Service counter";
        assert_eq!(self.start_day(counter).await, 8);
        self.click_row(counter).await;
        for name in ["Waste run", "Cable tray"] {
            self.click_css(&format!("button[aria-label='Remove link from {name}']"))
                .await;
            self.frames(2).await;
        }
        assert_eq!(
            self.start_day(counter).await,
            8,
            "removing constraints keeps the date"
        );
        // Drag the node back five day cells, from March 9 to March 4.
        self.seq_focus(counter, counter).await;
        let at = self.seq_point(counter, "center").await;
        let day = self
            .driver
            .find(By::Css(".seq-ruler .day"))
            .await
            .unwrap()
            .rect()
            .await
            .unwrap()
            .width;
        self.drag_client(at, (at.0 - day * 5.0, at.1)).await;
        self.frames(2).await;
        assert_eq!(self.start_day(counter).await, 3);
    }

    /// Install the selected part after a fixed service, from its details.
    async fn install_after(&self, service: &str) {
        let picker = self
            .driver
            .find(By::Css("#entity-detail [data-field=add-pred]"))
            .await
            .unwrap();
        // The menu is filled as it is about to open.
        picker.focus().await.unwrap();
        thirtyfour::components::SelectElement::new(&picker)
            .await
            .unwrap()
            .select_by_visible_text(&format!("Fixed services › {service}"))
            .await
            .unwrap();
        self.frames(2).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn cafe_service_links_restore_the_installation_order() {
    use basil_sample::{DAY, PROJECT_START};
    let page = open_at("?sample=cafe", "1560,1100").await;
    let start = async |name: &str| page.start_day(name).await;
    let counter = "Service counter";
    let services = ["Waste run", "Cable tray"];
    page.chord(&[SHIFT, "3"]).await; // Render shows only installed parts.
    page.install_counter_early().await;

    let scrub = async |day: i64| {
        let ruler = page.ruler().await;
        ruler.send_keys(Key::Home).await.unwrap();
        for _ in 0..day {
            ruler.send_keys(Key::Right).await.unwrap();
        }
        page.frames(2).await;
        assert_eq!(page.hook("time()").await, json!(PROJECT_START + day * DAY));
    };
    scrub(3).await;
    assert_eq!(
        page.count().await,
        5,
        "counter installed ahead of both runs"
    );
    page.save_screenshot("cafe-early.png").await;

    // SCH-001: each new constraint pushes the counter one day past that run.
    for (name, expected_day) in services.into_iter().zip([6, 8]) {
        page.install_after(name).await;
        assert_eq!(start(counter).await, expected_day);
        assert_eq!(start(name).await + 1, expected_day);
    }
    assert_eq!(
        page.count().await,
        4,
        "the counter is no longer present on day 3"
    );
    scrub(7).await;
    assert_eq!(page.count().await, 6, "both runs precede the counter");
    page.save_screenshot("cafe-services.png").await;
    page.ruler().await.send_keys(Key::Right).await.unwrap();
    page.frames(2).await;
    assert_eq!(page.count().await, 7);
    page.save_screenshot("cafe-restored.png").await;
    for expected_day in [6, 3] {
        page.click_css("#undo").await;
        assert_eq!(start(counter).await, expected_day);
        assert_eq!(start("Waste run").await, 5);
        assert_eq!(start("Cable tray").await, 7);
    }
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn unknown_sample_keeps_the_default_project_and_camera() {
    let page = open().await;
    let camera = page.observe().await;
    let time = page.hook("time()").await;
    let groups = page.group_names().await;
    page.driver
        .goto(format!("{}?sample=other#sample=cafe", base_url()))
        .await
        .unwrap();
    page.wait_ready().await;
    assert_eq!(page.observe().await, camera);
    assert_eq!(page.hook("time()").await, time);
    assert_eq!(page.group_names().await, groups);
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn right_drag_turns_the_camera_in_place() {
    // INP-003 through the real input path.
    let page = open().await;
    let c = page.center().await;
    let (ox, oy) = page.canvas_origin().await;
    let at = (c.0 as f64 - ox, c.1 as f64 - oy);
    let grabbed = page.pick_point(at).await;
    let before = page.observe().await;
    let to = (at.0 + 150.0, at.1 + 60.0);
    page.drag_canvas_with(2, at, to, None).await;
    let after = page.observe().await;
    assert!(
        dist3(after.eye, before.eye) < 1e-9,
        "the camera moved: {:?} -> {:?}",
        before.eye,
        after.eye
    );
    assert!(after.right.z.abs() < 1e-12, "the horizon tilted");
    // What was grabbed followed the pointer.
    let (x, y) = page.screen_of_point(grabbed).await;
    assert!(
        (x - to.0).abs() < 0.5 && (y - to.1).abs() < 0.5,
        "the grabbed point is at ({x}, {y}), the pointer at {to:?}"
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn alt_drag_orbits_about_the_point_pressed() {
    // CAM-001 and INP-002 through the real input path.
    let page = open().await;
    let c = page.center().await;
    let (ox, oy) = page.canvas_origin().await;
    let at = (c.0 as f64 - ox, c.1 as f64 - oy);
    let grabbed = page.pick_point(at).await;
    let before = page.observe().await;
    page.drag_canvas_with(0, at, (at.0 + 150.0, at.1), Some(ALT))
        .await;
    let after = page.observe().await;
    assert!(
        (after.eye.z - before.eye.z).abs() < 1e-9,
        "height changed: {} -> {}",
        before.eye.z,
        after.eye.z
    );
    // 150 px × 0.006 rad/px; content follows the cursor, so the camera yaws the other way.
    let d = angle_delta(yaw(&after), yaw(&before));
    assert!((d + 0.9).abs() < 1e-6, "yaw changed by {d}, expected -0.9");
    // It turned about the point under the press, which stayed under it.
    assert!(
        dist3(after.pivot, grabbed) < 1e-6,
        "pivot {:?}, pressed on {grabbed:?}",
        after.pivot
    );
    assert!(((after.eye - grabbed).length() - (before.eye - grabbed).length()).abs() < 1e-6);
    let (x, y) = page.screen_of_point(grabbed).await;
    assert!(
        (x - at.0).abs() < 0.5 && (y - at.1).abs() < 0.5,
        "the grabbed point moved on screen: ({x}, {y}) vs {at:?}"
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn middle_and_shift_right_drags_pan_without_rotating() {
    let page = open().await;
    let c = page.center().await;
    let (ox, oy) = page.canvas_origin().await;
    let at = (c.0 as f64 - ox, c.1 as f64 - oy);
    for (button, held) in [(1, None), (2, Some(SHIFT))] {
        let before = page.observe().await;
        page.drag_canvas_with(button, at, (at.0 - 80.0, at.1 + 40.0), held)
            .await;
        let after = page.observe().await;
        let d_eye = after.eye - before.eye;
        assert!(
            (d_eye - (after.pivot - before.pivot)).length() < 1e-9,
            "button {button}: eye and pivot moved differently"
        );
        assert!(
            d_eye.length() > 0.1,
            "button {button}: pan did not move the camera"
        );
        assert!(
            (after.forward - before.forward).length() < 1e-12,
            "button {button}: pan rotated the view"
        );
    }
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn wheel_zooms_toward_the_point_under_the_cursor() {
    let page = open().await;
    let (cx, cy) = page.center().await;
    let (x, y) = (cx - 200, cy + 120);
    let (ox, oy) = page.canvas_origin().await;
    let target: [f64; 3] = serde_json::from_value(
        page.js(&format!(
            "return window.__basil.pick({}, {})",
            x as f64 - ox,
            y as f64 - oy
        ))
        .await,
    )
    .unwrap();
    let target = glam::DVec3::from(target);
    let before = page.observe().await;
    page.actions(json!([{
        "type": "wheel", "id": "wheel",
        "actions": [{ "type": "scroll", "x": x, "y": y, "deltaX": 0, "deltaY": -400, "origin": "viewport" }]
    }]))
    .await;
    let after = page.observe().await;
    // The cursor point becomes the pivot and the eye moves straight toward it (CAM-010).
    assert!(
        dist3(after.pivot, target) < 1e-6,
        "pivot {:?} != picked point {target:?}",
        after.pivot
    );
    assert!(
        dist3(after.eye, target) < dist3(before.eye, target) * 0.8,
        "did not zoom in"
    );
    let dir_before = (before.eye - target).normalize();
    let dir_after = (after.eye - target).normalize();
    assert!(
        (dir_after - dir_before).length() < 1e-9,
        "zoom did not move straight toward the cursor point"
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn double_click_sets_the_pivot_without_moving_the_camera() {
    let page = open().await;
    let (cx, cy) = page.center().await;
    let (ox, oy) = page.canvas_origin().await;
    let picked: [f64; 3] = serde_json::from_value(
        page.js(&format!(
            "return window.__basil.pick({}, {})",
            cx as f64 - ox,
            cy as f64 - oy
        ))
        .await,
    )
    .unwrap();
    // Select the element first (a click selects it and pivots on its center). ChromeDriver
    // counts a second click as a double-click only if it is dispatched soon after the first,
    // and on a slow software-rendered page the work of selecting can delay it past that window.
    // With the element already selected, the double-click itself changes nothing until it lands.
    page.focus_canvas().await;
    let before = page.observe().await;
    assert!(
        dist3(before.pivot, glam::DVec3::from(picked)) > 1e-3,
        "the selection pivot is already the picked point; the test would prove nothing"
    );
    // Even so, a busy CI runner sometimes delivers the two clicks as single clicks, which change
    // nothing here. Count the browser's own `dblclick` events so a double-click that never arrived
    // is retried, while one that arrived and was handled wrong still fails below.
    page.js(
        "window.__dblclicks = 0; document.getElementById('viewport') \
         .addEventListener('dblclick', () => window.__dblclicks++)",
    )
    .await;
    let click = |kind: &str| json!({ "type": kind, "button": 0 });
    for attempt in 1..=3 {
        page.actions(json!([{
            "type": "pointer", "id": "mouse", "parameters": { "pointerType": "mouse" },
            "actions": [
                { "type": "pointerMove", "x": cx, "y": cy, "origin": "viewport" },
                click("pointerDown"), click("pointerUp"), click("pointerDown"), click("pointerUp")
            ]
        }]))
        .await;
        if page.js("return window.__dblclicks").await.as_u64() > Some(0) {
            break;
        }
        assert!(
            attempt < 3,
            "the browser delivered no double-click in 3 tries"
        );
    }
    let after = page.observe().await;
    assert!(dist3(after.pivot, glam::DVec3::from(picked)) < 1e-6);
    assert!(
        dist3(after.eye, before.eye) < 1e-9,
        "double-click moved the camera"
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn wasd_walks_at_constant_height() {
    let page = open().await;
    let (cx, cy) = page.center().await;
    // Click to focus the canvas, then hold W.
    page.actions(json!([{
        "type": "pointer", "id": "mouse", "parameters": { "pointerType": "mouse" },
        "actions": [
            { "type": "pointerMove", "x": cx, "y": cy, "origin": "viewport" },
            { "type": "pointerDown", "button": 0 }, { "type": "pointerUp", "button": 0 }
        ]
    }]))
    .await;
    let before = page.observe().await;
    page.hold("w", 12).await;
    let after = page.observe().await;
    assert!(
        (after.eye.z - before.eye.z).abs() < 1e-9,
        "walking changed height"
    );
    let walked = (after.eye - before.eye).truncate().length();
    assert!(walked > 1.0, "W did not move the camera (moved {walked} m)");
    page.close().await;
}

impl Page {
    async fn focus_canvas(&self) {
        let (cx, cy) = self.center().await;
        self.actions(json!([{
            "type": "pointer", "id": "mouse", "parameters": { "pointerType": "mouse" },
            "actions": [
                { "type": "pointerMove", "x": cx, "y": cy, "origin": "viewport" },
                { "type": "pointerDown", "button": 0 }, { "type": "pointerUp", "button": 0 }
            ]
        }]))
        .await;
    }

    /// Hold `key` for at least `frames` animation frames, then release it.
    ///
    /// Counted in frames, not milliseconds: held-key motion advances by each frame's time
    /// capped at 0.1 s (so a stalled tab doesn't teleport the camera). Headless Chrome rendering
    /// in software on a CI runner stalls for 100-300 ms at times, so a 300 ms hold can get just
    /// one or two frames' worth of motion. A frame count gives about `frames` / 60 s of motion
    /// or more. There is no upper bound: the key stays down through WebDriver round trips, which
    /// can take seconds on a busy machine (see [`Page::track_turn`]).
    async fn hold(&self, key: &str, frames: u32) {
        let key_action = |kind: &str| {
            json!([{
                "type": "key", "id": "keyboard",
                "actions": [{ "type": kind, "value": key }]
            }])
        };
        self.actions(key_action("keyDown")).await;
        self.frames(frames).await;
        self.actions(key_action("keyUp")).await;
    }

    /// Start (or restart) summing the camera's yaw change frame by frame, read by
    /// [`Page::turned`]. Comparing yaw before and after can't tell a 200° left turn from a 160°
    /// right one, and a held key can turn that far; one frame turns at most 0.1 s × 90°/s.
    async fn track_turn(&self) {
        self.js("const yaw = () => { const f = window.__basil.observe().forward; return Math.atan2(f[1], f[0]); }; \
                 if (!window.__turn) { \
                   const t = window.__turn = { sample() { \
                     const y = yaw(); t.total += Math.atan2(Math.sin(y - t.last), Math.cos(y - t.last)); t.last = y; \
                   } }; \
                   requestAnimationFrame(function step() { t.sample(); requestAnimationFrame(step); }); \
                 } \
                 window.__turn.total = 0; window.__turn.last = yaw(); return 0")
            .await;
    }

    /// Radians turned (counterclockwise positive) since the last [`Page::track_turn`].
    async fn turned(&self) -> f64 {
        self.js("window.__turn.sample(); return window.__turn.total")
            .await
            .as_f64()
            .unwrap()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn q_and_e_turn_in_place() {
    // CAM-019 through the real keyboard path.
    let page = open().await;
    page.focus_canvas().await;
    let before = page.observe().await;
    page.track_turn().await;
    page.hold("q", 12).await;
    let d = page.turned().await;
    let left = page.observe().await;
    assert!(dist3(left.eye, before.eye) < 1e-9, "turning moved the eye");
    assert!(
        d > 0.2,
        "Q should turn left (counterclockwise), turned {d} rad"
    );
    assert!(
        (left.pivot.z - before.pivot.z).abs() < 1e-9,
        "turning changed the pivot height"
    );
    page.track_turn().await;
    page.hold("e", 12).await;
    let d = page.turned().await;
    assert!(d < -0.2, "E should turn right, turned {d} rad");
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn r_and_f_move_vertically_and_home_frames_all() {
    let page = open().await;
    page.focus_canvas().await;
    // Framed (focusing clicked the model in the middle of the view, which selected it and moved
    // the pivot to it).
    page.press("\u{E011}").await;
    let framed = page.observe().await;
    page.hold("r", 12).await;
    let up = page.observe().await;
    assert!(up.eye.z > framed.eye.z + 1.0, "R should rise");
    assert!(
        (up.eye.truncate() - framed.eye.truncate()).length() < 1e-9,
        "R moved horizontally"
    );
    page.hold("f", 24).await;
    assert!(
        page.observe().await.eye.z < up.eye.z - 1.0,
        "F should descend"
    );
    // Orientation is unchanged, so Home returns to the framed view.
    page.press("\u{E011}").await;
    let again = page.observe().await;
    assert!(
        dist3(again.eye, framed.eye) < 1e-6 && dist3(again.pivot, framed.pivot) < 1e-6,
        "Home did not frame all"
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn timeline_scrubbing_changes_what_exists() {
    // 4D: the sequence drawer is the timeline. Its ruler scrubs: Home/End jump to the ends of
    // the schedule. Then TIME-002 (time never moves the camera).
    let page = open().await;
    assert_eq!(
        page.js("return [document.querySelector('.panel.bar'), document.querySelector('.panel.help'), document.getElementById('time')].every(e => e === null)")
            .await,
        json!(true),
        "no separate timeline bar or cheat-sheet"
    );
    let slider = page.ruler().await;
    slider.send_keys(Key::Home).await.unwrap();
    page.frames(1).await;
    assert_eq!(page.count().await, 1, "only the foundation exists on day 0");
    let upcoming = page
        .js("return document.querySelectorAll('#entity-list li.upcoming').length")
        .await;
    assert_eq!(
        upcoming,
        json!(72),
        "panel should mark everything else as not yet installed"
    );
    slider.send_keys(Key::End).await.unwrap();
    page.frames(1).await;
    assert_eq!(
        page.count().await,
        71,
        "everything except the dismantled crane at the end"
    );
    let camera = page.observe().await;
    for _ in 0..5 {
        slider.send_keys(Key::PageDown).await.unwrap();
    }
    // Clicking the ruler jumps to the day under the pointer.
    let day = page
        .js("const r = document.querySelector('#seq-canvas .seq-ruler').getBoundingClientRect(); return [r.left + 260, r.top + r.height / 2]")
        .await;
    let before = page.js("return window.__basil.time()").await;
    page.click_client((day[0].as_f64().unwrap(), day[1].as_f64().unwrap()))
        .await;
    assert_ne!(
        page.js("return window.__basil.time()").await,
        before,
        "the ruler scrubs"
    );
    page.frames(1).await;
    assert_eq!(
        page.observe().await,
        camera,
        "changing time moved the camera"
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn idle_viewer_draws_no_frames() {
    let page = open().await;
    page.frames(5).await;
    let a = page.frames_drawn().await;
    page.frames(30).await;
    assert_eq!(page.frames_drawn().await, a, "idle viewer kept rendering");
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn survey_scale_coordinates_render_identically() {
    // REN-003 and CAM-017 end to end: move the project to UTM coordinates.
    let page = open().await;
    let hide = "document.querySelectorAll('.panel').forEach(p => p.style.visibility = 'hidden')";
    let show = "document.querySelectorAll('.panel').forEach(p => p.style.visibility = '')";
    page.js(hide).await;
    page.frames(3).await;
    let (_, _, local) = page.canvas_rgba().await;
    page.js(show).await;
    page.driver
        .find(By::Id("toggle-coords"))
        .await
        .unwrap()
        .click()
        .await
        .unwrap();
    page.js(hide).await;
    page.frames(3).await;
    let (_, _, utm) = page.canvas_rgba().await;
    let o = page.observe().await;
    assert!(
        o.eye.x > 600_000.0 && o.eye.y > 4_000_000.0,
        "not at UTM coordinates: {:?}",
        o.eye
    );
    let changed = local
        .chunks(4)
        .zip(utm.chunks(4))
        .filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 3))
        .count();
    let fraction = changed as f64 / (local.len() / 4) as f64;
    assert!(
        fraction < 0.001,
        "{:.3}% of pixels changed when moving to UTM",
        fraction * 100.0
    );

    // Alt + drag orbits (INP-002): around the scene, at the same height (CAM-001).
    let c = page.center().await;
    let (ox, oy) = page.canvas_origin().await;
    let at = (c.0 as f64 - ox, c.1 as f64 - oy);
    page.drag_canvas_with(0, at, (at.0 - 220.0, at.1), Some(ALT))
        .await;
    let orbited = page.observe().await;
    assert!(
        dist3(orbited.eye, o.eye) > 1.0,
        "the orbit didn't move the camera"
    );
    assert!(
        (orbited.eye.z - o.eye.z).abs() < 1e-6,
        "orbit changed height at survey scale: {} -> {}",
        o.eye.z,
        orbited.eye.z
    );
    page.close().await;
}

impl Page {
    async fn text(&self, id: &str) -> String {
        self.js(&format!(
            "return document.getElementById('{id}').textContent"
        ))
        .await
        .as_str()
        .unwrap_or_default()
        .to_string()
    }

    /// Pixels close to the 3D selection color.
    /// Pixels in the selection's magenta (wash or ink), a hue nothing else in the scene uses.
    /// Texts of the visible dimension labels over the viewport.
    async fn dimension_labels(&self) -> Value {
        self.js("return [...document.querySelectorAll('#dimensions .dim-label')].filter(e => !e.hidden).map(e => e.textContent)")
            .await
    }

    /// Pixels in the selection's black outline ink (darker than any other line).
    async fn selection_ink_pixels(&self) -> usize {
        let (_, _, rgba) = self.canvas_rgba().await;
        rgba.chunks(4)
            .filter(|p| p[0].max(p[1]).max(p[2]) < 50)
            .count()
    }

    /// Magenta pixels: a colored selection wash (there should be none).
    async fn magenta_pixels(&self) -> usize {
        let (_, _, rgba) = self.canvas_rgba().await;
        rgba.chunks(4)
            .filter(|p| {
                let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
                r > 120 && r > g + 60 && b > g + 30
            })
            .count()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn entity_panel_lists_selects_and_highlights() {
    let page = open().await;
    let names = page
        .js("return [...document.querySelectorAll('#entity-list .name')].map(n => n.textContent)")
        .await;
    let names: Vec<String> = serde_json::from_value(names).unwrap();
    assert_eq!(names.len(), 73);
    assert_eq!(
        names[0], "Foundation slab",
        "groups and rows are in installation order"
    );
    assert_eq!(names.last().unwrap(), "Supply air shaft");
    // Each row leads with its type's icon: no install numbers, status dots or summary line.
    let kinds = page
        .js("return [...document.querySelectorAll('#entity-list li[data-id] .kind')].map(k => k.dataset.kind)")
        .await;
    let kinds: Vec<String> = serde_json::from_value(kinds).unwrap();
    assert_eq!(kinds.len(), 73, "every row shows its type");
    assert_eq!(kinds[0], "footing");
    assert_eq!(kinds.last().unwrap(), "duct");
    assert_eq!(
        page.js("return document.querySelectorAll('#entity-list .seq, #entity-list .dot, #entity-summary').length")
            .await,
        json!(0)
    );
    let colors = page
        .js("return new Set([...document.querySelectorAll('#entity-list .kind')].map(k => getComputedStyle(k).color)).size")
        .await;
    assert!(
        colors.as_u64().unwrap() >= 10,
        "types differ by color: {colors}"
    );
    let width = page
        .js("return document.querySelector('#entity-list .kind svg').getBoundingClientRect().width")
        .await;
    assert!(
        width.as_f64().unwrap() >= 12.0,
        "the icon is drawn: {width}"
    );
    let unselected_ink = page.selection_ink_pixels().await;

    // Select the roof plant by clicking its row.
    let row = page
        .driver
        .find(By::XPath(
            "//ol[@id='entity-list']//li[.//span[@class='name' and text()='Roof plant']]//button",
        ))
        .await
        .unwrap();
    row.click().await.unwrap();
    page.frames(3).await;
    assert_eq!(
        page.js("return document.getElementById('entity-detail').hidden")
            .await,
        json!(false)
    );
    let detail = page.text("entity-detail").await;
    for expected in ["Roof plant", "of 73", "In place"] {
        assert!(
            detail.contains(expected),
            "detail is missing {expected:?}: {detail}"
        );
    }
    // Details are editable fields.
    assert_eq!(page.field("material").await, "Packaged rooftop air handler");
    assert_eq!(page.field("cost").await, "85000");
    assert_eq!(
        page.js("return window.__basil.highlight()").await,
        json!(46)
    );
    let ink = page.selection_ink_pixels().await;
    assert!(
        ink > unselected_ink + 40,
        "the selection isn't outlined in 3D: {unselected_ink} -> {ink} black pixels"
    );
    assert_eq!(page.magenta_pixels().await, 0, "outlined, not filled");
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/e2e");
    std::fs::create_dir_all(&out).unwrap();
    let shot = page.driver.screenshot_as_png().await.unwrap();
    std::fs::write(out.join("entity-panel.png"), shot).unwrap();
    // Selecting moves the orbit pivot to the entity, without moving the camera.
    let center = glam::DVec3::new(-6.0, -2.0, 0.1 + 12.0 + 1.25);
    let selected = page.observe().await;
    assert!(
        dist3(selected.pivot, center) < 1e-9,
        "pivot {:?} is not the roof plant center",
        selected.pivot
    );

    // Zoom to frames it.
    page.driver
        .find(By::Id("detail-zoom"))
        .await
        .unwrap()
        .click()
        .await
        .unwrap();
    page.frames(2).await;
    let zoomed = page.observe().await;
    assert!(
        zoomed.pivot_distance() < selected.pivot_distance() / 2.0,
        "zoom-to did not move closer"
    );

    // Clearing the selection removes the highlight.
    page.driver
        .find(By::Id("detail-close"))
        .await
        .unwrap()
        .click()
        .await
        .unwrap();
    page.frames(3).await;
    assert_eq!(
        page.js("return window.__basil.highlight()").await,
        Value::Null
    );
    assert_eq!(
        page.js("return document.getElementById('entity-detail').hidden")
            .await,
        json!(true)
    );
    let ink = page.selection_ink_pixels().await;
    assert!(
        ink <= unselected_ink + 10,
        "the outline goes with the selection: {unselected_ink} -> {ink}"
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn space_plays_and_pauses_the_schedule() {
    let page = open().await;
    let time = || async {
        page.js("return window.__basil.time()")
            .await
            .as_f64()
            .unwrap()
    };
    let space = json!([{
        "type": "key", "id": "keyboard",
        "actions": [{ "type": "keyDown", "value": " " }, { "type": "keyUp", "value": " " }]
    }]);

    // Start from day 0. The viewer opens 40 schedule days (2 s of playback) before the end, and
    // each frame plays its own duration (up to 0.1 s). Headless Chrome rendering in software
    // plays back at 10-20 fps, slower on a busy CI runner, so the ~22 frames below could reach
    // the end, which stops playback by design.
    page.ruler().await.send_keys(Key::Home).await.unwrap();
    page.frames(1).await;

    // Give a button keyboard focus first: Space must play, not "click" that button too (it
    // would open the bottom slot's menu of panels).
    let menu_open = "return !document.getElementById('dock-menu').hidden";
    page.js("document.querySelector('#dock-bottom .dock-kind').focus(); return 0")
        .await;

    let t0 = time().await;
    page.actions(space.clone()).await;
    page.frames(20).await;
    let t1 = time().await;
    assert!(t1 > t0, "Space did not start playback ({t0} -> {t1})");
    assert_eq!(
        page.js(menu_open).await,
        json!(false),
        "Space also clicked the focused button"
    );

    page.actions(space).await;
    let t2 = time().await;
    page.frames(20).await;
    assert_eq!(time().await, t2, "Space did not pause playback");
    page.close().await;
}

impl Page {
    async fn press(&self, key: &str) {
        self.actions(json!([{
            "type": "key", "id": "keyboard",
            "actions": [{ "type": "keyDown", "value": key }, { "type": "keyUp", "value": key }]
        }]))
        .await;
    }

    /// Move the pointer (no buttons) to a canvas-relative CSS position.
    async fn hover(&self, x: f64, y: f64) {
        let origin = self.js("const r = document.getElementById('viewport').getBoundingClientRect(); return [r.left, r.top]").await;
        let (ox, oy) = (origin[0].as_f64().unwrap(), origin[1].as_f64().unwrap());
        self.actions(json!([{
            "type": "pointer", "id": "mouse", "parameters": { "pointerType": "mouse" },
            "actions": [{ "type": "pointerMove", "x": (ox + x).round() as i64, "y": (oy + y).round() as i64, "origin": "viewport" }]
        }]))
        .await;
    }

    async fn view_mode(&self) -> String {
        self.js("return window.__basil.viewMode()")
            .await
            .as_str()
            .unwrap()
            .to_string()
    }

    async fn save_screenshot(&self, name: &str) {
        let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/e2e");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(
            out.join(name),
            self.driver.screenshot_as_png().await.unwrap(),
        )
        .unwrap();
    }

    /// Pixels with clearly saturated color (not grays).
    async fn saturated_pixels(&self) -> usize {
        let (_, _, rgba) = self.canvas_rgba().await;
        rgba.chunks(4)
            .filter(|p| p[..3].iter().max().unwrap() - p[..3].iter().min().unwrap() > 60)
            .count()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn display_switcher_and_hotkeys_select_modes() {
    let page = open().await;
    assert_eq!(page.view_mode().await, "inspect");
    for want in ["render", "wireframe", "inspect"] {
        page.click_css(&format!("#display [data-mode={want}]"))
            .await;
        assert_eq!(page.view_mode().await, want, "the switcher picks {want}");
        assert_eq!(
            page.js(&format!(
                "return document.querySelector('#display [data-mode={want}]').getAttribute('aria-pressed')"
            ))
            .await,
            json!("true"),
            "and shows it"
        );
    }
    for (keys, want) in [
        (&[SHIFT, "1"][..], "wireframe"),
        (&[SHIFT, "3"], "render"),
        (&[SHIFT, "2"], "inspect"),
        (&["v"], "render"),
        (&["v"], "wireframe"),
        (&["2"], "wireframe"),
    ] {
        page.chord(keys).await;
        assert_eq!(page.view_mode().await, want, "after pressing {keys:?}");
    }
    assert_eq!(
        page.js("return document.querySelector('#display [data-mode=wireframe]').getAttribute('aria-pressed')")
            .await,
        json!("true")
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn wireframe_colors_faces_by_system() {
    let page = open().await;
    page.chord(&[SHIFT, "1"]).await;
    assert_eq!(
        page.js("return document.getElementById('legend').hidden")
            .await,
        json!(true)
    );
    page.save_screenshot("wireframe.png").await;
    let plain = page.saturated_pixels().await;

    page.press("c").await;
    page.frames(2).await;
    assert_eq!(
        page.js("return window.__basil.colorBy()").await,
        json!(true)
    );
    let legend = page.text("legend").await;
    for system in [
        "Structural",
        "Domestic cold water",
        "Domestic hot water",
        "Sanitary waste",
        "HVAC",
        "Electrical",
        "Architectural",
        "Temporary works",
    ] {
        assert!(
            legend.contains(system),
            "legend is missing {system}: {legend}"
        );
    }
    page.save_screenshot("wireframe-systems.png").await;
    let colored = page.saturated_pixels().await;
    assert!(
        colored > plain * 2 + 500,
        "system colors not visible: {plain} -> {colored} saturated pixels"
    );

    // C again returns to plain wireframe.
    page.press("c").await;
    assert_eq!(
        page.js("return document.getElementById('legend').hidden")
            .await,
        json!(true)
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn clicking_pins_details_and_alt_shows_dimensions() {
    let page = open().await;
    // Collapse the timeline for a taller viewport and step in toward the roof plant: from the
    // default view, its 2.5 m height is otherwise too short on screen to be dimensioned
    // (dimensions under 16 px are left out).
    page.press("l").await;
    page.zoom_toward("Roof plant").await;
    page.zoom_toward("Roof plant").await;
    let at = page
        .js("return window.__basil.screenOf('Roof plant')")
        .await;
    let (x, y, id) = (
        at[0].as_f64().unwrap(),
        at[1].as_f64().unwrap(),
        at[2].clone(),
    );
    let tooltip_hidden = "return document.getElementById('tooltip').hidden";
    // Hovering marks it in the panel, but shows no details or dimensions.
    page.hover(x, y).await;
    page.frames(2).await;
    assert_eq!(page.js("return window.__basil.hover()").await, id);
    let row = page.js("return document.querySelector('#entity-list li[data-hovered=\"true\"] .name').textContent").await;
    assert_eq!(row, json!("Roof plant"), "the panel row follows the hover");
    assert_eq!(
        page.js(tooltip_hidden).await,
        json!(true),
        "no details on hover"
    );
    assert_eq!(
        page.dimension_labels().await,
        json!([]),
        "no dimensions on hover"
    );

    // Clicking pins its details (and no dimensions).
    page.click_canvas(x, y).await;
    page.frames(2).await;
    assert_eq!(page.js("return window.__basil.highlight()").await, id);
    assert_eq!(page.js(tooltip_hidden).await, json!(false));
    assert_eq!(
        page.dimension_labels().await,
        json!([]),
        "a click shows no dimensions"
    );
    let tip = page.text("tooltip").await;
    for expected in [
        "Roof plant",
        "HVAC",
        "Cost $85,000",
        "Placement #",
        "of 73",
        "In place",
    ] {
        assert!(
            tip.contains(expected),
            "details are missing {expected:?}: {tip}"
        );
    }
    // Holding ⌥ over it dimensions it: width, depth, height, drawn in 3D and labeled, in
    // DotGothic16 (loaded, not a fallback).
    page.key(ALT, true).await;
    page.frames(2).await;
    let dims = json!(["6.00 m", "5.00 m", "2.50 m"]);
    assert_eq!(page.js("return window.__basil.dimensions()").await, dims);
    assert_eq!(
        page.dimension_labels().await,
        dims,
        "dimension text on screen"
    );
    assert_eq!(
        page.js("return document.fonts.ready.then(() => [getComputedStyle(document.querySelector('.dim-label')).fontFamily.replaceAll('\"', '').split(',')[0], document.fonts.check('16px DotGothic16')])")
            .await,
        json!(["DotGothic16", true]),
        "dimension labels are set in DotGothic16, and it loaded"
    );
    assert_eq!(page.magenta_pixels().await, 0, "outlined, not filled");
    page.save_screenshot("inspect-selected.png").await;
    // Let go of ⌥: gone.
    page.key(ALT, false).await;
    page.frames(2).await;
    assert_eq!(page.dimension_labels().await, json!([]), "⌥ let go");

    // The details stay pinned while the pointer goes elsewhere (onto the entity window)...
    let over_panel = page
        .js("return document.getElementById('dock-right').getBoundingClientRect().left - document.getElementById('viewport').getBoundingClientRect().left + 60")
        .await
        .as_f64()
        .unwrap();
    page.hover(over_panel, y).await;
    page.frames(2).await;
    assert_eq!(page.js(tooltip_hidden).await, json!(false), "pinned");

    // ...follow the schedule (scrubbed back, it's not installed yet)...
    page.press("l").await; // expand the timeline to scrub it
    page.ruler().await.send_keys(Key::Home).await.unwrap();
    page.frames(2).await;
    let tip = page.text("tooltip").await;
    assert!(
        tip.contains("Roof plant") && tip.contains("Not yet installed"),
        "pinned details follow the date: {tip}"
    );

    // ...and go with the selection.
    page.press("\u{E00C}").await; // Escape
    page.frames(2).await;
    assert_eq!(
        page.js("return window.__basil.highlight()").await,
        Value::Null
    );
    assert_eq!(page.js(tooltip_hidden).await, json!(true));
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn selection_details_in_every_mode() {
    let page = open().await;
    page.press("l").await; // a taller viewport (see clicking_pins_details_and_dimensions)
    page.zoom_toward("Roof plant").await;
    page.zoom_toward("Roof plant").await;
    let at = page
        .js("return window.__basil.screenOf('Roof plant')")
        .await;
    let (x, y) = (at[0].as_f64().unwrap(), at[1].as_f64().unwrap());
    page.click_canvas(x, y).await;
    for (key, mode) in [("1", "wireframe"), ("3", "render")] {
        page.chord(&[SHIFT, key]).await;
        page.hover(x + 400.0, 8.0).await;
        page.frames(2).await;
        assert_eq!(page.view_mode().await, mode);
        assert_eq!(
            page.js("return document.getElementById('tooltip').hidden")
                .await,
            json!(false),
            "{mode}: the selection's details are shown"
        );
        assert!(page.text("tooltip").await.contains("Roof plant"));
        // ⌥ over it: its dimensions.
        page.hover(x, y).await;
        page.key(ALT, true).await;
        page.frames(2).await;
        assert_eq!(
            page.dimension_labels().await,
            json!(["6.00 m", "5.00 m", "2.50 m"]),
            "{mode}: ⌥ dimensions it"
        );
        page.save_screenshot(&format!("{mode}-selected.png")).await;
        page.key(ALT, false).await;
    }
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn render_mode_is_a_shaded_drawing_on_paper() {
    let page = open().await;
    let (w, h, inspect) = page.canvas_rgba().await;
    page.chord(&[SHIFT, "3"]).await;
    page.frames(3).await;
    page.save_screenshot("render.png").await;
    let (_, _, lit) = page.canvas_rgba().await;
    let px = |img: &[u8], x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        [img[i], img[i + 1], img[i + 2]]
    };
    // Still paper at the top: warm off-white, no sky.
    let top = px(&lit, w / 2, 2);
    assert!(
        top.iter().all(|c| *c > 200) && top[0] >= top[2],
        "top of the frame should be paper, got {top:?}"
    );
    // Shading and hatching make it differ from the inspect drawing.
    let changed = inspect
        .chunks(4)
        .zip(lit.chunks(4))
        .filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 12))
        .count();
    assert!(
        changed > (w * h / 50) as usize,
        "render mode should look different from inspect ({changed} pixels changed)"
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn settings_switch_the_theme_and_remember_it() {
    let page = open().await;
    let data_theme = "return document.documentElement.dataset.theme";
    // The stage fills the page behind the floating windows.
    let page_bg = "return getComputedStyle(document.querySelector('.stage')).backgroundColor";
    let menu_hidden = "return document.getElementById('settings-menu').hidden";
    let checked = |id: &str| {
        format!(
            "return document.querySelector('[data-theme-choice={id}]').getAttribute('aria-checked')"
        )
    };
    // The share of the uncovered view that is exactly `c`.
    let share = |img: &[u8], c: [u8; 3]| {
        let n = img.chunks(4).filter(|p| p[..3] == c).count();
        n as f64 / (img.len() / 4) as f64
    };

    // Pure white at first: the drawing's paper and the page behind the windows.
    assert_eq!(page.hook("theme()").await, json!("light"));
    assert_eq!(page.js(data_theme).await, json!("light"));
    assert_eq!(page.js(page_bg).await, json!("rgb(255, 255, 255)"));
    let (_, _, img) = page.canvas_rgba().await;
    let white = share(&img, [255, 255, 255]);
    assert!(white > 0.2, "only {white:.2} of the view is pure white");

    // File → Settings → Dark: the drawing and the panels both.
    page.click_css("#file").await;
    page.click_css("#settings").await;
    assert_eq!(
        page.js("return document.getElementById('file-menu').hidden")
            .await,
        json!(true),
        "the File menu gives way to the settings"
    );
    assert_eq!(page.js(menu_hidden).await, json!(false));
    assert_eq!(page.js(&checked("light")).await, json!("true"));
    page.click_css("[data-theme-choice=dark]").await;
    assert_eq!(page.hook("theme()").await, json!("dark"));
    assert_eq!(page.js(data_theme).await, json!("dark"));
    assert_eq!(page.js(page_bg).await, json!("rgb(22, 24, 28)"));
    assert_eq!(page.js(&checked("dark")).await, json!("true"));
    assert_eq!(page.js(&checked("light")).await, json!("false"));
    page.frames(3).await;
    let (_, _, img) = page.canvas_rgba().await;
    let dark = share(&img, [22, 24, 28]);
    // The sample site fills most of the view; around it is the sheet.
    assert!(dark > 0.1, "only {dark:.2} of the view is the dark sheet");
    assert!(
        share(&img, [255, 255, 255]) < 0.01,
        "white left on the dark sheet"
    );
    page.save_screenshot("theme-dark.png").await;

    // Remembered across a reload.
    page.driver.refresh().await.unwrap();
    page.wait_ready().await;
    assert_eq!(page.hook("theme()").await, json!("dark"));
    assert_eq!(page.hook("themePreference()").await, json!("dark"));
    assert_eq!(page.js(data_theme).await, json!("dark"));

    // Paper is the natural sheet; System follows the computer (light in headless Chrome).
    page.click_css("#file").await;
    page.click_css("#settings").await;
    page.click_css("[data-theme-choice=paper]").await;
    assert_eq!(page.hook("theme()").await, json!("paper"));
    assert_eq!(page.js(page_bg).await, json!("rgb(247, 247, 244)"));
    page.click_css("[data-theme-choice=system]").await;
    assert_eq!(page.hook("themePreference()").await, json!("system"));
    let system = page
        .js("return matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'")
        .await;
    assert_eq!(page.hook("theme()").await, system);
    page.click_css("[data-theme-choice=light]").await;
    assert_eq!(page.hook("theme()").await, json!("light"));
    // Esc closes the menu.
    page.press(ESCAPE).await;
    assert_eq!(page.js(menu_hidden).await, json!(true));
    page.close().await;
}

// ------------------------------------------------------------------ edit tools

const CONTROL: &str = "\u{E009}";
const SHIFT: &str = "\u{E008}";
const ALT: &str = "\u{E00A}";
const ESCAPE: &str = "\u{E00C}";

impl Page {
    /// One wheel step in toward an element (the cursor point becomes the pivot).
    async fn zoom_toward(&self, name: &str) {
        let at = self
            .js(&format!("return window.__basil.screenOf('{name}')"))
            .await;
        let (ox, oy) = self.canvas_origin().await;
        let (x, y) = (
            (ox + at[0].as_f64().unwrap()).round() as i64,
            (oy + at[1].as_f64().unwrap()).round() as i64,
        );
        self.actions(json!([{
            "type": "wheel", "id": "wheel",
            "actions": [{ "type": "scroll", "x": x, "y": y, "deltaX": 0, "deltaY": -120, "origin": "viewport" }]
        }]))
        .await;
    }

    async fn canvas_origin(&self) -> (f64, f64) {
        let o = self.js("const r = document.getElementById('viewport').getBoundingClientRect(); return [r.left, r.top]").await;
        (o[0].as_f64().unwrap(), o[1].as_f64().unwrap())
    }

    async fn pose(&self, name: &str) -> basil_core::Pose {
        serde_json::from_value(
            self.js(&format!("return window.__basil.pose('{name}')"))
                .await,
        )
        .unwrap()
    }

    /// Canvas-relative screen point on the selected entity's gizmo, plus the arm length.
    /// Whether the element with this id is hidden.
    async fn hidden(&self, id: &str) -> bool {
        self.js(&format!("return document.getElementById('{id}').hidden"))
            .await
            .as_bool()
            .unwrap()
    }

    async fn handle_point(&self, handle: &str, along: f64) -> (f64, f64, f64) {
        let v = self
            .js(&format!(
                "return window.__basil.handlePoint('{handle}', {along})"
            ))
            .await;
        (
            v[0].as_f64().unwrap(),
            v[1].as_f64().unwrap(),
            v[2].as_f64().unwrap(),
        )
    }

    async fn click_canvas(&self, x: f64, y: f64) {
        let (ox, oy) = self.canvas_origin().await;
        self.actions(json!([{
            "type": "pointer", "id": "mouse", "parameters": { "pointerType": "mouse" },
            "actions": [
                { "type": "pointerMove", "x": (ox + x).round() as i64, "y": (oy + y).round() as i64, "origin": "viewport" },
                { "type": "pointerDown", "button": 0 }, { "type": "pointerUp", "button": 0 }
            ]
        }]))
        .await;
    }

    /// Drag with the primary button between canvas-relative points, optionally holding Shift.
    /// Drag on the canvas, with nothing held.
    async fn drag_canvas(&self, from: (f64, f64), to: (f64, f64)) {
        self.drag_canvas_with(0, from, to, None).await;
    }

    /// Turn snapping on with its button (it starts off).
    async fn turn_snapping_on(&self) {
        assert_eq!(self.hook("snapping()").await, json!(false));
        self.click_css("#snapping").await;
        assert_eq!(self.hook("snapping()").await, json!(true));
    }

    /// Drag with `button` (0 left, 1 middle, 2 right) between canvas points, with a modifier
    /// key held across it.
    async fn drag_canvas_with(
        &self,
        button: u8,
        from: (f64, f64),
        to: (f64, f64),
        held: Option<&str>,
    ) {
        let (ox, oy) = self.canvas_origin().await;
        let at = |p: (f64, f64)| ((ox + p.0).round() as i64, (oy + p.1).round() as i64);
        let (a, b) = (at(from), at(to));
        let pointer = json!({
            "type": "pointer", "id": "mouse", "parameters": { "pointerType": "mouse" },
            "actions": [
                { "type": "pointerMove", "x": a.0, "y": a.1, "origin": "viewport" },
                { "type": "pointerDown", "button": button },
                { "type": "pointerMove", "x": b.0, "y": b.1, "origin": "viewport", "duration": 250 },
                { "type": "pointerUp", "button": button }
            ]
        });
        match held {
            // Key and pointer sources advance tick by tick: the key is held across the drag.
            Some(key) => {
                let keys = json!({
                    "type": "key", "id": "keyboard",
                    "actions": [
                        { "type": "keyDown", "value": key }, { "type": "pause" }, { "type": "pause" },
                        { "type": "keyUp", "value": key }
                    ]
                });
                self.actions(json!([keys, pointer])).await;
            }
            None => self.actions(json!([pointer])).await,
        }
    }

    /// Press (`true`) or let go of a key, leaving it so between calls.
    async fn key(&self, key: &str, down: bool) {
        let kind = if down { "keyDown" } else { "keyUp" };
        self.actions(json!([{
            "type": "key", "id": "keyboard",
            "actions": [{ "type": kind, "value": key }]
        }]))
        .await;
    }

    /// An element's corners on screen (canvas px), and their bounding box.
    async fn screen_box(&self, name: &str) -> [f64; 4] {
        let p = self.pose(name).await;
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for i in 0..8 {
            let s = |bit: u32| if i & (1 << bit) == 0 { -0.5 } else { 0.5 };
            let corner = p.origin + p.rotation * (p.size * DVec3::new(s(0), s(1), s(2)));
            let (x, y) = self.screen_of_point(corner).await;
            b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
        }
        b
    }

    /// Press on the canvas and leave the button down (finish with `release`).
    async fn press_canvas(&self, at: (f64, f64)) {
        let (ox, oy) = self.canvas_origin().await;
        self.actions(json!([{
            "type": "pointer", "id": "mouse", "parameters": { "pointerType": "mouse" },
            "actions": [
                { "type": "pointerMove", "x": (ox + at.0).round() as i64, "y": (oy + at.1).round() as i64, "origin": "viewport" },
                { "type": "pointerDown", "button": 0 }
            ]
        }]))
        .await;
    }

    /// Move the pointer over the canvas (buttons as they are).
    async fn move_canvas(&self, to: (f64, f64)) {
        let (ox, oy) = self.canvas_origin().await;
        self.actions(json!([{
            "type": "pointer", "id": "mouse", "parameters": { "pointerType": "mouse" },
            "actions": [
                { "type": "pointerMove", "x": (ox + to.0).round() as i64, "y": (oy + to.1).round() as i64, "origin": "viewport", "duration": 30 }
            ]
        }]))
        .await;
    }

    async fn release(&self) {
        self.actions(json!([{
            "type": "pointer", "id": "mouse", "parameters": { "pointerType": "mouse" },
            "actions": [{ "type": "pointerUp", "button": 0 }]
        }]))
        .await;
    }

    async fn click_css(&self, css: &str) {
        self.driver
            .find(By::Css(css))
            .await
            .unwrap_or_else(|e| panic!("{css}: {e}"))
            .click()
            .await
            .unwrap();
        self.frames(1).await;
    }

    /// The world point under a viewport position (`window.__basil.pick`).
    async fn pick_point(&self, (x, y): (f64, f64)) -> DVec3 {
        let p: [f64; 3] = serde_json::from_value(
            self.js(&format!("return window.__basil.pick({x}, {y})"))
                .await,
        )
        .unwrap();
        DVec3::from(p)
    }

    /// The screen vector (px) from where `from` draws to where `to` does.
    async fn screen_span(&self, (from, to): (DVec3, DVec3)) -> (f64, f64) {
        let (a, b) = (
            self.screen_of_point(from).await,
            self.screen_of_point(to).await,
        );
        (b.0 - a.0, b.1 - a.1)
    }

    async fn screen_of_point(&self, p: DVec3) -> (f64, f64) {
        let v = self
            .hook(&format!("screenOfPoint({}, {}, {})", p.x, p.y, p.z))
            .await;
        (v[0].as_f64().unwrap(), v[1].as_f64().unwrap())
    }

    async fn chord(&self, keys: &[&str]) {
        let mut actions: Vec<Value> = keys
            .iter()
            .map(|k| json!({ "type": "keyDown", "value": k }))
            .collect();
        actions.extend(
            keys.iter()
                .rev()
                .map(|k| json!({ "type": "keyUp", "value": k })),
        );
        self.actions(json!([{ "type": "key", "id": "keyboard", "actions": actions }]))
            .await;
    }

    async fn select_by_click(&self, name: &str) {
        let at = self
            .js(&format!("return window.__basil.screenOf('{name}')"))
            .await;
        self.click_canvas(at[0].as_f64().unwrap(), at[1].as_f64().unwrap())
            .await;
    }

    /// Select an element and take up the Move tool (2).
    async fn move_by_click(&self, name: &str) {
        self.select_by_click(name).await;
        self.press("2").await;
    }

    async fn disabled(&self, id: &str) -> bool {
        self.js(&format!("return document.getElementById('{id}').disabled"))
            .await
            == json!(true)
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn click_selects_in_the_viewport_and_escape_clears() {
    let page = open().await;
    page.select_by_click("Roof plant").await;
    assert_eq!(
        page.js("return window.__basil.highlight()").await,
        json!(46)
    );
    assert!(page.text("entity-detail").await.contains("Roof plant"));
    page.press(ESCAPE).await;
    assert_eq!(
        page.js("return window.__basil.highlight()").await,
        Value::Null
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn move_tool_drags_along_an_axis_with_undo_and_snapping() {
    let page = open().await;
    page.move_by_click("Roof plant").await;
    let before = page.pose("Roof plant").await;
    let from = page.handle_point("x", 0.0).await;
    let to = page.handle_point("x", 3.0).await;
    page.drag_canvas((from.0, from.1), (to.0, to.1)).await;
    let after = page.pose("Roof plant").await;
    let dx = after.origin.x - before.origin.x;
    assert!((dx - 3.0).abs() < 0.3, "moved {dx} m along X, expected ~3");
    assert_eq!(
        (after.origin.y, after.origin.z),
        (before.origin.y, before.origin.z),
        "X arrow moved off-axis"
    );
    assert_eq!((after.rotation, after.size), (before.rotation, before.size));
    page.save_screenshot("move-tool.png").await;

    page.chord(&[CONTROL, "z"]).await;
    assert_eq!(
        page.pose("Roof plant").await,
        before,
        "undo restores the exact pose"
    );
    page.chord(&[CONTROL, SHIFT, "z"]).await;
    assert_eq!(page.pose("Roof plant").await, after, "redo re-applies it");

    // With snapping on, a move clicks onto another element's snap point if one is in reach,
    // else goes in 0.1 m steps.
    page.turn_snapping_on().await;
    let from = page.handle_point("y", 0.0).await;
    let to = page.handle_point("y", 1.87).await;
    page.press_canvas((from.0, from.1)).await;
    page.move_canvas((to.0, to.1)).await;
    let object_snap = page.hook("snap()").await;
    // Mid-drag, the readout beside the pointer says how far it has gone.
    page.frames(2).await;
    let readout = page.hook("readout()").await;
    let shown = !page.hidden("gizmo-readout").await;
    page.release().await;
    page.frames(2).await;
    assert!(
        readout.as_str().is_some_and(|t| t.starts_with("Y ")),
        "readout {readout}"
    );
    assert!(shown, "the readout is shown while dragging");
    assert!(page.hook("readout()").await.is_null());
    assert!(page.hidden("gizmo-readout").await, "and hidden after");
    let snapped = page.pose("Roof plant").await;
    let dy = (snapped.origin.y - after.origin.y) * 10.0;
    assert!(
        !object_snap.is_null() || ((dy - dy.round()).abs() < 1e-6 && dy.abs() > 0.5),
        "snapped move {} m is not a multiple of 0.1",
        dy / 10.0
    );
    assert_eq!(
        (snapped.origin.x, snapped.origin.z),
        (after.origin.x, after.origin.z),
        "Y arrow moved off-axis"
    );

    page.close().await;
}

/// 1 selects, and shows what an element is; 2, 3 and 4 move, rotate and scale it, without the
/// details card in the way.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn number_keys_pick_the_tool_and_only_select_shows_details() {
    let page = open().await;
    let pressed = "return [...document.querySelectorAll('.tools [aria-pressed=true]')].map(b => b.dataset.tool)";
    assert_eq!(page.js(pressed).await, json!(["select"]), "at first");
    page.select_by_click("Roof plant").await;
    page.frames(2).await;
    assert!(!page.hidden("tooltip").await);
    page.save_screenshot("select-tool.png").await;
    for (key, tool) in [("2", "move"), ("3", "rotate"), ("4", "scale")] {
        page.press(key).await;
        page.frames(2).await;
        assert_eq!(page.js(pressed).await, json!([tool]));
        assert!(page.hidden("tooltip").await, "{tool}: no details card");
        // Still selected, and in the entity window.
        assert_eq!(page.hook("selectionName()").await, json!("Roof plant"));
        assert!(page.text("entity-detail").await.contains("Roof plant"));
    }
    page.press("1").await;
    page.frames(2).await;
    assert_eq!(page.js(pressed).await, json!(["select"]));
    assert!(!page.hidden("tooltip").await);
    // Picking a tool puts Insert away.
    page.click_css("#insert").await;
    page.click_css("#catalog [data-asset=block]").await;
    assert_eq!(page.hook("inserting()").await, json!(true));
    page.click_css("#tool-move").await;
    assert_eq!(page.hook("inserting()").await, json!(false));
    assert_eq!(page.js(pressed).await, json!(["move"]));
    page.close().await;
}

/// Nothing snaps until it is asked to: the magnet button, M, or Ctrl held for a moment.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn snapping_is_off_until_it_is_turned_on() {
    let page = open().await;
    page.move_by_click("Roof plant").await;
    let pressed = "return document.getElementById('snapping').getAttribute('aria-pressed')";
    assert_eq!(page.js(pressed).await, json!("false"));
    let start = page.pose("Roof plant").await.origin;
    // Up along Z, clear of everything else, to a height off the grid.
    let from = page.handle_point("z", 0.0).await;
    let to = page.handle_point("z", 2.05).await;
    let stepped = |z: f64| ((z - start.z) * 10.0 - ((z - start.z) * 10.0).round()).abs() < 1e-6;
    let z = async || page.pose("Roof plant").await.origin.z;
    page.press_canvas((from.0, from.1)).await;
    page.move_canvas((to.0, to.1)).await;
    let free = z().await;
    assert!(free - start.z > 1.5 && !stepped(free), "{free}");
    // Ctrl, the pointer still: it steps while the key is down.
    page.key(CONTROL, true).await;
    let held = z().await;
    assert!(stepped(held) && held != free, "{held}");
    page.key(CONTROL, false).await;
    assert_eq!(z().await, free);
    // M turns it on in the middle of the drag, and the button shows it.
    page.press("m").await;
    page.frames(2).await;
    assert_eq!(page.js(pressed).await, json!("true"));
    assert_eq!(z().await, held);
    page.save_screenshot("snapping-on.png").await;
    page.release().await;
    page.click_css("#snapping").await;
    page.frames(2).await;
    assert_eq!(page.js(pressed).await, json!("false"));
    assert_eq!(z().await, held, "turning it off moves nothing");
    page.close().await;
}

/// As in Blender: X, Y or Z locks a move under way to that axis, and with Shift to the plane
/// across it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn a_move_locks_to_a_plane_or_axis_with_the_keyboard() {
    let page = open().await;
    page.move_by_click("Roof plant").await;
    let before = page.pose("Roof plant").await.origin;
    let moved = async || page.pose("Roof plant").await.origin - before;

    // Take the X arrow and go sideways and down: along X only.
    let from = page.handle_point("x", 0.0).await;
    page.press_canvas((from.0, from.1)).await;
    page.move_canvas((from.0 + 70.0, from.1 + 45.0)).await;
    let along = moved().await;
    assert!(along.x != 0.0 && along.y == 0.0 && along.z == 0.0);

    // Shift+Z: across the ground, at once and as the pointer goes on.
    page.chord(&[SHIFT, "z"]).await;
    let d = moved().await;
    assert!(d.x != 0.0 && d.y != 0.0 && d.z == 0.0, "{d:?}");
    page.move_canvas((from.0 + 20.0, from.1 + 60.0)).await;
    let on = moved().await;
    assert!(on != d && on.y != 0.0 && on.z == 0.0, "{on:?}");
    let readout = page.hook("readout()").await;
    let text = readout.as_str().unwrap();
    assert!(text.contains('X') && text.contains('Y') && !text.contains('Z'));
    page.save_screenshot("move-locked.png").await;

    // Z alone: up and down, without opening the display wheel that Z is for otherwise.
    page.press("z").await;
    let d = moved().await;
    assert!(d.x == 0.0 && d.y == 0.0 && d.z != 0.0, "{d:?}");
    assert_eq!(
        page.hook("wheelOpen()").await,
        json!(false),
        "the wheel stays shut"
    );
    // Z again lets go of it: back along the arrow.
    page.press("z").await;
    let d = moved().await;
    assert!(d.x != 0.0 && d.y == 0.0 && d.z == 0.0, "{d:?}");
    page.release().await;

    // One step to undo, and Z is the wheel's again.
    page.chord(&[CONTROL, "z"]).await;
    assert_eq!(moved().await, DVec3::ZERO);
    page.press("z").await;
    assert_eq!(page.hook("wheelOpen()").await, json!(true));
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn rotate_and_scale_tools() {
    let page = open().await;
    page.move_by_click("Roof plant").await;
    let before = page.pose("Roof plant").await;
    page.turn_snapping_on().await;

    page.press("g").await;
    assert_eq!(
        page.js("return window.__basil.tool()").await,
        json!("Rotate")
    );
    assert_eq!(
        page.js("return document.getElementById('tool-rotate').getAttribute('aria-pressed')")
            .await,
        json!("true")
    );
    page.save_screenshot("rotate-tool.png").await;
    let from = page.handle_point("ring-z", 0.0).await;
    let to = page.handle_point("ring-z", 0.6).await;
    page.drag_canvas((from.0, from.1), (to.0, to.1)).await;
    let turned = page.pose("Roof plant").await;
    let (yaw0, _, _) = before.rotation.to_euler(glam::EulerRot::ZYX);
    let (yaw1, pitch, roll) = turned.rotation.to_euler(glam::EulerRot::ZYX);
    // A ~0.6 rad drag snaps to 30°.
    assert!(
        (yaw1 - yaw0 - std::f64::consts::FRAC_PI_6).abs() < 1e-9,
        "turned {} rad about Z, expected 30° exactly",
        yaw1 - yaw0
    );
    assert!(
        pitch.abs() < 1e-9 && roll.abs() < 1e-9,
        "the Z ring tilted the element"
    );
    assert_eq!(
        (turned.origin, turned.size),
        (before.origin, before.size),
        "rotation is about the center"
    );

    page.press("g").await;
    assert_eq!(
        page.js("return window.__basil.tool()").await,
        json!("Scale")
    );
    let (cx, cy, arm) = page.handle_point("center", 0.0).await;
    let stage = page.screen_of_point(turned.origin).await;
    assert!(
        (stage.0 - cx).hypot(stage.1 - cy) < 1.0,
        "the center point is the element's middle"
    );
    // There is no uniform scaling: the middle is no handle. (A right drag there turns the view
    // and leaves the size; a left drag would draw a selection box.)
    page.drag_canvas_with(2, (cx, cy), (cx + 50.0, cy + 20.0), None)
        .await;
    assert_eq!(page.pose("Roof plant").await.size, turned.size);
    // The +X handle moves the +X face only: the -X face stays where it was.
    let x_face = |p: &basil_core::Pose, side: f64| {
        p.origin + p.rotation * DVec3::X * (side * p.size.x / 2.0)
    };
    let from = page.handle_point("face+x", 0.0).await;
    // A third of an arm (tens of pixels, so whole-pixel pointer positions hardly matter).
    let to = page.handle_point("face+x", 0.3 * arm).await;
    page.drag_canvas((from.0, from.1), (to.0, to.1)).await;
    let scaled = page.pose("Roof plant").await;
    assert!(
        (scaled.size.x - turned.size.x - 0.3 * arm).abs() < 0.06 * arm,
        "stretched X by {}, expected ~{}",
        scaled.size.x - turned.size.x,
        0.3 * arm
    );
    assert_eq!(
        (scaled.size.y, scaled.size.z, scaled.rotation),
        (turned.size.y, turned.size.z, turned.rotation),
        "scale changed other axes"
    );
    assert!(
        (x_face(&scaled, -1.0) - x_face(&turned, -1.0)).length() < 1e-9,
        "the opposite face moved"
    );
    // And the -X handle the -X face, leaving +X where it is.
    let from = page.handle_point("face-x", 0.0).await;
    let to = page.handle_point("face-x", 0.3 * arm).await;
    page.drag_canvas((from.0, from.1), (to.0, to.1)).await;
    let both = page.pose("Roof plant").await;
    assert!(
        (both.size.x - scaled.size.x - 0.3 * arm).abs() < 0.06 * arm,
        "{:?}",
        both.size
    );
    assert!((x_face(&both, 1.0) - x_face(&scaled, 1.0)).length() < 1e-9);
    let shown = page
        .js("return document.querySelector('#entity-detail [data-field=size][data-axis=\"0\"]').value")
        .await;
    assert!(
        (shown.as_str().unwrap().parse::<f64>().unwrap() - both.size.x).abs() < 1e-3,
        "details show the new size: {shown}"
    );
    page.save_screenshot("scale-tool.png").await;
    page.close().await;
}

// ------------------------------------------------------------------ groups, editing, sequence

impl Page {
    /// The value of a property field in the detail editor.
    async fn field(&self, key: &str) -> String {
        self.js(&format!(
            "return document.querySelector('#entity-detail [data-key=\"{key}\"][data-field=prop]').value"
        ))
        .await
        .as_str()
        .unwrap_or_default()
        .to_string()
    }

    /// Replace a detail-editor input's text and commit it with Enter.
    async fn type_into(&self, css: &str, text: &str) {
        // Like a person: focus the field, select what's there, type over it. (WebDriver's
        // clear() blurs the field, which would commit an empty value.)
        self.js(&format!(
            "const i = document.querySelector('{css}'); i.focus(); i.select();"
        ))
        .await;
        let input = self.driver.find(By::Css(css)).await.unwrap();
        input.send_keys(text).await.unwrap();
        input.send_keys(Key::Enter).await.unwrap();
        self.frames(2).await;
    }

    async fn click_row(&self, name: &str) {
        self.driver
            .find(By::XPath(format!(
                "//ol[@id='entity-list']//li[.//span[@class='name' and text()='{name}']]/button"
            )))
            .await
            .unwrap()
            .click()
            .await
            .unwrap();
        self.frames(2).await;
    }

    async fn group_names(&self) -> Vec<String> {
        serde_json::from_value(
            self.js("return [...document.querySelectorAll('#entity-list li.group .group-name')].map(n => n.textContent)")
                .await,
        )
        .unwrap()
    }

    async fn visible_rows(&self) -> u64 {
        self.js("return [...document.querySelectorAll('#entity-list li[data-id]')].filter(r => !r.hidden).length")
            .await
            .as_u64()
            .unwrap()
    }

    async fn hook(&self, call: &str) -> Value {
        self.js(&format!("return window.__basil.{call}")).await
    }

    /// Drag between two client (page) positions with the primary button.
    async fn drag_client(&self, from: (f64, f64), to: (f64, f64)) {
        let r = |v: f64| v.round() as i64;
        self.actions(json!([{
            "type": "pointer", "id": "mouse", "parameters": { "pointerType": "mouse" },
            "actions": [
                { "type": "pointerMove", "x": r(from.0), "y": r(from.1), "origin": "viewport" },
                { "type": "pointerDown", "button": 0 },
                { "type": "pointerMove", "x": r((from.0 + to.0) / 2.0), "y": r((from.1 + to.1) / 2.0), "origin": "viewport", "duration": 120 },
                { "type": "pointerMove", "x": r(to.0), "y": r(to.1), "origin": "viewport", "duration": 120 },
                { "type": "pointerUp", "button": 0 }
            ]
        }]))
        .await;
    }

    async fn click_client(&self, at: (f64, f64)) {
        self.actions(json!([{
            "type": "pointer", "id": "mouse", "parameters": { "pointerType": "mouse" },
            "actions": [
                { "type": "pointerMove", "x": at.0.round() as i64, "y": at.1.round() as i64, "origin": "viewport" },
                { "type": "pointerDown", "button": 0 }, { "type": "pointerUp", "button": 0 }
            ]
        }]))
        .await;
    }

    /// The timeline's ruler (the scrubber), focused.
    async fn ruler(&self) -> WebElement {
        self.js("document.querySelector('#seq-canvas .seq-ruler').focus()")
            .await;
        self.driver
            .find(By::Css("#seq-canvas .seq-ruler"))
            .await
            .unwrap()
    }

    /// Scroll the sequence to two elements, and wait until that is drawn. The browser skips what
    /// is in the elements out of view (`content-visibility` in style.css), so until it draws them
    /// again there is no link handle to press, and a press there grabs the element instead.
    async fn seq_focus(&self, a: &str, b: &str) {
        self.hook(&format!("seqFocus('{a}', '{b}')")).await;
        self.frames(2).await;
    }

    async fn seq_point(&self, name: &str, part: &str) -> (f64, f64) {
        let p = self.hook(&format!("seqPoint('{name}', '{part}')")).await;
        (p[0].as_f64().unwrap(), p[1].as_f64().unwrap())
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn groups_nest_and_elements_move_between_them() {
    let page = open().await;
    let groups = page.group_names().await;
    assert_eq!(
        groups[..7],
        [
            "Substructure",
            "Temporary works",
            "Level 1",
            "Structure",
            "Services",
            "Finishes",
            "Level 2"
        ],
        "nested groups in installation order: {groups:?}"
    );
    assert_eq!(page.visible_rows().await, 73);

    // Collapsing Level 1 hides everything in it (and in its nested groups).
    let caret = "//li[contains(@class,'group')][.//span[@class='group-name' and text()='Level 1']]/button[@class='caret']";
    page.driver
        .find(By::XPath(caret))
        .await
        .unwrap()
        .click()
        .await
        .unwrap();
    page.frames(1).await;
    assert_eq!(page.visible_rows().await, 73 - 21);
    page.driver
        .find(By::XPath(caret))
        .await
        .unwrap()
        .click()
        .await
        .unwrap();
    page.frames(1).await;
    assert_eq!(page.visible_rows().await, 73);

    // A new group (⌘/Ctrl+G), named in place.
    page.chord(&[CONTROL, "g"]).await;
    page.frames(1).await;
    page.type_into("#entity-detail [data-field=group-name]", "Facade")
        .await;
    assert!(page.group_names().await.contains(&"Facade".to_string()));

    // Move the lobby wall into it with the editor's group picker.
    page.click_row("Lobby feature wall").await;
    let picker = page
        .driver
        .find(By::Css("#entity-detail select[data-field=group]"))
        .await
        .unwrap();
    thirtyfour::components::SelectElement::new(&picker)
        .await
        .unwrap()
        .select_by_visible_text("Facade")
        .await
        .unwrap();
    page.frames(2).await;
    assert_eq!(
        page.hook("groupOf('Lobby feature wall')").await,
        json!("Facade")
    );
    page.save_screenshot("groups.png").await;

    // One undo puts it back.
    page.chord(&[CONTROL, "z"]).await;
    assert_eq!(
        page.hook("groupOf('Lobby feature wall')").await,
        json!("Level 1 › Finishes")
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn details_are_editable_and_undoable() {
    let page = open().await;
    page.click_row("Roof plant").await;
    page.type_into(
        "#entity-detail [data-key=material][data-field=prop]",
        "Packaged rooftop unit, 40 t",
    )
    .await;
    assert_eq!(
        page.hook("property('Roof plant', 'material')").await,
        json!("Packaged rooftop unit, 40 t")
    );
    page.type_into("#entity-detail [data-key=cost][data-field=prop]", "90000")
        .await;
    assert_eq!(
        page.hook("property('Roof plant', 'cost')").await,
        json!("$90,000")
    );
    let total = page
        .js("return [...document.querySelectorAll('#entity-list li.group')].find(g => g.querySelector('.group-name').textContent === 'Roof').querySelector('.cost').textContent")
        .await;
    assert_eq!(
        total,
        json!("$153k"),
        "the group total follows the new cost"
    );

    // A new property.
    page.type_into("#entity-detail [data-field=new-key]", "Supplier")
        .await;
    page.type_into("#entity-detail [data-field=new-value]", "Carrier")
        .await;
    assert_eq!(
        page.hook("property('Roof plant', 'supplier')").await,
        json!("Carrier")
    );
    page.save_screenshot("details.png").await;

    // Undo walks back one edit at a time: the new property, then the cost, then the material.
    page.chord(&[CONTROL, "z"]).await;
    page.chord(&[CONTROL, "z"]).await;
    assert_eq!(
        page.hook("property('Roof plant', 'supplier')").await,
        Value::Null
    );
    assert_eq!(
        page.hook("property('Roof plant', 'cost')").await,
        json!("$85,000")
    );
    page.chord(&[CONTROL, "z"]).await;
    assert_eq!(
        page.hook("property('Roof plant', 'material')").await,
        json!("Packaged rooftop air handler")
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn sequence_editor_links_reschedules_and_unlinks() {
    let page = open().await;
    // Open by default: it's the timeline. L collapses its slot and opens it again.
    let collapsed = "return document.getElementById('dock-bottom').classList.contains('collapsed')";
    assert_eq!(page.js(collapsed).await, json!(false));
    page.press("l").await;
    assert_eq!(page.js(collapsed).await, json!(true));
    page.press("l").await;
    assert_eq!(page.js(collapsed).await, json!(false));
    let nodes = page
        .js("return document.querySelectorAll('#seq-canvas .seq-node').length")
        .await;
    assert_eq!(nodes, json!(73));
    // A grid of day cells under the nodes, each node colored by its system, with a legend.
    let cells = page
        .js("return document.querySelectorAll('#seq-canvas .seq-ruler .day').length")
        .await
        .as_f64()
        .unwrap();
    assert!(cells > 60.0, "{cells} day cells");
    assert_eq!(
        page.js("return document.querySelectorAll('#seq-canvas .seq-ruler .day.today').length")
            .await,
        json!(1),
        "today's cell is marked"
    );
    let colors = page
        .js("return new Set([...document.querySelectorAll('#seq-canvas .seq-node')].map(n => getComputedStyle(n.querySelector('.cell')).backgroundColor)).size")
        .await
        .as_f64()
        .unwrap();
    assert!(colors >= 4.0, "nodes in {colors} system colors");
    let legend = page
        .js("return [...document.querySelectorAll('#seq-legend .chip')].map(c => c.textContent)")
        .await;
    assert!(
        legend
            .as_array()
            .is_some_and(|l| l.contains(&json!("Structural")) && l.contains(&json!("HVAC"))),
        "legend {legend}"
    );
    // One connection dot per node; links gray, or in their system's color within one system.
    let parts = page
        .js("const q = s => document.querySelectorAll('#seq-canvas ' + s).length; return [q('.seq-node .port.out'), q('.port.in'), q('.seq-link.system'), q('.seq-link')]")
        .await;
    let n = |i: usize| parts[i].as_f64().unwrap();
    assert_eq!((n(0), n(1)), (73.0, 0.0), "one dot per node: {parts}");
    assert!(
        n(2) > 0.0 && n(2) < n(3),
        "some links in system colors: {parts}"
    );
    let links = page.hook("links()").await.as_f64().unwrap();
    assert_eq!(
        page.js("return document.querySelectorAll('#seq-canvas .seq-link').length")
            .await
            .as_f64(),
        Some(links)
    );
    let day = 86_400.0;
    let start = |name: &'static str| {
        let page = &page;
        async move {
            page.hook(&format!("startOf('{name}')"))
                .await
                .as_f64()
                .unwrap()
        }
    };

    // Many to one: the cold water riser now also waits for the supply air shaft, so it moves to
    // the day after the shaft.
    let shaft = start("Supply air shaft").await;
    assert!(start("Cold water riser").await < shaft);
    page.seq_focus("Supply air shaft", "Cold water riser").await;
    let to = page.seq_point("Cold water riser", "center").await;
    let from = page.seq_point("Supply air shaft", "out").await;
    page.drag_client(from, to).await;
    assert_eq!(page.hook("links()").await.as_f64().unwrap(), links + 1.0);
    assert_eq!(
        start("Cold water riser").await,
        shaft + day,
        "pushed by the new link"
    );
    assert!(page.text("seq-message").await.contains("installs after"));
    page.save_screenshot("sequence-link.png").await;
    page.chord(&[CONTROL, "z"]).await;
    assert_eq!(page.hook("links()").await.as_f64().unwrap(), links);
    assert!(
        start("Cold water riser").await < shaft,
        "undo restores the date"
    );

    // A link that loops back is refused.
    page.seq_focus("Roof plant", "Roof slab").await;
    let to = page.seq_point("Roof slab", "center").await;
    let from = page.seq_point("Roof plant", "out").await;
    page.drag_client(from, to).await;
    assert_eq!(page.hook("links()").await.as_f64().unwrap(), links);
    assert!(page.text("seq-message").await.contains("loop"));

    // Dragging a node reschedules it, by whole days.
    let before = start("Roof plant").await;
    page.seq_focus("Roof plant", "Roof plant").await;
    let at = page.seq_point("Roof plant", "center").await;
    let day_px = page
        .js("return parseFloat(document.getElementById('seq-canvas').style.getPropertyValue('--day'))")
        .await
        .as_f64()
        .unwrap();
    page.drag_client(at, (at.0 + day_px * 10.0, at.1)).await;
    assert_eq!(start("Roof plant").await, before + 10.0 * day);

    // Click a link, then Delete.
    let mid = page.hook("linkPoint('Roof slab', 'Roof plant')").await;
    page.click_client((mid[0].as_f64().unwrap(), mid[1].as_f64().unwrap()))
        .await;
    page.press("\u{E017}").await; // Delete
    assert_eq!(page.hook("links()").await.as_f64().unwrap(), links - 1.0);
    // A taller drawer, for a look at the grid.
    page.js("document.getElementById('dock-bottom').style.height = '64%'; return 0")
        .await;
    page.seq_focus("Hot water riser", "Supply air shaft").await;
    page.frames(3).await;
    page.save_screenshot("sequence-grid.png").await;
    page.close().await;
}

// ------------------------------------------------------------------ group box, blackprint, panels

impl Page {
    /// Fraction of canvas pixels in the group box's blue.
    async fn hull_blue(&self) -> f64 {
        let (w, h, rgba) = self.canvas_rgba().await;
        let blue = rgba
            .chunks(4)
            .filter(|p| p[2] as i32 > p[0] as i32 + 45 && p[2] as i32 > p[1] as i32 + 12)
            .count();
        blue as f64 / (w * h) as f64
    }

    async fn rect(&self, id: &str) -> (f64, f64, f64, f64) {
        let r = self
            .js(&format!(
                "const r = document.getElementById('{id}').getBoundingClientRect(); return [r.left, r.top, r.width, r.height]"
            ))
            .await;
        let n = |i: usize| r[i].as_f64().unwrap();
        (n(0), n(1), n(2), n(3))
    }

    async fn wait_ready(&self) {
        for _ in 0..200 {
            if self
                .js("return !!(window.__basil && window.__basil.ready)")
                .await
                == json!(true)
            {
                self.frames(2).await;
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("viewer never became ready after reload");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn clicking_a_group_shows_its_box_and_blackprint() {
    let page = open().await;
    let before = page.hull_blue().await;
    page.driver
        .find(By::XPath(
            "//li[contains(@class,'group')][.//span[@class='group-name' and text()='Level 2']]/button[@class='group-head']",
        ))
        .await
        .unwrap()
        .click()
        .await
        .unwrap();
    page.frames(3).await;
    assert_eq!(page.hook("selectedGroup()").await, json!("Level 2"));
    assert_eq!(
        page.hook("groupBoxFaces()").await.as_f64(),
        Some(12.0),
        "a box"
    );
    let after = page.hull_blue().await;
    assert!(
        after > before + 0.001,
        "the box is drawn: {before:.4} -> {after:.4} of the canvas is box-blue"
    );

    // The blackprint's slot (collapsed at first) opens beside the viewport: Level 2's 21
    // elements in three views.
    let shut = "return document.getElementById('dock-left').classList.contains('collapsed')";
    assert_eq!(page.js(shut).await, json!(false));
    let polygons = page
        .js("return document.querySelectorAll('#blueprint-sheet polygon[data-id]').length")
        .await;
    assert_eq!(polygons, json!(21 * 3));
    assert!(page.text("blueprint-title").await.contains("Level 2"));
    page.save_screenshot("group-blueprint.png").await;

    // Hovering a component on the sheet highlights it in 3D; clicking selects it.
    let target = page
        .js("const all = document.querySelectorAll('#blueprint-sheet .view[data-view=\"1\"] polygon[data-id]'); const p = all[all.length - 1]; const r = p.getBoundingClientRect(); return [p.getAttribute('data-id') * 1, r.left + r.width / 2, r.top + r.height / 2]")
        .await;
    let (id, at) = (
        target[0].clone(),
        (target[1].as_f64().unwrap(), target[2].as_f64().unwrap()),
    );
    page.actions(json!([{
        "type": "pointer", "id": "mouse", "parameters": { "pointerType": "mouse" },
        "actions": [{ "type": "pointerMove", "x": at.0.round() as i64, "y": at.1.round() as i64, "origin": "viewport" }]
    }]))
    .await;
    assert_eq!(page.hook("hover()").await, id, "hovered on the sheet");
    page.click_client(at).await;
    assert_eq!(
        page.hook("highlight()").await,
        id,
        "selected from the sheet"
    );
    assert_eq!(page.hook("selectedGroup()").await, Value::Null);
    assert_eq!(page.js(shut).await, json!(false), "the sheet stays open");
    let marked = page
        .js("return document.querySelectorAll('#blueprint-sheet .selected').length")
        .await;
    assert_eq!(
        marked,
        json!(4),
        "the selection is marked in 3 views and the schedule"
    );

    // Dragged shut, its slot collapses to an expand button on the left edge.
    let (x, y, w, h) = page.rect("split-left").await;
    let (_, _, width, _) = page.rect("dock-left").await;
    page.drag_client(
        (x + w / 2.0, y + h / 2.0),
        (x + w / 2.0 - width, y + h / 2.0),
    )
    .await;
    assert_eq!(page.js(shut).await, json!(true));
    assert_eq!(
        page.js("return document.getElementById('expand-left').hidden")
            .await,
        json!(false)
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn panels_resize_and_remember_their_size() {
    let page = open().await;
    let (_, _, sidebar0, _) = page.rect("dock-right").await;
    let (_, _, canvas0, _) = page.rect("viewport").await;
    let (x, y, w, h) = page.rect("split-right").await;
    page.drag_client(
        (x + w / 2.0, y + h / 2.0),
        (x + w / 2.0 - 120.0, y + h / 2.0),
    )
    .await;
    page.frames(2).await;
    let (_, _, sidebar1, _) = page.rect("dock-right").await;
    let (_, _, canvas1, _) = page.rect("viewport").await;
    assert!(
        (sidebar1 - sidebar0 - 120.0).abs() < 3.0,
        "sidebar {sidebar0} -> {sidebar1}"
    );
    // The window floats over the view, which stays the whole window; the uncovered part (and
    // the drawer along the bottom of it) narrows instead.
    assert_eq!(canvas1, canvas0, "the view is the whole window");
    let free = page.hook("freeArea()").await;
    let (_, _, drawer_w, _) = page.rect("dock-bottom").await;
    assert!(
        (free[2].as_f64().unwrap() - (canvas1 - sidebar1 - 10.0)).abs() < 3.0,
        "uncovered to the entity window: {free}"
    );
    assert!(
        drawer_w < canvas1 - sidebar1 - 10.0,
        "the drawer stops at the entity window"
    );

    // The sequence drawer.
    let (_, _, _, drawer0) = page.rect("dock-bottom").await;
    let (x, y, w, h) = page.rect("split-bottom").await;
    page.drag_client(
        (x + w / 2.0, y + h / 2.0),
        (x + w / 2.0, y + h / 2.0 - 80.0),
    )
    .await;
    let (_, _, _, drawer1) = page.rect("dock-bottom").await;
    assert!(
        (drawer1 - drawer0 - 80.0).abs() < 3.0,
        "drawer {drawer0} -> {drawer1}"
    );
    page.save_screenshot("resized.png").await;

    // Sizes are remembered.
    page.driver.refresh().await.unwrap();
    page.wait_ready().await;
    let (_, _, sidebar2, _) = page.rect("dock-right").await;
    assert!(
        (sidebar2 - sidebar1).abs() < 2.0,
        "after reload: {sidebar2}"
    );
    page.close().await;
}

/// Resizing the viewport never paints it blank. Setting a canvas's size clears it, and a resize
/// is noticed after layout, just before the browser paints; so the viewer must draw right away
/// rather than on the next animation frame, or every frame of a drag shows an empty canvas.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn resizing_never_paints_the_viewport_blank() {
    let page = open().await;
    page.frames(2).await;
    // Several sizes in a row, like a drag: each sampled in a resize callback that runs after the
    // viewer's (observers are notified in creation order), i.e. what is about to be painted.
    // The panels float over the view, so resize the view itself (as the window would).
    for right in [40, 0, 25, 85] {
        let sample = page
            .driver
            .execute_async(
                format!(
                    "const done = arguments[0]; \
                     const canvas = document.getElementById('viewport'); \
                     const before = canvas.width; \
                     const ro = new ResizeObserver(() => {{ \
                       ro.disconnect(); \
                       const c = document.createElement('canvas'); c.width = canvas.width; c.height = canvas.height; \
                       const ctx = c.getContext('2d'); ctx.drawImage(canvas, 0, 0); \
                       const d = ctx.getImageData(0, 0, c.width, c.height).data; \
                       let drawn = 0, n = 0; \
                       for (let i = 0; i < d.length; i += 4 * 101) {{ n++; if (d[i + 3] > 0) drawn++; }} \
                       done([before, canvas.width, drawn / n]); \
                     }}); \
                     ro.observe(canvas); \
                     document.querySelector('.stage').style.right = '{right}px';"
                ),
                vec![],
            )
            .await
            .unwrap()
            .json()
            .clone();
        let (before, after, drawn) = (
            sample[0].as_u64().unwrap(),
            sample[1].as_u64().unwrap(),
            sample[2].as_f64().unwrap(),
        );
        assert_ne!(
            before, after,
            "the canvas changed size (right inset {right} px)"
        );
        assert!(
            drawn > 0.95,
            "the resized canvas is drawn before it is painted: {:.0}% of it has content",
            drawn * 100.0
        );
    }
    page.close().await;
}

// ------------------------------------------------------------------ show / hide, timeline collapse

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn elements_and_groups_hide_and_show() {
    let page = open().await;
    let hidden = || async { page.hook("hiddenCount()").await.as_f64().unwrap() };
    // Element rows show no cost (group rows keep their totals), and the eye only appears on hover.
    assert_eq!(
        page.js("return document.querySelectorAll('#entity-list li[data-id] .cost').length")
            .await,
        json!(0)
    );
    assert!(
        page.js("return document.querySelectorAll('#entity-list li.group .cost').length")
            .await
            .as_u64()
            .unwrap()
            > 0
    );
    let eye_opacity = "return getComputedStyle(document.querySelector('#entity-list li[data-id=\"46\"] > .eye')).opacity";
    assert_eq!(
        page.js(eye_opacity).await,
        json!("0"),
        "no eye until hovered"
    );
    // The eye on a row hides that element: no longer hoverable where it was.
    page.driver
        .find(By::XPath(
            "//li[@data-id][.//span[@class='name' and text()='Roof plant']]/button[contains(@class,'eye')]",
        ))
        .await
        .unwrap()
        .click()
        .await
        .unwrap();
    page.frames(2).await;
    assert_eq!(hidden().await, 1.0);
    assert_eq!(
        page.js("return document.querySelector('#entity-list li[data-id=\"46\"]').dataset.hidden")
            .await,
        json!("true")
    );
    let at = page.hook("screenOf('Roof plant')").await;
    page.hover(at[0].as_f64().unwrap(), at[1].as_f64().unwrap())
        .await;
    assert_ne!(
        page.hook("hover()").await,
        json!(46),
        "a hidden element can't be hovered"
    );
    page.frames(6).await; // let the fade finish
    assert_eq!(
        page.js(eye_opacity).await,
        json!("1"),
        "a hidden element's eye stays visible without hovering"
    );

    // A group's eye hides everything in it.
    page.driver
        .find(By::XPath(
            "//li[contains(@class,'group')][.//span[@class='group-name' and text()='Level 1']]/button[contains(@class,'eye')]",
        ))
        .await
        .unwrap()
        .click()
        .await
        .unwrap();
    page.frames(2).await;
    assert_eq!(hidden().await, 22.0);
    page.save_screenshot("hidden.png").await;

    // Shift+H shows everything; H hides the selection.
    page.chord(&[SHIFT, "h"]).await;
    assert_eq!(hidden().await, 0.0);
    page.click_row("Roof plant").await;
    page.press("h").await;
    assert_eq!(hidden().await, 1.0);
    assert_eq!(
        page.hook("highlight()").await,
        Value::Null,
        "hiding deselects"
    );
    // No count beside group costs any more.
    assert_eq!(
        page.js("return document.querySelectorAll('#entity-list li.group .count').length")
            .await,
        json!(0)
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn slots_collapse_only_when_let_go_dragged_shut() {
    let page = open().await;
    let class = |c: &str| {
        format!("return document.getElementById('dock-bottom').classList.contains('{c}')")
    };
    let expander = "return !document.getElementById('expand-bottom').hidden";
    let (_, _, _, h0) = page.rect("dock-bottom").await;
    let (x, y, w, h) = page.rect("split-bottom").await;
    let grip = ((x + w / 2.0).round() as i64, (y + h / 2.0).round() as i64);
    let pointer = async |actions: Value| {
        page.actions(json!([{
            "type": "pointer", "id": "mouse", "parameters": { "pointerType": "mouse" },
            "actions": actions
        }]))
        .await;
        page.frames(1).await;
    };
    let to = |dy: f64| json!({ "type": "pointerMove", "x": grip.0, "y": grip.1 + dy.round() as i64, "origin": "viewport", "duration": 60 });
    // Pressed on the grip and dragged nearly to the bottom: shown collapsed, not yet committed.
    pointer(json!([to(0.0), { "type": "pointerDown", "button": 0 }, to(h0 - 40.0)])).await;
    assert_eq!(page.js(&class("collapsing")).await, json!(true));
    assert_eq!(page.js(&class("collapsed")).await, json!(false));
    assert_eq!(
        page.js(expander).await,
        json!(true),
        "the expand button previews"
    );
    // Dragged back while still held: open again, at the dragged size.
    pointer(json!([to(-20.0)])).await;
    assert_eq!(page.js(&class("collapsing")).await, json!(false));
    assert_eq!(page.js(expander).await, json!(false));
    let (_, _, _, h1) = page.rect("dock-bottom").await;
    assert!((h1 - h0 - 20.0).abs() < 3.0, "{h0} -> {h1}");
    // Down again and let go there: collapsed for good; the view's free area reaches the bottom.
    pointer(json!([to(h0 - 40.0), { "type": "pointerUp", "button": 0 }])).await;
    assert_eq!(page.js(&class("collapsed")).await, json!(true));
    assert_eq!(page.js(&class("collapsing")).await, json!(false));
    assert_eq!(page.js(expander).await, json!(true));
    let canvas_h = page.rect("viewport").await.3;
    assert_eq!(page.hook("freeArea()").await[3].as_f64(), Some(canvas_h));
    page.save_screenshot("collapsed.png").await;
    // It stays collapsed after a reload.
    page.driver.refresh().await.unwrap();
    page.wait_ready().await;
    assert_eq!(page.js(&class("collapsed")).await, json!(true));
    // The expand button reopens it at its size from before the drag (the drag that shut it began
    // at h0).
    page.click_css("#expand-bottom").await;
    page.frames(2).await;
    assert_eq!(page.js(&class("collapsed")).await, json!(false));
    assert_eq!(page.js(expander).await, json!(false));
    let (_, _, _, h2) = page.rect("dock-bottom").await;
    assert!((h2 - h0).abs() < 3.0, "reopens at {h0}, not {h2}");
    // L does the same for the slot showing the sequence.
    page.press("l").await;
    assert_eq!(page.js(&class("collapsed")).await, json!(true));
    page.press("l").await;
    assert_eq!(page.js(&class("collapsed")).await, json!(false));
    page.close().await;
}

// ------------------------------------------------------------------ snapping, nudging, insert

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn moves_snap_onto_other_elements_and_arrow_keys_nudge() {
    let page = open().await;
    page.move_by_click("Roof plant").await;
    let before = page.pose("Roof plant").await;
    page.turn_snapping_on().await;
    let (_, _, arm) = page.handle_point("center", 0.0).await;
    // Slide along X a little at a time until something snaps (hold is taken 0.6 arms out).
    let grab = page.handle_point("x", 0.0).await;
    page.press_canvas((grab.0, grab.1)).await;
    let mut snap = Value::Null;
    // Out to +8 m, then back past the start to -8 m (the gizmo moves with the element, so
    // positions are from where the drag started).
    let steps = (1..=40)
        .map(|i| i as f64 * 0.2)
        .chain((-40..=40).rev().map(|i| i as f64 * 0.2));
    for along in steps {
        let to = page
            .screen_of_point(before.origin + DVec3::X * (0.6 * arm + along))
            .await;
        page.move_canvas(to).await;
        snap = page.hook("snap()").await;
        if !snap.is_null() {
            break;
        }
    }
    assert!(
        !snap.is_null(),
        "sliding the roof plant ±8 m along X never snapped"
    );
    page.frames(2).await;
    assert!(
        page.js("return !document.getElementById('snap-label').hidden")
            .await
            == json!(true),
        "the snap is labelled"
    );
    let label = page.text("snap-label").await;
    assert!(
        ["Corner", "Midpoint", "Face center"].contains(&label.as_str()),
        "{label}"
    );
    page.save_screenshot("snap.png").await;
    page.release().await;
    assert!(
        page.hook("snap()").await.is_null(),
        "the marker goes with the drag"
    );
    // Flush: one of the plant's snap points has the target's X exactly.
    let moved = page.pose("Roof plant").await;
    let target_x = snap["point"][0].as_f64().unwrap();
    let points = basil_core::snap::snap_points(&moved);
    assert!(
        points.iter().any(|p| (p.point.x - target_x).abs() < 1e-6),
        "no snap point of the plant lines up with x = {target_x}"
    );
    assert_eq!(
        (moved.origin.y, moved.origin.z),
        (before.origin.y, before.origin.z)
    );

    // Arrow keys nudge (0.1 m, Shift 1 m, Page Up/Down vertically) as one undo step.
    for _ in 0..3 {
        page.press("\u{E014}").await; // ArrowRight
    }
    page.chord(&[SHIFT, "\u{E013}"]).await; // Shift+ArrowUp
    page.press("\u{E00E}").await; // PageUp
    let nudged = page.pose("Roof plant").await;
    let d = nudged.origin - moved.origin;
    let mut horizontal = [d.x.abs(), d.y.abs()];
    horizontal.sort_by(f64::total_cmp);
    assert!(
        (horizontal[0] - 0.3).abs() < 1e-9
            && (horizontal[1] - 1.0).abs() < 1e-9
            && (d.z - 0.1).abs() < 1e-9,
        "nudged by {d:?}"
    );
    page.chord(&[CONTROL, "z"]).await;
    assert_eq!(
        page.pose("Roof plant").await,
        moved,
        "one undo reverts the nudges"
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn draw_shapes_a_roof_in_three_clicks_and_esc_cancels() {
    let page = open().await;
    let count = page.hook("entityCount()").await.as_f64().unwrap();
    let hidden = |id: &str| format!("return document.getElementById('{id}').hidden");
    // Draw opens a menu of floors, roofs and structure.
    page.click_css("#draw").await;
    assert_eq!(page.js(&hidden("draw-menu")).await, json!(false));
    let ids = page
        .js("return [...document.querySelectorAll('#draw-menu [data-draw]')].map(b => b.dataset.draw)")
        .await;
    assert_eq!(
        ids,
        json!(["slab", "roof", "wall", "column", "beam", "block"])
    );
    page.click_css("#draw-menu [data-draw=roof]").await;
    assert_eq!(page.js(&hidden("draw-menu")).await, json!(true));
    assert_eq!(page.hook("drawing()").await, json!(true));
    assert_eq!(
        page.text("draw").await.trim(),
        "Roof",
        "the button names it"
    );
    assert_eq!(page.js(&hidden("draw-hint")).await, json!(false));
    let now = "return document.querySelector('#draw-hint li.now').dataset.step";
    assert_eq!(page.js(now).await, json!("1"));

    // 1. A corner on the roof slab, on its level.
    let slab = page.pose("Roof slab").await;
    let top = slab.origin.z + slab.size.z / 2.0;
    let spot = |fx: f64, fy: f64| {
        DVec3::new(
            slab.origin.x + slab.size.x * fx,
            slab.origin.y + slab.size.y * fy,
            top,
        )
    };
    let a = page.screen_of_point(spot(-0.3, -0.3)).await;
    page.move_canvas(a).await;
    page.frames(2).await;
    assert_eq!(
        page.js("return document.getElementById('viewport').style.cursor")
            .await,
        json!("crosshair")
    );
    let state = page.hook("drawState()").await;
    assert_eq!(state["step"], json!(1));
    assert!(page.hidden("gizmo-readout").await, "no grid to speak of");
    assert!(page.text("draw-hint").await.contains("to snap"));
    page.turn_snapping_on().await;
    page.move_canvas(a).await;
    page.frames(2).await;
    assert!(
        page.text("gizmo-readout").await.ends_with("grid"),
        "the grid size beside the pointer"
    );
    assert!(page.text("draw-hint").await.contains("to draw freely"));
    page.click_canvas(a.0, a.1).await;
    assert_eq!(page.js(now).await, json!("2"));
    // 2. The opposite corner: a flat footprint on that level.
    let b = page.screen_of_point(spot(0.2, 0.15)).await;
    page.move_canvas(b).await;
    let state = page.hook("drawState()").await;
    let level = state["min"][2].as_f64().unwrap();
    assert_eq!(state["max"][2].as_f64().unwrap(), level, "flat: {state}");
    assert!(state["max"][0].as_f64().unwrap() > state["min"][0].as_f64().unwrap() + 1.0);
    page.click_canvas(b.0, b.1).await;
    assert_eq!(page.js(now).await, json!("3"));
    // 3. Up the screen for the height.
    let c = (b.0, b.1 - 50.0);
    page.move_canvas(c).await;
    page.frames(2).await;
    let state = page.hook("drawState()").await;
    let height = state["max"][2].as_f64().unwrap() - level;
    assert!(height > 0.3, "{state}");
    assert!(page.text("gizmo-readout").await.starts_with("H +"));
    page.save_screenshot("draw.png").await;
    page.click_canvas(c.0, c.1).await;
    assert_eq!(
        page.hook("entityCount()").await.as_f64().unwrap(),
        count + 1.0
    );
    assert_eq!(page.hook("selectionName()").await, json!("Roof 1"));
    let roof = page.pose("Roof 1").await;
    assert!((roof.origin.z - roof.size.z / 2.0 - level).abs() < 1e-6);
    assert!((roof.size.z - height).abs() < 1e-6);
    assert_eq!(
        page.hook("property('Roof 1', 'system')").await,
        json!("Structural")
    );
    // The tool starts over for the next one.
    assert_eq!(page.hook("drawing()").await, json!(true));
    assert_eq!(page.js(now).await, json!("1"));

    // Esc cancels a draw part-way, and leaves the tool.
    page.move_canvas(a).await;
    page.click_canvas(a.0, a.1).await;
    assert_eq!(page.hook("drawState()").await["step"], json!(2));
    page.press(ESCAPE).await;
    assert_eq!(page.hook("drawing()").await, json!(false));
    assert_eq!(page.js(&hidden("draw-hint")).await, json!(true));
    assert_eq!(page.text("draw").await.trim(), "Draw");
    assert_eq!(
        page.hook("entityCount()").await.as_f64().unwrap(),
        count + 1.0,
        "nothing more made"
    );
    assert_eq!(
        page.hook("selectionName()").await,
        json!("Roof 1"),
        "Esc only cancelled the draw"
    );
    // B draws another of the last one chosen.
    page.press("b").await;
    assert_eq!(page.hook("drawState()").await["asset"], json!("roof"));
    page.press(ESCAPE).await;
    assert_eq!(page.hook("drawing()").await, json!(false));
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn insert_places_an_element_and_delete_removes_it() {
    let page = open().await;
    let count = page.hook("entityCount()").await.as_f64().unwrap();
    // Insert opens the catalog; pick the plain block.
    page.click_css("#insert").await;
    assert_eq!(
        page.js("return document.getElementById('catalog').hidden")
            .await,
        json!(false)
    );
    page.click_css("#catalog [data-asset=block]").await;
    assert_eq!(
        page.js("return document.getElementById('catalog').hidden")
            .await,
        json!(true)
    );
    assert_eq!(page.hook("inserting()").await, json!(true));
    assert_eq!(
        page.js("return document.getElementById('insert').getAttribute('aria-pressed')")
            .await,
        json!("true")
    );
    // Over the roof slab, toward a corner away from the plant.
    let slab = page.pose("Roof slab").await;
    let top = slab.origin.z + slab.size.z / 2.0;
    let spot = DVec3::new(
        slab.origin.x - slab.size.x * 0.33,
        slab.origin.y - slab.size.y * 0.31,
        top,
    );
    let at = page.screen_of_point(spot).await;
    page.move_canvas(at).await;
    page.frames(2).await;
    assert_eq!(
        page.js("return document.getElementById('viewport').style.cursor")
            .await,
        json!("crosshair")
    );
    page.save_screenshot("insert.png").await;
    page.click_canvas(at.0, at.1).await;
    assert_eq!(
        page.hook("entityCount()").await.as_f64().unwrap(),
        count + 1.0
    );
    assert_eq!(page.hook("inserting()").await, json!(false));
    assert_eq!(page.hook("selectionName()").await, json!("Block 1"));
    assert_eq!(page.hook("tool()").await, json!("Move"));
    let e = page.pose("Block 1").await;
    assert!(
        (e.origin.z - e.size.z / 2.0 - top).abs() < 1e-6,
        "rests on the slab: bottom {} vs top {top}",
        e.origin.z - e.size.z / 2.0
    );
    assert_eq!(
        page.hook("groupOf('Block 1')").await,
        page.hook("groupOf('Roof slab')").await,
        "joins the group of what it was placed on"
    );

    // Ctrl/⌘+D duplicates it beside itself.
    page.chord(&[CONTROL, "d"]).await;
    assert_eq!(
        page.hook("entityCount()").await.as_f64().unwrap(),
        count + 2.0
    );
    assert_eq!(page.hook("selectionName()").await, json!("Block 2"));
    let copy = page.pose("Block 2").await;
    assert_eq!(copy.size, e.size);
    assert!(
        (copy.origin - e.origin).length() > 0.99,
        "beside it, not on top of it"
    );
    page.chord(&[CONTROL, "z"]).await;
    assert_eq!(
        page.hook("entityCount()").await.as_f64().unwrap(),
        count + 1.0
    );
    page.click_row("Block 1").await;

    // Its size is editable; it stays resting on the slab.
    page.js(
        "const i = document.querySelector('#entity-detail [data-field=size][data-axis=\"2\"]'); \
         i.focus(); i.value = '2.5'; i.dispatchEvent(new Event('change', { bubbles: true })); i.blur();",
    )
    .await;
    page.frames(2).await;
    let tall = page.pose("Block 1").await;
    assert!((tall.size.z - 2.5).abs() < 1e-9, "{:?}", tall.size);
    assert!((tall.origin.z - tall.size.z / 2.0 - top).abs() < 1e-6);

    // Delete removes it; undo brings it back.
    page.js("document.activeElement && document.activeElement.blur()")
        .await;
    page.press("\u{E017}").await; // Delete
    assert_eq!(page.hook("entityCount()").await.as_f64().unwrap(), count);
    page.chord(&[CONTROL, "z"]).await;
    assert_eq!(
        page.hook("entityCount()").await.as_f64().unwrap(),
        count + 1.0
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn catalog_assets_and_new_systems() {
    let page = open().await;
    // The catalog lists ready-made elements by category.
    page.click_css("#insert").await;
    let ids = page
        .js("return [...document.querySelectorAll('#catalog [data-asset]')].map(b => b.dataset.asset)")
        .await;
    for id in [
        "doorway", "strut", "column", "beam", "duct", "window", "scaffold",
    ] {
        assert!(
            ids.as_array().unwrap().contains(&json!(id)),
            "{id} missing from {ids}"
        );
    }
    page.save_screenshot("catalog.png").await;
    page.click_css("#catalog [data-asset=doorway]").await;
    assert_eq!(page.hook("insertingAsset()").await, json!("doorway"));
    assert_eq!(
        page.text("insert").await.trim(),
        "Doorway",
        "the button names it"
    );

    let slab = page.pose("Roof slab").await;
    let top = slab.origin.z + slab.size.z / 2.0;
    let spot = |fx: f64, fy: f64| {
        DVec3::new(
            slab.origin.x + slab.size.x * fx,
            slab.origin.y + slab.size.y * fy,
            top,
        )
    };
    let at = page.screen_of_point(spot(-0.33, -0.31)).await;
    page.move_canvas(at).await;
    page.click_canvas(at.0, at.1).await;
    assert_eq!(page.hook("selectionName()").await, json!("Doorway 1"));
    let door = page.pose("Doorway 1").await;
    assert_eq!(door.size, DVec3::new(1.0, 0.15, 2.2));
    assert_eq!(
        page.hook("property('Doorway 1', 'system')").await,
        json!("Architectural")
    );
    assert_eq!(
        page.hook("property('Doorway 1', 'cost')").await,
        json!("$1,450")
    );

    // I repeats the last asset; a strut leans.
    page.press("i").await;
    assert_eq!(page.hook("insertingAsset()").await, json!("doorway"));
    page.press(ESCAPE).await;
    page.click_css("#insert").await;
    page.click_css("#catalog [data-asset=strut]").await;
    let at = page.screen_of_point(spot(0.3, -0.31)).await;
    page.move_canvas(at).await;
    page.click_canvas(at.0, at.1).await;
    let strut = page.pose("Steel strut 1").await;
    assert!(
        strut.rotation.angle_between(glam::DQuat::IDENTITY) > 0.7,
        "leans"
    );
    page.save_screenshot("assets.png").await;

    // Placed elements carry their type; the inspector's Type menu changes it (undoably).
    let row_kind = "return document.querySelector(\"#entity-list li[aria-selected='true'] .kind\").dataset.kind";
    let menu = "document.querySelector('#entity-detail [data-field=kind]')";
    assert_eq!(page.js(row_kind).await, json!("brace"));
    assert_eq!(
        page.js(&format!("return {menu}.value")).await,
        json!("brace")
    );
    page.js(&format!(
        "const s = {menu}; s.value = 'column'; s.dispatchEvent(new Event('change', {{ bubbles: true }}));"
    ))
    .await;
    page.frames(1).await;
    assert_eq!(
        page.hook("property('Steel strut 1', 'type')").await,
        json!("Column")
    );
    assert_eq!(page.js(row_kind).await, json!("column"));
    page.click_css("#undo").await;
    page.frames(1).await;
    assert_eq!(page.js(row_kind).await, json!("brace"));

    // A new system, from the element's System menu: added and assigned in one step.
    page.js(
        "const s = document.querySelector('#entity-detail [data-field=system]'); \
         s.value = '\\u0001new'; s.dispatchEvent(new Event('change', { bubbles: true }));",
    )
    .await;
    page.frames(1).await;
    let name = page
        .driver
        .find(By::Css("#entity-detail [data-field=new-system-name]"))
        .await
        .unwrap();
    name.send_keys("Fire protection").await.unwrap();
    page.js(
        "const c = document.querySelector('#entity-detail [data-field=new-system-color]'); \
         c.value = '#d02020';",
    )
    .await;
    page.click_css("#entity-detail [data-action=add-system]")
        .await;
    assert_eq!(
        page.hook("property('Steel strut 1', 'system')").await,
        json!("Fire protection")
    );
    assert!(
        page.hook("systems()")
            .await
            .as_array()
            .unwrap()
            .contains(&json!("Fire protection"))
    );
    assert_eq!(
        page.hook("systemColor('Fire protection')").await,
        json!("#d02020")
    );
    assert_eq!(
        page.js("return document.querySelector('#entity-detail [data-field=system]').value")
            .await,
        json!("Fire protection"),
        "the menu shows it"
    );

    // The legend lists it, and adds and recolors systems too.
    page.press("c").await;
    assert!(page.text("legend").await.contains("Fire protection"));
    page.js(
        "const a = document.querySelector('#legend [data-field=add-system]'); \
         a.value = 'Data'; a.dispatchEvent(new Event('change', { bubbles: true }));",
    )
    .await;
    page.frames(1).await;
    assert!(
        page.hook("systems()")
            .await
            .as_array()
            .unwrap()
            .contains(&json!("Data"))
    );
    page.js(
        "const w = document.querySelector('#legend [data-system=\"Data\"]'); \
         w.value = '#00aa55'; w.dispatchEvent(new Event('change', { bubbles: true }));",
    )
    .await;
    assert_eq!(page.hook("systemColor('Data')").await, json!("#00aa55"));
    page.save_screenshot("systems.png").await;
    // Undo takes back the recolor.
    page.js("document.activeElement && document.activeElement.blur()")
        .await;
    page.chord(&[CONTROL, "z"]).await;
    assert_ne!(page.hook("systemColor('Data')").await, json!("#00aa55"));
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn z_opens_the_display_wheel() {
    let page = open().await;
    let (_, _, w, h) = page.rect("viewport").await;
    let at = (w * 0.45, h * 0.55);
    page.move_canvas(at).await;
    let item = |choice: &str| {
        format!(
            "const r = document.querySelector('#wheel [data-choice=\"{choice}\"]').getBoundingClientRect(); \
             const o = document.getElementById('viewport').getBoundingClientRect(); \
             return [r.left + r.width / 2 - o.left, r.top + r.height / 2 - o.top]"
        )
    };
    let point = |v: Value| (v[0].as_f64().unwrap(), v[1].as_f64().unwrap());

    // Z opens it under the pointer, showing what's current.
    page.press("z").await;
    assert_eq!(page.hook("wheelOpen()").await, json!(true));
    let hub = page
        .js(
            "const r = document.querySelector('#wheel .wheel-hub').getBoundingClientRect(); \
             const o = document.getElementById('viewport').getBoundingClientRect(); \
             return [r.left + r.width / 2 - o.left, r.top + r.height / 2 - o.top]",
        )
        .await;
    let hub = point(hub);
    assert!(
        (hub.0 - at.0).abs() < 2.0 && (hub.1 - at.1).abs() < 2.0,
        "centered on the pointer: {hub:?} vs {at:?}"
    );
    assert_eq!(
        page.js("return document.querySelector('#wheel [data-choice=inspect]').getAttribute('aria-pressed')")
            .await,
        json!("true")
    );
    page.save_screenshot("wheel.png").await;
    // Click a choice: Render.
    let render = point(page.js(&item("render")).await);
    page.click_canvas(render.0, render.1).await;
    assert_eq!(page.view_mode().await, "render");
    assert_eq!(page.hook("wheelOpen()").await, json!(false));

    // Colorings work in any mode: install status, in Render.
    page.move_canvas(at).await;
    page.press("z").await;
    let status = point(page.js(&item("install status")).await);
    page.click_canvas(status.0, status.1).await;
    assert_eq!(page.hook("coloring()").await, json!("status"));
    assert_eq!(page.view_mode().await, "render");
    let legend = page.text("legend").await;
    assert!(
        legend.contains("In place") && legend.contains("Not yet installed"),
        "{legend}"
    );
    let swatch = page
        .js("return document.querySelector('#legend i.swatch').getBoundingClientRect().width")
        .await;
    assert_eq!(
        swatch.as_f64().unwrap().round(),
        14.0,
        "status swatches are drawn"
    );
    page.save_screenshot("render-status.png").await;

    // Z again, or Esc, closes it without changing anything.
    page.move_canvas(at).await;
    page.press("z").await;
    page.press("z").await;
    assert_eq!(page.hook("wheelOpen()").await, json!(false));
    page.press("z").await;
    page.press(ESCAPE).await;
    assert_eq!(page.hook("wheelOpen()").await, json!(false));
    assert_eq!(page.view_mode().await, "render");

    // Hold Z, point at Wireframe, let go.
    page.press("z").await;
    let wire = point(page.js(&item("wireframe")).await);
    page.press(ESCAPE).await;
    let (ox, oy) = page.canvas_origin().await;
    page.actions(json!([
        {
            "type": "key", "id": "keyboard",
            "actions": [
                { "type": "keyDown", "value": "z" },
                { "type": "pause", "duration": 350 },
                { "type": "keyUp", "value": "z" }
            ]
        },
        {
            "type": "pointer", "id": "mouse", "parameters": { "pointerType": "mouse" },
            "actions": [
                { "type": "pause" },
                { "type": "pointerMove", "x": (ox + wire.0).round() as i64, "y": (oy + wire.1).round() as i64, "origin": "viewport", "duration": 300 },
                { "type": "pause" }
            ]
        }
    ]))
    .await;
    page.frames(1).await;
    assert_eq!(page.view_mode().await, "wireframe", "hold, point, release");
    assert_eq!(page.hook("wheelOpen()").await, json!(false));

    // The switcher on the right does the same, in any mode.
    page.click_css("#display [data-coloring=systems]").await;
    assert_eq!(page.hook("coloring()").await, json!("systems"));
    page.click_css("#display [data-mode=inspect]").await;
    assert_eq!(
        page.hook("coloring()").await,
        json!("systems"),
        "the coloring stays"
    );
    assert!(
        page.text("legend").await.contains("HVAC"),
        "the systems legend shows in Inspect"
    );
    page.click_css("#display [data-coloring=element]").await;
    assert_eq!(
        page.js("return document.getElementById('legend').hidden")
            .await,
        json!(true)
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn the_toolbar_fits_a_laptop_and_its_legend_never_covers_it() {
    let tops = "const [a, b] = ['file', 'display'].map(i => document.getElementById(i).closest('.panel').getBoundingClientRect().top); return a === b";
    let page = open().await;
    assert_eq!(page.js(tops).await, json!(true), "one row at 1280 px");
    page.close().await;

    // Narrower, the switcher wraps under the tools, and the legend goes below it.
    let page = open_at("", "1000,720").await;
    assert_eq!(page.js(tops).await, json!(false), "wrapped at 1000 px");
    for coloring in ["systems", "status", "element"] {
        page.click_css(&format!("#display [data-coloring={coloring}]"))
            .await;
        page.frames(2).await;
    }
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn axonometric_views_draw_vertical_edges_parallel() {
    // PRJ-002 end to end: two columns far apart, their vertical center lines on screen.
    let page = open().await;
    let edge = |p: basil_core::Pose| {
        let (bottom, top) = (
            p.origin - DVec3::Z * (p.size.z * 0.5),
            p.origin + DVec3::Z * (p.size.z * 0.5),
        );
        (bottom, top)
    };
    let (a, b) = (
        edge(page.pose("Column A1").await),
        edge(page.pose("Column D3").await),
    );
    let pressed = "return document.getElementById('toggle-axo').getAttribute('aria-pressed')";
    let differ = |u: (f64, f64), v: (f64, f64)| (u.0 - v.0).hypot(u.1 - v.1);
    // In perspective the two converge toward a vanishing point.
    assert_eq!(page.js(pressed).await, json!("false"));
    let (pa, pb) = (page.screen_span(a).await, page.screen_span(b).await);
    assert!(differ(pa, pb) > 1.0, "perspective: {pa:?} vs {pb:?}");
    // Isometric (Shift+O): the same screen vector for both, and the button shows it.
    page.focus_canvas().await;
    page.chord(&[SHIFT, "o"]).await;
    page.frames(2).await;
    assert_eq!(page.js(pressed).await, json!("true"));
    let o = page.observe().await;
    assert!(
        (o.pitch() + (0.5f64).sqrt().atan()).abs() < 1e-9,
        "isometric looks down 35.26°, not {}°",
        o.pitch().to_degrees()
    );
    let (ia, ib) = (page.screen_span(a).await, page.screen_span(b).await);
    assert!(differ(ia, ib) < 1e-3, "axonometric: {ia:?} vs {ib:?}");
    page.save_screenshot("axonometric.png").await;
    // O goes back to perspective.
    page.press("o").await;
    page.frames(2).await;
    assert_eq!(page.js(pressed).await, json!("false"));
    assert!(!page.observe().await.is_parallel());
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn the_ground_is_smooth_or_a_card_model() {
    // REN-019 end to end: the sample site loads with the project, drawn as sheets of card, shaded
    // where they step down, and File → Settings → Ground makes it a smooth surface.
    let page = open().await;
    page.frames(2).await;
    let card = basil_render::SITE_COLOR.map(|c| (c * 255.0).round() as i32);
    let pixels = |img: &[u8]| -> Vec<[i32; 3]> {
        img.chunks(4)
            .map(|p| [i32::from(p[0]), i32::from(p[1]), i32::from(p[2])])
            .collect()
    };
    // How bright a pixel is next to flat card, if it is board-toned.
    let tone = |p: &[i32; 3]| {
        let k = f64::from(p[0] + p[1] + p[2]) / f64::from(card[0] + card[1] + card[2]);
        (0..3)
            .all(|i| (f64::from(p[i]) - f64::from(card[i]) * k).abs() < 10.0)
            .then_some(k)
    };
    assert_eq!(page.hook("groundStyle()").await, json!(500));
    let (_, _, img) = page.canvas_rgba().await;
    let on_card = pixels(&img);
    page.save_screenshot("site.png").await;

    // Settings → Ground → Smooth, and card again, with sheets of 1 m.
    let steps_hidden = "return document.getElementById('ground-steps').hidden";
    page.click_css("#file").await;
    page.click_css("#settings").await;
    assert_eq!(page.js(steps_hidden).await, json!(false));
    page.click_css("[data-ground=smooth]").await;
    assert_eq!(page.hook("groundStyle()").await, json!("smooth"));
    assert_eq!(page.js(steps_hidden).await, json!(true));
    page.frames(3).await;
    page.save_screenshot("site-smooth.png").await;
    let (_, _, img) = page.canvas_rgba().await;
    let on_smooth = pixels(&img);
    page.click_css("[data-ground=card]").await;
    assert_eq!(page.hook("groundStyle()").await, json!(500));
    page.frames(3).await;
    page.save_screenshot("settings.png").await;
    // Much of the view is flat card, and the edges of sheets are dark where smooth ground isn't.
    // (Compared pixel by pixel: the building has greys like theirs, but the same in both.)
    assert_eq!(on_card.len(), on_smooth.len());
    let n = on_card.len() as f64;
    let is_flat = |p: &&[i32; 3]| (0..3).all(|i| (p[i] - card[i]).abs() <= 2);
    let flat = on_card.iter().filter(is_flat).count() as f64 / n;
    let is_edge = |(a, b): &(&[i32; 3], &[i32; 3])| {
        tone(a).is_some_and(|a| (0.55..0.8).contains(&a) && tone(b).is_some_and(|b| b > a + 0.1))
    };
    let edges = on_card.iter().zip(&on_smooth).filter(is_edge).count() as f64 / n;
    assert!(flat > 0.15, "only {flat:.3} of the view is flat card");
    assert!(
        edges > 0.005,
        "only {edges:.4} of the view is the edge of a sheet"
    );
    page.click_css("[data-ground-step='1000']").await;
    assert_eq!(page.hook("groundStyle()").await, json!(1000));

    // Remembered across a reload, and smooth again.
    page.driver.refresh().await.unwrap();
    page.wait_ready().await;
    assert_eq!(page.hook("groundStyle()").await, json!(1000));
    page.frames(2).await;
    page.save_screenshot("site-card.png").await;
    page.click_css("#file").await;
    page.click_css("#settings").await;
    let checked =
        "return document.querySelector('[data-ground-step=\"1000\"]').getAttribute('aria-checked')";
    assert_eq!(page.js(checked).await, json!("true"));
    page.click_css("[data-ground=smooth]").await;
    assert_eq!(page.hook("groundStyle()").await, json!("smooth"));
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn draw_terrain_in_a_curve_and_raise_it() {
    let page = open().await;
    // Draw → a terrain color.
    page.click_css("#draw").await;
    let colors = page
        .js("return [...document.querySelectorAll('#draw-menu [data-terrain-color]')].map(b => b.dataset.terrainColor)")
        .await;
    assert_eq!(
        colors,
        json!(["grass", "earth", "sand", "water", "paving", "card"])
    );
    // A color for the pad (the menu stays open for a tool), then the tool.
    page.click_css("#draw-menu [data-terrain-color=grass]")
        .await;
    assert_eq!(
        page.js("return document.getElementById('draw-menu').hidden")
            .await,
        json!(false)
    );
    page.click_css("#draw-menu [data-terrain-tool=pad]").await;
    assert_eq!(page.hook("drawing()").await, json!(true));
    assert_eq!(page.hook("drawState()").await["asset"], json!("terrain"));
    assert_eq!(page.text("draw").await.trim(), "Pad");
    let now = "return document.querySelector('#draw-hint li.now').textContent";
    assert_eq!(page.js(now).await, json!("1Outline"));

    // Four points on the level ground south of the building, then the first again to close.
    let slab = page.pose("Roof slab").await;
    let (cx, south) = (slab.origin.x, slab.origin.y - slab.size.y / 2.0);
    let pts = [
        DVec3::new(cx - 7.0, south - 5.0, 0.0),
        DVec3::new(cx + 7.0, south - 5.0, 0.0),
        DVec3::new(cx + 6.0, south - 14.0, 0.0),
        DVec3::new(cx - 6.0, south - 13.0, 0.0),
    ];
    for p in pts {
        let at = page.screen_of_point(p).await;
        page.move_canvas(at).await;
        page.click_canvas(at.0, at.1).await;
    }
    assert_eq!(page.hook("drawState()").await["points"].as_f64(), Some(4.0));
    assert!(
        page.text("gizmo-readout").await.contains("m\u{b2}"),
        "its area"
    );
    let first = page.screen_of_point(pts[0]).await;
    page.move_canvas(first).await;
    page.click_canvas(first.0, first.1).await;
    assert_eq!(page.js(now).await, json!("2Level"));
    // Its sides: one in two at first; one in one, from the bar.
    let sides =
        "return document.querySelector('#draw-hint .sides [aria-checked=true]').textContent";
    assert_eq!(page.js(sides).await, json!("1:2"));
    page.click_css("#draw-hint [data-pad-sides=oneToOne]").await;
    assert_eq!(page.js(sides).await, json!("1:1"));
    assert_eq!(page.js(now).await, json!("2Level"), "still choosing it");
    // Up the screen, then click: a pad in grass, its sides graded to the site.
    let up = (first.0, first.1 - 9.0);
    page.move_canvas(up).await;
    page.frames(2).await;
    let top = page.hook("drawState()").await["point"][2].as_f64().unwrap();
    assert!(
        top >= 0.5 && ((top * 2.0).round() - top * 2.0).abs() < 1e-6,
        "whole sheets of card: {top}"
    );
    page.save_screenshot("terrain-draw.png").await;
    let middle = (pts[0] + pts[2]) * 0.5;
    let ground = format!("groundAt({}, {})", middle.x, middle.y);
    let before = page.hook(&ground).await.as_f64().unwrap();
    page.click_canvas(up.0, up.1).await;
    // The ground inside the outline is filled to the level, and the bar says with how much: at
    // least the outline's area (about 100 m²) times the rise.
    let after = page.hook(&ground).await.as_f64().unwrap();
    assert!((after - top).abs() < 1e-6, "ground {after}, level {top}");
    assert_eq!(
        page.hook(&format!("groundColorAt({}, {})", middle.x, middle.y))
            .await,
        json!("#78a35c"),
        "in grass"
    );
    let moved = page.hook("earthwork()").await;
    assert!(moved[1].as_f64().unwrap() > 90.0 * top, "{moved}");
    let said = page
        .js("return document.querySelector('#draw-hint .earthwork').textContent")
        .await;
    assert!(said.as_str().unwrap().contains("fill"), "{said}");
    // Beyond the outline it falls away one in one: a meter out, a meter down.
    let out = DVec3::new(cx, south - 5.0 + 1.2, 0.0);
    let side = page
        .hook(&format!("groundAt({}, {})", out.x, out.y))
        .await
        .as_f64()
        .unwrap();
    assert!(side < top - 0.1, "{side} beside a pad at {top}");
    assert_eq!(page.js(now).await, json!("1Outline"), "ready for the next");
    page.press(ESCAPE).await;
    assert_eq!(page.hook("drawing()").await, json!(false));
    page.frames(3).await;
    let at = page
        .screen_of_point(DVec3::new(middle.x, middle.y, top))
        .await;
    let green = page.canvas().await.rgb_at(at);
    assert!(
        green[1] > green[0] + 20 && green[1] > green[2] + 20,
        "the top is grass green: {green:?}"
    );
    page.save_screenshot("terrain.png").await;
    // Closer, for the look of its edges.
    let (ox, oy) = page.canvas_origin().await;
    page.actions(json!([{
        "type": "wheel", "id": "wheel",
        "actions": [{ "type": "scroll", "x": (ox + at.0).round() as i64,
            "y": (oy + at.1).round() as i64, "deltaX": 0, "deltaY": -900, "origin": "viewport" }]
    }]))
    .await;
    page.frames(3).await;
    page.save_screenshot("pad.png").await;
    // One undo step takes it away.
    page.chord(&[CONTROL, "z"]).await;
    let undone = page.hook(&ground).await.as_f64().unwrap();
    assert!((undone - before).abs() < 1e-6, "undo: {undone} vs {before}");
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn on_card_raise_lays_a_sheet_a_stroke() {
    let page = open().await;
    page.click_css("#draw").await;
    page.click_css("#draw-menu [data-terrain-tool=raise]").await;
    let has = async |class: &str| {
        let q = format!("return !!document.querySelector('#draw-hint .{class}')");
        page.js(&q).await == json!(true)
    };
    assert!(!has("strength").await, "a sheet is a sheet");
    let slab = page.pose("Roof slab").await;
    let (cx, south) = (slab.origin.x, slab.origin.y - slab.size.y / 2.0);
    let (a, b) = (
        DVec3::new(cx - 5.0, south - 8.0, 0.0),
        DVec3::new(cx + 5.0, south - 8.0, 0.0),
    );
    let ground = async |p: DVec3| {
        let hook = format!("groundAt({}, {})", p.x, p.y);
        page.hook(&hook).await.as_f64().unwrap()
    };
    let beside = a + DVec3::Y * 2.5;
    let before = (ground(a).await, ground(b).await, ground(beside).await);
    // Two strokes: two sheets. (The site's own heights are finer than the millimetre that ground
    // is kept to once it is edited.)
    let same = |a: f64, b: f64| (a - b).abs() < 0.001;
    // The tools go on the sheet under the pointer, which is drawn up to 0.5 m under the ground
    // (and takes in what lies 0.4 mm short of its level).
    let on_sheet = async |p: DVec3| {
        let z = ((ground(p).await + 4e-4) / 0.5).floor() * 0.5;
        page.screen_of_point(p.with_z(z)).await
    };
    for sheets in [1.0, 2.0] {
        let (sa, sb) = (on_sheet(a).await, on_sheet(b).await);
        page.drag_canvas(sa, sb).await;
        for (p, was) in [(a, before.0), (b, before.1)] {
            let up = ground(p).await - was;
            assert!(same(up, 0.5 * sheets), "{up} m, {sheets} sheets");
        }
        let up = ground(beside).await - before.2;
        assert!(same(up, 0.0), "{up} m beyond the ring");
    }
    let moved = page.hook("earthwork()").await;
    assert!(moved[1].as_f64().unwrap() > 20.0, "{moved}");
    assert!(has("earthwork").await && has("slope").await);
    page.press(ESCAPE).await;
    page.frames(3).await;
    page.save_screenshot("card-raise.png").await;
    page.chord(&[CONTROL, "z"]).await;
    page.chord(&[CONTROL, "z"]).await;
    assert!(same(ground(a).await, before.0), "undone");
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn brushes_paint_raise_smooth_and_flatten_the_ground() {
    let page = open().await;
    // On smooth ground, where every brush is a soft one.
    page.click_css("#file").await;
    page.click_css("#settings").await;
    page.click_css("[data-ground=smooth]").await;
    page.press(ESCAPE).await;
    // Sand, then the Paint brush.
    page.click_css("#draw").await;
    page.click_css("#draw-menu [data-terrain-color=sand]").await;
    page.click_css("#draw-menu [data-terrain-tool=paint]").await;
    assert_eq!(page.hook("brushState()").await["kind"], json!("paint"));
    assert_eq!(page.text("draw").await.trim(), "Paint");
    assert_eq!(
        page.js("return document.getElementById('draw-hint').dataset.step")
            .await,
        json!("brush")
    );
    // A stroke over the level ground south of the building.
    let slab = page.pose("Roof slab").await;
    let (cx, south) = (slab.origin.x, slab.origin.y - slab.size.y / 2.0);
    let (a, b) = (
        DVec3::new(cx - 4.0, south - 8.0, 0.0),
        DVec3::new(cx + 4.0, south - 8.0, 0.0),
    );
    let (sa, sb) = (page.screen_of_point(a).await, page.screen_of_point(b).await);
    page.drag_canvas(sa, sb).await;
    let color = |p: DVec3| format!("groundColorAt({}, {})", p.x, p.y);
    assert_eq!(page.hook(&color(a)).await, json!("#e0cf9e"), "sand");
    assert_eq!(page.hook(&color((a + b) * 0.5)).await, json!("#e0cf9e"));
    let undo_title = "return document.getElementById('undo').title";
    assert_eq!(page.js(undo_title).await, json!("Undo Paint terrain"));
    // Raise: a soft ridge, a few centimeters a dab.
    let pick = async |tool: &str| {
        page.click_css("#draw").await;
        page.click_css(&format!("#draw-menu [data-terrain-tool={tool}]"))
            .await;
        assert_eq!(page.hook("brushState()").await["kind"], json!(tool));
    };
    let bar = async |class: &str| {
        let text = format!("return document.querySelector('#draw-hint .{class}').textContent");
        page.js(&text).await.as_str().unwrap().to_string()
    };
    pick("raise").await;
    let mid = (a + b) * 0.5;
    let ground = async |p: DVec3| {
        let hook = format!("groundAt({}, {})", p.x, p.y);
        page.hook(&hook).await.as_f64().unwrap()
    };
    let before = ground(mid).await;
    let at = page.screen_of_point(mid).await;
    page.drag_canvas(at, (at.0 + 30.0, at.1)).await;
    let raised = ground(mid).await - before;
    assert!((0.03..0.5).contains(&raised), "{raised} m");
    assert_eq!(bar("strength").await, "50 mm");
    page.frames(2).await;
    assert!(bar("earthwork").await.starts_with("fill "), "what it moved");
    assert!(bar("slope").await.starts_with("Slope "));
    // ] makes the brush larger, Shift+] stronger: the same stroke moves more.
    let brush = page.hook("brushState()").await;
    page.press("]").await;
    page.chord(&[SHIFT, "]"]).await;
    let now = page.hook("brushState()").await;
    assert!(now["radius"].as_f64() > brush["radius"].as_f64());
    assert_eq!(
        (&brush["strength"], &now["strength"]),
        (&json!(50), &json!(100))
    );
    for _ in 0..3 {
        page.drag_canvas(at, (at.0 + 30.0, at.1)).await;
    }
    let mound = ground(mid).await;
    assert!(mound - before > raised + 0.3, "{before} -> {mound}");
    // Smooth over it takes the top off.
    pick("smooth").await;
    let top = page.screen_of_point(DVec3::new(mid.x, mid.y, mound)).await;
    page.drag_canvas((top.0 - 20.0, top.1), (top.0 + 40.0, top.1))
        .await;
    assert_eq!(page.js(undo_title).await, json!("Undo Smooth terrain"));
    let smoothed = ground(mid).await;
    assert!(smoothed < mound - 0.005, "{mound} -> {smoothed}");
    page.frames(3).await;
    page.save_screenshot("brush.png").await;
    // Lower digs, and Flatten from the ground beside it fills it back to there.
    pick("lower").await;
    page.drag_canvas(at, (at.0 + 30.0, at.1)).await;
    assert!(ground(mid).await < smoothed);
    pick("flatten").await;
    let level = ground(a).await;
    for _ in 0..3 {
        page.drag_canvas(sa, sb).await;
    }
    let flat = ground(mid).await;
    assert!(
        (flat - level).abs() < 0.05,
        "{flat} m, flattened to {level}"
    );
    assert_eq!(page.js(undo_title).await, json!("Undo Flatten terrain"));
    // Esc stops the brush.
    page.press(ESCAPE).await;
    assert_eq!(page.hook("brushState()").await, json!(null));
    page.close().await;
}

/// M5 of docs/plans/active/smooth-terrain.md: the drawing keeps up with a one-second stroke of
/// Raise across the slope. Without a GPU (on CI) no frame rate can be promised, so there it is a
/// short stroke that must be drawn as it goes; what a frame costs there is its triangles, which
/// `m5_a_dab_is_drawn_in_time` counts.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn the_drawing_keeps_up_with_a_brush() {
    let page = open().await;
    page.click_css("#draw").await;
    page.click_css("#draw-menu [data-terrain-tool=raise]").await;
    // Press with the mouse, then move once every animation frame for a second, as fast as a
    // hand's moves can be drawn (the driver itself sends only about 30 a second), in an arc
    // over the open ground south of the building.
    let (cx, cy) = page.center().await;
    let gpu = page
        .js("const gl = document.createElement('canvas').getContext('webgl2'); return gl.getParameter(gl.getExtension('WEBGL_debug_renderer_info').UNMASKED_RENDERER_WEBGL)")
        .await;
    let gpu = gpu.as_str().unwrap();
    let software = gpu.contains("SwiftShader") || gpu.contains("llvmpipe");
    let moves = if software { 8 } else { 60 };
    page.actions(json!([{
        "type": "pointer", "id": "mouse", "parameters": { "pointerType": "mouse" },
        "actions": [
            { "type": "pointerMove", "x": cx - 220, "y": cy + 90, "origin": "viewport" },
            { "type": "pointerDown", "button": 0 }
        ]
    }]))
    .await;
    let script = format!(
        "const done = arguments[0], c = document.getElementById('viewport'), log = [];
         const f = (t) => {{
           const k = log.length;
           log.push([t, window.__basil.framesDrawn()]);
           if (k > {moves}) return done(log);
           c.dispatchEvent(new PointerEvent('pointermove', {{
             bubbles: true, pointerId: 1, pointerType: 'mouse', isPrimary: true, buttons: 1,
             clientX: {cx} - 220 + 440 * k / {moves},
             clientY: {cy} + 90 + 40 * Math.sin(Math.PI * k / {moves}) }}));
           requestAnimationFrame(f);
         }};
         requestAnimationFrame(f);"
    );
    let log = page.driver.execute_async(script, vec![]).await.unwrap();
    page.release().await;
    let log: Vec<(f64, f64)> = serde_json::from_value(log.json().clone()).unwrap();
    let (first, last) = (log[0], log[log.len() - 1]);
    let seconds = (last.0 - first.0) / 1000.0;
    let rate = (last.1 - first.1) / seconds;
    let slowest = log.windows(2).map(|w| w[1].0 - w[0].0).fold(0.0, f64::max);
    println!(
        "M5 stroke: {rate:.0} frames a second over {seconds:.2} s, longest gap {slowest:.0} ms ({gpu})"
    );
    let drawn = last.1 - first.1;
    assert!(
        drawn >= f64::from(moves) / 2.0,
        "{drawn} frames for {moves} moves"
    );
    assert!(software || rate >= 50.0, "only {rate:.0} frames a second");
    let undo = "return document.getElementById('undo').title";
    assert_eq!(page.js(undo).await, json!("Undo Raise terrain"));
    page.frames(3).await;
    page.save_screenshot("stroke.png").await;
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn panels_swap_from_their_icon() {
    let page = open().await;
    // Every header is the panel's icon (a button) and its name, nothing else.
    let heads = page
        .js("return [...document.querySelectorAll('.dock-head')].map(h => [...h.children].map(c => c.tagName + (c.classList.contains('dock-kind') ? '.dock-kind' : '')))")
        .await;
    let head = json!(["BUTTON.dock-kind", "H2"]);
    assert_eq!(heads, json!([head, head, head]));
    let shows =
        |slot: &str| format!("return document.querySelector('#dock-{slot} .dock-panel').id");
    assert_eq!(page.js(&shows("bottom")).await, json!("sequence"));
    assert_eq!(page.js(&shows("right")).await, json!("entities"));
    // The bottom slot's icon lists the panels; choosing Entities swaps the two slots.
    page.click_css("#dock-bottom .dock-kind").await;
    let items = page
        .js("return [...document.querySelectorAll('#dock-menu [data-panel]')].map(b => [b.dataset.panel, b.getAttribute('aria-checked')])")
        .await;
    assert_eq!(
        items,
        json!([
            ["entities", "false"],
            ["sequence", "true"],
            ["blackprint", "false"]
        ])
    );
    page.save_screenshot("panel-menu.png").await;
    page.click_css("#dock-menu [data-panel=entities]").await;
    page.frames(2).await;
    assert_eq!(page.js(&shows("bottom")).await, json!("entities"));
    assert_eq!(page.js(&shows("right")).await, json!("sequence"));
    assert_eq!(page.text("dock-bottom-title").await, "Entities");
    assert_eq!(page.text("dock-right-title").await, "Sequence");
    assert_eq!(
        page.js("return document.getElementById('dock-menu').hidden")
            .await,
        json!(true)
    );
    page.save_screenshot("panels-swapped.png").await;
    // Both still work where they are now: a row selects, the ruler scrubs.
    page.click_row("Column A1").await;
    assert_eq!(page.hook("selectionName()").await, json!("Column A1"));
    let nodes = page
        .js("return document.querySelectorAll('#seq-canvas .seq-node').length")
        .await;
    assert_eq!(nodes, json!(73), "the sequence draws in its new slot");
    let before = page.hook("time()").await;
    page.ruler().await.send_keys(Key::Home).await.unwrap();
    page.frames(1).await;
    assert_ne!(page.hook("time()").await, before, "the ruler scrubs");
    // The layout is remembered.
    page.driver.refresh().await.unwrap();
    page.wait_ready().await;
    assert_eq!(page.js(&shows("bottom")).await, json!("entities"));
    // Esc closes the menu and changes nothing else.
    page.click_css("#dock-right .dock-kind").await;
    page.press("\u{E00C}").await;
    assert_eq!(
        page.js("return document.getElementById('dock-menu').hidden")
            .await,
        json!(true)
    );
    // Play from day 0. The reload put the viewer 40 schedule days (2 s of playback) before the
    // end, and a busy CI runner can take that long between the two presses below: playback
    // stops at the end, and the second Space starts it again from the beginning, before `t0`.
    page.ruler().await.send_keys(Key::Home).await.unwrap();
    page.frames(1).await;
    // L finds the sequence wherever it is; Space still plays with it collapsed.
    page.focus_canvas().await;
    page.press("l").await;
    assert_eq!(
        page.js("return document.getElementById('dock-right').classList.contains('collapsed')")
            .await,
        json!(true),
        "L collapses the slot showing the sequence, wherever it is"
    );
    let t0 = page.hook("time()").await.as_f64().unwrap();
    page.press(" ").await;
    page.frames(10).await;
    page.press(" ").await;
    assert!(
        page.hook("time()").await.as_f64().unwrap() > t0,
        "Space plays the schedule"
    );
    // ⌘/Ctrl+G opens a collapsed Entities slot to name the new group.
    let (x, y, w, h) = page.rect("split-bottom").await;
    let (_, _, _, height) = page.rect("dock-bottom").await;
    page.drag_client(
        (x + w / 2.0, y + h / 2.0),
        (x + w / 2.0, y + h / 2.0 + height - 30.0),
    )
    .await;
    assert_eq!(
        page.js("return document.getElementById('dock-bottom').classList.contains('collapsed')")
            .await,
        json!(true)
    );
    page.focus_canvas().await;
    page.chord(&[CONTROL, "g"]).await;
    page.frames(1).await;
    assert_eq!(
        page.js("return document.getElementById('dock-bottom').classList.contains('collapsed')")
            .await,
        json!(false)
    );
    assert_eq!(
        page.js("return document.activeElement.dataset.field").await,
        json!("group-name")
    );
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn dragging_a_box_selects_and_shift_adds() {
    // SEL-001 and SEL-002 end to end, with REN-006's hull outlines on screen.
    let page = open().await;
    page.press("l").await; // a taller view
    page.frames(2).await;
    let ink_before = page.selection_ink_pixels().await;
    let id_of = async |name: &str| {
        page.js(&format!("return window.__basil.screenOf('{name}')[2]"))
            .await
    };
    let (a1, d3) = (id_of("Column A1").await, id_of("Column D3").await);
    // A window (left to right) around column A1, shown while it is dragged out.
    let a = page.screen_box("Column A1").await;
    page.press_canvas((a[0] - 3.0, a[1] - 3.0)).await;
    page.move_canvas((a[2] + 3.0, a[3] + 3.0)).await;
    page.frames(1).await;
    let marquee = page.hook("marquee()").await;
    assert_eq!(marquee[4], json!(0), "left to right is a window: {marquee}");
    assert_eq!(
        page.js("const m = document.getElementById('marquee'); return [m.hidden, m.classList.contains('crossing')]")
            .await,
        json!([false, false])
    );
    page.release().await;
    page.frames(2).await;
    assert!(page.hook("marquee()").await.is_null());
    let selected = page.hook("selected()").await;
    assert!(
        selected.as_array().unwrap().contains(&a1),
        "the window catches A1: {selected}"
    );
    // A crossing (right to left) over D3's middle, with Shift: D3 is added, A1 stays.
    let d = page.screen_box("Column D3").await;
    let (cx, cy) = ((d[0] + d[2]) / 2.0, (d[1] + d[3]) / 2.0);
    page.drag_canvas_with(0, (cx + 5.0, cy + 5.0), (cx - 5.0, cy - 5.0), Some(SHIFT))
        .await;
    page.frames(2).await;
    let selected = page.hook("selected()").await;
    let ids = selected.as_array().unwrap();
    assert!(
        ids.len() >= 2 && ids.contains(&a1) && ids.contains(&d3),
        "Shift + a crossing adds D3: {selected}"
    );
    // The panel marks every selected row and sums them up; only Move works on several.
    assert_eq!(
        page.js(
            "return document.querySelectorAll('#entity-list li[aria-selected=\"true\"]').length"
        )
        .await,
        json!(ids.len())
    );
    assert_eq!(
        page.text("detail-name").await,
        format!("{} elements", ids.len())
    );
    assert!(!page.disabled("tool-move").await);
    assert!(page.disabled("tool-rotate").await && page.disabled("tool-scale").await);
    // Each one's hull is outlined in black.
    assert!(
        page.selection_ink_pixels().await > ink_before + 40,
        "the selection's hull outlines are drawn"
    );
    page.save_screenshot("box-select.png").await;
    // Delete removes them all, and one undo brings them all back.
    let count = page.hook("entityCount()").await.as_u64().unwrap();
    // (Focused without a click, which would select again.)
    page.js("document.getElementById('viewport').focus(); return 0")
        .await;
    page.press("\u{E017}").await;
    page.frames(1).await;
    assert_eq!(
        page.hook("entityCount()").await.as_u64().unwrap(),
        count - ids.len() as u64
    );
    page.chord(&[CONTROL, "z"]).await;
    page.frames(1).await;
    assert_eq!(page.hook("entityCount()").await.as_u64().unwrap(), count);
    page.close().await;
}

/// Per pointer move of a gizmo drag over `moves` moves, in ms, and the DOM changes the Entities
/// and Sequence panels saw meanwhile. Synthetic events through the canvas's own listeners: the
/// time is the handler's (session, engine, panels), batched so the timer's 0.1 ms resolution
/// doesn't hide it. Drawing happens on the next animation frame, as it would anyway.
async fn drag_cost(page: &Page, moves: u32) -> (f64, u64) {
    page.press("2").await;
    let p = page.handle_point("x", 0.4).await;
    let r = page
        .js(&format!(
            "const c = document.getElementById('viewport'); const r = c.getBoundingClientRect();
             const at = (dx) => ({{ clientX: r.left + {x} + dx, clientY: r.top + {y}, pointerId: 1, pointerType: 'mouse', bubbles: true, isPrimary: true }});
             c.dispatchEvent(new PointerEvent('pointermove', {{ ...at(0), buttons: 0 }}));
             c.dispatchEvent(new PointerEvent('pointerdown', {{ ...at(0), button: 0, buttons: 1 }}));
             // From the press to the frame after the last move (which applies what they changed).
             let mutations = 0;
             const watch = new MutationObserver(m => {{ mutations += m.length; }});
             for (const id of ['entities', 'sequence'])
               watch.observe(document.getElementById(id), {{ subtree: true, childList: true, attributes: true, characterData: true }});
             const t0 = performance.now();
             for (let i = 1; i <= {moves}; i++)
               c.dispatchEvent(new PointerEvent('pointermove', {{ ...at(i * 0.5), buttons: 1 }}));
             const per = (performance.now() - t0) / {moves};
             return new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => {{
               mutations += watch.takeRecords().length; watch.disconnect();
               c.dispatchEvent(new PointerEvent('pointerup', {{ ...at({moves} * 0.5), button: 0, buttons: 0 }}));
               done([per, mutations]);
             }})));",
            x = p.0,
            y = p.1
        ))
        .await;
    (r[0].as_f64().unwrap(), r[1].as_u64().unwrap())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with `cargo xtask test --browser`"]
async fn group_moves_cost_the_floor() {
    // docs/plans/active/fast-group-moves.md: dragging many elements costs the move itself.
    let page = open().await;
    page.press("l").await;
    page.frames(2).await;
    let moves = 200;
    // The floor: a pointer move that changes nothing (over empty paper).
    let floor = page
        .js(&format!(
            "const c = document.getElementById('viewport'); const r = c.getBoundingClientRect();
             const t0 = performance.now();
             for (let i = 0; i < {moves}; i++)
               c.dispatchEvent(new PointerEvent('pointermove', {{ clientX: r.left + 20 + (i % 2), clientY: r.top + 300, pointerId: 1, pointerType: 'mouse', bubbles: true, buttons: 0 }}));
             return (performance.now() - t0) / {moves};"
        ))
        .await
        .as_f64()
        .unwrap();
    page.select_by_click("Column A1").await;
    page.frames(2).await;
    let (one, one_mutations) = drag_cost(&page, moves).await;
    let free = page.hook("freeArea()").await;
    let f = |i: usize| free[i].as_f64().unwrap();
    page.drag_canvas_with(0, (f(2) - 4.0, f(3) - 4.0), (f(0) + 4.0, f(1) + 4.0), None)
        .await;
    page.frames(2).await;
    let all = page.hook("selected()").await.as_array().unwrap().len();
    let (many, many_mutations) = drag_cost(&page, moves).await;
    eprintln!(
        "group moves: floor {floor:.3} ms per pointer move; dragging 1 element {one:.3} ms, \
         {all} elements {many:.3} ms; panel DOM changes while dragging: {one_mutations}, {many_mutations}"
    );
    assert!(all >= 70, "the box selected {all} elements");
    // Nothing the panels show changes while moving: no work there at all.
    assert_eq!((one_mutations, many_mutations), (0, 0));
    // What's left is the move itself: before this plan, 10 ms (1 element) and 220 ms (73).
    assert!(one < floor + 2.0, "1 element: {one:.3} ms per move");
    assert!(many < floor + 4.0, "{all} elements: {many:.3} ms per move");
    page.close().await;
}
