//! The Draw button, its menu (floor, roof, wall, column, beam, mass) and the step bar shown
//! while drawing: ① Corner ② Size ③ Height, the current one lit. The session does the drawing;
//! B draws another of the last one chosen.

use crate::ui::{
    append, create, el, hex, html, on_click, report, set_pressed, target_closest, window, with,
};
use basil_web::session::catalog;
use basil_web::session::draw::DRAWABLE;
use basil_web::session::{DrawStep, Session};
use basil_web::{Action, Listener, WebViewer};
use web_sys::{Element, HtmlElement};

/// Fill the menu (once, at startup).
fn build(root: &Element) {
    root.set_inner_html("");
    let _ = root.append_child(&create("h3", "", "Draw"));
    for (id, label) in DRAWABLE {
        let Some(a) = catalog::asset_by_id(id) else {
            continue;
        };
        let item = with(
            create("button", "asset", ""),
            &[
                ("type", "button"),
                ("role", "menuitem"),
                ("data-draw", id),
                ("title", &format!("{} — {}", a.name, a.material)),
            ],
        );
        let swatch = html(create("i", "", ""));
        let _ = swatch
            .style()
            .set_property("background", &hex(a.appearance.color));
        let figure = create("span", "figure", "");
        let _ = figure.append_child(&swatch);
        let text = create("span", "text", "");
        append(
            &text,
            &[
                &create("span", "name", label),
                &create("span", "dims", &standard(a)),
            ],
        );
        append(&item, &[&figure, &text]);
        let _ = root.append_child(&item);
    }
    let _ = root.append_child(&create(
        "p",
        "muted",
        "Click a corner, the opposite corner, then the height. A line, a point or no height \
         takes the standard size.",
    ));
}

/// What a draw makes without a size of its own: "250 mm thick", "200 mm wide, 3.0 m tall".
fn standard(a: &catalog::Asset) -> String {
    let [w, d, h] = a.size;
    let len = basil_web::session::annotate::format_length;
    if h < w.min(d) {
        format!("{} thick", len(h))
    } else if w.max(d) <= 1.0 {
        format!("{} × {}, {} tall", len(w), len(d), len(h))
    } else {
        format!("{} thick, {} tall", len(w.min(d)), len(h))
    }
}

pub fn set_open(open: bool) {
    el::<HtmlElement>("draw-menu").set_hidden(!open);
    let _ = el::<Element>("draw").set_attribute("aria-expanded", &open.to_string());
}

pub fn is_open() -> bool {
    !el::<HtmlElement>("draw-menu").hidden()
}

/// The Draw button and the step bar, after the tool or its step changed.
pub fn sync(session: &Session) {
    let state = session.draw_state();
    let button: HtmlElement = el("draw");
    set_pressed(&button, state.is_some());
    let label = state.map_or("Draw", |s| {
        DRAWABLE
            .iter()
            .find(|(id, _)| *id == s.asset.id)
            .map_or(s.asset.name, |(_, label)| *label)
    });
    if let Ok(Some(span)) = button.query_selector("span") {
        span.set_text_content(Some(label));
    }
    let bar: HtmlElement = el("draw-hint");
    let Some(state) = state else {
        bar.set_hidden(true);
        return;
    };
    bar.set_inner_html("");
    let steps = create("ol", "", "");
    for step in DrawStep::ALL {
        let class = match step.number().cmp(&state.step.number()) {
            std::cmp::Ordering::Less => "done",
            std::cmp::Ordering::Equal => "now",
            std::cmp::Ordering::Greater => "",
        };
        let li = with(
            create("li", class, ""),
            &[("data-step", &step.number().to_string())],
        );
        append(
            &li,
            &[
                &create("b", "", &step.number().to_string()),
                &create("span", "", step.label()),
            ],
        );
        let _ = steps.append_child(&li);
    }
    append(
        &bar,
        &[
            &create("strong", "", label),
            &steps,
            &create("span", "keys", "Esc cancels · Alt draws freely"),
        ],
    );
    let _ = bar.set_attribute("data-step", &state.step.number().to_string());
    bar.set_hidden(false);
}

/// Wire the Draw button and its menu.
pub fn install(viewer: &WebViewer) -> Vec<Listener> {
    let root: HtmlElement = el("draw-menu");
    build(&root);
    let mut out = Vec::new();
    {
        // Draw: open the menu, or stop drawing.
        let v = viewer.clone();
        out.push(on_click("draw", move || {
            if v.session().is_drawing() {
                report(v.perform(&Action::Draw));
                set_open(false);
            } else {
                crate::catalog::set_open(false);
                set_open(!is_open());
            }
        }));
    }
    {
        let v = viewer.clone();
        out.push(Listener::new(root.as_ref(), "click", None, move |e| {
            if let Some(item) = target_closest(&e, "[data-draw]") {
                let asset = item.get_attribute("data-draw").unwrap_or_default();
                set_open(false);
                report(v.perform(&Action::DrawAsset { asset }));
            }
        }));
    }
    {
        // A click anywhere else closes it.
        let window = window();
        out.push(Listener::new(
            window.as_ref(),
            "pointerdown",
            None,
            move |e| {
                if is_open() && target_closest(&e, "#draw-menu, #draw").is_none() {
                    set_open(false);
                }
            },
        ));
    }
    out
}
