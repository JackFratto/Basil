//! The web host only presents the session's route tool and dispatches actions.
use crate::ui::{append, create, data_u32, el, report, target_closest, with};
use basil_core::{BrokenConnection, Entity, EntityId, Event, RouteSide, props};
use basil_web::{Action, Listener, Session, WebViewer, session::routes::RouteTool};
use std::cell::Cell;
use std::rc::Rc;
use web_sys::{Element, HtmlElement};

fn button(key: &str, label: &str, class: &str) -> Element {
    with(
        create("button", class, label),
        &[("type", "button"), ("data-route", key)],
    )
}

fn swatch(s: &Session, run: &Entity) -> Element {
    let color = run
        .text(props::SYSTEM)
        .and_then(|name| s.engine().scene().system(name))
        .map_or(run.color, |system| system.color);
    let [r, g, b] = color.map(|v| 255.0 * v);
    with(
        create("span", "swatch", ""),
        &[("style", &format!("background:rgb({r:.0},{g:.0},{b:.0})"))],
    )
}

fn component(s: &Session, warning: &BrokenConnection) -> String {
    s.engine().scene().get(warning.component).map_or_else(
        || format!("Missing component #{}", warning.component.0),
        |e| e.name.clone(),
    )
}

fn distance(gap: Option<f64>) -> String {
    match gap {
        None => "Missing".into(),
        Some(m) if m < 0.0001 => "<0.1 mm".into(),
        Some(m) if m < 0.1 => format!("{:.1} mm", m * 1000.),
        Some(m) => format!("{m:.2} m"),
    }
}

fn warnings(s: &Session, root: &Element) {
    let breaks = s.broken_connections();
    if breaks.is_empty() {
        return;
    }
    let title = if breaks.len() == 1 {
        "1 disconnected end".into()
    } else {
        format!("{} disconnected ends", breaks.len())
    };
    let list = create("div", "breaks", "");
    append(&list, &[&create("h3", "", &title)]);
    for warning in breaks {
        let Some(run) = s.engine().scene().get(warning.run) else {
            continue;
        };
        let side = match warning.side {
            RouteSide::Start => "start",
            RouteSide::End => "end",
        };
        let row = with(
            button("preview", "", "gap"),
            &[("data-run", &run.id.0.to_string()), ("data-side", side)],
        );
        let labels = create("span", "labels", "");
        append(
            &labels,
            &[
                &create("strong", "", &run.name),
                &create("span", "", &format!("{side} → {}", component(s, warning))),
            ],
        );
        append(
            &row,
            &[
                &swatch(s, run),
                &labels,
                &create("span", "distance", &distance(warning.gap)),
            ],
        );
        append(&list, &[&row]);
        if let Some((_, state)) = s.proposal(warning) {
            use basil_web::session::agent::Proposal;
            let label = match state {
                Proposal::Waiting => "Asking your agent…",
                Proposal::Unavailable => "No suggestion. Select the gap to repair manually.",
                Proposal::Ready(_) => "Suggestion ready",
            };
            append(&list, &[&create("span", "suggestion", label)]);
        }
    }
    append(root, &[&list]);
}

