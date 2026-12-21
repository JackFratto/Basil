//! A tab-local bridge. The adapter receives only the typed request being made.
use crate::ui::{el, report, set_text, target_closest, window};
use basil_web::{Listener, WebViewer, session::agent::MoveReply};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{cell::Cell, rc::Rc};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    AbortSignal, Headers, HtmlElement, HtmlInputElement, RequestCredentials, RequestInit,
    RequestRedirect, Response,
};

async fn post<T: DeserializeOwned>(port: u16, body: &impl Serialize) -> Result<T, JsValue> {
    let init = RequestInit::new();
    init.set_method("POST");
    init.set_credentials(RequestCredentials::Omit);
    init.set_redirect(RequestRedirect::Error);
    init.set_signal(Some(&AbortSignal::timeout_with_u32(30_000)));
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

#[derive(Default)]
struct Bridge {
    port: Cell<Option<u16>>,
    generation: Cell<u64>,
    notice: Cell<&'static str>,
}

impl Bridge {
    fn request_repairs(&self, viewer: &WebViewer) {
        let Some(port) = self.port.get() else { return };
        for request in viewer.update(basil_web::Session::repair_requests) {
            let v = viewer.clone();
            spawn_local(async move {
                let reply = post::<basil_web::session::agent::RepairReply>(port, &request)
                    .await
                    .ok();
                v.update(|s| s.receive_repair(request.id, reply));
            });
        }
    }

    fn sync(&self, v: &WebViewer) {
        let s = v.session();
        let active = s.agent_connected();
        let pending = self.port.get().is_some() && !active;
        hidden("agent-setup", active || pending);
        hidden("agent-actions", !active && !pending);
        let button = el::<HtmlElement>("agent-toggle");
        button.set_class_name(if active { "connected" } else { "" });
        let movement = s.agent_move();
        hidden("agent-ask", !active || movement.is_some());
        hidden("agent-dismiss", movement.is_none());
        hidden("agent-apply", true);
        let status = if let Some((request, delta)) = movement {
            if let Some(d) = delta {
                let apply = el::<HtmlElement>("agent-apply");
                let _ = apply.set_attribute("data-ticket", &request.id.to_string());
                apply.set_hidden(false);
                format!(
                    "Move {} by X {:+}, Y {:+}, Z {:+} m?",
                    request.name, d.x, d.y, d.z
                )
            } else {
                format!("Waiting for a move for {}…", request.name)
            }
        } else if !self.notice.get().is_empty() {
            self.notice.get().into()
        } else if let Some(port) = self.port.get() {
            if active {
                format!(
                    "Connected on port {port}. Select one part to share its dimensions and dates."
                )
            } else {
                "Connecting…".into()
            }
        } else {
            String::new()
        };
        set_text("agent-status", &status);
    }

    fn click(self: &Rc<Self>, v: &WebViewer, button: &web_sys::Element) {
        self.notice.set("");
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
                    let hello = post::<Value>(port, &json!({"type":"hello","version":1})).await;
                    if bridge.generation.get() != epoch {
                        return;
                    }
                    if hello.ok() == Some(json!({"version":1})) {
                        viewer.update(|s| s.set_agent_connected(true));
                        bridge.request_repairs(&viewer);
                    } else {
                        bridge.port.set(None);
                        bridge
                            .notice
                            .set("Could not connect. Check the adapter and port.");
                    }
                    bridge.sync(&viewer);
                });
            }
            "agent-off" => {
                self.generation.set(self.generation.get() + 1);
                self.port.set(None);
                v.update(|s| s.set_agent_connected(false));
                el::<HtmlInputElement>("agent-port").set_value("");
            }
            "agent-ask" => {
                if let (Some(port), Some(request)) =
                    (self.port.get(), v.update(|s| s.request_agent_move()))
                {
                    let (bridge, viewer) = (self.clone(), v.clone());
                    spawn_local(async move {
                        let reply = post::<MoveReply>(port, &request).await.ok();
                        if viewer
                            .session()
                            .agent_move()
                            .is_none_or(|(r, _)| r.id != request.id)
                        {
                            return;
                        }
                        if !viewer.update(|s| s.receive_agent_move(request.id, reply)) {
                            bridge
                                .notice
                                .set("No valid move received. Try again or move manually.");
                        }
                        bridge.sync(&viewer);
                    });
                } else {
                    self.notice.set("Finish editing and select one part first.");
                }
            }
            "agent-apply" => {
                if let Some(ticket) = crate::ui::data_u32(button, "ticket") {
                    report(v.update(|s| s.confirm_agent_move(ticket)));
                }
            }
            "agent-dismiss" => v.update(|s| s.dismiss_agent_move()),
            _ => return,
        }
        self.sync(v);
    }
}

pub fn install(viewer: &WebViewer) -> Listener {
    let bridge = Rc::new(Bridge::default());
    let dirty = Rc::new(Cell::new(false));
    // Asking again changes only the route tool. Keep it apart from `dirty`, which clears notices.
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
    let model = dirty.clone();
    viewer.on_event(move |e| {
        if matches!(
            e,
            basil_core::Event::SceneChanged { .. }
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
        if !(dirty || retry) || !v.session().agent_connected() {
            return;
        }
        if dirty {
            frame.notice.set("");
            frame.sync(&v);
        }
        frame.request_repairs(&v);
    });
    let v = viewer.clone();
    Listener::new(
        el::<HtmlElement>("agent").as_ref(),
        "click",
        None,
        move |e| {
            if let Some(b) = target_closest(&e, "button") {
                bridge.click(&v, &b);
            }
        },
    )
}
