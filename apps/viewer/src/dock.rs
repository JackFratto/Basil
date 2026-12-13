//! Slots for panels. The floating windows (left, bottom and right) each show one panel, as areas
//! do in Blender. A slot's header is its panel's icon and name: the icon opens a menu of the
//! panels, and choosing one shows it in that slot (a panel shown in another slot swaps places
//! with this one, so every panel is always somewhere). Panels move between slots as they are,
//! listeners and state included.
//!
//! Dragging a slot's inner edge all the way in collapses it, but only if the pointer is let go
//! there: while held, the slot shows collapsed, and dragging back opens it again
//! ([`crate::ui::splitter`] with a [`crate::ui::Collapse`]). A collapsed slot leaves an expand
//! button on its edge, which reopens it with its panel at its size. What each slot shows, and
//! which slots are collapsed, is remembered per browser.

use crate::ui::{create, document, el, set_text, storage, target_closest, with};
use basil_web::Listener;
use std::cell::RefCell;
use std::rc::Rc;
use web_sys::{Element, HtmlElement};

/// The bottom slot collapses below this height (px): dragged there, or in a window too short.
pub const BOTTOM_MIN: f64 = 120.0;

/// A panel a slot can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Entities,
    Sequence,
    Blackprint,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Entities, Kind::Sequence, Kind::Blackprint];

    /// The panel's element id, also its name in the saved layout.
    pub fn id(self) -> &'static str {
        match self {
            Kind::Entities => "entities",
            Kind::Sequence => "sequence",
            Kind::Blackprint => "blackprint",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Kind::Entities => "Entities",
            Kind::Sequence => "Sequence",
            Kind::Blackprint => "Blackprint",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Kind::Entities => {
                r#"<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="5" cy="5.5" r="1.7" class="filled" /><path d="M9 5.5h11" /><circle cx="9" cy="12" r="1.7" class="filled" /><path d="M13 12h7" /><circle cx="9" cy="18.5" r="1.7" class="filled" /><path d="M13 18.5h7" /></svg>"#
            }
            Kind::Sequence => {
                r#"<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 5.5h8M9.5 12h8M15 18.5h5" stroke-width="3.8" /></svg>"#
            }
            Kind::Blackprint => {
                r#"<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M1.5 5.5h21v13h-21zM14.5 5.5v13M14.5 13.5h8" /></svg>"#
            }
        }
    }

    fn from_id(id: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == id)
    }

    fn element(self) -> HtmlElement {
        el(self.id())
    }
}

/// A floating window that shows a panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Left,
    Bottom,
    Right,
}

impl Slot {
    pub const ALL: [Slot; 3] = [Slot::Left, Slot::Bottom, Slot::Right];

    /// The slot's element id (its size lives in `--size-<id>`).
    pub fn id(self) -> &'static str {
        match self {
            Slot::Left => "dock-left",
            Slot::Bottom => "dock-bottom",
            Slot::Right => "dock-right",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Slot::Left => "left",
            Slot::Bottom => "bottom",
            Slot::Right => "right",
        }
    }

    fn from_name(name: &str) -> Option<Slot> {
        Slot::ALL.into_iter().find(|s| s.name() == name)
    }

    pub fn element(self) -> HtmlElement {
        el(self.id())
    }

    fn body(self) -> Option<Element> {
        self.element().query_selector(".dock-body").ok().flatten()
    }

    fn expander(self) -> HtmlElement {
        el(&format!("expand-{}", self.name()))
    }
}

thread_local! {
    /// Called after the layout changes (a panel moved, a slot opened or collapsed).
    static CHANGED: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
}

fn changed() {
    // Cloned out first: the callback may read the layout again.
    if let Some(f) = CHANGED.with(|c| c.borrow().clone()) {
        f();
    }
}

/// The panel `slot` shows.
pub fn shown_in(slot: Slot) -> Option<Kind> {
    slot.body()?
        .query_selector(".dock-panel")
        .ok()
        .flatten()?
        .get_attribute("data-panel")
        .and_then(|id| Kind::from_id(&id))
}

/// The slot showing `kind`.
pub fn slot_of(kind: Kind) -> Slot {
    Slot::ALL
        .into_iter()
        .find(|s| shown_in(*s) == Some(kind))
        // Every panel is always in a slot; this is where index.html starts it.
        .unwrap_or(match kind {
            Kind::Entities => Slot::Right,
            Kind::Sequence => Slot::Bottom,
            Kind::Blackprint => Slot::Left,
        })
}

