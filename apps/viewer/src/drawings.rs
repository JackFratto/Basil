//! The phase drawings: look through the sheets, say what each phase needs said, and download them.
//! What the sheets show comes from `basil_session::drawings`; this shows them and asks.

use crate::ui::{
    Download, append, create, el, on_click, report, set_text, storage, target_closest, today,
    window, with,
};
use basil_core::{GroupId, ProjectInfo};
use basil_web::session::drawings::{Drawings, Options, Paper, Sheet, Split, Step, span};
use basil_web::{Listener, WebViewer};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    Element, Event, HtmlButtonElement, HtmlDialogElement, HtmlElement, HtmlImageElement,
    HtmlInputElement, HtmlSelectElement, HtmlTextAreaElement, KeyboardEvent, Url,
};

/// Where this browser remembers the paper and whether to use color.
const PAPER_KEY: &str = "basil.drawings.paper";
const INK_KEY: &str = "basil.drawings.ink";

struct Window {
    viewer: WebViewer,
    set: RefCell<Rc<Drawings>>,
    options: Cell<Options>,
    /// The sheet that shows.
    at: Cell<usize>,
    /// The picture of it, kept while it shows.
    picture: RefCell<Option<String>>,
    download: Download,
    /// Whether a PDF is being made.
    making: Cell<bool>,
    /// Counts the sheets asked for, so only the last one shows.
    asked: Cell<u32>,
}

fn dialog() -> HtmlDialogElement {
    el("drawings")
}

/// True while the drawings are up: keys belong to them, not the view behind.
pub fn is_open() -> bool {
    dialog().open()
}

/// The paper people print on where they are, until they pick one.
fn usual_paper() -> Paper {
    let picked = storage().and_then(|s| s.get_item(PAPER_KEY).ok().flatten());
    if let Some(paper) = picked.and_then(|id| Paper::from_id(&id)) {
        return paper;
    }
    let language = window().navigator().language().unwrap_or_default();
    if ["-US", "-CA", "-MX"].iter().any(|c| language.ends_with(c)) {
        Paper::Tabloid
    } else {
        Paper::A3
    }
}

fn remember(key: &str, value: &str) {
    if let Some(s) = storage() {
        let _ = s.set_item(key, value);
    }
}

/// A file name for the project: `"Harbor Street Clinic"` becomes `"harbor-street-clinic"`.
fn stem(title: &str) -> String {
    let words = title.split(|c: char| !c.is_alphanumeric());
    let words: Vec<String> = words
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    if words.is_empty() {
        "project".into()
    } else {
        words.join("-")
    }
}

/// Let the browser draw and answer before going on.
async fn pause() {
    let wait = js_sys::Promise::new(&mut |done, _| {
        let _ = window().set_timeout_with_callback(&done);
    });
    let _ = JsFuture::from(wait).await;
}

impl Window {
    fn open(self: &Rc<Self>) {
        self.options.set(Options {
            issued: Some(today()),
            ..self.options.get()
        });
        self.fill_info();
        if !is_open() && dialog().show_modal().is_err() {
            return;
        }
        self.remake();
    }

    fn close(&self) {
        dialog().close();
        self.forget_picture();
    }

    fn forget_picture(&self) {
        el::<HtmlImageElement>("drawings-page")
            .remove_attribute("src")
            .ok();
        if let Some(old) = self.picture.take() {
            let _ = Url::revoke_object_url(&old);
        }
    }

    /// Draw the set again, after the project or an option changed. The sheet that shows stays.
    fn remake(self: &Rc<Self>) {
        let set = Rc::new(self.viewer.session().drawings(self.options.get()));
        let same = {
            let before = self.set.borrow();
            let shown = before.sheets().get(self.at.get());
            let step = before.steps().get(self.phase());
            // The same sheet, or else one of the same phase or of when it starts, though there may
            // be more or fewer before it.
            let find = |same: &dyn Fn(&Sheet, Option<&Step>) -> bool| {
                let of = |s: &Sheet| s.step().and_then(|i| set.steps().get(i));
                set.sheets().iter().position(|s| same(s, of(s)))
            };
            let phase =
                |now: &Step| step.is_some_and(|s| s.group == now.group && s.name == now.name);
            find(&|s, now| {
                shown.is_some_and(|b| b.title == s.title)
                    && now.is_some_and(phase) == step.is_some()
            })
            .or_else(|| find(&|_, now| now.is_some_and(phase)))
            .or_else(|| {
                let start = step?.from;
                find(&|_, now| now.is_some_and(|s| s.from <= start && start <= s.to))
            })
        };
        self.at.set(same.unwrap_or(0));
        *self.set.borrow_mut() = set;
        self.list();
        self.checks();
        self.show();
    }

