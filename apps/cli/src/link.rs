//! The way to the project a person has open. The viewer can't be called, so it calls here: it
//! keeps a request waiting, which gets the agent's next call, and brings the answer with the one
//! after. A waiting request, unlike a timer, isn't slowed down in a tab that is out of sight.
//!
//! Only the viewer may ask, and only from this computer (`docs/personal-agent.md`).

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Error, Read, Result, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const DEFAULT_PORT: u16 = 4778;
/// Where `cargo xtask dev` serves the viewer.
pub const DEFAULT_ORIGIN: &str = "http://localhost:5173";
/// An outline of a building with thousands of groups fits.
const MAX_REQUEST: usize = 8 << 20;
/// The viewer reads no more than 16 KB at once.
const MAX_ARGUMENTS: usize = 12_000;

/// How long each side waits for the other.
#[derive(Clone, Copy)]
struct Patience {
    /// The viewer's request for a call, before it is told there is none and asks again.
    hold: Duration,
    /// A call, for the viewer's answer.
    answer: Duration,
}

const PATIENCE: Patience = Patience {
    hold: Duration::from_secs(20),
    answer: Duration::from_secs(15),
};

pub struct Link {
    /// The port it listens on, or why it can't.
    port: std::result::Result<u16, String>,
    origin: String,
    patience: Patience,
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    /// The viewer that connected last. Another number is one that it replaced.
    viewer: Option<u64>,
    /// Requests that wait for a call now, and when the last one ended.
    waiting: usize,
    /// The viewer's latest request. One before it broke off, and must not take a call.
    turn: u64,
    seen: Option<Instant>,
    calls: u64,
    call: Option<Call>,
    answer: Option<std::result::Result<Value, String>>,
}

struct Call {
    id: u64,
    message: Value,
    taken: bool,
}

impl Link {
    /// Listen for the viewer. A port that is taken, as by the `basil mcp` of another agent, only
    /// keeps the open project out of reach: tools for files work without it.
    pub fn listen(port: u16, origin: &str) -> Arc<Link> {
        Link::with(port, origin, PATIENCE)
    }