pub fn is_collapsed(slot: Slot) -> bool {
    slot.element().class_list().contains("collapsed")
}

/// Whether `kind` is on screen: its slot is open (not collapsed, nor held collapsed).
pub fn is_shown(kind: Kind) -> bool {
    let list = slot_of(kind).element().class_list();
    !list.contains("collapsed") && !list.contains("collapsing")
}

/// Collapse a slot (leaving its expand button) or open it again.
pub fn set_collapsed(slot: Slot, collapsed: bool) {
    let list = slot.element().class_list();
    let _ = list.toggle_with_force("collapsed", collapsed);
    let _ = list.remove_1("collapsing");
    sync(slot);
    save();
    changed();
}

/// While a slot's edge is held dragged shut: show it collapsed (`true`), or open again.
pub fn preview_collapsed(slot: Slot, collapsing: bool) {
    let _ = slot
        .element()
        .class_list()
        .toggle_with_force("collapsing", collapsing);
    sync(slot);
    if !collapsing {
        changed();
    }
}

/// Open the slot showing `kind`, if it is collapsed.
pub fn reveal(kind: Kind) {
    let slot = slot_of(kind);
    if is_collapsed(slot) {
        set_collapsed(slot, false);
    }
}

/// Collapse or open the slot showing `kind`.
pub fn toggle(kind: Kind) {
    let slot = slot_of(kind);
    set_collapsed(slot, !is_collapsed(slot));
}

/// Collapse the bottom slot if the window has squeezed it below [`BOTTOM_MIN`].
pub fn collapse_if_cramped() {
    let slot = Slot::Bottom;
    if !is_collapsed(slot) && slot.element().get_bounding_client_rect().height() < BOTTOM_MIN {
        set_collapsed(slot, true);
    }
}

/// Show `kind` in `slot`. If another slot shows it, the two slots swap panels.
pub fn show(slot: Slot, kind: Kind) {
    if place(slot, kind) {
        save();
        changed();
    }
}

/// Move `kind` into `slot` (and `slot`'s panel to where `kind` was). Whether anything moved.
fn place(slot: Slot, kind: Kind) -> bool {
    let (Some(here), there) = (shown_in(slot), slot_of(kind)) else {
        return false;
    };
    if here == kind {
        return false;
    }
    if let (Some(a), Some(b)) = (slot.body(), there.body()) {
        let _ = a.append_child(&kind.element());
        let _ = b.append_child(&here.element());
    }
    sync(slot);
    sync(there);
    true
}

/// A slot's header and expand button, for the panel it shows.
fn sync(slot: Slot) {
    let Some(kind) = shown_in(slot) else {
        return;
    };
    if let Ok(Some(button)) = slot.element().query_selector(".dock-kind") {
        button.set_inner_html(kind.icon());
        let _ = button.set_attribute(
            "aria-label",
            &format!("Change the {} panel ({})", slot.name(), kind.title()),
        );
    }
    set_text(&format!("dock-{}-title", slot.name()), kind.title());
    let expander = slot.expander();
    expander.set_inner_html(kind.icon());
    let label = if kind == Kind::Sequence {
        format!("Open {} (L)", kind.title())
    } else {
        format!("Open {}", kind.title())
    };
    let _ = expander.set_attribute("aria-label", &label);
    let _ = expander.set_attribute("title", &label);
    let list = slot.element().class_list();
    expander.set_hidden(!list.contains("collapsed") && !list.contains("collapsing"));
}

fn key(slot: Slot) -> String {
    format!("basil.dock.{}", slot.name())
}

fn save() {
    let Some(s) = storage() else {
        return;
    };
    for slot in Slot::ALL {
        if let Some(kind) = shown_in(slot) {
            let _ = s.set_item(&key(slot), kind.id());
        }
        let collapsed = if is_collapsed(slot) { "1" } else { "0" };
        let _ = s.set_item(&format!("{}.collapsed", key(slot)), collapsed);
    }
}

