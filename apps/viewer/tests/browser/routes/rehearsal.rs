//! The café demo from start to finish: by hand, through an agent, and with the two mixed.
use super::agent::Adapter;
use super::*;

const PARTS: [&str; 9] = [
    "Café floor",
    "Service wall",
    "Fixed drain",
    "Electrical panel",
    "Waste run",
    "Cable tray",
    "Service counter",
    "Sink",
    "Power outlet",
];
const COUNTER: &str = "Service counter";
const FIRST_DAY: i64 = basil_sample::PROJECT_START;

impl Page {
    /// Every part with its place, path, dates, links and system, the warnings, and how many
    /// parts are installed on each of the first ten days.
    async fn project(&self) -> Value {
        self.press(ESCAPE).await;
        self.press("3").await; // Render counts only installed parts.
        let mut parts = Vec::new();
        for name in PARTS {
            let part = self.run_data(name).await;
            assert!(!part.is_null(), "{name}");
            parts.push(part);
        }
        let ruler = self.ruler().await;
        ruler.send_keys(Key::Home).await.unwrap();
        let mut playback = Vec::new();
        for day in 0..10 {
            self.frames(2).await;
            assert_eq!(
                self.hook("time()").await,
                json!(FIRST_DAY + day * basil_sample::DAY)
            );
            playback.push(self.count().await);
            ruler.send_keys(Key::Right).await.unwrap();
        }
        self.press("2").await;
        self.frames(2).await;
        json!({
            "parts": parts,
            "systems": self.hook("systems()").await,
            "warnings": self.text("route-tools").await,
            "playback": playback,
        })
    }

    /// Take back every step, then return how many there were.
    async fn undo_all(&self) -> usize {
        for steps in 0..50 {
            if self.disabled("undo").await {
                return steps;
            }
            self.click_css("#undo").await;
            self.frames(2).await;
        }
        panic!("undo never ran out");
    }

    /// Undo and redo the last step, checking that `name` goes back to `before` and returns.
    async fn undo_and_redo(&self, name: &str, before: &Value) {
        let after = self.run_data(name).await;
        assert_ne!(after, *before);
        self.click_css("#undo").await;
        assert_eq!(self.run_data(name).await, *before);
        self.click_css("#redo").await;
        assert_eq!(self.run_data(name).await, after);
        self.frames(2).await;
    }

    /// Ask the agent about the selected part, and apply the reply once it reads as expected.
    async fn ask_and_apply(&self, ask: &str, expected: &str) {
        self.click_css(ask).await;
        self.await_text("agent-status", expected).await;
        self.click_css("#agent-apply").await;
        self.frames(2).await;
    }

