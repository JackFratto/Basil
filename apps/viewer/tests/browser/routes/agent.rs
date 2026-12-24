//! Exercise the actual loopback bridge without credentials or a model.
use super::*;
use std::io::Read;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone)]
pub(super) struct Adapter {
    pub(super) port: u16,
    invalid: Arc<AtomicBool>,
    /// Repairs move only the broken end, as reconnecting by hand does.
    keep_bends: bool,
    /// While set, a design request waits for its answer.
    held: Arc<AtomicBool>,
    log: Arc<Mutex<Vec<Value>>>,
}

impl Adapter {
    pub(super) fn start() -> Self {
        Self::with(false, false)
    }

    pub(super) fn keeping_bends() -> Self {
        Self::with(false, true)
    }

    pub(super) fn with_invalid_reply(invalid: bool) -> Self {
        Self::with(invalid, false)
    }

    fn with(invalid: bool, keep_bends: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let adapter = Self {
            port: listener.local_addr().unwrap().port(),
            log: Arc::default(),
            invalid: Arc::new(AtomicBool::new(invalid)),
            keep_bends,
            held: Arc::default(),
        };
        let server = adapter.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let _ = server.respond(&mut stream);
            }
        });
        adapter
    }

    pub(super) fn hold(&self, on: bool) {
        self.held.store(on, Ordering::Relaxed);
    }

    /// Three ways to change what may change.
    fn options(&self, req: &Value) -> Value {
        if self.invalid.load(Ordering::Relaxed) {
            return json!([{"title":"Move the floor",
                "steps":[{"type":"move","entities":[1],"delta":[1,0,0]}]}]);
        }
        let ids: Vec<_> = req["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|p| p["change"] == true)
            .map(|p| p["entity"].clone())
            .collect();
        let slide = |x: f64| json!({"type":"move","entities":ids,"delta":[x,0,0]});
        json!([
            {"title":"Slide a metre east","steps":[slide(1.0)]},
            {"title":"Turn it","steps":[{"type":"turn","entities":ids,"degrees":90}]},
            {"title":"Slide, with a screen","steps":[slide(-0.5),
                {"type":"add","asset":"partition","at":[1.6,-0.9,0.2],"turn":90,"size":[1.5,0.12,1.2]}]},
        ])
    }

    fn respond(&self, stream: &mut TcpStream) -> std::io::Result<()> {
        let mut reader = BufReader::new(&*stream);
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let preflight = line.starts_with("OPTIONS /basil ");
        if !preflight && !line.starts_with("POST /basil ") {
            return Ok(());
        }
        let origin = base_url().trim_end_matches('/');
        let mut len = 0;
        let mut allowed = false;
        loop {
            line.clear();
            if reader.read_line(&mut line)? == 0 {
                return Ok(());
            }
            if line.trim().is_empty() {
                break;
            }
            let lower = line.to_ascii_lowercase();
            if let Some(n) = lower.strip_prefix("content-length:") {
                len = n.trim().parse::<usize>().map_err(std::io::Error::other)?;
            }
            if let Some(site) = lower.strip_prefix("origin:") {
                allowed = site.trim() == origin;
            }
            assert!(!lower.starts_with("cookie:") && !lower.starts_with("authorization:"));
        }
        if !allowed || len > 16384 {
            return Ok(());
        }
        let response = if preflight {
            String::new()
        } else {
            let mut data = vec![0; len];
            reader.read_exact(&mut data)?;
            let req: Value = serde_json::from_slice(&data)?;
            self.log
                .lock()
                .map_err(|_| std::io::Error::other("adapter log unavailable"))?
                .push(req.clone());
            match req["type"].as_str().unwrap_or_default() {
                "hello" => json!({"version":1}),
                "design" => {
                    while self.held.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    json!({"id":req["id"],"options":self.options(&req)})
                }
                "repair" if self.invalid.load(Ordering::Relaxed) => {
                    json!({"id":req["id"],"bends":[],"action":"acceptRepair"})
                }
                "repair" if self.keep_bends => json!({"id":req["id"],"bends":req["bends"]}),
                // A quarter of a metre further along the counter.
                "path" => {
                    let mut bends = req["bends"].clone();
                    bends[0][0] = json!(bends[0][0].as_f64().unwrap_or_default() + 0.25);
                    json!({"id":req["id"],"bends":bends})
                }
                "order" => {
                    let after: Vec<_> = req["services"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|s| s["linked"] == false)
                        .map(|s| s["entity"].clone())
                        .collect();
                    json!({"id":req["id"],"after":after})
                }
                "repair" => json!({"id":req["id"],"bends":[[0,0,0],[req["target"][0],0,0]]}),
                _ => Value::Null,
            }
            .to_string()
        };
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: {origin}\r\nAccess-Control-Allow-Headers: Content-Type\r\nAccess-Control-Allow-Methods: POST\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{response}",
            response.len()
        )
    }

    pub(super) fn requests(&self, kind: &str) -> Vec<Value> {
        self.log
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r["type"] == kind)
            .cloned()
            .collect()
    }
}

