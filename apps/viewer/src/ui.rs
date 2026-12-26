//! Small DOM helpers shared by the app's panels.

use basil_core::Timestamp;
use basil_web::Listener;
use basil_web::session::describe;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{
    Blob, BlobPropertyBag, Document, Element, HtmlAnchorElement, HtmlElement, Url, Window,
};

pub fn window() -> Window {
    web_sys::window().expect("the viewer runs in a browser window")
}

pub fn document() -> Document {
    window()
        .document()
        .expect("a browser window has a document")
}

/// The element `#id` from index.html, as `T`.
#[expect(
    clippy::panic,
    reason = "index.html ships with this code: a missing or mistyped element is a build bug, and the message names it"
)]
pub fn el<T: JsCast>(id: &str) -> T {
    document()
        .get_element_by_id(id)
        .unwrap_or_else(|| panic!("#{id} missing from index.html"))
        .dyn_into()
        .unwrap_or_else(|_| panic!("#{id} has an unexpected element type"))
}

pub fn set_text(id: &str, text: &str) {
    el::<HtmlElement>(id).set_text_content(Some(text));
}

pub fn create(tag: &str, class: &str, text: &str) -> Element {
    let e = document()
        .create_element(tag)
        .expect("tag names in this app are valid");
    if !class.is_empty() {
        e.set_class_name(class);
    }
    if !text.is_empty() {
        e.set_text_content(Some(text));
    }
    e
}

/// An element with attributes, e.g. `with(create("input", "", ""), &[("type", "date")])`.
pub fn with(e: Element, attrs: &[(&str, &str)]) -> Element {
    for (k, v) in attrs {
        let _ = e.set_attribute(k, v);
    }
    e
}

/// An SVG element (`svg`, `path`, ...).
pub fn svg(tag: &str) -> Element {
    document()
        .create_element_ns(Some("http://www.w3.org/2000/svg"), tag)
        .expect("SVG tag names in this app are valid")
}

/// `e` as an [`HtmlElement`]; for elements this app creates from HTML tags.
pub fn html(e: Element) -> HtmlElement {
    e.dyn_into()
        .expect("an element created from an HTML tag is an HtmlElement")
}

pub fn append(parent: &Element, children: &[&Element]) {
    for c in children {
        let _ = parent.append_child(c);
    }
}

pub fn set_pressed(e: &Element, on: bool) {
    let _ = e.set_attribute("aria-pressed", &on.to_string());
}

pub fn report<T>(r: Result<T, impl std::fmt::Display>) {
    if let Err(e) = r {
        web_sys::console::error_1(&format!("basil: {e}").into());
    }
}

pub fn on_click(id: &str, f: impl FnMut() + 'static) -> Listener {
    let mut f = f;
    Listener::new(el::<HtmlElement>(id).as_ref(), "click", None, move |_| f())
}

/// The element (or nearest ancestor) matching `selector` that an event happened on.
pub fn target_closest(e: &web_sys::Event, selector: &str) -> Option<Element> {
    e.target()
        .and_then(|t| t.dyn_into::<Element>().ok())
        .and_then(|t| t.closest(selector).ok().flatten())
}

/// A numeric `data-*` attribute.
pub fn data_u32(e: &Element, name: &str) -> Option<u32> {
    e.get_attribute(&format!("data-{name}"))?.parse().ok()
}

/// `YYYY-MM-DD` for `<input type="date">`.
pub fn date_value(t: Option<Timestamp>) -> String {
    t.map_or(String::new(), describe::date)
}

// ------------------------------------------------------------------ resizable panels

pub fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

/// Which way a splitter resizes its panel.
#[derive(Clone, Copy)]
pub enum Resize {
    /// A vertical bar changing the panel's width; `grow` is +1 if dragging right grows it.
    Width { grow: f64 },
    /// A horizontal bar changing the panel's height; `grow` is +1 if dragging down grows it.
    Height { grow: f64 },
}

/// The CSS variable a panel's size lives in (`--size-sidebar`), which the layout reads: floating
/// windows place their neighbors, their grips and what floats in the view from it.
fn size_var(panel: &HtmlElement) -> String {
    format!("--size-{}", panel.id())
}

