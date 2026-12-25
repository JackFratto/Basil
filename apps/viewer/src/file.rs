//! The File menu: open a project or an architect's IFC file, import one into the project, save,
//! or start from a sample. The session validates and replaces the project; this module picks
//! files, downloads them and asks first.

use crate::read::{Answer, Reader};
use crate::ui::{
    append, create, el, on_click, report, set_pressed, set_text, target_closest, window,
};
use basil_core::{Aabb, CameraCommand, Command, EngineError, ImportedModel, Timestamp};
use basil_sample::{PROJECT_END, PROJECT_START, SURVEY_OFFSET, cafe_project, reference_project};
use basil_web::session::{Session, describe, import, project};
use basil_web::{Listener, WebViewer};
use glam::DVec3;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    Blob, BlobPropertyBag, Element, File, HtmlAnchorElement, HtmlDialogElement, HtmlElement,
    HtmlInputElement, HtmlProgressElement, Url,
};

/// What Save calls a project that wasn't opened from a file.
const UNTITLED: &str = "basil-project.json";

#[derive(Clone, Copy)]
pub enum Sample {
    Reference,
    Cafe,
}

impl Sample {
    /// The sample called `id`; the reference project for no name or an unknown one.
    pub fn named(id: Option<&str>) -> Sample {
        match id {
            Some("cafe") => Sample::Cafe,
            _ => Sample::Reference,
        }
    }

    /// Replace the viewer's project with a fresh copy, at its own date and view. Returns the
    /// framing to repeat if the uncovered part of the view changes.
    pub fn open(self, viewer: &WebViewer) -> Result<Command, EngineError> {
        let sample = match self {
            Sample::Reference => reference_project(DVec3::ZERO),
            Sample::Cafe => cafe_project(DVec3::ZERO),
        };
        let mut session = Session::new();
        // Groups first: entities reference them.
        for command in [
            Command::UpsertGroups {
                groups: sample.groups,
            },
            Command::UpsertEntities {
                entities: sample.entities,
            },
            Command::SetTerrain {
                terrain: Some(sample.terrain),
            },
        ] {
            session.dispatch(&command)?;
        }
        viewer.update(|s| s.open(&session))?;
        let (eye, target, parallel, frame) = match self {
            Sample::Reference => {
                viewer.update(|s| {
                    s.set_schedule_range(Some((Timestamp(PROJECT_START), Timestamp(PROJECT_END))));
                });
                // Late in the schedule, while the crane is still up.
                viewer.set_time(Timestamp(
                    PROJECT_START + (PROJECT_END - PROJECT_START) * 4 / 5,
                ))?;
                (
                    DVec3::new(38.0, -46.0, 30.0),
                    DVec3::new(0.0, 0.0, 6.0),
                    false,
                    Command::FrameAll,
                )
            }
            // Look down between the wall and counter. The frame includes the service ends and
            // both counter positions, leaving the surrounding floor out of the fit. Home still
            // frames the whole room.
            Sample::Cafe => (
                DVec3::new(2.3, -5.5, 6.7),
                DVec3::new(0.0, 0.0, 1.1),
                true,
                Command::FrameBounds {
                    bounds: Aabb::new(DVec3::new(-1.8, -0.6, 0.2), DVec3::new(2.0, 1.6, 1.8)),
                },
            ),
        };
        viewer.camera(CameraCommand::LookAt { eye, target })?;
        viewer.camera(CameraCommand::SetProjection { parallel })?;
        viewer.dispatch(&frame)?;
        Ok(frame)
    }
}

/// Show whether the project is at local or UTM-scale coordinates.
pub fn set_coords(offset: &Cell<DVec3>, utm: bool) {
    offset.set(if utm { SURVEY_OFFSET } else { DVec3::ZERO });
    set_text("toggle-coords", if utm { "UTM" } else { "Local" });
    set_pressed(&el::<Element>("toggle-coords"), utm);
}

/// A replacement for the project that is ready, but may need confirming.
enum Next {
    Sample(Sample),
    File {
        name: String,
        project: Box<Session>,
        /// What to say once it is open.
        summary: Option<Summary>,
    },
}

/// What to do with a picked file.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Open,
    Import,
}

