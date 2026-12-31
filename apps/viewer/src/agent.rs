//! A tab-local bridge. An adapter receives only the typed request being made. `basil mcp` instead
//! gets answers to what its agent asks about the open project, which this tab fetches from it. A
//! change that agent asks for is a proposal, unless the person lets it edit.
use crate::ui::{el, report, set_text, target_closest, window};
use basil_web::{
    Listener, Session, WebViewer,
    session::{
        agent::{Ask, OrderReply, RepairReply},
        tools,
    },
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{cell::Cell, rc::Rc};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    AbortSignal, Headers, HtmlElement, HtmlInputElement, RequestCredentials, RequestInit,
    RequestRedirect, Response,
};

const TIME_LIMIT_MS: u32 = 30_000;

pub async fn post<T: DeserializeOwned>(
    port: u16,
    body: &impl Serialize,
    limit_ms: u32,
) -> Result<T, JsValue> {
    let init = RequestInit::new();
    init.set_method("POST");
    init.set_credentials(RequestCredentials::Omit);
    init.set_redirect(RequestRedirect::Error);
    init.set_signal(Some(&AbortSignal::timeout_with_u32(limit_ms)));
    let headers = Headers::new()?;
    headers.set("Content-Type", "application/json")?;
    init.set_headers(&headers);
    let payload = serde_json::to_string(body).map_err(|e| JsValue::from_str(&e.to_string()))?;
    init.set_body_opt_str(Some(&payload));
    let url = format!("http://127.0.0.1:{port}/basil");
    let response: Response = JsFuture::from(window().fetch_with_str_and_init(&url, &init))
        .await?
        .dyn_into()?;
    if !response.ok() {
        return Err(JsValue::NULL);
    }
    let text = JsFuture::from(response.text()?)
        .await?
        .as_string()
        .ok_or(JsValue::NULL)?;
    if text.len() > 16_384 {
        return Err(JsValue::NULL);
    }
    serde_json::from_str(&text).map_err(|_| JsValue::NULL)
}

fn hidden(id: &str, value: bool) {
    el::<HtmlElement>(id).set_hidden(value);
}

fn expand(open: bool) {
    hidden("agent-card", !open);
    let _ = el::<HtmlElement>("agent-toggle")
        .set_attribute("aria-expanded", if open { "true" } else { "false" });
}

/// What the card says about an ask, and the confirming button's label once there is a reply.
fn describe(ask: &Ask) -> (Option<&'static str>, String) {
    match ask {
        Ask::Order {
            request,
            after: Some(after),
        } => {
            let first: Vec<_> = request
                .services
                .iter()
                .filter(|s| after.contains(&s.entity))
                .map(|s| s.name.as_str())
                .collect();
            (
                Some("Apply order"),
                format!("Install {} after {}?", request.name, first.join(" and ")),
            )
        }
        // This viewer asks for moves in words. Another host can still ask for one.
        Ask::Move { request, .. } => (None, format!("Waiting for a move for {}…", request.name)),
        Ask::Path(request) => (None, format!("Waiting for a path for {}…", request.name)),
        Ask::Order { request, .. } => (
            None,
            format!("Waiting for an install order for {}…", request.name),
        ),
    }
}

#[derive(Default)]
struct Bridge {
    port: Cell<Option<u16>>,
    generation: Cell<u64>,
    /// Why the last ask in words brought nothing.
    note: Cell<&'static str>,
    notice: Cell<&'static str>,
    /// What `basil mcp` calls this tab, while its agent can read the project.
    reader: Cell<Option<u64>>,
}

impl Bridge {
    fn request_repairs(&self, viewer: &WebViewer) {
        let Some(port) = self.port.get() else { return };
        for request in viewer.update(Session::repair_requests) {
            let v = viewer.clone();
            spawn_local(async move {
                let reply = post::<RepairReply>(port, &request, TIME_LIMIT_MS)
                    .await
                    .ok();
                v.update(|s| s.receive_repair(request.id, reply));
            });
        }
    }

    fn sync(&self, v: &WebViewer) {
        let s = v.session();
        let reading = self.reader.get().is_some();
        let active = s.agent_connected() || reading;
        let pending = self.port.get().is_some() && !active;
        hidden("agent-setup", active || pending);
        hidden("agent-actions", !active && !pending);
        hidden("agent-direct", !reading);
        el::<HtmlInputElement>("agent-edits").set_checked(s.agent_edits());
        let button = el::<HtmlElement>("agent-toggle");
        button.set_class_name(if active { "connected" } else { "" });
        crate::design::sync(&s, self.note.get());
        let ask = s.agent_ask();
        let idle = s.agent_connected() && ask.is_none() && s.route_tool().is_none();
        hidden("agent-path", !idle || !s.can_ask_path());
        hidden("agent-order", !idle || s.connected_services().is_empty());
        hidden("agent-dismiss", ask.is_none());
        hidden("agent-apply", true);
        let status = if let Some(ask) = ask {
            let (ready, text) = describe(ask);
            if let Some(label) = ready {
                let apply = el::<HtmlElement>("agent-apply");
                let _ = apply.set_attribute("data-ticket", &ask.id().to_string());
                set_text("agent-apply", label);
                apply.set_hidden(false);
            }
            text
        } else if !self.notice.get().is_empty() {
            self.notice.get().into()
        } else if let Some(port) = self.port.get() {
            if reading {
                let may = if s.agent_edits() {
                    "read and change this project. Undo takes its changes back"
                } else {
                    "read this project and propose changes to it"
                };
                format!("Connected on port {port}. Your agent can {may}.")
            } else if active {
                format!("Connected on port {port}.")
            } else {
                "Connecting…".into()
            }
        } else {
            String::new()
        };
        set_text("agent-status", &status);
    }