fn root_style() -> Option<web_sys::CssStyleDeclaration> {
    document()
        .document_element()?
        .dyn_into::<HtmlElement>()
        .ok()
        .map(|e| e.style())
}

fn apply_size(panel: &HtmlElement, resize: Resize, px: f64) {
    let style = panel.style();
    let prop = match resize {
        Resize::Width { .. } => "width",
        Resize::Height { .. } => "height",
    };
    let _ = style.set_property(prop, &format!("{px:.0}px"));
    let _ = style.set_property("flex", "none");
    let _ = style.set_property("max-height", "none");
    if let Some(root) = root_style() {
        let _ = root.set_property(&size_var(panel), &format!("{px:.0}px"));
    }
}

/// What a splitter does when its panel is dragged below its minimum size: shows the panel
/// collapsed while the drag is held there (`preview(true)`; dragging back calls `preview(false)`)
/// and collapses it if the drag ends there (`commit`).
pub struct Collapse {
    pub preview: Rc<dyn Fn(bool)>,
    pub commit: Rc<dyn Fn()>,
}

/// Make `handle` a drag bar that resizes `panel` (remembered per viewer; double-click resets).
/// Sizes stay between `min` px and `max` of the parent's size. With `collapse`, dragging below
/// `min` collapses the panel instead, once the pointer is let go there; it keeps its size from
/// before the drag, to reopen at.
pub fn splitter(
    handle: &str,
    panel: &str,
    resize: Resize,
    min: f64,
    max: f64,
    collapse: Option<Collapse>,
) -> Vec<Listener> {
    let handle: HtmlElement = el(handle);
    let panel: HtmlElement = el(panel);
    let key = format!("basil.size.{}", panel.id());
    if let Some(px) = storage()
        .and_then(|s| s.get_item(&key).ok().flatten())
        .and_then(|v| v.parse::<f64>().ok())
    {
        apply_size(&panel, resize, px);
    }
    // Where the drag started (pointer, panel size), and whether it is held collapsed.
    let start = Rc::new(Cell::new(None::<(f64, f64)>));
    let shut = Rc::new(Cell::new(false));
    let collapse = collapse.map(Rc::new);
    let size_of = move |panel: &HtmlElement| {
        let r = panel.get_bounding_client_rect();
        match resize {
            Resize::Width { .. } => r.width(),
            Resize::Height { .. } => r.height(),
        }
    };
    let remember = {
        let key = key.clone();
        move |px: f64| {
            if let Some(s) = storage() {
                let _ = s.set_item(&key, &format!("{px:.0}"));
            }
        }
    };
    // The drag is followed on the window, not just the grip: events bubble there whether or not
    // the grip holds pointer capture (a browser may drop it, e.g. when the slot hides mid-drag).
    let window = window();
    let mut out = Vec::new();
    {
        let (start, panel, h) = (start.clone(), panel.clone(), handle.clone());
        out.push(Listener::typed(
            handle.as_ref(),
            "pointerdown",
            None,
            move |e: web_sys::PointerEvent| {
                if e.button() != 0 {
                    return;
                }
                e.prevent_default();
                let _ = h.set_pointer_capture(e.pointer_id());
                let _ = h.class_list().add_1("dragging");
                let pos = match resize {
                    Resize::Width { .. } => e.client_x() as f64,
                    Resize::Height { .. } => e.client_y() as f64,
                };
                start.set(Some((pos, size_of(&panel))));
            },
        ));
    }
    {
        let (start, shut, panel, collapse) =
            (start.clone(), shut.clone(), panel.clone(), collapse.clone());
        out.push(Listener::typed(
            window.as_ref(),
            "pointermove",
            None,
            move |e: web_sys::PointerEvent| {
                let Some((pos0, size0)) = start.get() else {
                    return;
                };
                let parent = panel.parent_element().map(|p| p.get_bounding_client_rect());
                let (delta, grow, room) = match resize {
                    Resize::Width { grow } => (
                        e.client_x() as f64 - pos0,
                        grow,
                        parent.map_or(f64::MAX, |r| r.width()),
                    ),
                    Resize::Height { grow } => (
                        e.client_y() as f64 - pos0,
                        grow,
                        parent.map_or(f64::MAX, |r| r.height()),
                    ),
                };
                let wanted = size0 + grow * delta;
                if let Some(collapse) = &collapse {
                    let below = wanted < min;
                    if below != shut.get() {
                        shut.set(below);
                        (collapse.preview)(below);
                    }
                    if below {
                        return;
                    }
                }
                let px = wanted.clamp(min, (room * max).max(min));
                apply_size(&panel, resize, px);
            },
        ));
    }
    for kind in ["pointerup", "pointercancel"] {
        let (start, shut, panel, h, collapse, remember) = (
            start.clone(),
            shut.clone(),
            panel.clone(),
            handle.clone(),
            collapse.clone(),
            remember.clone(),
        );
        out.push(Listener::typed(
            window.as_ref(),
            kind,
            None,
            move |_: web_sys::PointerEvent| {
                let Some((_, size0)) = start.take() else {
                    return;
                };
                let _ = h.class_list().remove_1("dragging");
                if !shut.replace(false) {
                    remember(size_of(&panel));
                    return;
                }
                // Let go collapsed: it reopens at the size it had before the drag.
                let size = size0.max(min);
                apply_size(&panel, resize, size);
                remember(size);
                if let Some(collapse) = &collapse {
                    if kind == "pointerup" {
                        (collapse.commit)();
                    } else {
                        (collapse.preview)(false);
                    }
                }
            },
        ));
    }
    {
        let (panel, key) = (panel.clone(), key.clone());
        out.push(Listener::new(
            handle.as_ref(),
            "dblclick",
            None,
            move |_| {
                let style = panel.style();
                for prop in ["width", "height", "flex", "max-height"] {
                    let _ = style.remove_property(prop);
                }
                if let Some(root) = root_style() {
                    let _ = root.remove_property(&size_var(&panel));
                }
                if let Some(s) = storage() {
                    let _ = s.remove_item(&key);
                }
            },
        ));
    }
    out
}