    /// The step the sheet that shows is about, or past the last one.
    fn phase(&self) -> usize {
        let set = self.set.borrow();
        let sheet = set.sheets().get(self.at.get());
        sheet.and_then(|s| s.step()).unwrap_or(usize::MAX)
    }

    /// The group whose note the sheet that shows has.
    fn group(&self) -> Option<GroupId> {
        self.set.borrow().steps().get(self.phase())?.group
    }

    fn list(&self) {
        let list: Element = el("drawings-list");
        list.set_text_content(None);
        let set = self.set.borrow();
        for (i, sheet) in set.sheets().iter().enumerate() {
            let row = with(
                create("button", "drawings-sheet", ""),
                &[("type", "button"), ("data-sheet", &i.to_string())],
            );
            let dates = sheet.dates.map_or(String::new(), |(a, b)| span(a, b));
            append(
                &row,
                &[
                    &create("span", "number", &sheet.number),
                    &create("span", "title", &sheet.title),
                    &create("span", "muted dates", &dates),
                ],
            );
            append(&list, &[&row]);
        }
    }

    fn checks(&self) {
        let list: Element = el("drawings-checks");
        list.set_text_content(None);
        let set = self.set.borrow();
        for check in set.checks() {
            append(&list, &[&create("li", "", check)]);
        }
        let clear = set.checks().is_empty();
        el::<HtmlElement>("drawings-clear").set_hidden(!clear);
        let any = !set.sheets().is_empty();
        for id in ["drawings-pdf", "drawings-svg", "drawings-csv"] {
            el::<HtmlButtonElement>(id).set_disabled(!any);
        }
    }

    /// Show the current sheet, and what goes with it.
    fn show(self: &Rc<Self>) {
        let (set, at) = (self.set.borrow().clone(), self.at.get());
        let rows = el::<Element>("drawings-list").children();
        for i in 0..rows.length() {
            let Some(row) = rows.item(i) else { continue };
            if i as usize == at {
                let _ = row.set_attribute("aria-current", "page");
                row.scroll_into_view_with_scroll_into_view_options(&{
                    let nearest = web_sys::ScrollIntoViewOptions::new();
                    nearest.set_block(web_sys::ScrollLogicalPosition::Nearest);
                    nearest
                });
            } else {
                let _ = row.remove_attribute("aria-current");
            }
        }
        let sheet = set.sheets().get(at);
        if sheet.is_none() {
            self.forget_picture();
        }
        el::<HtmlElement>("drawings-empty").set_hidden(sheet.is_some());
        let image: HtmlImageElement = el("drawings-page");
        image.set_hidden(sheet.is_none());
        let step = sheet
            .and_then(|s| s.step())
            .and_then(|i| set.steps().get(i));
        el::<HtmlElement>("drawings-phase").set_hidden(step.is_none());
        el::<HtmlButtonElement>("drawings-dxf").set_disabled(step.is_none());
        let note: HtmlTextAreaElement = el("drawings-note");
        let own = step.is_some_and(|s| s.group.is_some());
        note.set_disabled(!own);
        note.set_value(step.map_or("", |s| &s.note));
        note.set_placeholder(if own {
            "Access, working hours, what stays open…"
        } else {
            "Notes belong to phases. Draw by phase to add one."
        });
        let Some(sheet) = sheet else { return };
        image.set_alt(&format!("Sheet {}: {}", sheet.number, sheet.title));
        // The list answers at once, though a large building takes a moment to draw. The sheet
        // before stays up meanwhile, dimmed.
        let _ = image.set_attribute("aria-busy", "true");
        let asked = self.asked.get().wrapping_add(1);
        self.asked.set(asked);
        let w = self.clone();
        spawn_local(async move {
            pause().await;
            if w.asked.get() != asked || !is_open() {
                return;
            }
            // As a picture, nothing in a name can become part of the page.
            match Download::link(&set.svg(at).into_bytes(), "image/svg+xml") {
                Ok(url) => {
                    image.set_src(&url);
                    if let Some(old) = w.picture.replace(Some(url)) {
                        let _ = Url::revoke_object_url(&old);
                    }
                }
                Err(e) => web_sys::console::error_1(&e),
            }
            let _ = image.remove_attribute("aria-busy");
        });
    }