    /// Fetch what the agent asks about the project and send back the answers, until the person
    /// disconnects or the agent is gone.
    async fn read_for_agent(self: Rc<Self>, v: WebViewer, port: u16, reader: u64) {
        let epoch = self.generation.get();
        let mut done = Value::Null;
        let mut failed = false;
        let why = loop {
            let request = json!({"type": "next", "viewer": reader, "done": done});
            let next = post::<Value>(port, &request, TIME_LIMIT_MS).await;
            if self.generation.get() != epoch {
                return;
            }
            let Ok(call) = next else {
                // A computer that slept breaks off one request. A second means it is gone.
                if failed {
                    break "Your agent has stopped. Press Connect when it runs again.";
                }
                failed = true;
                continue;
            };
            failed = false;
            if call["replaced"] == true {
                break "Another tab connected, or your agent restarted. Press Connect to use this tab.";
            }
            done = match call["tool"].as_str() {
                Some(tool) => match v.update(|s| tools::call(s, tool, &call["arguments"])) {
                    Ok(found) => json!({"id": call["id"], "found": found}),
                    Err(why) => json!({"id": call["id"], "error": why}),
                },
                None => Value::Null,
            };
        };
        self.disconnect();
        // What it proposed stays for the person to choose, but not what they allowed it.
        v.update(|s| s.set_agent_edits(false));
        self.notice.set(why);
        self.sync(&v);
    }

    /// Forget the connection. Replies still on their way are ignored.
    fn disconnect(&self) {
        self.generation.set(self.generation.get() + 1);
        self.port.set(None);
        self.reader.set(None);
    }

    /// Send what the person asked for, and hand the reply to the session if it still wants it.
    fn ask<T: DeserializeOwned + 'static>(
        self: &Rc<Self>,
        v: &WebViewer,
        request: Option<impl Serialize + 'static>,
        receive: fn(&mut Session, u32, Option<T>) -> bool,
        failed: &'static str,
    ) {
        let id = v.session().agent_ask().map(Ask::id);
        let (Some(port), Some(request), Some(id)) = (self.port.get(), request, id) else {
            self.notice.set("Finish editing and select one part first.");
            return;
        };
        let (bridge, viewer) = (self.clone(), v.clone());
        spawn_local(async move {
            let reply = post::<T>(port, &request, TIME_LIMIT_MS).await.ok();
            if viewer.session().agent_ask().map(Ask::id) != Some(id) {
                return;
            }
            if !viewer.update(|s| receive(s, id, reply)) {
                bridge.notice.set(failed);
            }
            bridge.sync(&viewer);
        });
    }

    /// Ask for options in words.
    fn design(self: &Rc<Self>, v: &WebViewer) {
        self.note.set("");
        if let Some(port) = self.port.get() {
            let (bridge, viewer) = (self.clone(), v.clone());
            crate::design::ask(v, port, move |why| {
                bridge.note.set(why);
                bridge.sync(&viewer);
            });
        }
        self.sync(v);
    }

    fn click(self: &Rc<Self>, v: &WebViewer, button: &web_sys::Element) {
        self.notice.set("");
        self.note.set("");
        if crate::design::click(v, button) {
            self.sync(v);
            return;
        }
        match button.id().as_str() {
            "agent-toggle" => expand(el::<HtmlElement>("agent-card").hidden()),
            "agent-connect" => {
                let Some(port) = el::<HtmlInputElement>("agent-port")
                    .value()
                    .parse::<u16>()
                    .ok()
                    .filter(|&p| p > 0)
                else {
                    self.notice.set("Enter a port between 1 and 65535.");
                    self.sync(v);
                    return;
                };
                self.port.set(Some(port));
                let epoch = self.generation.get();
                let (bridge, viewer) = (self.clone(), v.clone());
                spawn_local(async move {
                    let hello =
                        post::<Value>(port, &json!({"type":"hello","version":1}), TIME_LIMIT_MS)
                            .await;
                    if bridge.generation.get() != epoch {
                        return;
                    }
                    let hello = hello.unwrap_or_default();
                    if let (Some(1), Some(reader)) =
                        (hello["version"].as_u64(), hello["tools"].as_u64())
                    {
                        bridge.reader.set(Some(reader));
                        viewer.update(|s| s.set_agent_edits(false));
                        spawn_local(bridge.clone().read_for_agent(viewer.clone(), port, reader));
                    } else if hello == json!({"version":1}) {
                        viewer.update(|s| s.set_agent_connected(true));
                        bridge.request_repairs(&viewer);
                    } else {
                        bridge.port.set(None);
                        bridge
                            .notice
                            .set("Could not connect. Check that your agent runs, and the port.");
                    }
                    bridge.sync(&viewer);
                });
            }
            "agent-off" => {
                if let (Some(port), Some(reader)) = (self.port.get(), self.reader.get()) {
                    spawn_local(async move {
                        let bye = json!({"type": "bye", "viewer": reader});
                        // Without it the agent only takes longer to notice.
                        let _ = post::<Value>(port, &bye, TIME_LIMIT_MS).await;
                    });
                }
                self.disconnect();
                v.update(|s| s.set_agent_connected(false));
                el::<HtmlInputElement>("agent-port").set_value("");
            }
            "agent-path" => self.ask::<RepairReply>(
                v,
                v.update(Session::request_agent_path),
                Session::receive_agent_path,
                "No new path received. Try again or move a bend manually.",
            ),
            "agent-order" => self.ask::<OrderReply>(
                v,
                v.update(Session::request_agent_order),
                Session::receive_agent_order,
                "No new order received. Try again or add links manually.",
            ),
            "agent-apply" => {
                if let Some(ticket) = crate::ui::data_u32(button, "ticket") {
                    report(v.update(|s| s.confirm_agent_order(ticket)));
                }
            }
            "agent-dismiss" => v.update(Session::dismiss_agent_ask),
            _ => return,
        }
        self.sync(v);
    }
}