fn editor(s: &Session, run: &Entity, root: &Element) {
    let heading = create("h3", "", "");
    append(&heading, &[&swatch(s, run), &create("span", "", &run.name)]);
    let actions = create("div", "actions", "");
    let mut meta = run.text(props::SYSTEM).unwrap_or("Service").to_string();
    let text = match s.route_tool() {
        None => {
            append(&actions, &[&button("sketch", "Sketch path", "primary")]);
            if let Some(path) = &run.route {
                let name = |a: Option<basil_core::Attachment>| {
                    a.and_then(|a| s.engine().scene().get(a.entity))
                        .map_or("Open end", |e| e.name.as_str())
                };
                for i in 0..path.bends.len() {
                    let b = button("bend", &format!("Move bend {}", i + 1), "");
                    append(&actions, &[&with(b, &[("data-index", &i.to_string())])]);
                }
                let length: f64 = run.solids().map(|p| p.size.x).sum();
                meta = format!("{meta} · {length:.2} m");
                format!("{} → {}", name(path.start.attach), name(path.end.attach))
            } else {
                "Connect two components through this run.".into()
            }
        }
        Some(RouteTool::Repair { warning, target }) => {
            let name = component(s, warning);
            if target.is_some() {
                meta = format!("{meta} · {} gap", distance(warning.gap));
                append(&actions, &[&button("reconnect", "Reconnect", "primary")]);
                format!("Reconnect to {name} along the blue line? Only this end will move.")
            } else {
                format!("{name}. Restore it before reconnecting.")
            }
        }
        Some(RouteTool::Start) => "Select the starting component in the view.".into(),
        Some(RouteTool::Sketch {
            bends, picking_end, ..
        }) => {
            if *picking_end {
                "Select the destination component to finish.".into()
            } else {
                append(&actions, &[&button("end", "Pick end", "primary")]);
                let unit = if bends.len() == 1 { "bend" } else { "bends" };
                meta = format!("{meta} · {} {unit}", bends.len());
                "Click to place bends at the start height, then choose Pick end.".into()
            }
        }
        Some(RouteTool::Move { index }) => format!(
            "Click a new position for bend {}. Both ends stay fixed.",
            index + 1
        ),
    };
    let active = s.route_tool().is_some();
    if active {
        append(&actions, &[&button("cancel", "Cancel", "")]);
    }
    append(
        root,
        &[
            &heading,
            &create("div", "meta", &meta),
            &create("p", if active { "hint" } else { "" }, &text),
            &actions,
        ],
    );
}

fn sync(s: &Session) {
    let root: HtmlElement = el("route-tools");
    root.set_text_content(None);
    if !s.is_drawing() && !s.is_inserting() {
        if s.route_tool().is_none() {
            warnings(s, &root);
        }
        if let Some(run) = s.selected_run() {
            editor(s, run, &root);
        }
    }
    root.set_hidden(root.child_element_count() == 0);
}

pub fn install(viewer: &WebViewer) -> Listener {
    let dirty = Rc::new(Cell::new(true));
    let changed = dirty.clone();
    viewer.on_change(move |c| {
        if c.selection || c.tool {
            changed.set(true);
        }
    });
    let model = dirty.clone();
    viewer.on_event(move |e| {
        if matches!(
            e,
            Event::EntitiesChanged { .. }
                | Event::EntitiesMoved { .. }
                | Event::ConnectionToleranceChanged { .. }
                | Event::SceneChanged { .. }
                | Event::SystemsChanged { .. }
        ) {
            model.set(true);
        }
    });
    let v = viewer.clone();
    viewer.on_frame(move || {
        if dirty.replace(false) {
            sync(&v.session());
        }
    });
    let v = viewer.clone();
    Listener::new(
        el::<HtmlElement>("route-tools").as_ref(),
        "click",
        None,
        move |e| {
            let Some(b) = target_closest(&e, "[data-route]") else {
                return;
            };
            let action = match b.get_attribute("data-route").as_deref() {
                Some("preview") => {
                    let Some(id) = data_u32(&b, "run") else {
                        return;
                    };
                    let side = match b.get_attribute("data-side").as_deref() {
                        Some("start") => RouteSide::Start,
                        Some("end") => RouteSide::End,
                        _ => return,
                    };
                    Action::PreviewRouteRepair {
                        run: EntityId(id),
                        side,
                    }
                }
                Some("reconnect") => Action::ReconnectRoute,
                Some("sketch") => Action::SketchRoute,
                Some("end") => Action::PickRouteEnd,
                Some("bend") => {
                    let Some(i) = data_u32(&b, "index") else {
                        return;
                    };
                    Action::MoveRouteBend { index: i as usize }
                }
                Some("cancel") => Action::CancelRoute,
                _ => return,
            };
            report(v.perform(&action));
        },
    )
}