    async fn accept_suggestion(&self, run: &str) {
        let review = format!("[aria-label='Review suggestion for {run}']");
        self.driver
            .query(By::Css(review.as_str()))
            .first()
            .await
            .unwrap();
        self.click_css(&review).await;
        self.await_text("route-tools", "Accept repair").await;
        self.route_button("accept").await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn cafe_by_hand_and_through_an_agent_end_the_same() {
    let page = open_at("?sample=cafe", "1560,1100").await;
    let original = page.project().await;

    // By hand: someone puts the counter in first, and the team works around it.
    page.install_counter_early().await;
    page.press(ESCAPE).await;
    let early = page.project().await;
    page.move_counter_one_metre().await;
    page.press(ESCAPE).await;
    page.await_text("route-tools", "2 disconnected ends").await;
    for _ in 0..2 {
        page.route_button("preview").await; // The first one left.
        page.route_button("reconnect").await;
    }
    page.click_row(COUNTER).await;
    for name in ["Waste run", "Cable tray"] {
        page.install_after(name).await;
    }
    let by_hand = page.project().await;
    page.save_screenshot("rehearsal-by-hand.png").await;
    assert_eq!(page.undo_all().await, 8);
    assert_eq!(page.project().await, original);
    page.close().await;

    // The same mistake, with the same work left to the agent.
    let page = open_at("?sample=cafe", "1560,1100").await;
    let adapter = Adapter::keeping_bends();
    page.install_counter_early().await;
    page.press(ESCAPE).await;
    assert_eq!(page.project().await, early);
    page.click_css("#agent-toggle").await;
    page.connect(&adapter).await;
    page.select_counter().await;
    page.ask_in_words("slide the counter a metre east").await;
    page.await_text("design-options", "Slide a metre east")
        .await;
    // It saw the sizes and dates before suggesting anything.
    let asked = adapter.requests("design").pop().unwrap();
    for part in asked["parts"].as_array().unwrap() {
        let before = page.run_data(part["name"].as_str().unwrap()).await;
        assert_eq!(part["start"], before["lifespan"]["start"]);
        assert_eq!(part["size"].as_array().unwrap().len(), 3);
    }
    page.click_css("#design-keep").await;
    page.press(ESCAPE).await;
    for run in ["Waste run", "Cable tray"] {
        page.accept_suggestion(run).await;
    }
    page.click_row(COUNTER).await;
    page.click_css("#agent-order").await;
    page.await_text(
        "agent-status",
        "Install Service counter after Waste run and Cable tray?",
    )
    .await;
    page.save_screenshot("rehearsal-order.png").await;
    let asked = adapter.requests("order").pop().unwrap();
    assert_eq!(asked["start"], json!(FIRST_DAY + 3 * basil_sample::DAY));
    let services = asked["services"].as_array().unwrap();
    assert_eq!(services.len(), 2);
    for (service, (name, day)) in services.iter().zip([("Waste run", 5), ("Cable tray", 7)]) {
        assert_eq!(service["name"], name);
        assert_eq!(service["linked"], false);
        assert_eq!(service["start"], json!(FIRST_DAY + day * basil_sample::DAY));
    }
    page.click_css("#agent-apply").await;
    let by_agent = page.project().await;
    page.save_screenshot("rehearsal-by-agent.png").await;

    assert_eq!(by_agent, by_hand);
    assert_eq!(by_agent["warnings"], "");
    assert_eq!(by_agent["playback"], original["playback"]);
    assert_ne!(early["playback"], original["playback"]);
    assert_eq!(page.undo_all().await, 7);
    assert_eq!(page.project().await, original);
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn cafe_people_and_an_agent_edit_each_others_work_then_reopen_it() {
    let page = open_at("?sample=cafe", "1560,1100").await;
    let adapter = Adapter::start();
    page.install_counter_early().await;
    page.press(ESCAPE).await;
    page.click_css("#agent-toggle").await;
    page.connect(&adapter).await;
    page.move_counter_one_metre().await;
    page.press(ESCAPE).await;

    // The agent repairs the waste run, then a person moves the bend it added.
    page.accept_suggestion("Waste run").await;
    page.click_row("Waste run").await;
    let repaired = page.run_data("Waste run").await;
    page.click_css("#route-tools [data-route='bend'][data-index='1']")
        .await;
    page.route_point(DVec3::new(-0.48, 0.96, 1.2)).await;
    page.undo_and_redo("Waste run", &repaired).await;

    // A person draws the tray, then tells the agent to change that path.
    page.press(ESCAPE).await;
    page.click_row("Cable tray").await;
    page.route_button("sketch").await;
    page.select_by_click("Electrical panel").await;
    page.route_point(DVec3::new(0.9, 0.8, 1.2)).await;
    page.route_button("end").await;
    page.select_by_click("Power outlet").await;
    page.frames(2).await;
    let drawn = page.run_data("Cable tray").await;
    page.await_text("route-tools", "Sketch path").await;
    assert!(!page.text("route-tools").await.contains("disconnected"));
    assert!(page.hidden("agent-order").await);
    page.click_css("#agent-path").await;
    page.await_text("route-tools", "Accept path").await;
    assert_eq!(page.run_data("Cable tray").await, drawn);
    assert!(page.hidden("agent-path").await);
    page.save_screenshot("rehearsal-path.png").await;
    let asked = adapter.requests("path").pop().unwrap();
    assert_eq!(asked["bends"], drawn["route"]["bends"]);
    page.route_button("accept").await;
    let mut expected = drawn.clone();
    let bend = drawn["route"]["bends"][0][0].as_f64().unwrap();
    expected["route"]["bends"][0][0] = json!(bend + 0.25);
    assert_eq!(page.run_data("Cable tray").await, expected);
    page.undo_and_redo("Cable tray", &drawn).await;

    // One link each. The agent is told which one is already there.
    page.click_row(COUNTER).await;
    page.install_after("Waste run").await;
    page.ask_and_apply("#agent-order", "Install Service counter after Cable tray?")
        .await;
    assert_eq!(page.start_day(COUNTER).await, 8);

    let agreed = page.project().await;
    assert_eq!(agreed["warnings"], "");
    page.save_screenshot("rehearsal-mixed.png").await;
    let file = page.save_file().await;
    let sent = adapter.requests("hello").len() + adapter.requests("repair").len();

    // Someone else opens the file. It brings the work, and nobody's agent.
    let other = open().await;
    other.pick_file(&file).await;
    other.await_run("Sink").await;
    assert_eq!(other.project().await, agreed);
    assert!(other.disabled("undo").await);
    other.click_css("#agent-toggle").await;
    assert!(!other.hidden("agent-connect").await);
    assert!(other.hidden("agent-actions").await);
    assert_eq!(other.text("agent-status").await, "");
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(!saved.contains("agent"));
    let saved: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(
        saved.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["version", "scene", "shapes"]
    );
    assert_eq!(
        adapter.requests("hello").len() + adapter.requests("repair").len(),
        sent
    );
    other.save_screenshot("rehearsal-reopened.png").await;
    other.close().await;
    page.close().await;
}
