//! The page around the viewer: entity panel (groups and editors), sequence drawer (node
//! editor), view controls, timeline, tooltip and hotkeys.
//!
//! Interaction logic (selection, gizmo, editing and undo, playback, hover, key bindings, the
//! sequence layout) lives in `basil-session`; this file and its modules render session state
//! into the DOM and turn DOM events into session calls.

use crate::blueprint::Blueprint;
use crate::dock::Slot;
use crate::file::Sample;
use crate::panel::{Panel, tool_button};
use crate::sequence::Sequence;
use crate::ui::{
    Collapse, Resize, create, document, el, hex, html, on_click, parse_hex, report, splitter,
    window, with,
};
use basil_core::manipulator::{Axis, Handle};
use basil_core::{
    CameraCommand, CameraObservation, Command, Event, InputEvent, Modifiers, MoveFrame,
};
use basil_sample::SURVEY_OFFSET;
use basil_web::session::describe;
use basil_web::session::phase::lag_text;
use basil_web::{Action, Changes, ColorBy, Listener, ViewerOptions, WebViewer};
use glam::DVec3;
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use web_sys::{
    HtmlCanvasElement, HtmlElement, HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement,
    KeyboardEvent,
};

pub fn show_error(message: &str) {
    web_sys::console::error_1(&message.into());
    let e = el::<HtmlElement>("error");
    e.set_hidden(false);
    e.set_text_content(Some(&format!("Basil could not start: {message}")));
}

// ------------------------------------------------------------------ view controls

/// Render view state: the display switcher and the legend.
fn sync_view(viewer: &WebViewer) {
    crate::wheel::sync_display(viewer);
    update_legend(viewer);
}

/// Legend of the systems present in the scene, shown with wireframe system colors.
fn update_legend(viewer: &WebViewer) {
    let legend: HtmlElement = el("legend");
    let Some(palette) = viewer.color_by() else {
        legend.set_hidden(true);
        return;
    };
    // Install status (or a custom palette): a plain key.
    if palette.key != basil_core::props::SYSTEM {
        legend.set_inner_html("");
        let entries: Vec<(String, [f32; 3])> = if palette.key == ColorBy::STATUS {
            [
                (ColorBy::INSTALLED, "In place"),
                (ColorBy::NEW, "Installed this week"),
                (ColorBy::UPCOMING, "Not yet installed"),
                (ColorBy::REMOVED, "Removed"),
            ]
            .into_iter()
            .filter_map(|(k, label)| Some((label.to_string(), *palette.colors.get(k)?)))
            .collect()
        } else if palette.key == ColorBy::PHASE {
            let engine = viewer.engine();
            let scene = engine.scene();
            let phases = scene.phases();
            // In the order they install, as in the panel.
            let mut entries: Vec<_> = describe::outline(&engine)
                .into_iter()
                .filter_map(|row| match row {
                    describe::OutlineRow::Group { id, name, .. }
                        if phases.get(&id) == Some(&id) =>
                    {
                        Some((name, ColorBy::phase_color(id)))
                    }
                    _ => None,
                })
                .collect();
            let phased = |e: &basil_core::Entity| e.group.is_some_and(|g| phases.contains_key(&g));
            if !scene.entities().iter().all(phased) {
                entries.push(("Not phased".to_string(), palette.fallback));
            }
            entries
        } else {
            palette
                .colors
                .iter()
                .map(|(k, c)| (k.clone(), *c))
                .collect()
        };
        for (label, color) in entries {
            let item = create("label", "", "");
            let swatch = html(create("i", "swatch", ""));
            let _ = swatch.style().set_property("background", &hex(color));
            let _ = item.append_child(&swatch);
            let _ = item.append_child(&document().create_text_node(&label));
            let _ = legend.append_child(&item);
        }
        legend.set_hidden(false);
        return;
    }
    // Every system in the project (unused ones muted): click a swatch to recolor it, or add
    // one at the bottom.
    let engine = viewer.engine();
    let present: std::collections::BTreeSet<&str> = engine
        .scene()
        .entities()
        .iter()
        .filter_map(|e| e.text(&palette.key))
        .collect();
    legend.set_inner_html("");
    for system in engine.scene().systems() {
        let used = present.contains(system.name.as_str());
        let item = create("label", if used { "" } else { "unused" }, "");
        let swatch = with(
            create("input", "swatch", ""),
            &[
                ("type", "color"),
                ("value", &hex(system.color)),
                ("data-system", &system.name),
                ("aria-label", &format!("{} color", system.name)),
                ("title", "Change the color"),
            ],
        );
        let _ = item.append_child(&swatch);
        let _ = item.append_child(&document().create_text_node(&system.name));
        let _ = legend.append_child(&item);
    }
    let add = with(
        create("input", "legend-add", ""),
        &[
            ("type", "text"),
            ("data-field", "add-system"),
            ("placeholder", "+ Add system"),
            ("aria-label", "Add a building system"),
        ],
    );
    let _ = legend.append_child(&add);
    legend.set_hidden(false);
}

/// The entity under the pointer: marked in the panel, timeline and blueprint (its details are
/// pinned on click instead: see [`sync_details`]).
fn sync_hover(viewer: &WebViewer, panel: &Panel, sequence: &Sequence, blueprint: &Blueprint) {
    let id = viewer.session().hover();
    panel.set_hovered(id);
    sequence.sync_hover(id);
    blueprint.sync_hover(id);
}

/// The windows that float over the view: the three slots, and the bar for designing in words.
fn floating() -> impl Iterator<Item = HtmlElement> {
    crate::dock::Slot::ALL
        .into_iter()
        .map(|slot| slot.element())
        .chain([el("design")])
}

/// The part of the viewport no floating window covers, in viewport px: `[left, top, right,
/// bottom]`. Each shown window covers the view in from the edge it's docked to (the entity
/// window from the right, the blackprint from the left, the drawer from the bottom; on a narrow
/// screen the entity window is a sheet along the bottom).
fn free_area(viewer: &WebViewer) -> [f64; 4] {
    let c = viewer.canvas().get_bounding_client_rect();
    let mut area = [0.0, 0.0, c.width(), c.height()];
    for e in floating() {
        let r = e.get_bounding_client_rect();
        if e.hidden() || r.width() <= 0.0 || r.height() <= 0.0 {
            continue;
        }
        let near = |a: f64, b: f64| (a - b).abs() <= 32.0;
        let tall = r.height() >= c.height() * 0.5;
        if tall && near(r.right(), c.right()) {
            area[2] = area[2].min(r.left() - c.left());
        } else if tall && near(r.left(), c.left()) {
            area[0] = area[0].max(r.right() - c.left());
        } else if r.bottom() >= c.bottom() - c.height() * 0.6 {
            area[3] = area[3].min(r.top() - c.top());
        }
    }
    area
}

