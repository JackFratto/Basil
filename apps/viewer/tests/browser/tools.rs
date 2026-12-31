//! An agent reads and changes the open project through the real `basil mcp`.
use super::*;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

struct Mcp {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    port: u16,
}

impl Mcp {
    fn start(folder: &Path) -> Mcp {
        let port = TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .unwrap()
            .port();
        let basil = std::env::var("BASIL_CLI").expect("`cargo xtask test --browser` sets it");
        let mut child = Command::new(basil)
            .args(["mcp", "--port", &port.to_string(), "--origin"])
            .arg(base_url().trim_end_matches('/'))
            .arg(folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Mcp {
            input: child.stdin.take(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
            port,
        }
    }

    /// What a tool found, or in words what went wrong.
    fn call(&mut self, tool: &str, arguments: &Value) -> Result<Value, String> {
        let result = self.result(tool, arguments);
        let text = result["content"][0]["text"].as_str().unwrap_or_default();
        if result["isError"] == true {
            return Err(text.into());
        }
        serde_json::from_str(text).map_err(|e| e.to_string())
    }

    fn result(&mut self, tool: &str, arguments: &Value) -> Value {
        let request = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
            "name": tool, "arguments": arguments,
            "_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"},
        }});
        writeln!(self.input.as_mut().unwrap(), "{request}").unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let mut reply: Value = serde_json::from_str(&line).unwrap();
        reply["result"].take()
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        // It ends when its input does.
        drop(self.input.take());
        let _ = self.child.wait();
    }
}

impl Page {
    async fn connect_tools(&self, mcp: &Mcp) {
        self.type_into("#agent-port", &mcp.port.to_string()).await;
        self.click_css("#agent-connect").await;
        self.await_text("agent-status", "can read this project")
            .await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn an_agent_reads_the_open_project_as_it_would_its_file() {
    let page = open_at("?sample=cafe", "1560,1100").await;
    // Breaks the connections to the counter's services.
    page.move_counter_one_metre().await;
    let file = page.save_file().await;
    let name = file.file_name().unwrap().to_str().unwrap();
    let mut mcp = Mcp::start(file.parent().unwrap());
    let said = mcp.call("outline", &json!({})).unwrap_err();
    assert!(said.contains(&format!("enter port {}", mcp.port)), "{said}");

    page.click_css("#agent-toggle").await;
    page.connect_tools(&mcp).await;
    let open = mcp.call("outline", &json!({})).unwrap();
    assert_ne!(open["brokenConnections"], json!([]));
    assert_eq!(open, mcp.call("outline", &json!({"file": name})).unwrap());
    // It can't answer what a personal adapter is asked.
    assert_eq!(
        page.js("return document.getElementById('design').checkVisibility()")
            .await,
        json!(false)
    );

    page.click_row("Sink").await;
    let found = mcp.call("find", &json!({"selected": true})).unwrap();
    assert_eq!(
        (&found["matches"], &found["elements"][0]["name"]),
        (&json!(1), &json!("Sink"))
    );
    let said = mcp.call("find", &json!({"group": 9999})).unwrap_err();
    assert!(said.contains("outline lists them"), "{said}");
    page.save_screenshot("agent-reads.png").await;

    // Another tab takes over, and this one says so.
    let other = open_at("?sample=cafe", "1560,1100").await;
    other.click_css("#agent-toggle").await;
    other.connect_tools(&mcp).await;
    page.await_text("agent-status", "Another tab connected")
        .await;
    let found = mcp.call("find", &json!({"selected": true})).unwrap();
    assert_eq!(found["matches"], 0);

    other.click_css("#agent-off").await;
    let mut said = String::new();
    for _ in 0..100 {
        // The goodbye may still be on its way.
        match mcp.call("outline", &json!({})) {
            Err(why) => {
                said = why;
                break;
            }
            Ok(_) => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }
    assert!(said.contains("onnect"), "{said}");

    // The agent ends, and the tab doesn't go on asking.
    other.connect_tools(&mcp).await;
    drop(mcp);
    other
        .await_text("agent-status", "Your agent has stopped")
        .await;
}

fn slide(x: f64) -> Value {
    json!({
        "title": "Move counter",
        "steps": [{"type": "move", "entities": [7, 8, 9], "delta": [x, 0, 0]}],
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "browser e2e: run with cargo xtask test --browser"]
async fn an_agent_proposes_a_change_and_edits_once_it_may() {
    let page = open_at("?sample=cafe", "1560,1100").await;
    let folder = page.save_file().await;
    let mut mcp = Mcp::start(folder.parent().unwrap());
    page.click_css("#agent-toggle").await;
    page.connect_tools(&mcp).await;
    let before = page.pose("Sink").await.origin.x;
    let moved = async || page.pose("Sink").await.origin.x - before;
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;

    // A proposal is drawn, and is the person's to keep.
    let said = mcp.call("change", &slide(1.0)).unwrap();
    assert_eq!(said["yourLastChange"]["outcome"], "waiting");
    page.await_text("design-facts", "breaks 2 connections")
        .await;
    page.await_text("design-words-asked", "Your agent proposes")
        .await;
    assert!(page.hidden("design-form").await);
    page.click_css("#agent-toggle").await;
    page.save_screenshot("agent-proposes.png").await;
    assert!(near(moved().await, 0.0) && page.disabled("undo").await);
    // One that takes its place has to be looked at before it can be kept.
    mcp.call("change", &slide(1.0)).unwrap();
    page.await_text("design-facts", "Press the change to see it")
        .await;
    assert!(page.hidden("design-keep").await);
    page.click_css("#design-options button:nth-child(2)").await;
    page.click_css("#design-keep").await;
    assert!(near(moved().await, 1.0));
    let found = mcp.call("outline", &json!({})).unwrap();
    assert_eq!(found["yourLastChange"]["outcome"], "kept");
    let said = mcp.call("undo", &json!({})).unwrap_err();
    assert!(said.contains("press Undo"), "{said}");
    page.click_css("#undo").await;
    assert!(near(moved().await, 0.0));

    // Allowed to, it edits and takes its edit back.
    page.click_css("#agent-toggle").await;
    page.click_css("#agent-edits").await;
    page.await_text("agent-status", "read and change this project")
        .await;
    let said = mcp.call("change", &slide(1.0)).unwrap();
    assert_eq!(said["yourLastChange"]["outcome"], "kept");
    assert!(near(moved().await, 1.0) && page.hidden("design").await);
    mcp.call("undo", &json!({})).unwrap();
    assert!(near(moved().await, 0.0));

    // Off again for the next connection. A proposal outlasts the agent that made it.
    page.click_css("#agent-edits").await;
    mcp.call("change", &slide(1.0)).unwrap();
    page.click_css("#agent-edits").await;
    drop(mcp);
    page.await_text("agent-status", "Your agent has stopped")
        .await;
    assert_eq!(
        page.js("return document.getElementById('agent-edits').checked")
            .await,
        json!(false)
    );
    assert!(!page.hidden("design").await);
    page.focus_canvas().await;
    page.press("k").await;
    assert!(near(moved().await, 1.0));
    page.frames(2).await;
    assert!(page.hidden("design").await);
}