impl Purpose {
    /// The file picker for it, which offers the files it takes.
    fn input(self) -> HtmlInputElement {
        el(match self {
            Purpose::Open => "file-input",
            Purpose::Import => "import-input",
        })
    }
}

/// What became of a file's elements, and each problem in it.
type Summary = (String, Vec<String>);

fn summary_of(name: &str, model: &ImportedModel) -> Summary {
    let text = format!("{name}: {}", import::summary(model));
    (text, import::details(&model.report))
}

struct Files {
    viewer: WebViewer,
    offset: Rc<Cell<DVec3>>,
    /// The file name Save offers.
    name: RefCell<String>,
    pending: RefCell<Option<Next>>,
    /// The file being read, if one is.
    reader: RefCell<Option<Reader>>,
    /// What the last picked file was for, to pick another one after it failed.
    purpose: Cell<Purpose>,
    /// The last download, kept until the next one: the browser reads it after the click.
    download: RefCell<Option<String>>,
    /// Lets the panels drop what they remember about the old project.
    replaced: Box<dyn Fn()>,
}

fn dialog() -> HtmlDialogElement {
    el("file-dialog")
}

/// True while the confirmation or error is up: keys belong to it, not the view behind it.
pub fn dialog_open() -> bool {
    dialog().open()
}

pub fn set_open(open: bool) {
    el::<HtmlElement>("file-menu").set_hidden(!open);
    let _ = el::<Element>("file").set_attribute("aria-expanded", &open.to_string());
}

pub fn is_open() -> bool {
    !el::<HtmlElement>("file-menu").hidden()
}

fn show_dialog(title: &str, text: &str, confirm: bool) {
    set_text("file-dialog-title", title);
    set_text("file-dialog-text", text);
    set_text("file-cancel", if confirm { "Cancel" } else { "Close" });
    el::<HtmlElement>("file-replace").set_hidden(!confirm);
    el::<HtmlElement>("file-retry").set_hidden(confirm);
    if !dialog_open() && dialog().show_modal().is_err() {
        web_sys::console::error_1(&format!("basil: {title}: {text}").into());
    }
}

fn pick_file(purpose: Purpose) {
    let input = purpose.input();
    // Picking the same file again (after fixing it) must still count as a change.
    input.set_value("");
    input.click();
}

/// Say how the file is doing in the panel over the view. `close` is what its button does.
fn show_reading(text: &str, close: &str, problems: &[String]) {
    set_text("reading-text", text);
    set_text("reading-count", "");
    set_text("reading-close", close);
    set_text("reading-list", "");
    let list: Element = el("reading-list");
    for problem in problems {
        append(&list, &[&create("li", "", problem)]);
    }
    let details: HtmlElement = el("reading-problems");
    details.set_hidden(problems.is_empty());
    let _ = details.remove_attribute("open");
    el::<HtmlElement>("reading").set_hidden(false);
}

fn show_summary((text, problems): &Summary) {
    show_reading(text, "Close", problems);
    el::<HtmlElement>("reading-progress").set_hidden(true);
}

/// The day it is here, at midnight UTC, as the date fields have it.
fn today() -> Timestamp {
    let now = js_sys::Date::new_0();
    let days = describe::days_from_civil(
        now.get_full_year().into(),
        now.get_month() + 1,
        now.get_date(),
    );
    Timestamp(days * 86_400)
}

/// The name of an IFC file without its ending, or nothing for another file.
fn ifc_stem(name: &str) -> Option<&str> {
    let (stem, ending) = name.rsplit_once('.')?;
    ending.eq_ignore_ascii_case("ifc").then_some(stem)
}

/// What Save calls a project from the file `name`. It writes a project, never an IFC file.
fn save_name(name: &str) -> String {
    ifc_stem(name).map_or_else(|| name.to_owned(), |stem| format!("{stem}.json"))
}

async fn load(file: &File) -> Result<Session, String> {
    let buffer = JsFuture::from(file.array_buffer())
        .await
        .map_err(|_| "The browser could not read the file".to_string())?;
    project::load(&js_sys::Uint8Array::new(&buffer).to_vec())
}