/// Tell the engine which parts of the view the windows cover, so framing (Frame all, Home,
/// Zoom to) fits the model in the part you can see.
fn sync_insets(viewer: &WebViewer) {
    let c = viewer.canvas();
    let (w, h) = (c.client_width() as f64, c.client_height() as f64);
    let [l, t, r, b] = free_area(viewer);
    let insets = basil_core::Insets {
        left: l.max(0.0),
        top: t.max(0.0),
        right: (w - r).max(0.0),
        bottom: (h - b).max(0.0),
    };
    let rounded = |i: basil_core::Insets| [i.left, i.top, i.right, i.bottom].map(|v| v.round());
    if rounded(insets) != rounded(viewer.engine().insets()) {
        report(viewer.dispatch(&Command::SetInsets { insets }));
    }
}

/// The selected entity's details card, pinned beside it and its dimensions (right, else left,
/// else below or above), following it as the view moves. Rebuilt only when what it says
/// changes; hidden with nothing selected or the element off screen.
fn sync_details(viewer: &WebViewer) {
    let tip: HtmlElement = el("tooltip");
    let selected = viewer.selection();
    let content = selected.and_then(|id| Some((id, describe::tooltip(&viewer.engine(), id)?)));
    let extent = viewer.session().details_extent();
    let (Some((id, t)), Some([x0, y0, x1, y1])) = (content, extent) else {
        tip.set_hidden(true);
        return;
    };
    // In the part of the view no window covers; hidden if the element is out of it.
    let [ax0, ay0, ax1, ay1] = free_area(viewer);
    if x1 < ax0 || y1 < ay0 || x0 > ax1 || y0 > ay1 {
        tip.set_hidden(true);
        return;
    }
    let lines: Vec<(&str, &str)> = [
        Some(("strong", t.name.as_str())),
        t.group.as_deref().map(|g| ("div muted", g)),
        t.system.as_deref().map(|g| ("div muted", g)),
        Some(("div", t.cost.as_str())),
        Some(("div muted", t.status.as_str())),
    ]
    .into_iter()
    .flatten()
    .collect();
    let key = format!(
        "{}|{}",
        id.0,
        lines.iter().map(|(_, l)| *l).collect::<Vec<_>>().join("|")
    );
    if tip.get_attribute("data-key").as_deref() != Some(key.as_str()) {
        tip.set_inner_html("");
        for (tag, text) in &lines {
            let (tag, class) = tag.split_once(' ').unwrap_or((tag, ""));
            let _ = tip.append_child(&create(tag, class, text));
        }
        let _ = tip.set_attribute("data-key", &key);
        let _ = tip.set_attribute("data-entity", &id.0.to_string());
    }
    tip.set_hidden(false);
    let (tw, th) = (tip.offset_width() as f64, tip.offset_height() as f64);
    let gap = 14.0;
    let (left, top) = if x1 + gap + tw <= ax1 {
        (x1 + gap, y0)
    } else if x0 - gap - tw >= ax0 {
        (x0 - gap - tw, y0)
    } else if y1 + gap + th <= ay1 {
        (x0, y1 + gap)
    } else {
        (x0, y0 - gap - th)
    };
    let left = left.clamp(ax0 + 4.0, (ax1 - tw - 4.0).max(ax0 + 4.0));
    let top = top.clamp(ay0 + 4.0, (ay1 - th - 4.0).max(ay0 + 4.0));
    let style = tip.style();
    let _ = style.set_property("left", &format!("{left:.1}px"));
    let _ = style.set_property("top", &format!("{top:.1}px"));
}

/// "Corner" / "Midpoint" / "Face center" beside the snap marker drawn in 3D.
/// The selection box being dragged out, over the view: solid for a window, dashed for a
/// crossing.
fn sync_marquee(viewer: &WebViewer) {
    let el: HtmlElement = el("marquee");
    let Some(m) = viewer.session().marquee() else {
        el.set_hidden(true);
        return;
    };
    let [x0, y0, x1, y1] = m.rect();
    let style = el.style();
    for (prop, v) in [
        ("left", x0),
        ("top", y0),
        ("width", x1 - x0),
        ("height", y1 - y0),
    ] {
        let _ = style.set_property(prop, &format!("{v:.1}px"));
    }
    let _ = el.class_list().toggle_with_force("crossing", m.crossing());
    el.set_hidden(false);
}

fn sync_snap(viewer: &WebViewer) {
    let label: HtmlElement = el("snap-label");
    match viewer.session().snap_indicator() {
        Some(s) => {
            label.set_text_content(Some(s.kind.label()));
            let style = label.style();
            let _ = style.set_property(
                "transform",
                &format!("translate({:.1}px, {:.1}px)", s.x + 11.0, s.y + 9.0),
            );
            label.set_hidden(false);
        }
        None => label.set_hidden(true),
    }
}

/// "X +1.20 m" / "Z +30°" beside the pointer while a gizmo drag is under way: above and to
/// the right, flipped to stay inside the viewport (and clear of the snap label below it).
fn sync_readout(viewer: &WebViewer) {
    let label: HtmlElement = el("gizmo-readout");
    let Some(r) = viewer.session().gizmo_readout() else {
        label.set_hidden(true);
        return;
    };
    if label.text_content().as_deref() != Some(r.text.as_str()) {
        label.set_text_content(Some(&r.text));
    }
    match r.axis {
        Some(a) => {
            let _ = label.set_attribute("data-axis", ["x", "y", "z"][a.min(2)]);
        }
        None => {
            let _ = label.remove_attribute("data-axis");
        }
    }
    label.set_hidden(false);
    let [ax0, ay0, ax1, _] = free_area(viewer);
    let (lw, lh) = (label.offset_width() as f64, label.offset_height() as f64);
    let left = if r.x + 16.0 + lw > ax1 - 4.0 {
        r.x - 16.0 - lw
    } else {
        r.x + 16.0
    };
    let left = left.max(ax0 + 4.0);
    let top = if r.y - 14.0 - lh < ay0 + 4.0 {
        r.y + 26.0
    } else {
        r.y - 14.0 - lh
    };
    let _ = label.style().set_property(
        "transform",
        &format!("translate({:.1}px, {:.1}px)", left.max(4.0), top),
    );
}

