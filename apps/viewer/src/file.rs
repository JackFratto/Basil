//! The File menu: open a project file, save one, or start from a sample. The session validates
//! and replaces the project; this module picks files, downloads them and asks first.

use crate::ui::{el, on_click, report, set_pressed, set_text, target_closest, window};
use basil_core::{Aabb, CameraCommand, Command, EngineError, Timestamp};
use basil_sample::{PROJECT_END, PROJECT_START, SURVEY_OFFSET, cafe_project, reference_project};
use basil_web::session::{Session, project};
use basil_web::{Listener, WebViewer};
use glam::DVec3;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    Blob, BlobPropertyBag, Element, File, HtmlAnchorElement, HtmlDialogElement, HtmlElement,
    HtmlInputElement, Url,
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
    File { name: String, project: Box<Session> },
}

struct Files {
    viewer: WebViewer,
    offset: Rc<Cell<DVec3>>,
    /// The file name Save offers.
    name: RefCell<String>,
    pending: RefCell<Option<Next>>,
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

fn pick_file() {
    let input: HtmlInputElement = el("file-input");
    // Picking the same file again (after fixing it) must still count as a change.
    input.set_value("");
    input.click();
}

async fn read(file: &File) -> Result<Session, String> {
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
        let (result, name, utm) = match next {
            Next::Sample(sample) => (
                sample.open(&self.viewer).map(drop),
                UNTITLED.to_string(),
                false,
            ),
            Next::File { name, project } => {
                // The Local/UTM switch moves the project between two places: which is it near?
                let utm = project
                    .engine()
                    .scene()
                    .bounds()
                    .map(|b| b.center())
                    .is_some_and(|c| c.distance(SURVEY_OFFSET) < c.length());
                (self.viewer.update(|s| s.open(&project)), name, utm)
            }
        };
        if result.is_ok() {
            self.name.replace(name);
            set_coords(&self.offset, utm);
            (self.replaced)();
        }
        report(result);
    }

    /// Read a picked file. Until it proves to be a project, nothing changes.
    fn open(self: &Rc<Self>, file: File) {
        let files = self.clone();
        spawn_local(async move {
            let name = file.name();
            match read(&file).await {
                Ok(project) => files.offer(Next::File {
                    name,
                    project: Box::new(project),
                }),
                Err(reason) => {
                    files.pending.take();
                    show_dialog(
                        &format!("Could not open “{name}”"),
                        &format!("{reason}. Your current project hasn't changed."),
                        false,
                    );
                }
            }
        });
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
            pick_file();
        }),
        on_click("file-retry", || {
            dialog().close();
            pick_file();
        }),
    ];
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
    let f = files.clone();
    out.push(Listener::new(
        el::<HtmlElement>("file-input").as_ref(),
        "change",
        None,
        move |_| {
            let input: HtmlInputElement = el("file-input");
            if let Some(file) = input.files().and_then(|list| list.get(0)) {
                f.open(file);
            }
        },
    ));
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
