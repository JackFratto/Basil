//! The ground setting (File → Settings → Ground): a card model with a sheet at every 0.25, 0.5, 1
//! or 2 m, or smooth, remembered in the browser. The session draws the chosen [`GroundStyle`].

use crate::ui::{document, el, report, storage, target_closest};
use basil_web::{Action, GroundStyle, Listener, WebViewer};
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement};

const KEY: &str = "basil.ground";

/// What the person chose: card or smooth, and the sheets card has (kept while it is smooth).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Preference {
    card: bool,
    step: u32,
}

impl Preference {
    fn style(self) -> GroundStyle {
        if self.card {
            GroundStyle::Card { step: self.step }
        } else {
            GroundStyle::Smooth
        }
    }

    /// "smooth:500", "card:250".
    fn id(self) -> String {
        format!(
            "{}:{}",
            if self.card { "card" } else { "smooth" },
            self.step
        )
    }

    fn from_id(id: &str) -> Option<Preference> {
        let (kind, step) = id.split_once(':')?;
        let step = step.parse().ok()?;
        let card = match kind {
            "card" => true,
            "smooth" => false,
            _ => return None,
        };
        GroundStyle::STEPS
            .contains(&step)
            .then_some(Preference { card, step })
    }
}

/// The saved choice; a card model until one is made.
fn preference() -> Preference {
    storage()
        .and_then(|s| s.get_item(KEY).ok().flatten())
        .and_then(|id| Preference::from_id(&id))
        .unwrap_or(Preference {
            card: true,
            step: GroundStyle::DEFAULT_STEP,
        })
}

/// Draw the ground as `p` says, and show it as chosen.
fn apply(viewer: &WebViewer, p: Preference) {
    report(viewer.perform(&Action::SetGroundStyle { style: p.style() }));
    let kind = if p.card { "card" } else { "smooth" };
    let step = p.step.to_string();
    for (name, chosen) in [("data-ground", kind), ("data-ground-step", &step)] {
        let Ok(buttons) = document().query_selector_all(&format!("[{name}]")) else {
            continue;
        };
        for i in 0..buttons.length() {
            if let Some(b) = buttons.item(i).and_then(|n| n.dyn_into::<Element>().ok()) {
                let on = b.get_attribute(name).as_deref() == Some(chosen);
                let _ = b.set_attribute("aria-checked", &on.to_string());
            }
        }
    }
    el::<HtmlElement>("ground-steps").set_hidden(!p.card);
}

/// Apply the saved choice, and wire the setting.
pub fn install(viewer: &WebViewer) -> Vec<Listener> {
    apply(viewer, preference());
    let v = viewer.clone();
    let menu: HtmlElement = el("settings-menu");
    vec![Listener::new(menu.as_ref(), "click", None, move |e| {
        let mut p = preference();
        if let Some(kind) =
            target_closest(&e, "[data-ground]").and_then(|b| b.get_attribute("data-ground"))
        {
            p.card = kind == "card";
        } else if let Some(step) = target_closest(&e, "[data-ground-step]")
            .and_then(|b| b.get_attribute("data-ground-step"))
            .and_then(|s| s.parse().ok())
        {
            p = Preference { card: true, step };
        } else {
            return;
        }
        if let Some(s) = storage() {
            let _ = s.set_item(KEY, &p.id());
        }
        apply(&v, p);
    })]
}