impl Page {
    pub(super) async fn await_text(&self, id: &str, needle: &str) {
        for _ in 0..100 {
            if self.text(id).await.contains(needle) {
                return;
            }
            self.frames(2).await;
        }
        panic!("Expected {needle} in {id}, saw {}", self.text(id).await);
    }

    pub(super) async fn connect(&self, adapter: &Adapter) {
        self.type_into("#agent-port", &adapter.port.to_string())
            .await;
        self.click_css("#agent-connect").await;
        self.await_text("agent-status", "Connected on port").await;
        assert_eq!(
            adapter.requests("hello"),
            [json!({"type":"hello","version":1})]
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn cafe_agent_confirms_move_undo_and_handoff() {
    let page = open_at("?sample=cafe", "1560,1100").await;
    let (first, second) = (Adapter::start(), Adapter::start());
    page.click_row("Sink").await;
    let sink = page.run_data("Sink").await;
    page.click_css("#agent-toggle").await;
    page.connect(&first).await;
    assert!(first.requests("design").is_empty());
    page.ask_in_words("slide it east").await;
    page.await_text("design-options", "Slide a metre east")
        .await;
    let request = first.requests("design").pop().unwrap();
    let change: Vec<_> = request["parts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["change"] == true)
        .collect();
    assert_eq!(change.len(), 1);
    assert_eq!(change[0]["entity"], sink["id"]);
    assert_eq!(change[0]["at"], json!([-1.2, -0.04, 1.1]));
    assert_eq!(change[0]["size"], json!([0.56, 0.48, 0.2]));
    assert_eq!(change[0]["start"], sink["lifespan"]["start"]);
    assert_eq!(change[0]["end"], sink["lifespan"]["end"]);
    assert_eq!(page.run_data("Sink").await, sink);
    page.save_screenshot("agent-confirm.png").await;
    page.click_css("#design-keep").await;
    page.await_text("route-tools", "1 disconnected end").await;
    let mut moved = sink.clone();
    moved["origin"][0] = json!(sink["origin"][0].as_f64().unwrap() + 1.);
    assert_eq!(page.run_data("Sink").await, moved);
    page.await_text("detail-body", "-0.20, -0.04, 1.20").await;
    page.save_screenshot("agent-moved.png").await;
    page.click_css("#undo").await;
    assert_eq!(page.run_data("Sink").await, sink);
    page.click_css("#agent-off").await;
    page.connect(&second).await;
    page.ask_in_words("slide it east").await;
    page.await_text("design-options", "Slide a metre east")
        .await;
    assert_eq!(second.requests("design").len(), 1);
    assert_eq!(second.requests("design")[0]["earlier"], json!([]));
    assert_eq!(first.requests("design").len(), 1);
    page.click_css("#agent-off").await;
    page.click_css("#redo").await;
    assert_eq!(page.run_data("Sink").await, moved);
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn cafe_agent_receives_two_breaks_once_without_editing() {
    let page = open_at("?sample=cafe", "1560,1100").await;
    let adapter = Adapter::start();
    let original = page.run_data("Waste run").await;
    let tray = page.run_data("Cable tray").await;
    page.click_css("#agent-toggle").await;
    page.connect(&adapter).await;
    page.click_css("#agent-toggle").await;
    page.move_counter_one_metre().await;
    page.press(ESCAPE).await;
    page.await_text("route-tools", "Review suggestion").await;
    page.press("c").await;
    page.frames(5).await;
    let mut requests = adapter.requests("repair");
    requests.sort_by_key(|r| r["run"].as_u64());
    assert_eq!(requests.len(), 2);
    for (request, run, component) in [(&requests[0], 5, 8), (&requests[1], 6, 9)] {
        assert_eq!(request["run"], run);
        assert_eq!(request["side"], "end");
        assert_eq!(request["component"], component);
        assert_eq!(request["end"], json!([0., -0.6, 0.]));
        assert_eq!(request["bends"], json!([[0., 0., 0.]]));
        let target: DVec3 = serde_json::from_value(request["target"].clone()).unwrap();
        assert!(target.distance(DVec3::new(1., -0.6, 0.)) < 1e-10);
        assert!(request.get("properties").is_none());
    }
    assert_eq!(page.run_data("Waste run").await, original);
    assert_eq!(page.run_data("Cable tray").await, tray);
    page.save_screenshot("agent-requests.png").await;
    page.click_css("#undo").await;
    assert_eq!(page.text("route-tools").await, "");
    assert_eq!(adapter.requests("repair").len(), 2);
    page.close().await;
}

async fn open_review() -> Page {
    let page = open_at("?sample=cafe", "1560,1100").await;
    let adapter = Adapter::start();
    page.press("c").await;
    page.click_css("#agent-toggle").await;
    page.connect(&adapter).await;
    page.click_css("#agent-toggle").await;
    page.move_counter_one_metre().await;
    page.press(ESCAPE).await;
    // The responses can arrive in either order. Wait for the waste proposal.
    page.driver
        .query(By::Css("[aria-label='Review suggestion for Waste run']"))
        .first()
        .await
        .unwrap();
    page.click_css("[aria-label='Review suggestion for Waste run']")
        .await;
    page.await_text("route-tools", "Accept repair").await;
    page
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn cafe_agent_decline_preserves_both_warnings_and_undo() {
    let page = open_review().await;
    let waste = page.run_data("Waste run").await;
    let tray = page.run_data("Cable tray").await;
    let counter = page.run_data("Service counter").await;
    page.save_screenshot("agent-preview.png").await;
    page.route_button("decline").await;
    page.await_text("route-tools", "Declined").await;
    assert_eq!(page.run_data("Waste run").await, waste);
    assert_eq!(page.run_data("Cable tray").await, tray);
    assert_eq!(page.run_data("Service counter").await, counter);
    assert!(
        page.text("route-tools")
            .await
            .contains("2 disconnected ends")
    );
    page.save_screenshot("agent-declined.png").await;
    page.click_css("#undo").await;
    assert_eq!(page.text("route-tools").await, "");
    assert_ne!(page.run_data("Service counter").await, counter);
    page.close().await;
}

async fn accept(modify: bool) {
    let page = open_review().await;
    let original = page.run_data("Waste run").await;
    let tray = page.run_data("Cable tray").await;
    if modify {
        page.click_css("[data-route='adjust'][data-index='1']")
            .await;
        page.route_point(DVec3::new(-0.48, 0.96, 1.2)).await;
        page.await_text("route-tools", "Accept changes").await;
        page.save_screenshot("agent-adjusted.png").await;
    }
    assert_eq!(page.run_data("Waste run").await, original);
    page.route_button("accept").await;
    page.await_text("route-tools", "1 disconnected end").await;
    let after = page.run_data("Waste run").await;
    let mut expected = original.clone();
    let path = &after["route"];
    assert_eq!(path["bends"].as_array().unwrap().len(), 2);
    assert_eq!(path["bends"][0], original["route"]["bends"][0]);
    let bend: DVec3 = serde_json::from_value(path["bends"][1].clone()).unwrap();
    let target: DVec3 = serde_json::from_value(path["end"]["point"].clone()).unwrap();
    assert!(target.distance(DVec3::new(1., -0.6, 0.)) < 1e-10);
    let wanted = if modify {
        DVec3::new(0.72, 0.16, 0.)
    } else {
        DVec3::X
    };
    assert!(bend.distance(wanted) < 0.02, "{bend:?} versus {wanted:?}");
    expected["route"]["bends"] = path["bends"].clone();
    expected["route"]["end"]["point"] = path["end"]["point"].clone();
    assert_eq!(after, expected);
    assert_eq!(page.run_data("Cable tray").await, tray);
    page.save_screenshot(if modify {
        "agent-modified-accepted.png"
    } else {
        "agent-accepted.png"
    })
    .await;
    page.click_css("#undo").await;
    page.await_text("route-tools", "2 disconnected ends").await;
    assert_eq!(page.run_data("Waste run").await, original);
    assert_eq!(page.run_data("Cable tray").await, tray);
    page.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn cafe_agent_accepts_one_preview_then_undo_restores_the_break() {
    accept(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn cafe_agent_changes_a_bend_before_accepting() {
    accept(true).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn cafe_agent_stale_preview_closes_and_a_failed_handoff_leaves_manual_repair() {
    let page = open_review().await;
    let original = page.run_data("Waste run").await;
    page.press("\u{E014}").await;
    page.frames(3).await;
    assert_ne!(page.run_data("Waste run").await, original);
    assert!(!page.text("route-tools").await.contains("Accept repair"));
    page.click_css("#undo").await;
    assert_eq!(page.run_data("Waste run").await, original);
    page.click_css("#agent-toggle").await;
    page.click_css("#agent-off").await;
    let invalid = Adapter::with_invalid_reply(true);
    page.connect(&invalid).await;
    page.click_css("#agent-toggle").await;
    page.await_text("route-tools", "No suggestion").await;
    assert_eq!(page.run_data("Waste run").await, original);
    assert!(
        page.text("route-tools")
            .await
            .contains("2 disconnected ends")
    );
    // The adapter recovers. Asking again sends one new request, for this break alone.
    page.driver
        .query(By::Css("[aria-label='Ask again for Waste run']"))
        .first()
        .await
        .unwrap();
    assert_eq!(invalid.requests("repair").len(), 2);
    page.save_screenshot("agent-ask-again.png").await;
    invalid.invalid.store(false, Ordering::Relaxed);
    page.click_css("[aria-label='Ask again for Waste run']")
        .await;
    page.await_text("route-tools", "Review suggestion").await;
    page.frames(5).await;
    let requests = invalid.requests("repair");
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[2]["run"], 5);
    assert_eq!(page.run_data("Waste run").await, original);
    page.route_button("preview").await;
    page.route_button("reconnect").await;
    assert!(
        page.text("route-tools")
            .await
            .contains("1 disconnected end")
    );
    page.close().await;
}
