//! The Draw button, its menu (floor, roof, wall, column, beam, mass; and for the voxel terrain a
//! color and a tool: the lasso, or the Paint, Raise, Lower and Smooth brushes) and the bar shown
//! while drawing: ① Corner ② Size ③ Height, or ① Outline ② Level for the lasso, the current one
//! lit, or the brush and its size. The session does the work; B draws another of the last one
//! chosen.

use crate::ui::{
    append, create, el, hex, html, on_click, report, set_pressed, target_closest, window, with,
};
use basil_web::session::catalog;
use basil_web::session::draw::DRAWABLE;
use basil_web::session::draw::terrain::TERRAIN_COLORS;
use basil_web::session::{BrushKind, DrawKind, DrawStep, Session};
use basil_web::{Action, Listener, WebViewer};
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, HtmlInputElement};

/// The terrain tools: `(id, label, title)`.
const TERRAIN_TOOLS: [(&str, &str, &str); 5] = [
    (
        "lasso",
        "Lasso",
        "Outline ground with a curve, then fill or cut it to a level",
    ),
    (
        "paint",
        "Paint",
        "Drag to paint the ground in the color chosen",
    ),
    ("raise", "Raise", "Drag to raise the ground a layer"),
    ("lower", "Lower", "Drag to lower the ground a layer"),
    ("smooth", "Smooth", "Drag to even out steps and sharp edges"),
];