impl Files {
    fn save(&self) -> Result<(), JsValue> {
        let bytes =
            project::save(&self.viewer.session()).map_err(|e| JsValue::from_str(&e.to_string()))?;
        let options = BlobPropertyBag::new();
        options.set_type("application/json");
        let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes.as_slice()));
        let blob = Blob::new_with_u8_array_sequence_and_options(&parts, &options)?;
        let url = Url::create_object_url_with_blob(&blob)?;
        let link: HtmlAnchorElement = crate::ui::create("a", "", "").dyn_into()?;
        link.set_href(&url);
        link.set_download(&self.name.borrow());
        link.click();
        if let Some(old) = self.download.replace(Some(url)) {
            Url::revoke_object_url(&old)?;
        }
        self.viewer.update(Session::mark_saved);
        Ok(())
    }

    /// Replace the project now if that loses nothing, or say what would go and ask.
    fn offer(&self, next: Next) {
        let (unsaved, history) = {
            let s = self.viewer.session();
            (s.has_unsaved_changes(), s.can_undo() || s.can_redo())
        };
        if !unsaved && !history {
            self.replace(next);
            return;
        }
        let what = match &next {
            Next::Sample(Sample::Reference) => "the three-storey sample".to_string(),
            Next::Sample(Sample::Cafe) => "the café sample".to_string(),
            Next::File { name, .. } => format!("“{name}”"),
        };
        self.pending.replace(Some(next));
        if unsaved {
            show_dialog(
                "Replace this project?",
                &format!(
                    "It has changes you haven't saved. Opening {what} discards them and clears the undo history."
                ),
                true,
            );
        } else {
            show_dialog(
                "Replace this project?",
                &format!("It is saved. Opening {what} clears the undo history."),
                true,
            );
        }
    }

    fn replace(&self, next: Next) {
        self.stop_reading();
        let mut summary = None;
        let (result, name, utm) = match next {
            Next::Sample(sample) => (
                sample.open(&self.viewer).map(drop),
                UNTITLED.to_string(),
                false,
            ),
            Next::File {
                name,
                project,
                summary: about,
            } => {
                summary = about;
                // The Local/UTM switch moves the project between two places: which is it near?
                let utm = project
                    .engine()
                    .scene()
                    .bounds()
                    .map(|b| b.center())
                    .is_some_and(|c| c.distance(SURVEY_OFFSET) < c.length());
                (
                    self.viewer.update(|s| s.open(&project)),
                    save_name(&name),
                    utm,
                )
            }
        };
        if result.is_ok() {
            self.name.replace(name);
            set_coords(&self.offset, utm);
            (self.replaced)();
            if let Some(summary) = &summary {
                show_summary(summary);
            }
        }
        report(result);
    }

    /// Stop reading a file, and close the panel about the last one.
    fn stop_reading(&self) {
        self.reader.take();
        el::<HtmlElement>("reading").set_hidden(true);
    }

    fn fail(&self, purpose: Purpose, name: &str, reason: &str) {
        self.pending.take();
        let verb = match purpose {
            Purpose::Open => "open",
            Purpose::Import => "import",
        };
        let mut letters = reason.chars();
        let first = letters.next().into_iter().flat_map(char::to_uppercase);
        let reason: String = first.chain(letters).collect();
        show_dialog(
            &format!("Could not {verb} “{name}”"),
            &format!("{reason}. Your current project hasn't changed."),
            false,
        );
    }

    /// Read a picked file. Until it proves to be one Basil can use, nothing changes.
    fn picked(self: &Rc<Self>, purpose: Purpose) {
        let files = purpose.input().files();
        let Some(file) = files.and_then(|list| list.get(0)) else {
            return;
        };
        self.purpose.set(purpose);
        self.stop_reading();
        let name = file.name();
        // Import only takes models from other tools.
        if purpose == Purpose::Import || ifc_stem(&name).is_some() {
            self.read(file, name, purpose);
            return;
        }
        let files = self.clone();
        spawn_local(async move {
            match load(&file).await {
                Ok(project) => files.offer(Next::File {
                    name,
                    project: Box::new(project),
                    summary: None,
                }),
                Err(reason) => files.fail(purpose, &name, &reason),
            }
        });
    }

    fn read(self: &Rc<Self>, file: File, name: String, purpose: Purpose) {
        show_reading(&format!("Reading {name}…"), "Cancel", &[]);
        let progress: HtmlProgressElement = el("reading-progress");
        progress.set_hidden(false);
        // Without a value it shows that something is going on.
        let _ = progress.remove_attribute("value");

        let installed = match purpose {
            Purpose::Open => today(),
            Purpose::Import => self.viewer.session().first_day(),
        };
        let files = self.clone();
        let reader = Reader::start(file, installed, move |answer| match answer {
            Answer::Progress { done, total } => {
                progress.set_max(total);
                progress.set_value(done);
                set_text("reading-count", &format!("{done} of {total}"));
            }
            Answer::Model(model) => {
                files.stop_reading();
                files.finish(purpose, &name, model);
            }
            Answer::Failed(reason) => {
                files.stop_reading();
                files.fail(purpose, &name, &reason);
            }
        });
        match reader {
            Ok(reader) => {
                self.reader.replace(Some(reader));
            }
            Err(e) => {
                web_sys::console::error_1(&e);
                self.stop_reading();
                self.fail(
                    purpose,
                    "the file",
                    "This browser could not start the reader",
                );
            }
        }
    }

    /// Use a model that was read.
    fn finish(&self, purpose: Purpose, name: &str, model: ImportedModel) {
        let summary = summary_of(name, &model);
        let result = match purpose {
            Purpose::Open => import::project(model).map(|project| {
                self.offer(Next::File {
                    name: name.to_owned(),
                    project: Box::new(project),
                    summary: Some(summary),
                });
            }),
            Purpose::Import => self
                .viewer
                .update(|s| s.import(name, model))
                .map(|()| show_summary(&summary)),
        };
        if let Err(e) = result {
            self.fail(purpose, name, &e.to_string());
        }
    }
}