/// Dimension text over the viewport, along the dimension lines drawn in 3D. Elements are
/// reused between frames (there are at most three).
fn sync_dimensions(viewer: &WebViewer) {
    let layer: HtmlElement = el("dimensions");
    let labels = viewer.session().dimension_labels();
    let children = layer.children();
    while children.length() < labels.len() as u32 {
        let _ = layer.append_child(&create("span", "dim-label", ""));
    }
    for i in 0..children.length() {
        let Some(span) = children
            .item(i)
            .and_then(|c| c.dyn_into::<HtmlElement>().ok())
        else {
            continue;
        };
        match labels.get(i as usize) {
            Some(l) => {
                span.set_hidden(false);
                if span.text_content().as_deref() != Some(l.text.as_str()) {
                    span.set_text_content(Some(&l.text));
                }
                let _ = span.set_attribute("data-axis", ["x", "y", "z"][l.axis.min(2)]);
                // Centered on the anchor, running along the dimension line.
                let _ = span.style().set_property(
                    "transform",
                    &format!(
                        "translate({:.1}px, {:.1}px) rotate({:.2}rad) translate(-50%, -50%)",
                        l.x, l.y, l.angle
                    ),
                );
            }
            None => span.set_hidden(true),
        }
    }
}

// ------------------------------------------------------------------ app

/// Model changes the panels haven't caught up with. Events only mark them; the next frame
/// applies them once, however many arrived.
#[derive(Default)]
struct Stale {
    /// Entities, groups or the scene changed: the tree, the Sequence, the sheet and the legend.
    model: Cell<bool>,
    /// Elements hidden or shown: the tree and the Sequence.
    visibility: Cell<bool>,
    /// Only poses changed (ENG-002): the sheet's geometry and the editor's size fields. The tree
    /// and the Sequence show no geometry, so moving costs them nothing.
    poses: Cell<bool>,
    /// The panels just caught up, and the sheet hasn't.
    sheet: Cell<bool>,
}