/// Put the saved layout back (index.html has the default one).
fn restore() {
    let Some(s) = storage() else {
        return;
    };
    for slot in Slot::ALL {
        if let Some(kind) = s
            .get_item(&key(slot))
            .ok()
            .flatten()
            .and_then(|id| Kind::from_id(&id))
        {
            place(slot, kind);
        }
        if let Ok(Some(v)) = s.get_item(&format!("{}.collapsed", key(slot))) {
            let _ = slot
                .element()
                .class_list()
                .toggle_with_force("collapsed", v == "1");
        }
    }
}

// ------------------------------------------------------------------ the menu of panels

fn menu() -> HtmlElement {
    el("dock-menu")
}

pub fn menu_open() -> bool {
    !menu().hidden()
}

pub fn close_menu() {
    menu().set_hidden(true);
    if let Ok(buttons) = document().query_selector_all(".dock-kind") {
        for i in 0..buttons.length() {
            if let Some(Ok(b)) = buttons
                .item(i)
                .map(wasm_bindgen::JsCast::dyn_into::<Element>)
            {
                let _ = b.set_attribute("aria-expanded", "false");
            }
        }
    }
}

/// The menu under `slot`'s icon: every panel's icon and name, the one shown here checked
/// (choosing another swaps it here).
fn open_menu(slot: Slot, anchor: &Element) {
    let menu = menu();
    menu.set_inner_html("");
    let current = shown_in(slot);
    for kind in Kind::ALL {
        let item = with(
            create("button", "", ""),
            &[
                ("type", "button"),
                ("role", "menuitemradio"),
                ("data-panel", kind.id()),
                ("aria-checked", &(Some(kind) == current).to_string()),
            ],
        );
        item.set_inner_html(&format!("{}<span>{}</span>", kind.icon(), kind.title()));
        let _ = menu.append_child(&item);
    }
    let _ = menu.set_attribute("data-slot", slot.name());
    menu.set_hidden(false);
    let _ = anchor.set_attribute("aria-expanded", "true");
    // Under the icon, or above it if there is no room below.
    let Some(layout) = menu.parent_element() else {
        return;
    };
    let (area, at) = (
        layout.get_bounding_client_rect(),
        anchor.get_bounding_client_rect(),
    );
    let height = f64::from(menu.offset_height());
    let below = at.bottom() - area.top() + 4.0;
    let top = if below + height > area.height() {
        (at.top() - area.top() - height - 4.0).max(0.0)
    } else {
        below
    };
    let left = (at.left() - area.left()).min(area.width() - f64::from(menu.offset_width()) - 4.0);
    let style = menu.style();
    let _ = style.set_property("top", &format!("{top:.0}px"));
    let _ = style.set_property("left", &format!("{:.0}px", left.max(4.0)));
}

/// Restore the saved layout, then wire the headers' icons, the menu and the expand buttons.
/// `on_change` runs after every change to the layout (panels redraw for their new place).
pub fn install(on_change: impl Fn() + 'static) -> Vec<Listener> {
    restore();
    for slot in Slot::ALL {
        sync(slot);
    }
    CHANGED.with(|c| *c.borrow_mut() = Some(Rc::new(on_change)));
    let mut out = Vec::new();
    for slot in Slot::ALL {
        if let Ok(Some(button)) = slot.element().query_selector(".dock-kind") {
            let anchor = button.clone();
            out.push(Listener::new(button.as_ref(), "click", None, move |_| {
                let again = menu_open()
                    && menu().get_attribute("data-slot").as_deref() == Some(slot.name());
                close_menu();
                if !again {
                    open_menu(slot, &anchor);
                }
            }));
        }
        let expander = slot.expander();
        out.push(Listener::new(expander.as_ref(), "click", None, move |_| {
            set_collapsed(slot, false);
        }));
    }
    out.push(Listener::new(menu().as_ref(), "click", None, move |e| {
        let chosen = target_closest(&e, "[data-panel]")
            .and_then(|b| b.get_attribute("data-panel"))
            .and_then(|id| Kind::from_id(&id));
        let slot = menu()
            .get_attribute("data-slot")
            .and_then(|n| Slot::from_name(&n));
        close_menu();
        if let (Some(kind), Some(slot)) = (chosen, slot) {
            show(slot, kind);
        }
    }));
    // A press anywhere else closes the menu.
    out.push(Listener::new(
        document().as_ref(),
        "pointerdown",
        None,
        move |e| {
            if menu_open() && target_closest(&e, "#dock-menu, .dock-kind").is_none() {
                close_menu();
            }
        },
    ));
    out
}