    fn go(self: &Rc<Self>, to: usize) {
        if to < self.set.borrow().sheets().len() && to != self.at.get() {
            self.keep_note();
            self.at.set(to);
            self.show();
        }
    }

    /// Save the note if it changed. Typing alone doesn't: that would be a step to undo per letter.
    fn keep_note(self: &Rc<Self>) {
        let note = el::<HtmlTextAreaElement>("drawings-note").value();
        let Some(group) = self.group() else { return };
        let before = self
            .viewer
            .engine()
            .scene()
            .group(group)
            .map(|g| g.note.clone());
        if before.is_some_and(|b| b != note.trim()) {
            report(self.viewer.update(|s| s.set_group_note(group, &note)));
            self.remake();
        }
    }

    // ------------------------------------------------------------------ the title block

    fn fill_info(&self) {
        let info = self.viewer.engine().scene().info().clone();
        for (id, value) in [
            ("name", &info.name),
            ("address", &info.address),
            ("client", &info.client),
            ("architect", &info.architect),
            ("number", &info.number),
            ("status-text", &info.status),
            ("revision", &info.revision),
        ] {
            el::<HtmlInputElement>(&format!("drawings-{id}")).set_value(value);
        }
    }

    fn keep_info(self: &Rc<Self>) {
        let value = |id: &str| {
            let input: HtmlInputElement = el(&format!("drawings-{id}"));
            input.value().trim().to_string()
        };
        let info = ProjectInfo {
            name: value("name"),
            address: value("address"),
            client: value("client"),
            architect: value("architect"),
            number: value("number"),
            status: value("status-text"),
            revision: value("revision"),
        };
        report(self.viewer.update(|s| s.set_project_info(info)));
        self.remake();
    }

    fn keep_options(self: &Rc<Self>) {
        let value = |id: &str| el::<HtmlSelectElement>(id).value();
        let (paper, ink) = (value("drawings-paper"), value("drawings-ink"));
        self.options.set(Options {
            split: match value("drawings-split").as_str() {
                "months" => Split::Months,
                "weeks" => Split::Weeks,
                _ => Split::Phases,
            },
            paper: Paper::from_id(&paper).unwrap_or_default(),
            mono: ink == "mono",
            removal_apart: value("drawings-removal") == "apart",
            ..self.options.get()
        });
        remember(PAPER_KEY, &paper);
        remember(INK_KEY, &ink);
        self.remake();
    }

    // ------------------------------------------------------------------ files

    fn save(&self, ending: &str, kind: &str, bytes: &[u8]) {
        let set = self.set.borrow().clone();
        let part = match (ending, set.sheets().get(self.at.get())) {
            ("svg" | "dxf", Some(sheet)) => format!("-{}", sheet.number.to_lowercase()),
            ("csv", _) => "-quantities".into(),
            _ => "-phase-drawings".into(),
        };
        let name = format!("{}{part}.{ending}", stem(&set.title()));
        if let Err(e) = self.download.save(&name, kind, bytes) {
            self.failed(&e);
        }
    }

    #[expect(clippy::unused_self, reason = "reads with the rest")]
    fn failed(&self, e: &JsValue) {
        web_sys::console::error_1(e);
        set_text(
            "drawings-status",
            "The browser didn’t accept the download. Nothing in the project changed.",
        );
    }

    /// Make the PDF a sheet at a time, so the page stays alive with many.
    async fn save_pdf(self: Rc<Self>) {
        if self.making.replace(true) {
            return;
        }
        let set = self.set.borrow().clone();
        let count = set.sheets().len();
        let button: HtmlButtonElement = el("drawings-pdf");
        button.set_disabled(true);
        let mut pdf = set.start_pdf();
        for i in 0..count {
            set_text(
                "drawings-status",
                &format!("Drawing sheet {} of {count}…", i + 1),
            );
            pause().await;
            if !is_open() {
                break;
            }
            set.add_to_pdf(&mut pdf, i);
        }
        if is_open() {
            self.save("pdf", "application/pdf", &pdf.finish());
            set_text("drawings-status", &format!("Saved {count} sheets."));
        } else {
            set_text("drawings-status", "");
        }
        button.set_disabled(false);
        self.making.set(false);
    }

    /// Leave the drawings for the model, on the last day of the phase that shows.
    fn show_in_model(&self) {
        let end = self.set.borrow().steps().get(self.phase()).map(|s| s.to);
        self.close();
        if let Some(end) = end {
            report(self.viewer.set_time(end));
        }
    }

