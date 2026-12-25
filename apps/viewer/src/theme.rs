//! The theme setting (Settings, the gear at the end of the display bar): System, Light, Dark or
//! Paper, remembered in the browser. System follows the computer's light or dark setting, also
//! when it changes. The session draws the chosen [`Theme`]; the page restyles from `data-theme`
//! on `<html>` (style.css), so the panels match the drawing.

use crate::ui::{document, el, report, storage, target_closest, window};
use basil_web::{Action, Listener, Theme, WebViewer};
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement};

const KEY: &str = "basil.theme";
const DARK_QUERY: &str = "(prefers-color-scheme: dark)";

/// What the person chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preference {
    /// Light or dark, as the computer is set.
    System,
    Fixed(Theme),
}

impl Preference {
    pub fn id(self) -> &'static str {
        match self {
            Preference::System => "system",
            Preference::Fixed(t) => t.id(),
        }
    }

    fn from_id(id: &str) -> Option<Preference> {
        match id {
            "system" => Some(Preference::System),
            _ => Theme::from_id(id).map(Preference::Fixed),
        }
    }
}

/// The saved choice; pure white (Light) until one is made.
pub fn preference() -> Preference {
    storage()
        .and_then(|s| s.get_item(KEY).ok().flatten())
        .and_then(|id| Preference::from_id(&id))
        .unwrap_or(Preference::Fixed(Theme::Light))
}

fn system_is_dark() -> bool {
    window()
        .match_media(DARK_QUERY)
        .ok()
        .flatten()
        .is_some_and(|m| m.matches())
}

fn resolve(p: Preference) -> Theme {
    match p {
        Preference::Fixed(t) => t,
        Preference::System if system_is_dark() => Theme::Dark,
        Preference::System => Theme::Light,
    }
}

/// Draw and style the page in the theme `p` resolves to, and show `p` as chosen.
fn apply(viewer: &WebViewer, p: Preference) {
    let theme = resolve(p);
    report(viewer.perform(&Action::SetTheme { theme }));
    if let Some(root) = document().document_element() {
        let _ = root.set_attribute("data-theme", theme.id());
    }
    if let Ok(buttons) = document().query_selector_all("[data-theme-choice]") {
        for i in 0..buttons.length() {
            if let Some(b) = buttons.item(i).and_then(|n| n.dyn_into::<Element>().ok()) {
                let on = b.get_attribute("data-theme-choice").as_deref() == Some(p.id());
                let _ = b.set_attribute("aria-checked", &on.to_string());
            }
        }
    }
}

pub fn set_open(open: bool) {
    el::<HtmlElement>("settings-menu").set_hidden(!open);
    let _ = el::<Element>("settings").set_attribute("aria-expanded", &open.to_string());
}

pub fn is_open() -> bool {
    !el::<HtmlElement>("settings-menu").hidden()
}

/// Apply the saved theme, and wire File → Settings → Theme, its dialog and the system setting.
pub fn install(viewer: &WebViewer) -> Vec<Listener> {
    apply(viewer, preference());
    let mut out = Vec::new();
    // File → Settings → Theme: the File menu gives way to the theme dialog in its place.
    out.push(crate::ui::on_click("settings", || {
        crate::file::set_open(false);
        set_open(!is_open());
    }));
    {
        let v = viewer.clone();
        let menu: HtmlElement = el("settings-menu");
        out.push(Listener::new(menu.as_ref(), "click", None, move |e| {
            let Some(choice) = target_closest(&e, "[data-theme-choice]")
                .and_then(|b| b.get_attribute("data-theme-choice"))
                .and_then(|id| Preference::from_id(&id))
            else {
                return;
            };
            if let Some(s) = storage() {
                let _ = s.set_item(KEY, choice.id());
            }
            apply(&v, choice);
        }));
    }
    {
        // A click anywhere else closes the menu.
        out.push(Listener::new(
            window().as_ref(),
            "pointerdown",
            None,
            move |e| {
                if is_open() && target_closest(&e, "#settings-menu, #settings").is_none() {
                    set_open(false);
                }
            },
        ));
    }
    if let Ok(Some(query)) = window().match_media(DARK_QUERY) {
        // The computer switched between light and dark: follow it if that's the choice.
        let v = viewer.clone();
        out.push(Listener::new(query.as_ref(), "change", None, move |_| {
            if preference() == Preference::System {
                apply(&v, Preference::System);
            }
        }));
    }
    out
}