pub fn install(viewer: &WebViewer) -> [Listener; 4] {
    let bridge = Rc::new(Bridge::default());
    let dirty = Rc::new(Cell::new(false));
    // A route tool opening or closing, or asking again. Keep it apart from `dirty`, which clears
    // notices.
    let retry = Rc::new(Cell::new(false));
    let (changed, tool) = (dirty.clone(), retry.clone());
    viewer.on_change(move |c| {
        if c.selection || c.history {
            changed.set(true);
        }
        if c.tool {
            tool.set(true);
        }
    });
    // Which parts may change depends on the day.
    let day = Rc::new(Cell::new(false));
    let (model, moved) = (dirty.clone(), day.clone());
    viewer.on_event(move |e| {
        if matches!(e, basil_core::Event::TimeChanged { .. }) {
            moved.set(true);
        }
        if matches!(
            e,
            basil_core::Event::SceneChanged { .. }
                | basil_core::Event::VisibilityChanged { .. }
                | basil_core::Event::EntitiesMoved { .. }
                | basil_core::Event::EntitiesChanged { .. }
                | basil_core::Event::ConnectionToleranceChanged { .. }
                | basil_core::Event::GroupsChanged { .. }
                | basil_core::Event::SystemsChanged { .. }
        ) {
            model.set(true);
        }
    });
    let (frame, v) = (bridge.clone(), viewer.clone());
    viewer.on_frame(move || {
        let (dirty, retry) = (dirty.replace(false), retry.replace(false));
        if day.replace(false) && v.session().agent_connected() {
            crate::design::sync(&v.session(), frame.note.get());
        }
        let asked = v.session().agent_connected();
        // A proposal can outlast its agent.
        let shown = frame.reader.get().is_some() || !el::<HtmlElement>("design").hidden();
        if !(dirty || retry) || !(asked || shown) {
            return;
        }
        if dirty {
            frame.notice.set("");
            frame.note.set("");
        }
        frame.sync(&v);
        if asked {
            frame.request_repairs(&v);
        }
    });
    let (allow, v) = (bridge.clone(), viewer.clone());
    let edits = Listener::new(
        el::<HtmlElement>("agent-edits").as_ref(),
        "change",
        None,
        move |_| {
            let allowed = el::<HtmlInputElement>("agent-edits").checked();
            v.update(|s| s.set_agent_edits(allowed));
            allow.sync(&v);
        },
    );
    let (form, v) = (bridge.clone(), viewer.clone());
    let submit = Listener::new(
        el::<HtmlElement>("design-form").as_ref(),
        "submit",
        None,
        move |e| {
            e.prevent_default();
            form.design(&v);
        },
    );
    let [card, bar] = ["agent", "design"].map(|id| {
        let (bridge, v) = (bridge.clone(), viewer.clone());
        Listener::new(el::<HtmlElement>(id).as_ref(), "click", None, move |e| {
            if let Some(b) = target_closest(&e, "button") {
                bridge.click(&v, &b);
            }
        })
    });
    [submit, card, bar, edits]
}