// ------------------------------------------------------------------ colors

/// `#rrggbb` for `<input type="color">`.
pub fn hex(c: [f32; 3]) -> String {
    let [r, g, b] = c.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Parse `#rrggbb`.
pub fn parse_hex(s: &str) -> Option<[f32; 3]> {
    let s = s.trim().strip_prefix('#')?;
    if s.len() != 6 {
        return None;
    }
    // `get`, not `s[i..i + 2]`: six bytes can still hold a multi-byte character ("aé123").
    let c = |i: usize| {
        u8::from_str_radix(s.get(i..i + 2)?, 16)
            .ok()
            .map(|v| v as f32 / 255.0)
    };
    Some([c(0)?, c(2)?, c(4)?])
}

/// The day it is here, at midnight UTC, as the date fields have it.
pub fn today() -> Timestamp {
    let now = js_sys::Date::new_0();
    let days = describe::days_from_civil(
        now.get_full_year().into(),
        now.get_month() + 1,
        now.get_date(),
    );
    Timestamp(days * 86_400)
}

/// Saves files. The last one is kept until the next: the browser reads it after the click.
#[derive(Default)]
pub struct Download {
    last: RefCell<Option<String>>,
}

impl Download {
    /// An address for bytes of a media type, until it is revoked.
    pub fn link(bytes: &[u8], kind: &str) -> Result<String, JsValue> {
        let options = BlobPropertyBag::new();
        options.set_type(kind);
        let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
        let blob = Blob::new_with_u8_array_sequence_and_options(&parts, &options)?;
        Url::create_object_url_with_blob(&blob)
    }

    pub fn save(&self, name: &str, kind: &str, bytes: &[u8]) -> Result<(), JsValue> {
        let url = Download::link(bytes, kind)?;
        let link: HtmlAnchorElement = create("a", "", "").dyn_into()?;
        link.set_href(&url);
        link.set_download(name);
        link.click();
        if let Some(old) = self.last.replace(Some(url)) {
            Url::revoke_object_url(&old)?;
        }
        Ok(())
    }
}