pub async fn run() -> Result<(), String> {
    let canvas: HtmlCanvasElement = el("viewport");
    let viewer = WebViewer::create(canvas, ViewerOptions::default())
        .await
        .map_err(|e| e.to_string())?;
    web_sys::console::info_1(&format!("Basil renderer: {}", viewer.adapter_info()).into());

    let panel = Panel::new(viewer.clone());
    let sequence = Sequence::new(viewer.clone());
    let blueprint = Blueprint::new(viewer.clone());
    // The slots (the saved layout first): after any change, the panels redraw for their place,
    // and the view learns what is covered now.
    let dock_listeners = {
        let (sequence, blueprint, v) = (sequence.clone(), blueprint.clone(), viewer.clone());
        crate::dock::install(move || {
            sequence.shown();
            blueprint.render();
            sync_insets(&v);
            sync_details(&v);
        })
    };

    // Model changes reach the panels once per frame, however many events arrived (see
    // `Stale`).
    let stale = Rc::new(Stale::default());
    {
        let (panel, sequence, blueprint, v, stale) = (
            panel.clone(),
            sequence.clone(),
            blueprint.clone(),
            viewer.clone(),
            stale.clone(),
        );
        viewer.on_event(move |e| match e {
            Event::TimeChanged { .. } => {
                panel.time_changed();
                sequence.time_changed();
                // Statuses on the sheet: not every frame of playback.
                if !v.session().is_playing() {
                    blueprint.render();
                }
            }
            Event::SceneChanged { .. }
            | Event::EntitiesChanged { .. }
            | Event::GroupsChanged { .. } => {
                stale.model.set(true);
                v.request_redraw();
            }
            Event::VisibilityChanged { .. } => {
                stale.visibility.set(true);
                v.request_redraw();
            }
            // A move redraws by itself.
            Event::EntitiesMoved { .. } => stale.poses.set(true),
            Event::SystemsChanged { .. } => {
                panel.render_detail();
                update_legend(&v);
            }
            _ => {}
        });
    }
    {
        let (panel, sequence, blueprint, v) = (
            panel.clone(),
            sequence.clone(),
            blueprint.clone(),
            viewer.clone(),
        );
        viewer.on_frame(move || {
            let (model, visibility, poses) = (
                stale.model.take(),
                stale.visibility.take(),
                stale.poses.take(),
            );
            if model || visibility {
                panel.rebuild();
                sequence.render();
            }
            if model {
                update_legend(&v);
            }
            // The sheet of a whole building takes as long as the panels, so it gets a frame of its
            // own: one long stall would become two short ones.
            if stale.sheet.replace(model) || poses {
                blueprint.render();
            }
            if model {
                v.request_redraw();
            }
            if poses && !model {
                if v.is_editing() {
                    panel.sync_size();
                } else {
                    // A completed translation also changes the read-only position.
                    panel.render_detail();
                }
            }
        });
    }
    {
        let v = viewer.clone();
        viewer.on_frame(move || {
            sync_dimensions(&v);
            sync_snap(&v);
            sync_readout(&v);
            crate::draw::sync_live(&v.session());
            sync_details(&v);
            crate::wheel::sync_projection(&v);
        });
    }
    {
        let (panel, sequence, blueprint, v) = (
            panel.clone(),
            sequence.clone(),
            blueprint.clone(),
            viewer.clone(),
        );
        viewer.on_change(move |c: &Changes| {
            if c.selection {
                panel.selection_changed();
                sequence.sync_selection();
                // Selecting a group opens its blueprint; the pane stays until closed.
                let group = v.session().selected_group();
                match group {
                    Some(g) => blueprint.show(g),
                    None => blueprint.render(),
                }
            }
            if c.marquee {
                sync_marquee(&v);
            }
            if c.selection || c.tool {
                panel.update_tools();
            }
            if c.tool {
                crate::draw::sync(&v.session());
            }
            if c.history {
                panel.update_history();
            }
            if c.view {
                sync_view(&v);
            }
            if c.hover || c.view {
                sync_hover(&v, &panel, &sequence, &blueprint);
            }
            if c.playback && !v.session().is_playing() {
                blueprint.render();
            }
        });
    }

    let offset = Rc::new(Cell::new(DVec3::ZERO));
    let sample = window()
        .location()
        .search()
        .and_then(|query| web_sys::UrlSearchParams::new_with_str(&query))
        .ok()
        .and_then(|params| params.get("sample"));
    let initial_frame = Sample::named(sample.as_deref())
        .open(&viewer)
        .map_err(|e| e.to_string())?;
    sync_view(&viewer);
    panel.update_tools();
    panel.update_history();

    let mut listeners = Vec::new();
    listeners.extend(crate::agent::install(&viewer));
    let perform = |action: Action| {
        let v = viewer.clone();
        move || report(v.perform(&action))
    };

    listeners.extend(panel.install());
    listeners.extend(sequence.install());
    listeners.extend(blueprint.install());
    listeners.extend(dock_listeners);
    // Each slot resizes from its inner edge, and collapses when dragged shut and let go there.
    for (slot, handle, resize, min, max) in [
        (
            Slot::Right,
            "split-right",
            Resize::Width { grow: -1.0 },
            220.0,
            0.6,
        ),
        (
            Slot::Left,
            "split-left",
            Resize::Width { grow: 1.0 },
            240.0,
            0.7,
        ),
        (
            Slot::Bottom,
            "split-bottom",
            Resize::Height { grow: -1.0 },
            crate::dock::BOTTOM_MIN,
            0.8,
        ),
    ] {
        let collapse = Collapse {
            preview: Rc::new(move |shut| crate::dock::preview_collapsed(slot, shut)),
            commit: Rc::new(move || crate::dock::set_collapsed(slot, true)),
        };
        listeners.extend(splitter(
            handle,
            slot.id(),
            resize,
            min,
            max,
            Some(collapse),
        ));
    }
    {
        // A window too short for the bottom slot collapses it.
        let window = window();
        listeners.push(Listener::new(window.as_ref(), "resize", None, move |_| {
            crate::dock::collapse_if_cramped();
        }));
        crate::dock::collapse_if_cramped();
    }
    listeners.extend(splitter(
        "split-detail",
        "entity-detail",
        Resize::Height { grow: -1.0 },
        120.0,
        0.85,
        None,
    ));
    {
        // The windows float over the view: whenever one opens, closes or is resized, tell the
        // engine what they cover (framing fits the rest) and keep the details card clear.
        let (v, panel) = (viewer.clone(), panel.clone());
        let list = panel.list.clone();
        let changed = Closure::<dyn FnMut(js_sys::Array)>::new(move |_: js_sys::Array| {
            sync_insets(&v);
            sync_details(&v);
            panel.scrolled();
        });
        if let Ok(observer) = web_sys::ResizeObserver::new(changed.as_ref().unchecked_ref()) {
            for window in floating() {
                observer.observe(&window);
            }
            observer.observe(viewer.canvas());
            observer.observe(&list);
        }
        // For the page's lifetime, like the windows it watches.
        changed.forget();
        // Saved sizes are in place now: frame the model in the part of the view left uncovered.
        sync_insets(&viewer);
        report(viewer.dispatch(&initial_frame));
    }
    listeners.push(on_click("detail-zoom", perform(Action::FrameSelection)));
    listeners.push(on_click("frame-all", perform(Action::FrameAll)));
    {
        let (panel, sequence, blueprint) = (panel.clone(), sequence.clone(), blueprint.clone());
        listeners.extend(crate::file::install(&viewer, offset.clone(), move || {
            panel.forget_project();
            sequence.forget_project();
            blueprint.clear();
        }));
    }
    listeners.extend(crate::drawings::install(&viewer));
    listeners.extend(crate::catalog::install(&viewer));
    listeners.extend(crate::draw::install(&viewer));
    listeners.extend(crate::theme::install(&viewer));
    listeners.extend(crate::ground::install(&viewer));
    listeners.push(crate::routes::install(&viewer));
    {
        // The legend: recolor a system from its swatch, or type a name to add one.
        let v = viewer.clone();
        let legend: HtmlElement = el("legend");
        listeners.push(Listener::new(legend.as_ref(), "change", None, move |e| {
            let Some(t) = e
                .target()
                .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
            else {
                return;
            };
            if let Some(name) = t.get_attribute("data-system") {
                if let Some(color) = parse_hex(&t.value()) {
                    report(v.update(|s| s.set_system_color(&name, color)));
                }
            } else if t.get_attribute("data-field").as_deref() == Some("add-system") {
                let name = t.value();
                if !name.trim().is_empty() {
                    let color = v.session().suggest_system_color();
                    report(v.update(|s| s.add_system(&name, color)));
                }
            }
        }));
    }
    listeners.push(on_click("undo", perform(Action::Undo)));
    listeners.push(on_click("redo", perform(Action::Redo)));
    listeners.push(on_click("snapping", perform(Action::ToggleSnapping)));
    for tool in basil_core::Tool::ALL {
        listeners.push(on_click(
            tool_button(tool),
            perform(Action::SetTool { tool }),
        ));
    }
    {
        let (v, offset) = (viewer.clone(), offset.clone());
        listeners.push(on_click("toggle-coords", move || {
            let utm = offset.get() == DVec3::ZERO;
            crate::file::set_coords(&offset, utm);
            // Carry the camera along so the view is unchanged; only the coordinates differ.
            let delta = if utm { SURVEY_OFFSET } else { -SURVEY_OFFSET };
            report(v.camera(CameraCommand::Translate {
                delta,
                frame: MoveFrame::World,
            }));
            // The site moves with it.
            let site = v.engine().scene().terrain().map(|t| t.translated(delta));
            report(v.dispatch(&Command::SetTerrain { terrain: site }));
            // Only positions change: keep any edits made to details, groups or logic.
            let moved: Vec<_> = v
                .engine()
                .scene()
                .entities()
                .iter()
                .map(|e| basil_core::Entity {
                    origin: e.origin + delta,
                    ..e.clone()
                })
                .collect();
            report(v.upsert_entities(moved));
        }));
    }
    let wheel = crate::wheel::Wheel::new(viewer.clone());
    listeners.extend(wheel.install());
    listeners.extend(crate::wheel::install_display(&viewer, &wheel));
    listeners.extend(hotkeys(
        viewer.clone(),
        panel.clone(),
        sequence.clone(),
        wheel.clone(),
    ));

    install_test_hook(&viewer, &sequence);
    install_wheel_hook(&wheel);
    // The page lives as long as the tab: keep listeners and panels alive.
    std::mem::forget(listeners);
    std::mem::forget(panel);
    std::mem::forget(sequence);
    std::mem::forget(blueprint);
    Ok(())
}

