//! Chrome proof through the existing café controls, with read-only observations.
use super::*;

#[path = "routes/agent.rs"]
mod agent;
#[path = "routes/design.rs"]
mod design;
#[path = "routes/rehearsal.rs"]
mod rehearsal;

impl Page {
    pub(super) async fn select_counter(&self) {
        // A left-to-right window encloses the three parts without catching either run.
        let mut bounds = self.screen_box("Service counter").await;
        for name in ["Sink", "Power outlet"] {
            let b = self.screen_box(name).await;
            bounds[0] = bounds[0].min(b[0]);
            bounds[1] = bounds[1].min(b[1]);
            bounds[2] = bounds[2].max(b[2]);
            bounds[3] = bounds[3].max(b[3]);
        }
        self.drag_canvas(
            (bounds[0] - 3.0, bounds[1] - 3.0),
            (bounds[2] + 3.0, bounds[3] + 3.0),
            false,
        )
        .await;
        self.frames(2).await;
        assert_eq!(self.text("detail-name").await, "3 elements");
    }

    pub(super) async fn move_counter_one_metre(&self) {
        self.select_counter().await;
        self.chord(&[SHIFT, "\u{E014}"]).await; // Shift+Right, one metre along +X.
    }

    pub(super) async fn run_data(&self, name: &str) -> Value {
        self.hook(&format!("run('{name}')")).await
    }

    async fn route_button(&self, key: &str) {
        self.click_css(&format!("#route-tools [data-route='{key}']"))
            .await;
        self.frames(2).await;
    }