fn brush_of(id: &str) -> Option<BrushKind> {
    BrushKind::ALL.into_iter().find(|b| b.id() == id)
}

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
        "Click a corner, the opposite corner, then the height. A line or a point is as narrow \
         as the element goes; no height takes its standard height.",
    ));
    // Terrain: a color (for the lasso and Paint), then a tool.
    let _ = root.append_child(&create("h3", "", "Terrain"));
    let colors = create("div", "terrain-colors", "");
    for (id, name, rgb) in TERRAIN_COLORS {
        let b = html(with(
            create("button", "", ""),
            &[
                ("type", "button"),
                ("data-terrain-color", id),
                ("title", name),
                ("aria-label", &format!("Terrain color: {name}")),
                ("aria-pressed", "false"),
            ],
        ));
        let _ = b.style().set_property("background", &hex(rgb));
        let _ = colors.append_child(&b);
    }
    let custom = with(
        create("input", "", ""),
        &[
            ("type", "color"),
            ("id", "terrain-color"),
            ("title", "Any color"),
            ("aria-label", "Terrain color: any"),
            ("value", &hex(TERRAIN_COLORS[0].2)),
        ],
    );
    let _ = colors.append_child(&custom);
    let _ = root.append_child(&colors);
    let tools = create("div", "terrain-tools", "");
    for (id, label, title) in TERRAIN_TOOLS {
        let b = with(
            create("button", "", label),
            &[
                ("type", "button"),
                ("role", "menuitem"),
                ("data-terrain-tool", id),
                ("title", title),
            ],
        );
        let _ = tools.append_child(&b);
    }
    let _ = root.append_child(&tools);
    let _ = root.append_child(&create(
        "p",
        "muted",
        "The ground is voxels: the lasso fills or cuts what it outlines to a level, and the \
         brushes work whatever is under them as you drag. [ and ] size the brush.",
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
    sync_terrain(session);
    if let Some(b) = session.brush_state() {
        sync_brush(&b);
        return;
    }
    let state = session.draw_state();
    let button: HtmlElement = el("draw");
    set_pressed(&button, state.is_some());
    let label = state.as_ref().map_or("Draw", |s| match s.kind {
        DrawKind::Element(a) => DRAWABLE
            .iter()
            .find(|(id, _)| *id == a.id)
            .map_or(a.name, |(_, label)| *label),
        DrawKind::Terrain { .. } => "Terrain",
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
    for step in state.kind.steps().iter().copied() {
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
    let keys = match state.step {
        DrawStep::Outline if state.points >= 3 => {
            "Shift+click: corner · click the first point or Enter: close · Backspace: undo · Esc cancels"
        }
        DrawStep::Outline => {
            "Shift+click: corner · Backspace: undo · Esc cancels · Alt draws freely"
        }
        DrawStep::Level => "Click to set · Backspace: reopen · Esc cancels",
        _ => "Esc cancels · Alt draws freely",
    };
    let title = create("strong", "", label);
    if let DrawKind::Terrain { color } = state.kind {
        let swatch = html(create("i", "swatch", ""));
        let _ = swatch.style().set_property("background", &hex(color));
        let _ = title.prepend_with_node_1(&swatch);
    }
    append(&bar, &[&title, &steps, &create("span", "keys", keys)]);
    let _ = bar.set_attribute("data-step", &state.step.number().to_string());
    bar.set_hidden(false);
}

/// The terrain color and tool shown as chosen in the menu.
fn sync_terrain(session: &Session) {
    let color = hex(session.terrain_color());
    let tool = match (session.brush_state(), session.draw_state()) {
        (Some(b), _) => Some(b.kind.id()),
        (None, Some(d)) if matches!(d.kind, DrawKind::Terrain { .. }) => Some("lasso"),
        _ => None,
    };
    let root: HtmlElement = el("draw-menu");
    if let Ok(list) = root.query_selector_all("[data-terrain-color]") {
        for i in 0..list.length() {
            if let Some(b) = list.item(i).and_then(|n| n.dyn_into::<Element>().ok()) {
                let id = b.get_attribute("data-terrain-color").unwrap_or_default();
                let on = TERRAIN_COLORS
                    .iter()
                    .any(|(c, _, rgb)| *c == id && hex(*rgb) == color);
                set_pressed(&b, on);
            }
        }
    }
    if let Ok(list) = root.query_selector_all("[data-terrain-tool]") {
        for i in 0..list.length() {
            if let Some(b) = list.item(i).and_then(|n| n.dyn_into::<Element>().ok()) {
                let on = b.get_attribute("data-terrain-tool").as_deref() == tool;
                set_pressed(&b, on);
            }
        }
    }
}

/// The Draw button and the bar while a brush is on.
fn sync_brush(b: &basil_web::session::BrushState) {
    let button: HtmlElement = el("draw");
    set_pressed(&button, true);
    if let Ok(Some(span)) = button.query_selector("span") {
        span.set_text_content(Some(b.kind.label()));
    }
    let bar: HtmlElement = el("draw-hint");
    bar.set_inner_html("");
    let title = create("strong", "", b.kind.label());
    if b.kind == BrushKind::Paint {
        let swatch = html(create("i", "swatch", ""));
        let _ = swatch.style().set_property("background", &hex(b.color));
        let _ = title.prepend_with_node_1(&swatch);
    }
    let size = create(
        "span",
        "size",
        &basil_web::session::annotate::format_length(b.radius),
    );
    append(
        &bar,
        &[
            &title,
            &size,
            &create(
                "span",
                "keys",
                "Drag over the ground · [ ] size · Esc stops",
            ),
        ],
    );
    let _ = bar.set_attribute("data-step", "brush");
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
            } else if let Some(item) = target_closest(&e, "[data-terrain-color]") {
                // A color: chosen for the lasso and Paint (the menu stays open for a tool).
                let color = item.get_attribute("data-terrain-color").unwrap_or_default();
                report(v.perform(&Action::TerrainColor { color }));
                sync_terrain(&v.session());
            } else if let Some(item) = target_closest(&e, "[data-terrain-tool]") {
                let tool = item.get_attribute("data-terrain-tool").unwrap_or_default();
                set_open(false);
                let action = match brush_of(&tool) {
                    Some(brush) => Action::Brush { brush },
                    None => Action::DrawTerrain { color: None },
                };
                report(v.perform(&action));
            }
        }));
    }
    {
        // Any color: the picker draws terrain in it.
        let v = viewer.clone();
        let input: HtmlElement = el("terrain-color");
        out.push(Listener::new(input.as_ref(), "change", None, move |e| {
            let Some(input) = e
                .target()
                .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
            else {
                return;
            };
            report(v.perform(&Action::TerrainColor {
                color: input.value(),
            }));
            sync_terrain(&v.session());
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
