//! Exercise the actual loopback bridge without credentials or a model.
use super::*;
use std::io::Read;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
struct Adapter {
    port: u16,
    log: Arc<Mutex<Vec<Value>>>,
}

impl Adapter {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let adapter = Self {
            port: listener.local_addr().unwrap().port(),
            log: Arc::default(),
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
                "move" => json!({"id":req["id"],"delta":[1,0,0]}),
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

    fn requests(&self, kind: &str) -> Vec<Value> {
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
    async fn await_text(&self, id: &str, needle: &str) {
        for _ in 0..100 {
            if self.text(id).await.contains(needle) {
                return;
            }
            self.frames(2).await;
        }
        panic!("Expected {needle} in {id}, saw {}", self.text(id).await);
    }

    async fn connect(&self, adapter: &Adapter) {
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
    assert!(first.requests("move").is_empty());
    page.click_css("#agent-ask").await;
    page.await_text("agent-status", "Move Sink").await;
    let request = first.requests("move").pop().unwrap();
    assert_eq!(request["entity"], sink["id"]);
    assert_eq!(request["origin"], sink["origin"]);
    assert_eq!(request["size"], sink["geometry"]["size"]);
    assert_eq!(request["start"], sink["lifespan"]["start"]);
    assert_eq!(request["end"], sink["lifespan"]["end"]);
    assert_eq!(page.run_data("Sink").await, sink);
    page.save_screenshot("agent-confirm.png").await;
    page.click_css("#agent-apply").await;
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
    page.click_css("#agent-ask").await;
    page.await_text("agent-status", "Move Sink").await;
    assert_eq!(second.requests("move").len(), 1);
    assert_eq!(first.requests("move").len(), 1);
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
    page.await_text("route-tools", "Suggestion ready").await;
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