/// True when a key event is aimed at a field that takes keys (text, dates, pickers).
/// Whether a key event is aimed at a side panel (the timeline, the element list, the
/// blackprint) rather than the viewport.
fn in_panel(e: &KeyboardEvent) -> bool {
    e.target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        .and_then(|t| t.closest("#sequence, #sidebar, #blueprint").ok().flatten())
        .is_some()
}

fn typing(e: &KeyboardEvent) -> bool {
    let Some(target) = e.target() else {
        return false;
    };
    if let Some(input) = target.dyn_ref::<HtmlInputElement>() {
        return !matches!(
            input.type_().as_str(),
            "range" | "checkbox" | "radio" | "button" | "submit" | "color"
        );
    }
    target.dyn_ref::<HtmlTextAreaElement>().is_some()
        || target.dyn_ref::<HtmlSelectElement>().is_some()
        || target
            .dyn_ref::<HtmlElement>()
            .is_some_and(|el| el.is_content_editable())
}

fn modifiers(e: &KeyboardEvent) -> Modifiers {
    Modifiers {
        shift: e.shift_key(),
        ctrl: e.ctrl_key(),
        alt: e.alt_key(),
        meta: e.meta_key(),
    }
}

/// App hotkeys from anywhere on the page (except fields), bound by the session's keymap, plus
/// the page's own: L toggles the sequence drawer, ⌘/Ctrl+G makes a group, Delete removes the
/// selected link.
fn hotkeys(
    viewer: WebViewer,
    panel: Rc<Panel>,
    sequence: Rc<Sequence>,
    wheel: Rc<crate::wheel::Wheel>,
) -> Vec<Listener> {
    let window = window();
    let release = wheel.clone();
    let (alt_viewer, blur_viewer) = (viewer.clone(), viewer.clone());
    vec![
        // Leaving the window with a modifier down never delivers its key-up: let it go.
        Listener::new(window.as_ref(), "blur", None, move |_| {
            for code in ["AltLeft", "MetaLeft"] {
                blur_viewer.input(&InputEvent::KeyUp { code: code.into() });
            }
        }),
        Listener::typed(window.as_ref(), "keydown", None, move |e: KeyboardEvent| {
            // ⌥ shows dimensions, and Ctrl or ⌘ switches snapping, wherever focus is (the canvas
            // only hears keys when focused).
            if is_held_modifier(&e.code()) && !e.repeat() {
                viewer.input(&InputEvent::KeyDown {
                    code: e.code(),
                    modifiers: modifiers(&e),
                });
            }
            if typing(&e) || dialog_open() {
                return;
            }
            let plain = !e.ctrl_key() && !e.meta_key() && !e.alt_key();
            match e.code().as_str() {
                // Z: the display wheel under the pointer (Z again closes it). During a drag it is
                // the session's: it locks a move to that axis.
                "KeyZ" if plain && !viewer.session().is_editing() => {
                    e.prevent_default();
                    if !e.repeat() {
                        wheel.toggle();
                    }
                    return;
                }
                "Escape" if wheel.is_open() => {
                    e.prevent_default();
                    wheel.close();
                    return;
                }
                "KeyL" if plain && !e.repeat() => {
                    e.prevent_default();
                    crate::dock::toggle(crate::dock::Kind::Sequence);
                    return;
                }
                "Escape" if crate::dock::menu_open() => {
                    e.prevent_default();
                    crate::dock::close_menu();
                    return;
                }
                // ⌘/Ctrl+G: a new group, inside the selected one (as in drawing tools).
                "KeyG" if (e.ctrl_key() || e.meta_key()) && !e.alt_key() && !e.shift_key() => {
                    e.prevent_default();
                    if !e.repeat() {
                        panel.new_group();
                    }
                    return;
                }
                // A selected link in the timeline goes first; otherwise the selected element.
                "Delete" | "Backspace" if plain && sequence.delete_selected_link() => {
                    e.prevent_default();
                    return;
                }
                // Arrow keys belong to whatever panel has focus (the timeline ruler, a list);
                // over the viewport they nudge the selection.
                "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown" | "PageUp" | "PageDown"
                    if in_panel(&e) =>
                {
                    return;
                }
                "Escape" => {
                    sequence.clear_link();
                    panel.clear_group();
                    if crate::file::is_open() {
                        crate::file::set_open(false);
                        e.prevent_default();
                        return;
                    }
                    if crate::catalog::is_open() {
                        crate::catalog::set_open(false);
                        e.prevent_default();
                        return;
                    }
                    if crate::draw::is_open() {
                        crate::draw::set_open(false);
                        e.prevent_default();
                        return;
                    }
                    if crate::theme::is_open() {
                        crate::theme::set_open(false);
                        e.prevent_default();
                        return;
                    }
                }
                _ => {}
            }
            let action = viewer
                .session()
                .key_action(&e.code(), modifiers(&e), e.repeat());
            if let Some(action) = action {
                // No page scroll, and no click on whatever button has focus.
                e.prevent_default();
                report(viewer.perform(&action));
            } else if e.code() == "Space" && e.repeat() {
                e.prevent_default();
            }
        }),
        // Buttons activate on Space *keyup*; suppress that too.
        Listener::typed(window.as_ref(), "keyup", None, move |e: KeyboardEvent| {
            if e.code() == "KeyZ" {
                release.release();
            }
            if is_held_modifier(&e.code()) {
                alt_viewer.input(&InputEvent::KeyUp { code: e.code() });
            }
            let plain = !e.ctrl_key() && !e.meta_key() && !e.alt_key();
            if e.code() == "Space" && plain && !typing(&e) && !dialog_open() {
                e.prevent_default();
            }
        }),
    ]
}

/// The keys that do something for as long as they are held: Alt, Ctrl and ⌘.
fn is_held_modifier(code: &str) -> bool {
    ["Alt", "Control", "Meta"]
        .iter()
        .any(|k| code.starts_with(k))
}

