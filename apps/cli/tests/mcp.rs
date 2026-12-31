//! `basil mcp` as an agent meets it: the program itself, a line at a time.

#![expect(clippy::unwrap_used, reason = "a panic is a failed test")]

use basil_core::schedule::DAY;
use basil_core::{Entity, GroupId, Timestamp};
use basil_session::describe::parse_date;
use basil_session::phase::SequenceOrder;
use basil_session::{Action, Session, import, project};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

const TWO_STOREYS: &[u8] = include_bytes!("../../../crates/basil-ifc/tests/data/TwoStoreys.ifc");
const VERSION: &str = "io.modelcontextprotocol/protocolVersion";

/// The program, serving a folder of its own that goes with it.
struct Server {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    folder: PathBuf,
}

impl Server {
    /// `name` keeps the folders of tests that run together apart.
    fn start(name: &str) -> Server {
        let outer = std::env::temp_dir().join(format!("basil-mcp-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&outer);
        let folder = outer.join("models");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("house.ifc"), TWO_STOREYS).unwrap();
        std::fs::write(outer.join("private.ifc"), TWO_STOREYS).unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_basil"))
            // Any free port, since tests run together.
            .args(["mcp", "--port", "0"])
            .arg(&folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Server {
            input: child.stdin.take(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
            folder,
        }
    }

    fn send(&mut self, line: &str) {
        writeln!(self.input.as_mut().unwrap(), "{line}").unwrap();
    }

    fn read(&mut self) -> Value {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn ask(&mut self, method: &str, params: &Value) -> Value {
        let request = json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params});
        self.send(&request.to_string());
        let reply = self.read();
        assert_eq!(reply["id"], 7);
        reply
    }

    /// What a tool found, or in words what went wrong.
    fn call(&mut self, tool: &str, arguments: &Value) -> Result<Value, String> {
        let params = json!({
            "name": tool, "arguments": arguments, "_meta": {VERSION: "2026-07-28"},
        });
        let result = self.ask("tools/call", &params)["result"].take();
        assert_eq!(result["resultType"], "complete");
        let text = result["content"][0]["text"].as_str().unwrap();
        if result["isError"] == true {
            return Err(text.into());
        }
        serde_json::from_str(text).map_err(|e| e.to_string())
    }

    fn files(&self) -> Vec<String> {
        let files = std::fs::read_dir(&self.folder).unwrap();
        let name = |f: std::io::Result<std::fs::DirEntry>| f.unwrap().file_name();
        let mut files: Vec<_> = files.map(|f| name(f).into_string().unwrap()).collect();
        files.sort();
        files
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // It ends when its input does.
        drop(self.input.take());
        let ended = self.child.wait();
        let _ = std::fs::remove_dir_all(self.folder.parent().unwrap());
        if !std::thread::panicking() {
            assert!(ended.unwrap().success());
        }
    }
}

fn starts(s: &Session) -> Vec<Option<Timestamp>> {
    let start = |e: &Entity| e.lifespan.start;
    s.engine().scene().entities().iter().map(start).collect()
}

#[test]
fn an_agent_sequences_a_building_as_a_person_would() {
    let mut server = Server::start("sequence");
    let found = server
        .call("outline", &json!({"file": "house.ifc"}))
        .unwrap();
    assert_eq!(
        (&found["elements"], &found["alreadyThere"]),
        (&json!(2), &json!(0))
    );
    assert_eq!(found["import"], "2 elements");
    let groups = found["groups"].as_array().unwrap();
    let names: Vec<_> = groups.iter().map(|g| g["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Courtyard", "Studio", "Ground", "Upper"]);
    let (studio, upper) = (&groups[1], &groups[3]);
    assert_eq!(
        (&upper["inside"], &upper["elevation"]),
        (&studio["id"], &json!(3.0))
    );

    // First to see what it would do.
    let mut asked = json!({
        "file": "house.ifc", "group": studio["id"], "startDate": "2027-03-01", "daysBetween": 2,
    });
    let tried = server.call("sequence", &asked).unwrap();
    assert_eq!(tried["saved"], Value::Null);
    assert_eq!(server.files(), ["house.ifc"]);
    asked["saveAs"] = json!("house phased.json");
    let done = server.call("sequence", &asked).unwrap();
    assert_eq!(done["order"], tried["order"]);
    let order = done["order"].as_array().unwrap();
    let names: Vec<_> = order.iter().map(|g| g["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Ground", "Upper"]);
    let days: Vec<_> = order.iter().map(|g| g["first"].as_str().unwrap()).collect();
    assert_eq!(days, ["2027-03-01", "2027-03-03"]);

    // The new project is what the same action makes of the same file.
    assert_eq!(server.files(), ["house phased.json", "house.ifc"]);
    let original = std::fs::read(server.folder.join("house.ifc")).unwrap();
    assert_eq!(original, TWO_STOREYS);
    let saved = std::fs::read(server.folder.join("house phased.json")).unwrap();
    let saved = project::load(&saved).unwrap();
    let start = parse_date("2027-03-01").unwrap();
    let model = basil_ifc::import(TWO_STOREYS, start).unwrap();
    let mut by_hand = import::project(model).unwrap();
    let group = studio["id"].as_u64().map(|id| GroupId(id as u32));
    let (lag, order) = (2 * DAY, SequenceOrder::Height);
    by_hand
        .perform(&Action::Sequence { group, lag, order })
        .unwrap();
    assert_eq!(
        saved.engine().scene().groups(),
        by_hand.engine().scene().groups()
    );
    assert_eq!(starts(&saved), starts(&by_hand));

    // It reads its own.
    let found = server
        .call("outline", &json!({"file": "house phased.json"}))
        .unwrap();
    let after = json!([{"group": groups[2]["id"], "wait": "2 days"}]);
    assert_eq!(found["groups"][3]["after"], after);
    let restart = json!({"file": "house phased.json", "startDate": "2027-04-01"});
    let said = server.call("sequence", &restart).unwrap_err();
    assert!(said.contains("already has its dates"), "{said}");
}

#[test]
fn an_agent_draws_the_phases_of_a_building() {
    let mut server = Server::start("drawings");
    let sequenced = json!({"file": "house.ifc", "startDate": "2027-03-01", "saveAs": "plan.json"});
    server.call("sequence", &sequenced).unwrap();
    let outline = server
        .call("outline", &json!({"file": "plan.json"}))
        .unwrap();
    let groups = outline["groups"].as_array().unwrap();
    let upper = groups.iter().find(|g| g["name"] == "Upper").unwrap();

    let mut asked = json!({
        "file": "plan.json", "paper": "tabloid", "issueDate": "2027-02-01",
        "titleBlock": {"name": "Two storeys"},
        "notes": [{"group": upper["id"], "text": "Lift the wall in from the north."}],
    });
    let tried = server.call("drawings", &asked).unwrap();
    assert_eq!(
        server.files(),
        ["house.ifc", "plan.json"],
        "nothing is written"
    );
    let titles = tried["sheets"].as_array().unwrap().iter();
    let titles: Vec<_> = titles.map(|s| s["title"].as_str().unwrap()).collect();
    assert_eq!(titles, ["Program", "Storyboard", "Ground", "Upper"]);
    let last = &tried["sheets"][3];
    assert_eq!(
        (&last["first"], &last["group"]),
        (&json!("2027-03-02"), &upper["id"])
    );
    assert_eq!(last["changes"][0]["type"], "Wall");
    assert_eq!(last["changes"][0]["count"], 1);
    assert_eq!(tried["checks"], json!([]));

    asked["saveAs"] = json!("phases.pdf");
    server.call("drawings", &asked).unwrap();
    let pdf = std::fs::read(server.folder.join("phases.pdf")).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    let again = server.call("drawings", &asked).unwrap_err();
    assert!(again.contains("exists"), "{again}");
    for name in ["phases.json", "../phases2.pdf", "phases2.pdf:x.pdf"] {
        asked["saveAs"] = json!(name);
        assert!(server.call("drawings", &asked).is_err(), "{name}");
    }
    let plan = std::fs::read(server.folder.join("plan.json")).unwrap();
    let kept = project::load(&plan).unwrap();
    assert_eq!(
        kept.engine().scene().info().name,
        "",
        "the project stays as it was"
    );
}

#[test]
fn what_an_agent_may_not_do_changes_nothing() {
    let mut server = Server::start("refused");
    let mut refused = |arguments: Value, why: &str| {
        let said = server.call("sequence", &arguments).unwrap_err();
        assert!(said.contains(why), "{arguments}: {said}");
    };
    let save = |name: &str| json!({"file": "house.ifc", "saveAs": name});
    // The last is another computer on Windows: just looking there would sign in to it.
    for file in [
        "../private.ifc",
        "../missing.ifc",
        "/missing.ifc",
        "//127.0.0.1/missing/x.ifc",
    ] {
        refused(json!({"file": file}), "outside the folder");
    }
    refused(json!({"file": "missing.ifc"}), "can't open");
    refused(json!({"file": "."}), "Basil opens .ifc and .json");
    for name in [
        "../out.json",
        "sub/out.json",
        "house.ifc",
        "",
        "..",
        "house.ifc:x.json",
    ] {
        refused(save(name), "saveAs");
    }
    refused(
        json!({"file": "house.ifc", "group": 99}),
        "no group with id 99",
    );
    refused(
        json!({"file": "house.ifc", "daysBetween": -1}),
        "invalid value",
    );
    refused(
        json!({"file": "house.ifc", "startDate": "2027-02-30"}),
        "startDate is a day",
    );
    refused(json!({"file": "house.ifc", "days": 1}), "unknown field");
    // Without a file it is for the open project, which no viewer has connected.
    refused(Value::Null, "no project is open to you");
    refused(json!({"saveAs": "out.json"}), "saveAs is for a file");
    // The storey has no groups of its own.
    refused(json!({"file": "house.ifc", "group": 4}), "two groups");
    assert_eq!(server.files(), ["house.ifc"]);

    server.call("sequence", &save("out.json")).unwrap();
    let first = std::fs::read(server.folder.join("out.json")).unwrap();
    let mut again = save("out.json");
    again["daysBetween"] = json!(5);
    let said = server.call("sequence", &again).unwrap_err();
    assert!(said.contains("exists"), "{said}");
    assert_eq!(
        std::fs::read(server.folder.join("out.json")).unwrap(),
        first
    );
}

#[test]
fn clients_of_this_version_and_earlier_ones_get_the_tools() {
    let mut server = Server::start("protocol");
    let now = json!({"_meta": {VERSION: "2026-07-28"}});
    let found = server.ask("server/discover", &now);
    assert_eq!(found["result"]["supportedVersions"], json!(["2026-07-28"]));
    let tools = server.ask("tools/list", &now);
    let tools = tools["result"]["tools"].as_array().unwrap();
    let names: Vec<_> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        ["outline", "find", "sequence", "drawings", "change", "undo"]
    );

    // Earlier ones open with a handshake.
    for (asked, given) in [("2025-06-18", "2025-06-18"), ("1999-01-01", "2025-11-25")] {
        let hello = json!({"protocolVersion": asked, "capabilities": {}});
        let hello = server.ask("initialize", &hello);
        assert_eq!(hello["result"]["protocolVersion"], given);
        assert_eq!(hello["result"]["serverInfo"]["name"], "basil");
    }
    // This has no reply, so the next one read is for what follows.
    server.send(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    server.send("");
    let tools = server.ask("tools/list", &json!({}));
    assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 6);

    let code = |reply: &Value| reply["error"]["code"].as_i64();
    let later = json!({"_meta": {VERSION: "2099-01-01"}});
    let later = server.ask("tools/list", &later);
    assert_eq!(code(&later), Some(-32022));
    assert_eq!(later["error"]["data"]["supported"], json!(["2026-07-28"]));
    assert_eq!(
        code(&server.ask("resources/list", &json!({}))),
        Some(-32601)
    );
    let unknown = server.ask("tools/call", &json!({"name": "delete"}));
    assert_eq!(code(&unknown), Some(-32602));
    for (line, expected) in [("{", -32700), ("[]", -32600), (r#"{"id":1}"#, -32600)] {
        server.send(line);
        assert_eq!(code(&server.read()), Some(expected), "{line}");
    }
}

#[test]
fn find_reads_a_file_and_says_how_to_open_a_project() {
    let mut server = Server::start("find");
    let outline = server.call("outline", &json!({"file": "house.ifc"}));
    let upper = outline.unwrap()["groups"][3].take();
    let asked = json!({"file": "house.ifc", "group": upper["id"]});
    let found = server.call("find", &asked).unwrap();
    assert_eq!(found["matches"], upper["elements"]);
    assert_eq!(found["elements"][0]["group"]["name"], "Upper");

    // Only the open project has a selection.
    let asked = json!({"file": "house.ifc", "selected": true});
    let said = server.call("find", &asked).unwrap_err();
    assert!(said.contains("leave out file"), "{said}");
    // None is open. A client may send no arguments at all.
    for asked in [json!({}), json!({"file": null}), Value::Null] {
        let said = server.call("outline", &asked).unwrap_err();
        assert!(said.contains("press Connect"), "{asked}: {said}");
    }
}