    async fn route_point(&self, world: DVec3) {
        let (x, y) = self.screen_of_point(world).await;
        self.click_canvas(x, y).await;
        self.frames(2).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn cafe_route_sketch_both_systems_adjust_undo_and_cancel() {
    let page = open_at("?sample=cafe", "1560,1100").await;
    page.press("c").await;
    let runs = [
        ("Waste run", "Fixed drain", "Sink", -1.2, -0.53),
        ("Cable tray", "Electrical panel", "Power outlet", 0.4, 0.54),
    ];
    for (name, source, target, x, dx) in runs {
        let original = page.run_data(name).await;
        page.click_row(name).await;
        page.route_button("sketch").await;
        page.select_by_click(source).await;
        page.route_point(DVec3::new(x + dx, 0.80, 1.20)).await;
        assert_eq!(page.run_data(name).await, original);
        page.route_button("end").await;
        page.select_by_click(target).await;
        page.frames(2).await;
        let edited = page.run_data(name).await;
        assert_eq!(
            edited["route"]["start"]["attach"],
            original["route"]["start"]["attach"]
        );
        assert_eq!(
            edited["route"]["end"]["attach"],
            original["route"]["end"]["attach"]
        );
        assert_eq!(edited["route"]["bends"].as_array().unwrap().len(), 1);
        assert!(
            (edited["route"]["bends"][0][0].as_f64().unwrap() - dx).abs() < 0.02,
            "{edited}"
        );
        assert_eq!(edited["properties"], original["properties"]);
        page.press(ESCAPE).await;
        page.frames(2).await;
        // Click a visible new segment well away from the original straight box.
        let mid = DVec3::new(x + dx * 0.5, 1.1, 1.2);
        page.route_point(mid).await;
        assert_eq!(page.text("detail-name").await, name);
        page.press(ESCAPE).await;
    }
    page.frames(2).await;
    assert_eq!(page.hook("coloring()").await, json!("systems"));
    // Sample the new segments away from the fixtures and the old straight boxes.
    // Both are warm against the neutral floor. The tray is more yellow than the pipe.
    let canvas = page.canvas().await;
    for (x, electrical) in [(-1.465, false), (0.67, true)] {
        let (u, v) = page.screen_of_point(DVec3::new(x, 1.1, 1.2)).await;
        let mut matched = 0;
        for dy in -2..=2 {
            for dx in -2..=2 {
                let px = ((u + f64::from(dx)) * canvas.scale).round() as u32;
                let py = ((v + f64::from(dy)) * canvas.scale).round() as u32;
                let i = ((py * canvas.width + px) * 4) as usize;
                let [r, g, b] = [0, 1, 2].map(|k| i32::from(canvas.rgba[i + k]));
                if r - b > 15 && (g - b > 20) == electrical {
                    matched += 1;
                }
            }
        }
        assert!(matched >= 5, "missing service color at {u}, {v}");
    }
    page.save_screenshot("routes-sketch.png").await;
    let before = page.run_data("Waste run").await;
    let tray = page.run_data("Cable tray").await;
    page.click_row("Waste run").await;
    page.route_button("bend").await;
    let dest = DVec3::new(-0.64, 0.8, 1.2);
    let (x, y) = page.screen_of_point(dest).await;
    page.hover(x, y).await;
    page.frames(2).await;
    page.save_screenshot("routes-bend.png").await;
    page.route_point(dest).await;
    let after = page.run_data("Waste run").await;
    let mut expected = before.clone();
    expected["route"]["bends"] = after["route"]["bends"].clone();
    assert_ne!(before, after);
    assert_eq!(after, expected);
    page.chord(&[CONTROL, "z"]).await;
    assert_eq!(page.run_data("Waste run").await, before);
    page.chord(&[CONTROL, SHIFT, "z"]).await;
    assert_eq!(page.run_data("Waste run").await, after);
    page.route_button("sketch").await;
    page.select_by_click("Fixed drain").await;
    page.route_point(DVec3::new(-1.7, 0.7, 1.2)).await;
    page.press(ESCAPE).await;
    page.frames(2).await;
    assert_eq!(page.run_data("Waste run").await, after);
    assert_eq!(page.run_data("Cable tray").await, tray);
    assert_eq!(page.count().await, 9);
    page.save_screenshot("routes-edited.png").await;
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn cafe_route_repair_clears_only_the_chosen_warning() {
    let page = open_at("?sample=cafe", "1560,1100").await;
    page.press("c").await;
    assert_eq!(page.text("route-tools").await, "");
    let waste = page.run_data("Waste run").await;
    let tray = page.run_data("Cable tray").await;
    page.move_counter_one_metre().await;
    page.press(ESCAPE).await;
    page.frames(2).await;
    let counter = page.run_data("Service counter").await;
    let warnings = page.text("route-tools").await;
    assert_eq!(warnings.matches("1.00 m").count(), 2, "{warnings}");
    for label in [
        "2 disconnected ends",
        "Waste run",
        "Sink",
        "Cable tray",
        "Power outlet",
    ] {
        assert!(warnings.contains(label), "{warnings}");
    }
    assert_eq!(page.run_data("Waste run").await, waste);
    assert_eq!(page.run_data("Cable tray").await, tray);
    page.save_screenshot("routes-breaks.png").await;
    page.route_button("preview").await;
    assert!(page.text("route-tools").await.contains("Reconnect to Sink"));
    page.save_screenshot("routes-preview.png").await;
    page.route_button("cancel").await;
    assert_eq!(page.run_data("Waste run").await, waste);
    assert!(page.text("route-tools").await.starts_with(&warnings));
    page.route_button("preview").await;
    page.route_button("reconnect").await;
    let remaining = page.text("route-tools").await;
    assert!(
        remaining.contains("1 disconnected end") && remaining.contains("Power outlet"),
        "{remaining}"
    );
    assert!(!remaining.contains("Waste run"));
    let repaired = page.run_data("Waste run").await;
    let mut expected = waste.clone();
    let endpoint = &repaired["route"]["end"]["point"];
    for (i, value) in [1.0, -0.6, 0.0].into_iter().enumerate() {
        assert!(
            (endpoint[i].as_f64().unwrap() - value).abs() < 1e-12,
            "{endpoint}"
        );
    }
    expected["route"]["end"]["point"] = endpoint.clone();
    assert_eq!(repaired, expected);
    page.save_screenshot("routes-repaired.png").await;
    page.chord(&[CONTROL, "z"]).await;
    page.frames(2).await;
    assert_eq!(page.text("route-tools").await, warnings);
    assert_eq!(page.run_data("Waste run").await, waste);
    page.chord(&[CONTROL, SHIFT, "z"]).await;
    page.frames(2).await;
    assert_eq!(page.text("route-tools").await, remaining);
    assert_eq!(page.run_data("Waste run").await, repaired);
    assert_eq!(page.run_data("Cable tray").await, tray);
    assert_eq!(page.run_data("Service counter").await, counter);
    page.close().await;
}
