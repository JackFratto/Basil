//! Asking for a layout in words, and choosing between the options as ghosts in the scene.
use super::agent::Adapter;
use super::*;

const COUNTER: [&str; 3] = ["Service counter", "Sink", "Power outlet"];

impl Page {
    /// Ask the connected agent in words, without waiting for the reply.
    pub(super) async fn ask_in_words(&self, words: &str) {
        self.type_into("#design-words", words).await; // Ends with Enter, which asks.
        self.await_text("design-words-asked", words).await;
    }

    async fn counter(&self) -> Vec<Value> {
        let mut parts = Vec::new();
        for name in COUNTER {
            parts.push(self.run_data(name).await);
        }
        parts
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn cafe_design_flip_keep_undo_and_repair() {
    let page = open_at("?sample=cafe", "1560,1100").await;
    let adapter = Adapter::start();
    page.click_css("#agent-toggle").await;
    page.connect(&adapter).await;
    let original = page.counter().await;
    let before = std::fs::read_to_string(page.save_file().await).unwrap();
    page.select_counter().await;
    page.await_text(
        "design-scope",
        "3 parts may change. Asking shares 9 parts of any date",
    )
    .await;

    // The agent takes its time. The designer looks around and works on something else.
    adapter.hold(true);
    page.ask_in_words("open up the entrance").await;
    page.await_text("design-thinking", "Your agent is thinking")
        .await;
    assert!(page.hidden("design-form").await);
    page.click_row("Service wall").await;
    page.press("f").await;
    page.frames(3).await;
    assert!(!page.hidden("design-thinking").await);
    page.save_screenshot("design-thinking.png").await;
    adapter.hold(false);
    page.await_text("design-options", "Slide a metre east")
        .await;
    let asked = adapter.requests("design").pop().unwrap();
    assert_eq!(asked["words"], "open up the entrance");
    assert_eq!(asked["parts"].as_array().unwrap().len(), 9);

    // Flip through all three and back to the layout as it is.
    page.press("\u{E011}").await; // Home
    let facts = [
        "Changes 3 parts · breaks 2 connections · same cost",
        "Changes 3 parts · breaks 2 connections · same cost",
        "Changes 3 parts · adds 1 part · breaks 2 connections · $",
    ];
    for (i, fact) in facts.into_iter().enumerate() {
        page.await_text("design-facts", fact).await;
        page.save_screenshot(&format!("design-option-{}.png", i + 1))
            .await;
        page.press("]").await;
    }
    page.await_text("design-facts", "The layout as it is now")
        .await;
    assert!(page.hidden("design-keep").await);
    assert_eq!(page.counter().await, original);
    assert!(page.disabled("undo").await);

    // Escape puts them away, and the saved project is the one from before asking.
    page.press("[").await;
    page.press(ESCAPE).await;
    page.frames(2).await;
    assert!(page.hidden("design-round").await);
    let after = std::fs::read_to_string(page.save_file().await).unwrap();
    assert_eq!(after, before);

    // Ask again and keep the first. The services it leaves behind get their suggestions.
    page.select_counter().await;
    page.ask_in_words("like that, but leave room for a queue")
        .await;
    page.await_text("design-facts", facts[0]).await;
    let asked = adapter.requests("design").pop().unwrap();
    assert_eq!(asked["earlier"][0]["words"], "open up the entrance");
    assert_eq!(
        asked["earlier"][0]["option"]["title"],
        "Slide, with a screen"
    );
    assert!(adapter.requests("repair").is_empty());
    page.press("k").await;
    page.await_text("route-tools", "Review suggestion").await;
    assert_eq!(adapter.requests("repair").len(), 2);
    for (now, was) in page.counter().await.iter().zip(&original) {
        assert_eq!(
            now["origin"][0],
            json!(was["origin"][0].as_f64().unwrap() + 1.0)
        );
    }
    assert_eq!(page.text("detail-name").await, "3 elements");
    page.save_screenshot("design-kept.png").await;
    page.click_css("#undo").await;
    page.frames(2).await;
    assert!(page.disabled("undo").await);
    let undone = std::fs::read_to_string(page.save_file().await).unwrap();
    assert_eq!(undone, before);
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn cafe_design_refused_cancelled_and_outdated() {
    let page = open_at("?sample=cafe", "1560,1100").await;
    let adapter = Adapter::with_invalid_reply(true);
    page.click_css("#agent-toggle").await;
    page.connect(&adapter).await;
    // Hidden parts are not shared, and the count says so straight away.
    page.click_row("Sink").await;
    page.press("h").await;
    page.await_text("design-scope", "Asking shares 8 parts")
        .await;
    page.press("H").await;
    page.await_text("design-scope", "Asking shares 9 parts")
        .await;
    page.press(ESCAPE).await;
    // Before the counter stands it is still shared, but may not change.
    let ruler = page.ruler().await;
    for (key, scope) in [
        (Key::Left, "4 parts may change. Asking shares 9 parts"),
        (Key::Right, "7 parts may change. Asking shares 9 parts"),
    ] {
        for _ in 0..2 {
            ruler.send_keys(key.clone()).await.unwrap();
        }
        page.await_text("design-scope", scope).await;
    }
    page.click_css("#design-ask").await;
    page.await_text("design-note", "Say what you'd like to change")
        .await;
    page.click_row("Sink").await;
    let sink = page.run_data("Sink").await;

    // It tries to move the floor, which wasn't offered.
    page.ask_in_words("open it up").await;
    page.await_text("design-note", "No usable options came back")
        .await;
    assert!(page.hidden("design-round").await && !page.hidden("design-form").await);

    // The words come back, to change and try again.
    let typed = "return document.getElementById('design-words').value";
    assert_eq!(page.js(typed).await, "open it up");

    // Typing is typing: no key in the words flips, keeps or draws anything.
    let words = page.driver.find(By::Css("#design-words")).await.unwrap();
    words.clear().await.unwrap();
    words.send_keys("keep [this] back").await.unwrap();
    assert_eq!(adapter.requests("design").len(), 1);
    assert_eq!(page.run_data("Sink").await, sink);
    page.click_css("#agent-off").await;
    assert!(page.hidden("design").await);

    let adapter = Adapter::start();
    page.connect(&adapter).await;
    adapter.hold(true);
    page.ask_in_words("move the sink").await;
    page.click_css("#design-discard").await;
    page.frames(2).await;
    assert_eq!(page.js(typed).await, "move the sink");
    page.driver
        .find(By::Css("#design-words"))
        .await
        .unwrap()
        .clear()
        .await
        .unwrap();
    adapter.hold(false);
    page.frames(10).await;
    assert!(page.hidden("design-round").await);

    // Moving the part by hand outdates what the agent worked out for it.
    page.ask_in_words("move the sink").await;
    page.await_text("design-options", "Slide a metre east")
        .await;
    page.chord(&[SHIFT, "\u{E014}"]).await;
    page.await_text("design-facts", "Those parts have changed since")
        .await;
    assert!(page.hidden("design-options").await && page.hidden("design-keep").await);
    page.close().await;
}