    fn key(self: &Rc<Self>, e: &KeyboardEvent) {
        let typing = e.target().is_some_and(|t| {
            t.is_instance_of::<HtmlInputElement>()
                || t.is_instance_of::<HtmlTextAreaElement>()
                || t.is_instance_of::<HtmlSelectElement>()
        });
        if typing || e.ctrl_key() || e.meta_key() || e.alt_key() {
            return;
        }
        let last = self.set.borrow().sheets().len().saturating_sub(1);
        let to = match e.key().as_str() {
            "ArrowRight" | "ArrowDown" | "PageDown" => self.at.get() + 1,
            "ArrowLeft" | "ArrowUp" | "PageUp" => match self.at.get().checked_sub(1) {
                Some(before) => before,
                None => return,
            },
            "Home" => 0,
            "End" => last,
            _ => return,
        };
        e.prevent_default();
        self.go(to);
    }
}

/// Wire the window and what opens it.
pub fn install(viewer: &WebViewer) -> Vec<Listener> {
    let ink = storage().and_then(|s| s.get_item(INK_KEY).ok().flatten());
    let options = Options {
        paper: usual_paper(),
        mono: ink.as_deref() == Some("mono"),
        ..Options::default()
    };
    let papers: Element = el("drawings-paper");
    for paper in Paper::ALL {
        let option = with(
            create("option", "", paper.label()),
            &[("value", paper.id())],
        );
        append(&papers, &[&option]);
    }
    el::<HtmlSelectElement>("drawings-paper").set_value(options.paper.id());
    el::<HtmlSelectElement>("drawings-ink").set_value(if options.mono { "mono" } else { "color" });

    let w = Rc::new(Window {
        set: RefCell::new(Rc::new(viewer.session().drawings(options))),
        viewer: viewer.clone(),
        options: Cell::new(options),
        at: Cell::new(0),
        picture: RefCell::default(),
        download: Download::default(),
        making: Cell::new(false),
        asked: Cell::new(0),
    });
    let on = |f: fn(&Rc<Window>)| {
        let w = w.clone();
        move || f(&w)
    };
    let mut out = vec![
        on_click("open-drawings", on(Window::open)),
        on_click("drawings-close", on(|w| w.close())),
        on_click("drawings-model", on(|w| w.show_in_model())),
        on_click("drawings-svg", {
            let w = w.clone();
            move || {
                let svg = w.set.borrow().svg(w.at.get());
                w.save("svg", "image/svg+xml", svg.as_bytes());
            }
        }),
        on_click("drawings-dxf", {
            let w = w.clone();
            move || {
                let dxf = w.set.borrow().dxf(w.at.get());
                if let Some(dxf) = dxf {
                    w.save("dxf", "image/vnd.dxf", dxf.as_bytes());
                }
            }
        }),
        on_click("drawings-csv", {
            let w = w.clone();
            move || {
                let csv = w.set.borrow().csv();
                w.save("csv", "text/csv", csv.as_bytes());
            }
        }),
        on_click("drawings-pdf", {
            let w = w.clone();
            move || spawn_local(w.clone().save_pdf())
        }),
        // The sheet at the size it prints, and back to all of it.
        on_click("drawings-page", || {
            let _ = el::<Element>("drawings-view")
                .class_list()
                .toggle("close-up");
        }),
    ];
    let on_event = |id: &str, name: &'static str, f: fn(&Rc<Window>, &Event)| {
        let w = w.clone();
        Listener::new(el::<Element>(id).as_ref(), name, None, move |e| f(&w, &e))
    };
    out.extend([
        on_event("drawings-list", "click", |w, e| {
            let row = target_closest(e, "[data-sheet]");
            let to = row.and_then(|r| r.get_attribute("data-sheet")?.parse().ok());
            if let Some(to) = to {
                w.go(to);
            }
        }),
        on_event("drawings-note", "change", |w, _| w.keep_note()),
        on_event("drawings-info", "change", |w, _| w.keep_info()),
        on_event("drawings-options", "change", |w, _| w.keep_options()),
        on_event("drawings", "keydown", |w, e| {
            if let Some(e) = e.dyn_ref::<KeyboardEvent>() {
                w.key(e);
            }
        }),
        // Esc closes it by itself.
        on_event("drawings", "close", |w, _| w.forget_picture()),
    ]);
    out
}