    fn with(port: u16, origin: &str, patience: Patience) -> Arc<Link> {
        let listener = TcpListener::bind(("127.0.0.1", port));
        let bound = listener.and_then(|l| Ok((l.local_addr()?.port(), l)));
        let (port, listener) = match bound {
            Ok((port, listener)) => (Ok(port), Some(listener)),
            Err(e) => (
                Err(format!(
                    "can't reach the open project: port {port} is in use or not allowed ({e}). \
                     Another agent may be running `basil mcp`. Give this one a port of its own \
                     with --port, or use a file"
                )),
                None,
            ),
        };
        let link = Arc::new(Link {
            port,
            origin: origin.trim_end_matches('/').into(),
            patience,
            state: Mutex::default(),
            changed: Condvar::new(),
        });
        if let Some(listener) = listener {
            let server = link.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let server = server.clone();
                    // One that breaks off has nobody left to tell.
                    std::thread::spawn(move || server.respond(&stream));
                }
            });
        }
        link
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // Each change to the state is whole, whatever happened to the thread that made it.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run a tool on the open project: what it found or what went wrong, for the agent to read.
    pub fn call(&self, tool: &str, arguments: &Value) -> std::result::Result<Value, String> {
        let port = self.port.clone()?;
        if arguments.to_string().len() > MAX_ARGUMENTS {
            return Err("the arguments are too long".into());
        }
        let mut state = self.state();
        let gone = state.waiting == 0
            && state
                .seen
                .is_none_or(|seen| seen.elapsed() > self.patience.answer);
        if state.viewer.is_none() || gone {
            return Err(format!(
                "no project is open to you. Ask the person to open Basil, press Agent, enter port \
                 {port} and press Connect. Or give a file"
            ));
        }
        let viewer = state.viewer;
        state.calls += 1;
        let id = state.calls;
        state.answer = None;
        state.call = Some(Call {
            id,
            message: json!({"id": id, "tool": tool, "arguments": arguments}),
            taken: false,
        });
        self.changed.notify_all();
        let (mut state, _) = self
            .changed
            .wait_timeout_while(state, self.patience.answer, |s| {
                s.answer.is_none() && s.viewer == viewer
            })
            .unwrap_or_else(PoisonError::into_inner);
        state.call = None;
        if let Some(answer) = state.answer.take() {
            return answer;
        }
        Err(if state.viewer == viewer {
            format!(
                "Basil didn't answer within {} seconds. A change may still have been made: outline \
                 says so in yourLastChange. Ask the person to bring its tab to the \
                 front, then try again. If that doesn't help, they can press Agent, Disconnect \
                 and Connect, with port {port}",
                self.patience.answer.as_secs()
            )
        } else {
            "the person disconnected Basil, or connected another tab, before it answered".into()
        })
    }

    /// What to tell the viewer, or `None` for a request that isn't one of its own.
    fn hear(&self, request: &Value) -> Option<Value> {
        match request["type"].as_str()? {
            "hello" => {
                let now = SystemTime::now().duration_since(UNIX_EPOCH);
                let now = now.map_or(0, |t| t.as_millis() as u64);
                let mut state = self.state();
                // Different from any before, by an earlier run of this program too.
                let viewer = state.viewer.map_or(now, |old| now.max(old + 1));
                state.viewer = Some(viewer);
                state.seen = Some(Instant::now());
                self.changed.notify_all();
                Some(json!({"version": 1, "tools": viewer}))
            }
            "next" => Some(self.next(request["viewer"].as_u64()?, &request["done"])),
            "bye" => {
                let mut state = self.state();
                if state.viewer == request["viewer"].as_u64() {
                    state.viewer = None;
                    self.changed.notify_all();
                }
                Some(json!({}))
            }
            _ => None,
        }
    }

    /// Take the answer the viewer brings, and hold on until there is another call for it.
    fn next(&self, viewer: u64, done: &Value) -> Value {
        let mut state = self.state();
        if state.viewer != Some(viewer) {
            return json!({"replaced": true});
        }
        let asked = state.call.as_ref().is_some_and(|c| done["id"] == c.id);
        if asked && state.answer.is_none() {
            state.answer = Some(match done["error"].as_str() {
                Some(why) => Err(why.into()),
                None => Ok(done["found"].clone()),
            });
            self.changed.notify_all();
        }
        if let Some(call) = state.call.as_mut().filter(|_| !asked) {
            // The viewer would have brought the answer, so the call never reached it.
            call.taken = false;
        }
        state.waiting += 1;
        state.turn += 1;
        let turn = state.turn;
        self.changed.notify_all();
        let (mut state, _) = self
            .changed
            .wait_timeout_while(state, self.patience.hold, |s| {
                s.viewer == Some(viewer)
                    && s.turn == turn
                    && s.call.as_ref().is_none_or(|c| c.taken)
            })
            .unwrap_or_else(PoisonError::into_inner);
        state.waiting -= 1;
        state.seen = Some(Instant::now());
        if state.viewer != Some(viewer) {
            return json!({"replaced": true});
        }
        let latest = state.turn == turn;
        match &mut state.call {
            Some(call) if latest && !call.taken => {
                call.taken = true;
                call.message.clone()
            }
            _ => json!({}),
        }
    }

    fn respond(&self, mut stream: &TcpStream) -> Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        let (status, body) = match self.read(stream)? {
            Ok(None) => ("204 No Content", String::new()),
            Ok(Some(request)) => match self.hear(&request) {
                Some(reply) => ("200 OK", reply.to_string()),
                None => ("400 Bad Request", String::new()),
            },
            Err(status) => (status, String::new()),
        };
        write!(
            stream,
            "HTTP/1.1 {status}\r\nAccess-Control-Allow-Origin: {}\r\nVary: Origin\r\n\
             Access-Control-Allow-Headers: Content-Type\r\nAccess-Control-Allow-Methods: POST\r\n\
             Content-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
            self.origin,
            body.len()
        )?;
        // Closing with some of a refused request unread would reset the connection, and the
        // sender might never see why.
        stream.shutdown(Shutdown::Write)?;
        stream.set_read_timeout(Some(Duration::from_secs(1)))?;
        std::io::copy(&mut stream.take(MAX_REQUEST as u64), &mut std::io::sink())?;
        Ok(())
    }

    /// The request's JSON, nothing for a CORS preflight, or the status that refuses it.
    fn read(&self, stream: &TcpStream) -> Result<std::result::Result<Option<Value>, &'static str>> {
        // The headers can't grow without end either.
        let mut reader = BufReader::new(stream.take(MAX_REQUEST as u64 + 16_384));
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let preflight = line.starts_with("OPTIONS /basil ");
        let known = preflight || line.starts_with("POST /basil ");
        let port = self.port.as_ref().map_err(|e| Error::other(e.as_str()))?;
        let hosts = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
        let (mut origin, mut host, mut is_json, mut length) = (false, false, false, 0);
        loop {
            line.clear();
            if reader.read_line(&mut line)? == 0 {
                return Ok(Err("400 Bad Request"));
            }
            if line.trim().is_empty() {
                break;
            }
            let Some((name, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim();
            match name.to_ascii_lowercase().as_str() {
                "origin" => origin = value == self.origin,
                "host" => host = hosts.iter().any(|h| h == value),
                "content-type" => is_json = value.starts_with("application/json"),
                "content-length" => length = value.parse().unwrap_or(usize::MAX),
                _ => {}
            }
        }
        if !known {
            return Ok(Err("404 Not Found"));
        }
        if !origin || !host {
            return Ok(Err("403 Forbidden"));
        }
        if preflight {
            return Ok(Ok(None));
        }
        if !is_json || length > MAX_REQUEST {
            return Ok(Err("400 Bad Request"));
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body)?;
        Ok(serde_json::from_slice(&body)
            .map(Some)
            .map_err(|_| "400 Bad Request"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link() -> Arc<Link> {
        Link::with(
            0,
            DEFAULT_ORIGIN,
            Patience {
                hold: Duration::from_millis(300),
                answer: Duration::from_millis(600),
            },
        )
    }

    fn send(link: &Link, method: &str, origin: &str, host: &str, body: &str) -> (String, String) {
        let port = *link.port.as_ref().unwrap();
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(
            stream,
            "{method} /basil HTTP/1.1\r\nHost: {}\r\nOrigin: {origin}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            host.replace("PORT", &port.to_string()),
            body.len()
        )
        .unwrap();
        let mut text = String::new();
        stream.read_to_string(&mut text).unwrap();
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        (head.to_owned(), body.to_owned())
    }

    fn post(link: &Link, body: &Value) -> Value {
        let (head, reply) = send(
            link,
            "POST",
            DEFAULT_ORIGIN,
            "127.0.0.1:PORT",
            &body.to_string(),
        );
        assert!(head.starts_with("HTTP/1.1 200"), "{head}");
        serde_json::from_str(&reply).unwrap()
    }

    fn hello(link: &Link) -> Value {
        let hello = post(link, &json!({"type": "hello", "version": 1}));
        assert_eq!(hello["version"], 1);
        hello["tools"].clone()
    }

    #[test]
    fn only_the_viewer_on_this_computer_is_heard() {
        let link = link();
        // Long enough that a refusal which left it unread would reset the connection.
        let body = json!({"type": "hello", "more": "x".repeat(200_000)}).to_string();
        for (origin, host) in [
            ("https://example.com", "127.0.0.1:PORT"),
            ("null", "127.0.0.1:PORT"),
            // A name of someone else's that leads here.
            (DEFAULT_ORIGIN, "example.com:PORT"),
            (DEFAULT_ORIGIN, "127.0.0.1"),
        ] {
            for method in ["OPTIONS", "POST"] {
                let (head, reply) = send(&link, method, origin, host, &body);
                assert!(
                    head.starts_with("HTTP/1.1 403"),
                    "{method} {origin} {host}: {head}"
                );
                assert_eq!(reply, "");
            }
        }
        assert!(link.state().viewer.is_none(), "nobody connected");
        let (head, _) = send(&link, "OPTIONS", DEFAULT_ORIGIN, "127.0.0.1:PORT", "");
        assert!(head.starts_with("HTTP/1.1 204") && head.contains(DEFAULT_ORIGIN));
        for wrong in ["{", "[]", r#"{"type":"open"}"#] {
            let (head, _) = send(&link, "POST", DEFAULT_ORIGIN, "127.0.0.1:PORT", wrong);
            assert!(head.starts_with("HTTP/1.1 400"), "{wrong}: {head}");
        }
        let port = *link.port.as_ref().unwrap();
        let listener = TcpStream::connect(("127.0.0.1", port)).unwrap();
        assert!(listener.peer_addr().unwrap().ip().is_loopback());
    }

    #[test]
    fn a_call_reaches_the_viewer_and_its_answer_comes_back() {
        let link = link();
        let viewer = hello(&link);
        let agent = link.clone();
        let asked = std::thread::spawn(move || {
            let first = agent.call("find", &json!({"name": "sink"}));
            (first, agent.call("find", &json!({"group": 9})))
        });
        let mut next = json!({"type": "next", "viewer": viewer});
        let call = loop {
            let call = post(&link, &next);
            if call["id"].is_u64() {
                break call;
            }
        };
        assert_eq!(
            (&call["tool"], &call["arguments"]),
            (&json!("find"), &json!({"name": "sink"}))
        );
        next["done"] = json!({"id": call["id"], "found": {"matches": 1}});
        let mut call = post(&link, &next);
        while !call["id"].is_u64() {
            call = post(&link, &json!({"type": "next", "viewer": viewer}));
        }
        next["done"] = json!({"id": call["id"], "error": "no such group"});
        post(&link, &next);
        let (first, second) = asked.join().unwrap();
        assert_eq!(first, Ok(json!({"matches": 1})));
        assert_eq!(second, Err("no such group".into()));
    }

    #[test]
    fn without_an_answer_the_agent_hears_what_the_person_can_do() {
        let link = link();
        let port = link.port.clone().unwrap().to_string();
        let ask = || link.call("outline", &json!({})).unwrap_err();
        let said = ask();
        assert!(
            said.contains("press Connect") && said.contains(&port),
            "{said}"
        );
        // It connected, then stopped.
        let viewer = hello(&link);
        let said = ask();
        assert!(said.contains("bring its tab to the front"), "{said}");
        let said = ask();
        assert!(said.contains("press Connect"), "{said}");
        // An answer that comes too late isn't taken for the next one.
        let late = json!({"type": "next", "viewer": viewer, "done": {"id": 1, "found": "late"}});
        post(&link, &late);
        assert!(ask().contains("bring its tab"));
        // It said goodbye.
        post(&link, &json!({"type": "bye", "viewer": viewer}));
        assert!(ask().contains("press Connect"));
    }

    #[test]
    fn the_tab_that_connects_last_is_the_one() {
        let link = link();
        let first = hello(&link);
        let second = hello(&link);
        assert_ne!(first, second);
        let next = |viewer: &Value| post(&link, &json!({"type": "next", "viewer": viewer}));
        assert_eq!(next(&first), json!({"replaced": true}));
        assert_eq!(next(&second), json!({}));
        // The first one's goodbye isn't the second's.
        post(&link, &json!({"type": "bye", "viewer": first}));
        assert_eq!(next(&second), json!({}));
    }

    #[test]
    fn a_call_isnt_lost_with_the_request_that_took_it() {
        let link = link();
        let viewer = hello(&link);
        let next = json!({"type": "next", "viewer": viewer});
        // The computer slept: two requests broke off, and nobody reads their replies.
        let port = *link.port.as_ref().unwrap();
        let broken: Vec<TcpStream> = (0..2)
            .map(|_| {
                let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
                let body = next.to_string();
                write!(
                    stream,
                    "POST /basil HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: {DEFAULT_ORIGIN}\r\n\
                     Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
                stream
            })
            .collect();
        while link.state().waiting == 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
        let agent = link.clone();
        let asked = std::thread::spawn(move || agent.call("outline", &json!({})));
        while !link.state().call.as_ref().is_some_and(|c| c.taken) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let call = post(&link, &next);
        assert_eq!(call["tool"], "outline", "it is given again");
        let done = json!({"id": call["id"], "found": 1});
        post(
            &link,
            &json!({"type": "next", "viewer": viewer, "done": done}),
        );
        assert_eq!(asked.join().unwrap(), Ok(json!(1)));
        drop(broken);
    }

    #[test]
    fn a_port_that_is_taken_leaves_the_files() {
        let one = link();
        let two = Link::listen(*one.port.as_ref().unwrap(), DEFAULT_ORIGIN);
        let said = two.call("outline", &json!({})).unwrap_err();
        assert!(
            said.contains("--port") && said.contains("use a file"),
            "{said}"
        );
    }
}