/// `window.__basil`: read-only state for the WebDriver end-to-end tests and console use.
fn install_test_hook(viewer: &WebViewer, sequence: &Rc<Sequence>) {
    let hook = js_sys::Object::new();
    let set = |k: &str, v: JsValue| {
        let _ = js_sys::Reflect::set(&hook, &k.into(), &v);
    };
    let to_js = |o: &CameraObservation| {
        serde::Serialize::serialize(o, &serde_wasm_bindgen::Serializer::json_compatible())
            .unwrap_or(JsValue::NULL)
    };
    let v = viewer.clone();
    set(
        "observe",
        Closure::<dyn Fn() -> JsValue>::new(move || to_js(&v.observe())).into_js_value(),
    );
    let v = viewer.clone();
    set(
        "pick",
        Closure::<dyn Fn(f64, f64) -> JsValue>::new(move |x, y| {
            v.pick(x, y).map_or(JsValue::NULL, |p| {
                js_sys::Array::of3(&p.x.into(), &p.y.into(), &p.z.into()).into()
            })
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "visibleCount",
        Closure::<dyn Fn() -> f64>::new(move || v.visible_entity_ids().len() as f64)
            .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "framesDrawn",
        Closure::<dyn Fn() -> f64>::new(move || v.frames_drawn() as f64).into_js_value(),
    );
    let v = viewer.clone();
    set(
        "time",
        Closure::<dyn Fn() -> f64>::new(move || v.time().0 as f64).into_js_value(),
    );
    let v = viewer.clone();
    set(
        "selected",
        Closure::<dyn Fn() -> JsValue>::new(move || {
            v.selected()
                .iter()
                .map(|id| JsValue::from(id.0))
                .collect::<js_sys::Array>()
                .into()
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "marquee",
        Closure::<dyn Fn() -> JsValue>::new(move || {
            v.session().marquee().map_or(JsValue::NULL, |m| {
                let [x0, y0, x1, y1] = m.rect();
                [x0, y0, x1, y1, f64::from(u8::from(m.crossing()))]
                    .into_iter()
                    .map(JsValue::from)
                    .collect::<js_sys::Array>()
                    .into()
            })
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "highlight",
        Closure::<dyn Fn() -> JsValue>::new(move || {
            v.selection().map_or(JsValue::NULL, |id| id.0.into())
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "viewMode",
        Closure::<dyn Fn() -> String>::new(move || {
            crate::wheel::mode_id(v.view_mode()).to_string()
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "hover",
        Closure::<dyn Fn() -> JsValue>::new(move || {
            v.hover().map_or(JsValue::NULL, |id| id.0.into())
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "colorBy",
        Closure::<dyn Fn() -> bool>::new(move || v.color_by().is_some()).into_js_value(),
    );
    // Screen position (CSS px, canvas-relative) of an entity's center, by name.
    let v = viewer.clone();
    set(
        "screenOf",
        Closure::<dyn Fn(String) -> JsValue>::new(move |name: String| {
            let engine = v.engine();
            let Some(e) = engine.scene().entities().iter().find(|e| e.name == name) else {
                return JsValue::NULL;
            };
            let vp = engine.viewport();
            engine
                .observe()
                .project_to_screen(e.world_bounds().center(), &vp)
                .map_or(JsValue::NULL, |(x, y)| {
                    js_sys::Array::of3(&x.into(), &y.into(), &e.id.0.into()).into()
                })
        })
        .into_js_value(),
    );
    // Read the complete service run for route, system and installation assertions.
    let v = viewer.clone();
    set(
        "run",
        Closure::<dyn Fn(String) -> JsValue>::new(move |name: String| {
            v.engine()
                .scene()
                .entities()
                .iter()
                .find(|e| e.name == name)
                .and_then(|e| {
                    serde::Serialize::serialize(
                        e,
                        &serde_wasm_bindgen::Serializer::json_compatible(),
                    )
                    .ok()
                })
                .unwrap_or(JsValue::NULL)
        })
        .into_js_value(),
    );
    // Pose of an entity by name: { origin, rotation, size }.
    let v = viewer.clone();
    set(
        "pose",
        Closure::<dyn Fn(String) -> JsValue>::new(move |name: String| {
            let engine = v.engine();
            engine
                .scene()
                .entities()
                .iter()
                .find(|e| e.name == name)
                .and_then(|e| {
                    serde::Serialize::serialize(
                        &e.pose(),
                        &serde_wasm_bindgen::Serializer::json_compatible(),
                    )
                    .ok()
                })
                .unwrap_or(JsValue::NULL)
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "tool",
        Closure::<dyn Fn() -> String>::new(move || v.tool().label().to_string()).into_js_value(),
    );
    // Screen position for grabbing a handle of the selected entity's gizmo, and dragging it:
    // "x" | "y" | "z" (move arrows),
    // "ring-x" | ... (rotate rings), "face+x" | "face-x" | ... (scale grips) or "center" (the
    // element's middle, in any tool), moved by `along` (meters, or radians around a ring; 0 is where to take hold). Returns
    // [x, y, armLength], or null if that handle can't be grabbed from here.
    let v = viewer.clone();
    set(
        "handlePoint",
        Closure::<dyn Fn(String, f64) -> JsValue>::new(move |handle: String, along: f64| {
            let s = v.session();
            let Some(m) = s.gizmo() else {
                return JsValue::NULL;
            };
            let axis = |c: Option<char>| match c {
                Some('x') => Axis::X,
                Some('y') => Axis::Y,
                _ => Axis::Z,
            };
            let last = handle.chars().last();
            let h = match handle.as_str() {
                "center" => Handle::Center,
                h if h.starts_with("face") => Handle::Face {
                    axis: axis(last),
                    positive: !h.starts_with("face-"),
                },
                _ => Handle::Axis(axis(last)),
            };
            let (obs, vp) = (s.engine().observe(), s.engine().viewport());
            // "center" is the element's middle in any tool (a handle only for Move).
            let world = match h {
                Handle::Center => Some(m.pose.origin + obs.right * along),
                h => m.drag_point(h, &obs, &vp, along),
            };
            world
                .and_then(|p| obs.project_to_screen(p, &vp))
                .map_or(JsValue::NULL, |(x, y)| {
                    js_sys::Array::of3(&x.into(), &y.into(), &m.length.into()).into()
                })
        })
        .into_js_value(),
    );
    // The part of the view no floating window covers: [left, top, right, bottom] (viewport px).
    let v = viewer.clone();
    set(
        "freeArea",
        Closure::<dyn Fn() -> js_sys::Array>::new(move || {
            free_area(&v).into_iter().map(JsValue::from).collect()
        })
        .into_js_value(),
    );
    // The gizmo drag readout ("X +1.20 m"), or null.
    let v = viewer.clone();
    set(
        "readout",
        Closure::<dyn Fn() -> JsValue>::new(move || {
            v.session()
                .gizmo_readout()
                .map_or(JsValue::NULL, |r| r.text.into())
        })
        .into_js_value(),
    );
    // Dimension texts currently shown (from the session, as drawn).
    let v = viewer.clone();
    set(
        "dimensions",
        Closure::<dyn Fn() -> js_sys::Array>::new(move || {
            v.session()
                .dimension_labels()
                .into_iter()
                .map(|l| JsValue::from(l.text))
                .collect()
        })
        .into_js_value(),
    );
    // Install logic and groups, by entity name (unique names in these tests).
    let id_of = |v: &WebViewer, name: &str| {
        v.engine()
            .scene()
            .entities()
            .iter()
            .find(|e| e.name == name)
            .map(|e| e.id)
    };
    let v = viewer.clone();
    set(
        "startOf",
        Closure::<dyn Fn(String) -> JsValue>::new(move |name: String| {
            id_of(&v, &name)
                .and_then(|id| v.engine().scene().get(id).and_then(|e| e.lifespan.start))
                .map_or(JsValue::NULL, |t| JsValue::from(t.0 as f64))
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "property",
        Closure::<dyn Fn(String, String) -> JsValue>::new(move |name: String, key: String| {
            id_of(&v, &name)
                .and_then(|id| {
                    v.engine()
                        .scene()
                        .get(id)
                        .and_then(|e| e.property(&key).map(describe::property))
                })
                .map_or(JsValue::NULL, JsValue::from)
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "groupOf",
        Closure::<dyn Fn(String) -> JsValue>::new(move |name: String| {
            id_of(&v, &name)
                .and_then(|id| {
                    let engine = v.engine();
                    let g = engine.scene().get(id)?.group?;
                    engine.scene().group_label(g)
                })
                .map_or(JsValue::NULL, JsValue::from)
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "links",
        Closure::<dyn Fn() -> f64>::new(move || {
            v.engine()
                .scene()
                .entities()
                .iter()
                .map(|e| e.predecessors.len())
                .sum::<usize>() as f64
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "groupLinks",
        Closure::<dyn Fn() -> JsValue>::new(move || {
            let engine = v.engine();
            let name = |id| engine.scene().group(id).map_or("", |g| g.name.as_str());
            let groups = engine.scene().groups().iter();
            let links = groups.flat_map(|g| {
                g.predecessors
                    .iter()
                    .map(|p| format!("{} after {} by {}", g.name, name(p.id), lag_text(p.lag)))
            });
            links.map(JsValue::from).collect::<js_sys::Array>().into()
        })
        .into_js_value(),
    );
    let (v, sq) = (viewer.clone(), sequence.clone());
    set(
        "seqPoint",
        Closure::<dyn Fn(String, String) -> JsValue>::new(move |name: String, part: String| {
            id_of(&v, &name)
                .and_then(|id| sq.point(id, &part))
                .map_or(JsValue::NULL, |(x, y)| {
                    js_sys::Array::of2(&x.into(), &y.into()).into()
                })
        })
        .into_js_value(),
    );
    let (v, sq) = (viewer.clone(), sequence.clone());
    set(
        "seqFocus",
        Closure::<dyn Fn(String, String)>::new(move |a: String, b: String| {
            let ids: Vec<_> = [a, b].iter().filter_map(|n| id_of(&v, n)).collect();
            sq.focus(&ids);
        })
        .into_js_value(),
    );
    let (v, sq) = (viewer.clone(), sequence.clone());
    set(
        "linkPoint",
        Closure::<dyn Fn(String, String) -> JsValue>::new(move |from: String, to: String| {
            id_of(&v, &from)
                .zip(id_of(&v, &to))
                .and_then(|(a, b)| sq.link_point(a, b))
                .map_or(JsValue::NULL, |(x, y)| {
                    js_sys::Array::of2(&x.into(), &y.into()).into()
                })
        })
        .into_js_value(),
    );
    // The selected group's label, and its box's triangle count (0 without one).
    let v = viewer.clone();
    set(
        "selectedGroup",
        Closure::<dyn Fn() -> JsValue>::new(move || {
            let s = v.session();
            s.selected_group()
                .and_then(|g| s.engine().scene().group_label(g))
                .map_or(JsValue::NULL, JsValue::from)
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "groupBoxFaces",
        Closure::<dyn Fn() -> f64>::new(move || {
            v.session()
                .group_box()
                .map_or(0.0, |h| h.faces.len() as f64)
        })
        .into_js_value(),
    );
    // Insert tool and snapping.
    let v = viewer.clone();
    set(
        "snap",
        Closure::<dyn Fn() -> JsValue>::new(move || {
            v.session().snap_indicator().map_or(JsValue::NULL, |s| {
                let o = js_sys::Object::new();
                let _ = js_sys::Reflect::set(&o, &"kind".into(), &s.kind.label().into());
                let _ = js_sys::Reflect::set(&o, &"x".into(), &s.x.into());
                let _ = js_sys::Reflect::set(&o, &"y".into(), &s.y.into());
                let p = js_sys::Array::of3(&s.point.x.into(), &s.point.y.into(), &s.point.z.into());
                let _ = js_sys::Reflect::set(&o, &"point".into(), &p);
                o.into()
            })
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "snapping",
        Closure::<dyn Fn() -> bool>::new(move || v.session().snapping()).into_js_value(),
    );
    let v = viewer.clone();
    set(
        "inserting",
        Closure::<dyn Fn() -> bool>::new(move || v.session().is_inserting()).into_js_value(),
    );
    let v = viewer.clone();
    set(
        "theme",
        Closure::<dyn Fn() -> String>::new(move || v.session().theme().id().to_string())
            .into_js_value(),
    );
    set(
        "themePreference",
        Closure::<dyn Fn() -> String>::new(|| crate::theme::preference().id().to_string())
            .into_js_value(),
    );
    // The ground's height at a plan point (null off the site), and the color of its surface.
    let v = viewer.clone();
    set(
        "groundAt",
        Closure::<dyn Fn(f64, f64) -> JsValue>::new(move |x: f64, y: f64| {
            v.engine()
                .scene()
                .terrain()
                .and_then(|t| t.ground_at(x, y))
                .map_or(JsValue::NULL, JsValue::from)
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "groundColorAt",
        Closure::<dyn Fn(f64, f64) -> JsValue>::new(move |x: f64, y: f64| {
            let e = v.engine();
            let Some(vox) = e.scene().terrain().and_then(|t| t.voxels.as_ref()) else {
                return JsValue::NULL;
            };
            vox.cell_at(x, y)
                .and_then(|(i, j)| vox.column(i, j).last())
                .and_then(|r| vox.materials.get(usize::from(r.material)))
                .map_or(JsValue::NULL, |m| crate::ui::hex(m.color).into())
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "brushState",
        Closure::<dyn Fn() -> JsValue>::new(move || {
            v.session().brush_state().map_or(JsValue::NULL, |b| {
                let o = js_sys::Object::new();
                let _ = js_sys::Reflect::set(&o, &"kind".into(), &b.kind.id().into());
                let _ = js_sys::Reflect::set(&o, &"radius".into(), &b.radius.into());
                let _ = js_sys::Reflect::set(&o, &"strength".into(), &b.strength.0.into());
                let slope = b.slope.map_or(JsValue::NULL, JsValue::from);
                let _ = js_sys::Reflect::set(&o, &"slope".into(), &slope);
                let _ = js_sys::Reflect::set(&o, &"stroking".into(), &b.stroking.into());
                o.into()
            })
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "drawing",
        Closure::<dyn Fn() -> bool>::new(move || v.session().is_drawing()).into_js_value(),
    );
    // How the ground is drawn: "smooth", or the height of a sheet of card (mm).
    let v = viewer.clone();
    set(
        "groundStyle",
        Closure::<dyn Fn() -> JsValue>::new(move || match v.session().ground_style() {
            basil_web::GroundStyle::Smooth => "smooth".into(),
            basil_web::GroundStyle::Card { step } => step.into(),
        })
        .into_js_value(),
    );
    // What the last edit to the ground moved: [cut, fill] in cubic meters, or null.
    let v = viewer.clone();
    set(
        "earthwork",
        Closure::<dyn Fn() -> JsValue>::new(move || {
            v.session().earthwork().map_or(JsValue::NULL, |e| {
                js_sys::Array::of2(&e.cut.into(), &e.fill.into()).into()
            })
        })
        .into_js_value(),
    );
    // The Draw tool: { asset, step (1–3), grid, point, min, max } or null.
    let v = viewer.clone();
    set(
        "drawState",
        Closure::<dyn Fn() -> JsValue>::new(move || {
            v.session().draw_state().map_or(JsValue::NULL, |d| {
                let o = js_sys::Object::new();
                let put = |k: &str, val: JsValue| {
                    let _ = js_sys::Reflect::set(&o, &k.into(), &val);
                };
                let xyz = |p: DVec3| -> JsValue {
                    js_sys::Array::of3(&p.x.into(), &p.y.into(), &p.z.into()).into()
                };
                put("asset", d.asset().map_or("terrain", |a| a.id).into());
                put("points", (d.points as f64).into());
                put("outline", (d.outline.len() as f64).into());
                put("step", (d.step.number() as f64).into());
                put("grid", d.grid.into());
                put("point", d.point.map_or(JsValue::NULL, xyz));
                put("min", d.bounds.map_or(JsValue::NULL, |b| xyz(b.min)));
                put("max", d.bounds.map_or(JsValue::NULL, |b| xyz(b.max)));
                o.into()
            })
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "insertingAsset",
        Closure::<dyn Fn() -> JsValue>::new(move || {
            v.session()
                .inserting_asset()
                .map_or(JsValue::NULL, |a| a.id.into())
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "systems",
        Closure::<dyn Fn() -> js_sys::Array>::new(move || {
            v.session()
                .systems()
                .iter()
                .map(|s| JsValue::from(s.name.clone()))
                .collect()
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "systemColor",
        Closure::<dyn Fn(String) -> JsValue>::new(move |name: String| {
            v.engine()
                .scene()
                .system(&name)
                .map_or(JsValue::NULL, |s| hex(s.color).into())
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "entityCount",
        Closure::<dyn Fn() -> f64>::new(move || v.engine().scene().len() as f64).into_js_value(),
    );
    let v = viewer.clone();
    set(
        "selectionName",
        Closure::<dyn Fn() -> JsValue>::new(move || {
            let engine = v.engine();
            v.selection()
                .and_then(|id| engine.scene().get(id))
                .map_or(JsValue::NULL, |e| e.name.clone().into())
        })
        .into_js_value(),
    );
    // Screen position of a world point (relative to the shown origin).
    let v = viewer.clone();
    set(
        "screenOfPoint",
        Closure::<dyn Fn(f64, f64, f64) -> JsValue>::new(move |x: f64, y: f64, z: f64| {
            let engine = v.engine();
            engine
                .observe()
                .project_to_screen(DVec3::new(x, y, z), &engine.viewport())
                .map_or(JsValue::NULL, |(x, y)| {
                    js_sys::Array::of2(&x.into(), &y.into()).into()
                })
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "coloring",
        Closure::<dyn Fn() -> JsValue>::new(move || {
            v.session()
                .coloring()
                .map_or(JsValue::NULL, |c| c.id().into())
        })
        .into_js_value(),
    );
    let v = viewer.clone();
    set(
        "hiddenCount",
        Closure::<dyn Fn() -> f64>::new(move || v.engine().hidden().len() as f64).into_js_value(),
    );
    set("ready", JsValue::TRUE);
    let _ = js_sys::Reflect::set(&window(), &"__basil".into(), &hook);
}

/// Test hook: whether the display wheel is open.
fn install_wheel_hook(wheel: &Rc<crate::wheel::Wheel>) {
    let Some(hook) = web_sys::window()
        .and_then(|w| js_sys::Reflect::get(&w, &"__basil".into()).ok())
        .filter(|h| h.is_object())
    else {
        return;
    };
    let w = wheel.clone();
    let _ = js_sys::Reflect::set(
        &hook,
        &"wheelOpen".into(),
        &Closure::<dyn Fn() -> bool>::new(move || w.is_open()).into_js_value(),
    );
}

/// True while a dialog is up: keys belong to it, not the view behind it.
fn dialog_open() -> bool {
    crate::file::dialog_open() || crate::drawings::is_open()
}