/// Wire the menu, the file picker and the dialog. `replaced` runs after a project is replaced.
pub fn install(
    viewer: &WebViewer,
    offset: Rc<Cell<DVec3>>,
    replaced: impl Fn() + 'static,
) -> Vec<Listener> {
    let files = Rc::new(Files {
        viewer: viewer.clone(),
        offset,
        name: RefCell::new(UNTITLED.into()),
        pending: RefCell::default(),
        reader: RefCell::default(),
        purpose: Cell::new(Purpose::Open),
        download: RefCell::default(),
        replaced: Box::new(replaced),
    });
    let mut out = vec![
        on_click("file", || set_open(!is_open())),
        // A click anywhere else closes the menu.
        Listener::new(window().as_ref(), "pointerdown", None, |e| {
            if is_open() && target_closest(&e, "#file-menu, #file").is_none() {
                set_open(false);
            }
        }),
        on_click("file-open", || {
            set_open(false);
            pick_file(Purpose::Open);
        }),
        on_click("file-import", || {
            set_open(false);
            pick_file(Purpose::Import);
        }),
    ];
    let f = files.clone();
    out.push(on_click("file-retry", move || {
        dialog().close();
        pick_file(f.purpose.get());
    }));
    let f = files.clone();
    out.push(on_click("reading-close", move || f.stop_reading()));
    let f = files.clone();
    out.push(on_click("file-save", move || {
        set_open(false);
        if let Err(e) = f.save() {
            web_sys::console::error_1(&e);
            show_dialog(
                "Could not save",
                "The browser didn't accept the download. Your project is still open here.",
                false,
            );
        }
    }));
    let f = files.clone();
    out.push(Listener::new(
        el::<HtmlElement>("file-menu").as_ref(),
        "click",
        None,
        move |e| {
            if let Some(item) = target_closest(&e, "[data-sample]") {
                set_open(false);
                let id = item.get_attribute("data-sample");
                f.offer(Next::Sample(Sample::named(id.as_deref())));
            }
        },
    ));
    for purpose in [Purpose::Open, Purpose::Import] {
        let f = files.clone();
        out.push(Listener::new(&purpose.input(), "change", None, move |_| {
            f.picked(purpose);
        }));
    }
    let f = files.clone();
    out.push(on_click("file-replace", move || {
        dialog().close();
        if let Some(next) = f.pending.take() {
            f.replace(next);
        }
    }));
    let f = files.clone();
    out.push(on_click("file-cancel", move || {
        f.pending.take();
        dialog().close();
    }));
    // Esc closes the dialog by itself.
    out.push(Listener::new(
        dialog().as_ref(),
        "cancel",
        None,
        move |_| {
            files.pending.take();
        },
    ));
    out
}
