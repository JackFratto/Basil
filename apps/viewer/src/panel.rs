//! The docked entity panel: the project as a tree of groups (collapse them; drag elements or
//! groups onto a group to move them), and an editor for the selected element or group. Every
//! edit goes through the session, so it is undoable.

use crate::ui::{
    append, create, data_u32, date_value, document, el, hex, html, on_click, parse_hex, report,
    set_pressed, set_text, target_closest, window, with,
};
use basil_core::props;
use basil_core::schedule::{DAY, DEFAULT_LAG, dependents, groups_after};
use basil_core::{EngineError, EntityId, EntityPatch, GroupId, Lifespan, PropertyValue, Tool};
use basil_web::session::SelectMode;
use basil_web::session::describe::{self, OutlineRow, Status};
use basil_web::session::phase::{SequenceOrder, sequenced};
use basil_web::session::sequence::short_date;
use basil_web::session::{Kind, Session, Visibility};
use basil_web::{Action, Listener, WebViewer};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::{Rc, Weak};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{
    DragEvent, Element, FocusEvent, HtmlButtonElement, HtmlElement, HtmlInputElement,
    HtmlSelectElement, HtmlTextAreaElement, IdleDeadline,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Row {
    Group(GroupId),
    Entity(EntityId),
}

/// A row of the list: what it is drawn from (see [`drawn`]), and whether a group is open.
type Listed = (OutlineRow, bool);

struct RowEl {
    from: Listed,
    el: Element,
    /// What it last showed, to leave the page alone when that is still right.
    status: Cell<Option<Status>>,
    selected: Cell<Option<bool>>,
    hovered: Cell<bool>,
}

/// The rows are drawn in blocks of this many, so that the browser can skip the ones out of view.
const BLOCK: usize = 100;
/// With more rows than this, only the blocks in view (and [`MARGIN`] px around) are drawn at once.
const DRAW_ALL: usize = 400;
const MARGIN: f64 = 600.0;
/// Every row's height (px), so what is in view follows from how far the list is scrolled.
const ROW: f64 = 26.0;
/// Above the first row and below the last (px).
const PAD: f64 = 4.0;

/// The place of [`BLOCK`] rows in the list, as high as they are. It has none until it is drawn.
struct Block {
    el: Element,
    rows: Vec<RowEl>,
}

fn drawn_in(blocks: &[Block]) -> impl Iterator<Item = &RowEl> {
    blocks.iter().flat_map(|b| &b.rows)
}

pub struct Panel {
    viewer: WebViewer,
    pub list: Element,
    /// Every row, except in collapsed groups.
    rows: RefCell<Vec<Listed>>,
    blocks: RefCell<Vec<Block>>,
    /// Draws blocks that are still empty, and whether it is waiting to.
    fill: Closure<dyn FnMut(JsValue)>,
    filling: Cell<bool>,
    /// Every group as the list orders them, with its depth.
    groups: RefCell<Vec<(GroupId, String, usize)>>,
    collapsed: RefCell<HashSet<GroupId>>,
    hovered: Cell<Option<EntityId>>,
    /// The editor is out of date but has focus; re-render when focus leaves it.
    stale: Cell<bool>,
    /// The editor shows the "new system" form.
    new_system: Cell<bool>,
    /// What is said above the list is about the change now being drawn.
    noted: Cell<bool>,
    /// The days between and the order chosen for a sequence, until something else is selected.
    pace: Cell<(Option<i64>, SequenceOrder)>,
}

const CONVENTIONAL: [&str; 4] = [props::SYSTEM, props::MATERIAL, props::QUANTITY, props::COST];

/// The System menu's "+ New system…" entry.
const NEW_SYSTEM: &str = "\u{1}new";

const EYE: &str = r#"<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M2.5 12s3.5-6 9.5-6 9.5 6 9.5 6-3.5 6-9.5 6-9.5-6-9.5-6z"/><circle cx="12" cy="12" r="2.6"/></svg>"#;
const EYE_OFF: &str = r#"<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M2.5 12s3.5-6 9.5-6 9.5 6 9.5 6-3.5 6-9.5 6-9.5-6-9.5-6z"/><path d="M4 4l16 16"/></svg>"#;

/// The element type's duotone glyph, in its color.
fn kind_icon(kind: Kind) -> Element {
    let icon = with(
        create("span", "kind", ""),
        &[
            ("data-kind", &kind.id()),
            ("style", &format!("--kind: {}", kind.css_color())),
            ("role", "img"),
            ("aria-label", kind.label()),
            ("title", kind.label()),
        ],
    );
    icon.set_inner_html(&kind.glyph().svg("currentColor", 16));
    icon
}

/// Show/hide toggle for a row.
fn eye_button(name: &str, hidden: bool) -> Element {
    let b = with(
        create("button", "eye", ""),
        &[
            ("type", "button"),
            ("aria-pressed", &hidden.to_string()),
            (
                "aria-label",
                &format!("{} {name}", if hidden { "Show" } else { "Hide" }),
            ),
            (
                "title",
                if hidden {
                    "Show (Shift+H shows all)"
                } else {
                    "Hide (H)"
                },
            ),
        ],
    );
    b.set_inner_html(if hidden { EYE_OFF } else { EYE });
    b
}

pub fn tool_button(tool: Tool) -> &'static str {
    match tool {
        Tool::Select => "tool-select",
        Tool::Move => "tool-move",
        Tool::Rotate => "tool-rotate",
        Tool::Scale => "tool-scale",
    }
}

/// Seconds in a number of days. `None` unless it is one, and not negative.
fn days(value: &str) -> Option<i64> {
    let days: f64 = value.trim().parse().ok()?;
    (0.0..=36_500.0)
        .contains(&days)
        .then(|| (days * DAY as f64).round() as i64)
}

/// An outline row with only what the list draws once. A status changes with the date, and the
/// rest isn't shown.
fn drawn(mut row: OutlineRow) -> OutlineRow {
    match &mut row {
        OutlineRow::Group {
            count, in_place, ..
        } => (*count, *in_place) = (0, 0),
        OutlineRow::Entity { row, .. } => {
            row.order = 0;
            row.cost.clear();
            row.status = Status::Installed;
        }
    }
    row
}

fn key(row: &OutlineRow) -> Row {
    match row {
        OutlineRow::Group { id, .. } => Row::Group(*id),
        OutlineRow::Entity { row, .. } => Row::Entity(row.id),
    }
}

impl RowEl {
    fn new(from: &Listed) -> RowEl {
        let el = match &from.0 {
            OutlineRow::Group {
                id,
                name,
                depth,
                cost,
                visibility,
                ..
            } => {
                let li = with(
                    create("li", "group", ""),
                    &[
                        ("data-group", &id.0.to_string()),
                        ("draggable", "true"),
                        ("style", &format!("--depth: {depth}")),
                        (
                            "data-hidden",
                            match visibility {
                                Visibility::Shown => "false",
                                Visibility::Mixed => "mixed",
                                Visibility::Hidden => "true",
                            },
                        ),
                    ],
                );
                let open = from.1;
                let caret = with(
                    create("button", "caret", if open { "▾" } else { "▸" }),
                    &[
                        ("type", "button"),
                        ("aria-expanded", &open.to_string()),
                        ("aria-label", &format!("Collapse {name}")),
                    ],
                );
                let head = with(create("button", "group-head", ""), &[("type", "button")]);
                append(
                    &head,
                    &[
                        &create("span", "group-name", name),
                        &create("span", "cost", cost),
                    ],
                );
                let eye = eye_button(name, *visibility != Visibility::Shown);
                append(&li, &[&caret, &head, &eye]);
                li
            }
            OutlineRow::Entity { row, depth } => {
                let li = with(
                    create("li", "", ""),
                    &[
                        ("data-id", &row.id.0.to_string()),
                        ("draggable", "true"),
                        ("style", &format!("--depth: {depth}")),
                        ("data-hidden", &row.hidden.to_string()),
                    ],
                );
                let button = with(create("button", "row", ""), &[("type", "button")]);
                append(
                    &button,
                    &[&kind_icon(row.kind), &create("span", "name", &row.name)],
                );
                let eye = eye_button(&row.name, row.hidden);
                append(&li, &[&button, &eye]);
                li
            }
        };
        RowEl {
            from: from.clone(),
            el,
            status: Cell::new(None),
            selected: Cell::new(None),
            hovered: Cell::new(false),
        }
    }

    fn show_status(&self, status: Status) {
        if self.status.replace(Some(status)) != Some(status) {
            self.el.set_class_name(status.id());
        }
    }

    fn show_selected(&self, selected: bool) {
        if self.selected.replace(Some(selected)) != Some(selected) {
            let _ = self
                .el
                .set_attribute("aria-selected", &selected.to_string());
        }
    }

    fn show_hovered(&self, hovered: Option<EntityId>) {
        let on = hovered.is_some_and(|id| key(&self.from.0) == Row::Entity(id));
        if self.hovered.replace(on) == on {
            return;
        }
        if on {
            let _ = self.el.set_attribute("data-hovered", "true");
        } else {
            let _ = self.el.remove_attribute("data-hovered");
        }
    }
}

fn option(value: &str, text: &str, selected: bool) -> Element {
    let o = with(create("option", "", text), &[("value", value)]);
    if selected {
        let _ = o.set_attribute("selected", "");
    }
    o
}

fn field(label: &str, controls: &[&Element]) -> Element {
    let row = create("div", "field", "");
    let l = create("label", "", label);
    let c = create("div", "controls", "");
    append(&c, controls);
    append(&row, &[&l, &c]);
    row
}

/// An element's current size (zero if it's gone).
fn id_size(v: &WebViewer, id: EntityId) -> glam::DVec3 {
    v.engine()
        .scene()
        .get(id)
        .map_or(glam::DVec3::ZERO, |e| e.size())
}

fn value_of(e: &Element) -> String {
    if let Some(i) = e.dyn_ref::<HtmlInputElement>() {
        i.value()
    } else if let Some(s) = e.dyn_ref::<HtmlSelectElement>() {
        s.value()
    } else if let Some(t) = e.dyn_ref::<HtmlTextAreaElement>() {
        t.value()
    } else {
        String::new()
    }
}

impl Panel {
    pub fn new(viewer: WebViewer) -> Rc<Panel> {
        let list: Element = el("entity-list");
        let _ = html(list.clone())
            .style()
            .set_property("--row", &format!("{ROW}px"));
        Rc::new_cyclic(|panel: &Weak<Panel>| Panel {
            viewer,
            list,
            rows: RefCell::default(),
            blocks: RefCell::default(),
            fill: Closure::new({
                let panel = panel.clone();
                move |time: JsValue| {
                    if let Some(panel) = panel.upgrade() {
                        panel.fill(time.dyn_ref());
                    }
                }
            }),
            filling: Cell::new(false),
            groups: RefCell::default(),
            collapsed: RefCell::new(HashSet::new()),
            hovered: Cell::new(None),
            stale: Cell::new(false),
            new_system: Cell::new(false),
            noted: Cell::new(false),
            pace: Cell::default(),
        })
    }

    // ------------------------------------------------------------------ tree

    /// Another project is open, whose groups may reuse the ids of ones collapsed here. The tree
    /// follows with the next frame, as after any change to the scene.
    pub fn forget_project(&self) {
        self.collapsed.borrow_mut().clear();
        self.list.set_scroll_top(0);
        self.new_system.set(false);
    }

    /// Rebuild the tree from the scene (after entities or groups change).
    pub fn rebuild(&self) {
        if !self.noted.take() {
            set_text("list-note", "");
        }
        self.set_hovered(None);
        let (mut rows, mut groups) = (Vec::new(), Vec::new());
        {
            let collapsed = self.collapsed.borrow();
            // The depth of the collapsed group this is in.
            let mut closed: Option<usize> = None;
            for row in describe::outline(&self.viewer.engine()) {
                let (depth, group) = match &row {
                    OutlineRow::Group {
                        id, name, depth, ..
                    } => {
                        groups.push((*id, name.clone(), *depth));
                        (*depth, Some(*id))
                    }
                    OutlineRow::Entity { depth, .. } => (*depth, None),
                };
                if closed.is_some_and(|closed| depth > closed) {
                    continue;
                }
                let open = group.is_none_or(|g| !collapsed.contains(&g));
                closed = (!open).then_some(depth);
                rows.push((drawn(row), open));
            }
        }
        *self.rows.borrow_mut() = rows;
        *self.groups.borrow_mut() = groups;
        self.draw();
        self.sync_group_by();
        self.show_statuses(drawn_in(&self.blocks.borrow()));
        self.show_selection(drawn_in(&self.blocks.borrow()));
        self.render_detail();
    }

    /// The rows in view, or within [`MARGIN`] px of it.
    fn in_view(&self) -> Range<usize> {
        let count = self.rows.borrow().len();
        let height = f64::from(self.list.client_height());
        // The list may have become shorter than it was scrolled.
        let last = (2.0 * PAD + count as f64 * ROW - height).max(0.0);
        let top = f64::from(self.list.scroll_top()).min(last) - PAD;
        let at = |y: f64| (y / ROW).max(0.0) as usize;
        let end = (at(top + height + MARGIN) + 1).min(count);
        at(top - MARGIN).min(end)..end
    }

    /// Draw the rows: all of them, or if there are many, those in view for now. A row already in
    /// the page that is still right stays as it is, with the focus if it has it.
    fn draw(&self) {
        let rows = self.rows.borrow();
        let mut old = HashMap::new();
        {
            let mut blocks = self.blocks.borrow_mut();
            let count = rows.len().div_ceil(BLOCK);
            while blocks.len() < count {
                let el = with(create("div", "block", ""), &[("role", "none")]);
                append(&self.list, &[&el]);
                blocks.push(Block { el, rows: vec![] });
            }
            for gone in blocks.drain(count..) {
                gone.el.remove();
                old.extend(gone.rows.into_iter().map(|r| (key(&r.from.0), r)));
            }
            for (block, now) in blocks.iter_mut().zip(rows.chunks(BLOCK)) {
                let height = format!("{}px", now.len() as f64 * ROW);
                let _ = html(block.el.clone())
                    .style()
                    .set_property("height", &height);
                if !block.rows.iter().map(|r| &r.from).eq(now) {
                    let changed = block.rows.drain(..);
                    old.extend(changed.map(|r| (key(&r.from.0), r)));
                }
            }
        }
        let now = if rows.len() > DRAW_ALL {
            self.in_view()
        } else {
            0..rows.len()
        };
        self.draw_blocks(now, &mut old);
        for gone in old.into_values() {
            gone.el.remove();
        }
    }

    /// Draw the empty blocks that hold any of the rows `at`, from the `old` rows where those are
    /// still right.
    fn draw_blocks(&self, at: Range<usize>, old: &mut HashMap<Row, RowEl>) {
        let rows = self.rows.borrow();
        let mut blocks = self.blocks.borrow_mut();
        let first = at.start / BLOCK;
        let count = at.end.div_ceil(BLOCK) - first;
        let places = blocks.iter_mut().zip(rows.chunks(BLOCK));
        for (block, now) in places.skip(first).take(count) {
            if !block.rows.is_empty() {
                continue;
            }
            for from in now {
                let row = key(&from.0);
                let same = old.get(&row).is_some_and(|r| r.from == *from);
                let same = if same { old.remove(&row) } else { None };
                block.rows.push(same.unwrap_or_else(|| RowEl::new(from)));
            }
            self.show_statuses(&block.rows);
            self.show_selection(&block.rows);
            let mut next = block.el.first_element_child();
            for r in &block.rows {
                r.show_hovered(self.hovered.get());
                if next.as_ref() == Some(&r.el) {
                    next = r.el.next_element_sibling();
                } else {
                    let _ = block.el.insert_before(&r.el, next.as_deref());
                }
            }
        }
        drop(blocks);
        self.fill_later();
    }

    /// Draw the empty blocks when the browser has time, until the page has every row: its own find
    /// (Ctrl+F) and screen readers know only of what is in the page.
    fn fill_later(&self) {
        if self.first_empty().is_none() || self.filling.replace(true) {
            return;
        }
        let fill = self.fill.as_ref().unchecked_ref();
        // Not every browser says when it is idle.
        if window().request_idle_callback(fill).is_err() {
            let _ = window().set_timeout_with_callback(fill);
        }
    }

    /// The browser has time to draw a block, and more while enough of it is left.
    fn fill(&self, time: Option<&IdleDeadline>) {
        while let Some(at) = self.first_empty() {
            self.draw_blocks(at * BLOCK..at * BLOCK + 1, &mut HashMap::new());
            if time.is_none_or(|t| t.time_remaining() < 25.0) {
                break;
            }
        }
        self.filling.set(false);
        self.fill_later();
    }

    fn first_empty(&self) -> Option<usize> {
        self.blocks.borrow().iter().position(|b| b.rows.is_empty())
    }

    /// The list was scrolled or resized: draw what came into view.
    pub fn scrolled(&self) {
        self.draw_blocks(self.in_view(), &mut HashMap::new());
    }

    /// How each element stands at the current date.
    fn show_statuses<'a>(&self, rows: impl IntoIterator<Item = &'a RowEl>) {
        let engine = self.viewer.engine();
        let (scene, t) = (engine.scene(), engine.time());
        for r in rows {
            if let Row::Entity(id) = key(&r.from.0)
                && let Some(e) = scene.get(id)
            {
                r.show_status(Status::of(e, t));
            }
        }
    }

    fn show_selection<'a>(&self, rows: impl IntoIterator<Item = &'a RowEl>) {
        let mut selected = self.viewer.selected();
        selected.sort_unstable();
        let group = self.group().filter(|_| selected.is_empty());
        for r in rows {
            r.show_selected(match key(&r.from.0) {
                Row::Entity(id) => selected.binary_search(&id).is_ok(),
                Row::Group(g) => group == Some(g),
            });
        }
    }

    /// The date changed, as in every frame of playback: only what depends on it follows.
    pub fn time_changed(&self) {
        self.show_statuses(drawn_in(&self.blocks.borrow()));
        // Nothing about a group, or in the summary of several elements, depends on the date.
        if self.viewer.selection().is_some() {
            self.render_detail();
        }
    }

    fn toggle(&self, g: GroupId) {
        {
            let mut c = self.collapsed.borrow_mut();
            if !c.remove(&g) {
                c.insert(g);
            }
        }
        self.rebuild();
    }

    /// Keep the selected row visible: expand its groups and scroll to it.
    pub fn reveal_selection(&self) {
        let Some(id) = self.viewer.selection() else {
            return;
        };
        let mut opened = false;
        {
            let engine = self.viewer.engine();
            let scene = engine.scene();
            let mut collapsed = self.collapsed.borrow_mut();
            let group = scene.get(id).and_then(|e| e.group);
            for g in group.map_or(vec![], |g| scene.group_path(g)) {
                opened |= collapsed.remove(&g.id);
            }
        }
        if opened {
            self.rebuild();
        }
        let row = |r: &Listed| key(&r.0) == Row::Entity(id);
        let Some(at) = self.rows.borrow().iter().position(row) else {
            return;
        };
        let top = PAD + at as f64 * ROW;
        let from = f64::from(self.list.scroll_top());
        let height = f64::from(self.list.client_height());
        if top < from {
            self.list.set_scroll_top(top as i32);
        } else if top + ROW > from + height {
            self.list.set_scroll_top((top + ROW - height).ceil() as i32);
        }
        self.scrolled();
    }

    /// Mark the row of the entity under the pointer.
    pub fn set_hovered(&self, id: Option<EntityId>) {
        if self.hovered.replace(id) == id {
            return;
        }
        for r in drawn_in(&self.blocks.borrow()) {
            r.show_hovered(id);
        }
    }

    /// Tool buttons: pressed for the active tool, disabled where the selection can't use one.
    pub fn update_tools(&self) {
        let tool = self.viewer.tool();
        let s = self.viewer.session();
        let building = s.is_inserting() || s.is_drawing() || s.brush_state().is_some();
        for t in Tool::ALL {
            let b: HtmlButtonElement = el(tool_button(t));
            let usable = self.viewer.session().can_use(t);
            b.set_disabled(!usable);
            set_pressed(&b, t == tool && !building);
        }
        let snapping: HtmlButtonElement = el("snapping");
        set_pressed(&snapping, self.viewer.session().snapping());
        let insert: HtmlButtonElement = el("insert");
        set_pressed(&insert, self.viewer.session().is_inserting());
        // While placing, the button names what's being placed.
        let label = self
            .viewer
            .session()
            .inserting_asset()
            .map_or("Insert", |a| a.name);
        if let Ok(Some(span)) = insert.query_selector("span") {
            span.set_text_content(Some(label));
        }
    }

    /// Undo/redo buttons, labeled with what they'd do.
    pub fn update_history(&self) {
        let s = self.viewer.session();
        for (id, label, verb) in [
            ("undo", s.undo_label(), "Undo"),
            ("redo", s.redo_label(), "Redo"),
        ] {
            let b: HtmlButtonElement = el(id);
            b.set_disabled(label.is_none());
            b.set_title(&label.map_or(verb.to_string(), |l| format!("{verb} {l}")));
        }
    }

    /// The selected group (the session draws its hull; the editor shows it).
    fn group(&self) -> Option<GroupId> {
        self.viewer.session().selected_group()
    }

    /// Select a group (refreshes through the change listener).
    fn select_group(&self, g: Option<GroupId>) {
        self.viewer.update(|s| s.select_group(g));
    }

    /// The selection changed (element or group): the tree and editor follow it.
    pub fn selection_changed(&self) {
        self.new_system.set(false);
        self.pace.take();
        self.show_selection(drawn_in(&self.blocks.borrow()));
        self.render_detail();
        self.reveal_selection();
    }

    // ------------------------------------------------------------------ editor

    fn error(&self, r: Result<(), EngineError>) {
        set_text(
            "detail-error",
            &r.err().map_or(String::new(), |e| e.to_string()),
        );
    }

    pub fn render_detail(&self) {
        let detail: HtmlElement = el("entity-detail");
        let active = document().active_element();
        if active
            .as_ref()
            .is_some_and(|a| detail.contains(Some(a.as_ref())) && a.tag_name() == "INPUT")
        {
            self.stale.set(true);
            return;
        }
        self.stale.set(false);
        let body: Element = el("detail-body");
        body.set_inner_html("");
        let zoom: HtmlElement = el("detail-zoom");
        let selected = self.viewer.selected();
        if let Some(id) = self.viewer.selection() {
            self.entity_editor(id, &body);
            zoom.set_hidden(false);
            detail.set_hidden(false);
        } else if selected.len() > 1 {
            self.many_summary(&selected, &body);
            zoom.set_hidden(false);
            detail.set_hidden(false);
        } else if let Some(g) = self.group() {
            self.group_editor(g, &body);
            zoom.set_hidden(true);
            detail.set_hidden(false);
        } else {
            detail.set_hidden(true);
        }
    }

    /// The group picker: every group, indented by depth, optionally excluding a subtree.
    fn group_select(
        &self,
        field_name: &str,
        current: Option<GroupId>,
        exclude: Option<GroupId>,
    ) -> Element {
        let select = with(create("select", "", ""), &[("data-field", field_name)]);
        let _ = select.append_child(&option("", "— None —", current.is_none()));
        let engine = self.viewer.engine();
        for (id, name, depth) in self.groups.borrow().iter() {
            if exclude.is_some_and(|x| engine.scene().is_within(*id, x)) {
                continue;
            }
            let text = format!("{}{name}", "  ".repeat(*depth));
            let _ = select.append_child(&option(&id.0.to_string(), &text, current == Some(*id)));
        }
        select
    }

    fn entity_editor(&self, id: EntityId, body: &Element) {
        let engine = self.viewer.engine();
        let scene = engine.scene();
        let Some(e) = scene.get(id) else {
            return;
        };
        set_text("detail-name", &e.name);
        let input = |field: &str, kind: &str, value: &str| {
            with(
                create("input", "", ""),
                &[("data-field", field), ("type", kind), ("value", value)],
            )
        };
        append(
            body,
            &[
                &field("Name", &[&input("name", "text", &e.name)]),
                &field("Group", &[&self.group_select("group", e.group, None)]),
                &field(
                    "Installed",
                    &[&input("start", "date", &date_value(e.lifespan.start))],
                ),
                &field(
                    "Removed",
                    &[&input("end", "date", &date_value(e.lifespan.end))],
                ),
            ],
        );
        // Size (m): width, depth, height along the element's own axes.
        let size = e.size();
        let sizes: Vec<Element> = ["Width", "Depth", "Height"]
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let input = with(
                    create("input", "", ""),
                    &[
                        ("data-field", "size"),
                        ("data-axis", &i.to_string()),
                        ("type", "number"),
                        ("step", "0.05"),
                        ("min", "0.01"),
                        ("value", &format!("{:.3}", size[i])),
                        ("aria-label", &format!("{name} (m)")),
                        ("title", &format!("{name} (m)")),
                    ],
                );
                // A mesh keeps its shape.
                if !e.is_resizable() {
                    let _ = input.set_attribute("disabled", "");
                    let title = format!("{name} (m) · a mesh can't be resized");
                    let _ = input.set_attribute("title", &title);
                }
                input
            })
            .collect();
        let row = field(
            "Size",
            &[
                &sizes[0],
                &sizes[1],
                &sizes[2],
                &create("span", "unit muted", "m"),
            ],
        );
        if let Ok(Some(c)) = row.query_selector(".controls") {
            let _ = c.class_list().add_1("size");
        }
        let _ = body.append_child(&row);

        // Install logic: the entities this one installs after.
        let preds = create("div", "preds", "");
        for p in &e.predecessors {
            let Some(from) = scene.get(p.id) else {
                continue;
            };
            let chip = create("span", "pred", "");
            let lag = if p.lag % 86_400 == 0 {
                format!("+{}d", p.lag / 86_400)
            } else {
                format!("+{}h", p.lag / 3600)
            };
            append(
                &chip,
                &[
                    &create("span", "", &from.name),
                    &create("span", "muted", &lag),
                    &with(
                        create("button", "icon", "×"),
                        &[
                            ("type", "button"),
                            ("data-action", "unlink"),
                            ("data-from", &p.id.0.to_string()),
                            ("aria-label", &format!("Remove link from {}", from.name)),
                        ],
                    ),
                ],
            );
            let _ = preds.append_child(&chip);
        }
        let add = with(create("select", "", ""), &[("data-field", "add-pred")]);
        let _ = add.append_child(&option("", "+ Installs after…", true));
        let _ = preds.append_child(&add);
        let _ = body.append_child(&field("After", &[&preds]));

        // Properties: the type and the building system first (always shown), then the
        // conventional ones.
        let _ = body.append_child(&create("h4", "", "Properties"));
        let kind = Kind::of(e);
        let select = with(create("select", "", ""), &[("data-field", "kind")]);
        for k in std::iter::once(Kind::Generic)
            .chain(Kind::ALL.into_iter().filter(|k| *k != Kind::Generic))
        {
            let text = if k == Kind::Generic {
                "— None —"
            } else {
                k.label()
            };
            let _ = select.append_child(&option(&k.id(), text, k == kind));
        }
        let _ = body.append_child(&field("Type", &[&kind_icon(kind), &select]));
        let current = e.text(props::SYSTEM);
        let system = with(create("select", "", ""), &[("data-field", "system")]);
        let _ = system.append_child(&option("", "— None —", current.is_none()));
        let mut known: Vec<&str> = scene.systems().iter().map(|s| s.name.as_str()).collect();
        if let Some(c) = current.filter(|c| !known.contains(c)) {
            known.push(c);
        }
        for name in known {
            let _ = system.append_child(&option(name, name, Some(name) == current));
        }
        let _ = system.append_child(&option(NEW_SYSTEM, "+ New system…", false));
        let _ = body.append_child(&field("System", &[&system]));
        if self.new_system.get() {
            let name = with(
                create("input", "", ""),
                &[
                    ("data-field", "new-system-name"),
                    ("type", "text"),
                    ("placeholder", "System name"),
                    ("aria-label", "New system name"),
                ],
            );
            let color = with(
                create("input", "swatch", ""),
                &[
                    ("data-field", "new-system-color"),
                    ("type", "color"),
                    ("value", &hex(self.viewer.session().suggest_system_color())),
                    ("aria-label", "New system color"),
                ],
            );
            let add = with(
                create("button", "chip", "Add"),
                &[("type", "button"), ("data-action", "add-system")],
            );
            let cancel = with(
                create("button", "icon", "×"),
                &[
                    ("type", "button"),
                    ("data-action", "cancel-system"),
                    ("aria-label", "Cancel"),
                ],
            );
            let row = field("New", &[&name, &color, &add, &cancel]);
            let _ = row.class_list().add_1("new-system");
            let _ = body.append_child(&row);
        }
        let mut keys: Vec<&String> = e.properties.keys().collect();
        keys.sort_by_key(|k| {
            (
                CONVENTIONAL.iter().position(|c| c == k).unwrap_or(99),
                (*k).clone(),
            )
        });
        // A type the menu doesn't know stays editable as text.
        let typed = kind != Kind::Generic;
        for key in keys
            .into_iter()
            .filter(|k| *k != props::SYSTEM && *k != props::NOTE)
            .filter(|k| !(typed && *k == props::TYPE))
        {
            let value = &e.properties[key];
            let remove = with(
                create("button", "icon", "×"),
                &[
                    ("type", "button"),
                    ("data-action", "remove-prop"),
                    ("data-key", key),
                    ("aria-label", &format!("Remove {key}")),
                ],
            );
            let prop = |kind: &str, input_type: &str, v: &str| {
                with(
                    create("input", "", ""),
                    &[
                        ("data-field", "prop"),
                        ("data-key", key),
                        ("data-kind", kind),
                        ("type", input_type),
                        ("value", v),
                        ("step", "any"),
                    ],
                )
            };
            let controls: Vec<Element> = match value {
                PropertyValue::Text { value } => vec![prop("text", "text", value)],
                PropertyValue::Number { value, unit } => vec![
                    prop("number", "number", &value.to_string()),
                    with(
                        create("input", "unit", ""),
                        &[
                            ("data-field", "prop-unit"),
                            ("data-key", key),
                            ("type", "text"),
                            ("value", unit.as_deref().unwrap_or("")),
                            ("aria-label", "Unit"),
                        ],
                    ),
                ],
                PropertyValue::Money { amount, currency } => vec![
                    with(
                        prop("money", "number", &amount.to_string()),
                        &[("data-currency", currency)],
                    ),
                    create("span", "unit muted", currency),
                ],
            };
            let mut refs: Vec<&Element> = controls.iter().collect();
            refs.push(&remove);
            let _ = body.append_child(&field(&describe::label(key), &refs));
        }
        let note = with(
            create("input", "", ""),
            &[
                ("data-field", "note"),
                ("type", "text"),
                ("maxlength", "500"),
                ("value", e.text(props::NOTE).unwrap_or_default()),
                ("placeholder", "Numbered on the phase drawings"),
            ],
        );
        let _ = body.append_child(&field("Note", &[&note]));
        let new_key = with(
            create("input", "", ""),
            &[
                ("data-field", "new-key"),
                ("type", "text"),
                ("placeholder", "New property"),
            ],
        );
        let new_value = with(
            create("input", "", ""),
            &[
                ("data-field", "new-value"),
                ("type", "text"),
                ("placeholder", "Value"),
            ],
        );
        let _ = body.append_child(&field("Add", &[&new_key, &new_value]));

        // Read-only facts.
        if let Some(d) = describe::details(&engine, id) {
            let dl = create("dl", "", "");
            for (k, v) in d.rows {
                if ["Status", "Install order", "Position", "Rotation"].contains(&k.as_str()) {
                    append(&dl, &[&create("dt", "", &k), &create("dd", "", &v)]);
                }
            }
            let _ = body.append_child(&dl);
        }
    }

    /// List what the selected element could install after, as the menu for it is about to open. In
    /// a building that is thousands of elements, too many to list with every selection.
    fn list_predecessors(&self, menu: &Element) {
        let engine = self.viewer.engine();
        let scene = engine.scene();
        let Some(e) = self.viewer.selection().and_then(|id| scene.get(id)) else {
            return;
        };
        if menu.child_element_count() > 1 {
            return;
        }
        // A link from something that installs after this one would close a cycle.
        let later = dependents(scene.entities(), scene.groups(), e.id);
        for other in scene.installation_order() {
            if other.id == e.id || e.predecessor(other.id).is_some() || later.contains(&other.id) {
                continue;
            }
            let group = other
                .group
                .and_then(|g| scene.group_label(g))
                .map_or(String::new(), |g| format!("{g} › "));
            let _ = menu.append_child(&option(
                &other.id.0.to_string(),
                &format!("{group}{}", other.name),
                false,
            ));
        }
    }

    fn group_editor(&self, g: GroupId, body: &Element) {
        let engine = self.viewer.engine();
        let scene = engine.scene();
        let Some(group) = scene.group(g) else {
            return;
        };
        set_text("detail-name", &group.name);
        let name = with(
            create("input", "", ""),
            &[
                ("data-field", "group-name"),
                ("type", "text"),
                ("value", &group.name),
            ],
        );
        let count = scene.members(g).count();

        // Install logic: the groups this one installs after.
        let preds = create("div", "preds", "");
        for p in &group.predecessors {
            let Some(from) = scene.group(p.id) else {
                continue;
            };
            let chip = create("span", "pred", "");
            append(
                &chip,
                &[
                    &create("span", "", &from.name),
                    &with(
                        create("input", "lag", ""),
                        &[
                            ("type", "number"),
                            ("min", "0"),
                            ("step", "any"),
                            ("value", &(p.lag as f64 / DAY as f64).to_string()),
                            ("data-field", "group-lag"),
                            ("data-from", &p.id.0.to_string()),
                            ("aria-label", &format!("Days after {}", from.name)),
                        ],
                    ),
                    &create("span", "muted", "d"),
                    &with(
                        create("button", "icon", "×"),
                        &[
                            ("type", "button"),
                            ("data-action", "unlink-group"),
                            ("data-from", &p.id.0.to_string()),
                            ("aria-label", &format!("Remove link from {}", from.name)),
                        ],
                    ),
                ],
            );
            let _ = preds.append_child(&chip);
        }
        let add = with(
            create("select", "", ""),
            &[("data-field", "add-group-pred")],
        );
        let _ = add.append_child(&option("", "+ Installs after…", true));
        let later = groups_after(scene.entities(), scene.groups(), g);
        for other in scene.groups() {
            let linked = group.predecessors.iter().any(|p| p.id == other.id);
            if !linked && !later.contains(&other.id) {
                let label = scene.group_label(other.id).unwrap_or_default();
                let _ = add.append_child(&option(&other.id.0.to_string(), &label, false));
            }
        }
        let _ = preds.append_child(&add);
        let note = with(
            create("textarea", "", &group.note),
            &[
                ("data-field", "group-note"),
                ("rows", "2"),
                ("maxlength", "2000"),
                ("placeholder", "On its sheet in the phase drawings"),
            ],
        );

        append(
            body,
            &[
                &field("Name", &[&name]),
                &field(
                    "Inside",
                    &[&self.group_select("group-parent", group.parent, Some(g))],
                ),
                &field(
                    "Contains",
                    &[&create(
                        "span",
                        "",
                        &format!("{count} element{}", if count == 1 { "" } else { "s" }),
                    )],
                ),
                &field("After", &[&preds]),
                &field("Note", &[&note]),
            ],
        );
        if let Some((lag, plan)) = self.plan(g) {
            let days = with(
                create("input", "lag", ""),
                &[
                    ("type", "number"),
                    ("min", "0"),
                    ("step", "any"),
                    ("value", &(lag as f64 / DAY as f64).to_string()),
                    ("data-field", "sequence-days"),
                    ("aria-label", "Days between"),
                ],
            );
            let order = with(
                create("select", "", ""),
                &[("data-field", "sequence-order"), ("aria-label", "Order")],
            );
            let chosen = self.pace.get().1;
            for (value, text) in [("height", "Lowest first"), ("listed", "As listed")] {
                let on = (value == "listed") == (chosen == SequenceOrder::Listed);
                let _ = order.append_child(&option(value, text, on));
            }
            let button = with(
                create("button", "primary", "Sequence"),
                &[
                    ("type", "button"),
                    ("data-action", "sequence"),
                    (
                        "title",
                        "Install the groups in this one after another, and link them",
                    ),
                ],
            );
            append(
                body,
                &[
                    &create("h4", "", "Sequence what is in it"),
                    &field("Days between", &[&days, &order]),
                    &with(
                        create("p", "muted", &plan),
                        &[("id", "sequence-plan"), ("role", "status")],
                    ),
                    &button,
                ],
            );
        }
        append(
            body,
            &[&with(
                create("button", "danger", "Delete group"),
                &[
                    ("type", "button"),
                    ("data-action", "delete-group"),
                    (
                        "title",
                        "Delete the group; what it contains moves up a level",
                    ),
                ],
            )],
        );
    }

    /// The seconds between the groups in `g` and what sequencing them would do, in words. `None`
    /// if it hasn't two groups to sequence.
    fn plan(&self, g: GroupId) -> Option<(i64, String)> {
        let engine = self.viewer.engine();
        let scene = engine.scene();
        let (lag, order) = self.pace.get();
        let found = sequenced(scene, Some(g), DEFAULT_LAG, order);
        // As they are linked now, unless another was typed.
        let current = found.as_ref().ok().and_then(|plan| {
            let (first, second) = (plan.groups.first()?, plan.groups.get(1)?);
            let links = &scene.group(*second)?.predecessors;
            links.iter().find(|p| p.id == *first).map(|p| p.lag)
        });
        let lag = lag.or(current).unwrap_or(DEFAULT_LAG);
        let found = if lag == DEFAULT_LAG {
            found
        } else {
            sequenced(scene, Some(g), lag, order)
        };
        match found {
            Ok(plan) => {
                let dates = plan.dates.map_or(String::new(), |(a, b)| {
                    format!(", {} to {}", short_date(a), short_date(b))
                });
                let name = |id: &GroupId| scene.group(*id).map_or("", |g| g.name.as_str());
                let ends = plan.groups.first().zip(plan.groups.last());
                let (first, last) = ends.map(|(a, b)| (name(a), name(b)))?;
                let n = plan.groups.len();
                Some((lag, format!("{n} groups, {first} to {last}{dates}")))
            }
            // Without two groups there is nothing to offer; a loop is worth saying.
            Err(e) => {
                let groups = scene
                    .groups()
                    .iter()
                    .filter(|x| x.parent == Some(g))
                    .count();
                (groups > 1).then(|| (lag, e.to_string()))
            }
        }
    }

    /// The Group by menu: what at least one element has.
    fn sync_group_by(&self) {
        let menu: Element = el("group-by");
        menu.set_inner_html("");
        let _ = menu.append_child(&option("", "Group by…", true));
        let engine = self.viewer.engine();
        for key in [props::TYPE, props::SYSTEM, props::STOREY] {
            if engine
                .scene()
                .entities()
                .iter()
                .any(|e| e.text(key).is_some())
            {
                let _ = menu.append_child(&option(key, &describe::label(key), false));
            }
        }
    }

    /// Say something above the list, until the model changes again.
    fn note(&self, text: &str) {
        self.noted.set(true);
        set_text("list-note", text);
    }

    /// Move something into another group, and say how many dates its links moved.
    fn regroup(
        &self,
        edit: impl FnOnce(&mut Session) -> Result<(), EngineError>,
    ) -> Result<(), EngineError> {
        let starts = || {
            let engine = self.viewer.engine();
            let entities = engine.scene().entities().iter();
            let starts = entities.map(|e| (e.id, e.lifespan.start));
            starts.collect::<HashMap<_, _>>()
        };
        let before = starts();
        self.viewer.update(edit)?;
        let after = starts();
        match after.iter().filter(|(id, s)| before[*id] != **s).count() {
            0 => {}
            1 => self.note("1 date moved"),
            n => self.note(&format!("{n} dates moved")),
        }
        Ok(())
    }

    fn group_by(&self, property: &str) {
        let links = || {
            let engine = self.viewer.engine();
            let groups = engine.scene().groups().iter();
            groups.map(|g| g.predecessors.len()).sum::<usize>()
        };
        let before = links();
        let result = self.viewer.perform(&Action::GroupBy {
            property: property.into(),
        });
        let note = match (result, before - links().min(before)) {
            (Err(e), _) => e.to_string(),
            (Ok(()), 0) => String::new(),
            (Ok(()), 1) => "1 group link removed, dates kept".into(),
            (Ok(()), n) => format!("{n} group links removed, dates kept"),
        };
        self.note(&note);
        self.sync_group_by();
    }

    /// Several elements selected: how many, what they cost, and Delete (Move, Hide and Zoom to
    /// also act on all of them).
    fn many_summary(&self, ids: &[EntityId], body: &Element) {
        set_text("detail-name", &format!("{} elements", ids.len()));
        let engine = self.viewer.engine();
        let mut total: Option<(f64, String)> = None;
        for e in ids.iter().filter_map(|id| engine.scene().get(*id)) {
            if let Some((amount, currency)) = describe::cost(e) {
                match &mut total {
                    Some((sum, c)) if c == currency => *sum += amount,
                    Some(_) => {}
                    None => total = Some((amount, currency.to_string())),
                }
            }
        }
        let mut rows = vec![field(
            "Selected",
            &[&create("span", "", &format!("{} elements", ids.len()))],
        )];
        if let Some((sum, currency)) = total {
            rows.push(field(
                "Cost",
                &[&create("span", "", &describe::money(sum, &currency))],
            ));
        }
        rows.push(with(
            create(
                "button",
                "danger",
                &format!("Delete {} elements", ids.len()),
            ),
            &[("type", "button"), ("data-action", "delete-selection")],
        ));
        append(body, &rows.iter().collect::<Vec<_>>());
    }

    /// An editor field changed.
    fn on_change(&self, target: &Element) {
        let Some(field) = target.get_attribute("data-field") else {
            return;
        };
        let value = value_of(target);
        let key = target.get_attribute("data-key").unwrap_or_default();
        let v = &self.viewer;
        let patch = |p: EntityPatch| move |id: EntityId| v.update(|s| s.update_entity(id, p));
        let entity = v.selection();
        let result = match (field.as_str(), entity, self.group()) {
            ("name", Some(id), _) if !value.trim().is_empty() => patch(EntityPatch {
                name: Some(value.trim().to_string()),
                ..EntityPatch::default()
            })(id),
            ("group", Some(id), _) => {
                let g = value.parse().ok().map(GroupId);
                self.regroup(|s| s.move_to_group(&[id], g))
            }
            ("start", Some(id), _) => match describe::parse_date(&value) {
                Some(t) => v.update(|s| s.set_install_date(id, t)),
                None => self.set_lifespan(id, |l| Lifespan { start: None, ..l }),
            },
            ("end", Some(id), _) => {
                let end = describe::parse_date(&value);
                self.set_lifespan(id, |l| Lifespan { end, ..l })
            }
            ("size", Some(id), _) => {
                let mut size = id_size(v, id);
                for input in document()
                    .query_selector_all("#entity-detail [data-field=size]")
                    .ok()
                    .into_iter()
                    .flat_map(|l| (0..l.length()).filter_map(move |i| l.item(i)))
                {
                    let Some(input) = input.dyn_ref::<Element>() else {
                        continue;
                    };
                    let axis = data_u32(input, "axis").unwrap_or(0) as usize;
                    if let Ok(x) = value_of(input).trim().parse::<f64>() {
                        size[axis.min(2)] = x;
                    }
                }
                v.update(|s| s.set_size(id, size))
                    .map_err(|_| EngineError::InvalidEdit {
                        reason: "sizes must be more than 0 m".into(),
                    })
            }
            ("system", Some(_), _) if value == NEW_SYSTEM => {
                self.new_system.set(true);
                self.render_detail();
                if let Ok(Some(input)) =
                    document().query_selector("#entity-detail [data-field=new-system-name]")
                    && let Ok(input) = input.dyn_into::<HtmlInputElement>()
                {
                    let _ = input.focus();
                }
                return;
            }
            ("kind", Some(id), _) => {
                let kind = Kind::ALL
                    .into_iter()
                    .find(|k| k.id() == value)
                    .unwrap_or(Kind::Generic);
                v.update(|s| s.set_kind(id, kind))
            }
            ("system", Some(id), _) => {
                let name = value.trim();
                v.update(|s| s.set_system(id, (!name.is_empty()).then_some(name)))
            }
            ("new-system-name" | "new-system-color", _, _) => return,
            ("add-pred", Some(id), _) => match value.parse() {
                Ok(from) => v.update(|s| s.link(EntityId(from), id)),
                Err(_) => Ok(()),
            },
            ("note", Some(id), _) => {
                let note = value.trim();
                let note = (!note.is_empty()).then(|| PropertyValue::text(note));
                patch(EntityPatch {
                    properties: [(props::NOTE.into(), note)].into(),
                    ..EntityPatch::default()
                })(id)
            }
            ("prop" | "prop-unit", Some(id), _) => match self.property_value(&key) {
                Some(p) => patch(EntityPatch {
                    properties: [(key, Some(p))].into(),
                    ..EntityPatch::default()
                })(id),
                None => Err(EngineError::InvalidEdit {
                    reason: "enter a number".into(),
                }),
            },
            ("new-value", Some(id), _) => {
                let key_el = document().query_selector("#entity-detail [data-field=new-key]");
                let new_key = key_el
                    .ok()
                    .flatten()
                    .map(|k| value_of(&k).trim().to_lowercase())
                    .unwrap_or_default();
                if new_key.is_empty() || value.trim().is_empty() {
                    Ok(())
                } else {
                    patch(EntityPatch {
                        properties: [(new_key, Some(PropertyValue::text(value.trim())))].into(),
                        ..EntityPatch::default()
                    })(id)
                }
            }
            ("add-group-pred", None, Some(g)) => match value.parse() {
                Ok(from) => v.update(|s| s.link_groups(GroupId(from), g, DEFAULT_LAG)),
                Err(_) => Ok(()),
            },
            ("group-lag", None, Some(g)) => match (data_u32(target, "from"), days(&value)) {
                (Some(from), Some(lag)) => v.update(|s| s.link_groups(GroupId(from), g, lag)),
                _ => Err(EngineError::InvalidEdit {
                    reason: "enter a number of days".into(),
                }),
            },
            ("sequence-days", None, Some(g)) => {
                self.pace.set((days(&value), self.pace.get().1));
                // In place: this comes from pressing the button too, which has to stay.
                if let Some((_, plan)) = self.plan(g) {
                    set_text("sequence-plan", &plan);
                }
                Ok(())
            }
            ("sequence-order", None, Some(_)) => {
                let order = if value == "listed" {
                    SequenceOrder::Listed
                } else {
                    SequenceOrder::Height
                };
                self.pace.set((self.pace.get().0, order));
                Ok(())
            }
            ("group-name", None, Some(g)) if !value.trim().is_empty() => {
                v.update(|s| s.rename_group(g, value.trim()))
            }
            ("group-note", None, Some(g)) => v.update(|s| s.set_group_note(g, &value)),
            ("group-parent", None, Some(g)) => {
                let parent = value.parse().ok().map(GroupId);
                self.regroup(|s| s.move_group(g, parent))
            }
            _ => Ok(()),
        };
        let failed = result.is_err();
        self.error(result);
        // Pickers and dates commit at once: show the outcome (dates may have been pushed by
        // install logic). Text fields re-render when focus leaves the editor.
        if failed
            || target.tag_name() == "SELECT"
            || target.get_attribute("type").as_deref() == Some("date")
        {
            let msg = el::<HtmlElement>("detail-error").text_content();
            self.stale.set(false);
            if let Some(a) = document()
                .active_element()
                .and_then(|a| a.dyn_into::<HtmlElement>().ok())
            {
                let _ = a.blur();
            }
            self.render_detail();
            set_text("detail-error", &msg.unwrap_or_default());
        }
    }

    fn set_lifespan(
        &self,
        id: EntityId,
        f: impl FnOnce(Lifespan) -> Lifespan,
    ) -> Result<(), EngineError> {
        let Some(old) = self.viewer.engine().scene().get(id).map(|e| e.lifespan) else {
            return Ok(());
        };
        let lifespan = f(old);
        self.viewer.update(|s| {
            s.update_entity(
                id,
                EntityPatch {
                    lifespan: Some(lifespan),
                    ..EntityPatch::default()
                },
            )
        })
    }

    /// The property value the editor currently shows for `key`.
    fn property_value(&self, key: &str) -> Option<PropertyValue> {
        let q = |field: &str| {
            document()
                .query_selector(&format!(
                    "#entity-detail [data-field={field}][data-key=\"{key}\"]"
                ))
                .ok()
                .flatten()
        };
        let input = q("prop")?;
        let value = value_of(&input);
        match input.get_attribute("data-kind").as_deref() {
            Some("number") => {
                let n: f64 = value.trim().parse().ok()?;
                let unit = q("prop-unit").map(|u| value_of(&u)).unwrap_or_default();
                Some(PropertyValue::Number {
                    value: n,
                    unit: (!unit.trim().is_empty()).then(|| unit.trim().to_string()),
                })
            }
            Some("money") => {
                let n: f64 = value.trim().parse().ok()?;
                let currency = input.get_attribute("data-currency").unwrap_or("USD".into());
                Some(PropertyValue::money(n, currency))
            }
            _ => Some(PropertyValue::text(value.trim())),
        }
    }

    fn on_action(&self, target: &Element) {
        let Some(action) = target.get_attribute("data-action") else {
            return;
        };
        let v = &self.viewer;
        let result = match (action.as_str(), v.selection(), self.group()) {
            ("unlink", Some(id), _) => match data_u32(target, "from") {
                Some(from) => v.update(|s| s.unlink(EntityId(from), id)),
                None => Ok(()),
            },
            ("remove-prop", Some(id), _) => {
                let key = target.get_attribute("data-key").unwrap_or_default();
                v.update(|s| {
                    s.update_entity(
                        id,
                        EntityPatch {
                            properties: [(key, None)].into(),
                            ..EntityPatch::default()
                        },
                    )
                })
            }
            ("delete-group", None, Some(g)) => v.update(|s| s.delete_group(g)),
            ("unlink-group", None, Some(g)) => match data_u32(target, "from") {
                Some(from) => v.update(|s| s.unlink_groups(GroupId(from), g)),
                None => Ok(()),
            },
            ("sequence", None, Some(g)) => self.plan(g).map_or(Ok(()), |(lag, _)| {
                v.perform(&Action::Sequence {
                    group: Some(g),
                    lag,
                    order: self.pace.get().1,
                })
            }),
            ("delete-selection", _, _) => v.perform(&Action::DeleteSelection),
            ("add-system", Some(_), _) => return self.add_system(),
            ("cancel-system", _, _) => {
                self.new_system.set(false);
                Ok(())
            }
            _ => Ok(()),
        };
        self.error(result);
        self.render_detail();
    }

    /// Add the system typed into the "new system" form and put the element in it.
    fn add_system(&self) {
        let Some(id) = self.viewer.selection() else {
            return;
        };
        let get = |field: &str| {
            document()
                .query_selector(&format!("#entity-detail [data-field={field}]"))
                .ok()
                .flatten()
                .map(|e| value_of(&e))
                .unwrap_or_default()
        };
        let (name, color) = (get("new-system-name"), get("new-system-color"));
        if name.trim().is_empty() {
            self.error(Err(EngineError::InvalidEdit {
                reason: "name the system".into(),
            }));
            return;
        }
        let color =
            parse_hex(&color).unwrap_or_else(|| self.viewer.session().suggest_system_color());
        let result = self
            .viewer
            .update(|s| s.add_system_for(id, &name, color))
            .map(drop);
        if result.is_ok() {
            self.new_system.set(false);
        }
        self.error(result);
        if let Some(a) = document().active_element()
            && let Ok(a) = a.dyn_into::<HtmlElement>()
        {
            let _ = a.blur();
        }
        self.render_detail();
    }

    /// Create a group inside the selected group (or the selected element's group), select it,
    /// and put the cursor in its name (⌘/Ctrl+G). Opens the panel's slot if it is collapsed.
    pub fn new_group(&self) {
        crate::dock::reveal(crate::dock::Kind::Entities);
        let parent = self.group().or_else(|| {
            self.viewer
                .selection()
                .and_then(|id| self.viewer.engine().scene().get(id).and_then(|e| e.group))
        });
        match self.viewer.update(|s| s.create_group("New group", parent)) {
            Ok(g) => {
                self.select_group(Some(g));
                if let Ok(Some(input)) =
                    document().query_selector("#entity-detail [data-field=group-name]")
                    && let Ok(input) = input.dyn_into::<HtmlInputElement>()
                {
                    let _ = input.focus();
                    input.select();
                }
            }
            Err(e) => self.error(Err(e)),
        }
    }

    // ------------------------------------------------------------------ events

    pub fn install(self: &Rc<Self>) -> Vec<Listener> {
        let mut out = Vec::new();
        let list: &web_sys::EventTarget = self.list.as_ref();
        {
            // Click: caret toggles, group selects the group, element selects (or deselects).
            let p = self.clone();
            out.push(Listener::new(list, "click", None, move |e| {
                // The eye: show or hide (a group hides or shows everything in it).
                if target_closest(&e, ".eye").is_some() {
                    let result = if let Some(group) = target_closest(&e, "li.group") {
                        match data_u32(&group, "group") {
                            Some(g) => p.viewer.update(|s| s.toggle_group_hidden(GroupId(g))),
                            None => Ok(()),
                        }
                    } else {
                        match target_closest(&e, "li[data-id]").and_then(|r| data_u32(&r, "id")) {
                            Some(id) => p.viewer.update(|s| s.toggle_hidden(EntityId(id))),
                            None => Ok(()),
                        }
                    };
                    p.error(result);
                    return;
                }
                if let Some(group) = target_closest(&e, "li.group") {
                    let Some(g) = data_u32(&group, "group").map(GroupId) else {
                        return;
                    };
                    if target_closest(&e, ".caret").is_some() {
                        p.toggle(g);
                    } else {
                        let again = p.group() == Some(g);
                        p.select_group((!again).then_some(g));
                    }
                } else if let Some(row) = target_closest(&e, "li[data-id]")
                    && let Some(id) = data_u32(&row, "id").map(EntityId)
                {
                    // Shift (or ⌘/Ctrl) toggles the row in or out of the selection.
                    let toggle = e
                        .dyn_ref::<web_sys::MouseEvent>()
                        .is_some_and(|m| m.shift_key() || m.meta_key() || m.ctrl_key());
                    if toggle {
                        let r = p.viewer.perform(&Action::Select {
                            ids: vec![id],
                            mode: SelectMode::Toggle,
                        });
                        p.error(r);
                    } else {
                        p.viewer
                            .select((p.viewer.selection() != Some(id)).then_some(id));
                    }
                }
            }));
        }
        {
            out.push(Listener::typed(
                list,
                "dragstart",
                None,
                move |e: DragEvent| {
                    let payload = if let Some(g) = target_closest(&e, "li.group") {
                        data_u32(&g, "group").map(|g| format!("group:{g}"))
                    } else {
                        target_closest(&e, "li[data-id]")
                            .and_then(|r| data_u32(&r, "id"))
                            .map(|id| format!("entity:{id}"))
                    };
                    if let (Some(payload), Some(dt)) = (payload, e.data_transfer()) {
                        let _ = dt.set_data("text/plain", &payload);
                        dt.set_effect_allowed("move");
                    }
                },
            ));
        }
        let clear_drop = |list: &Element| {
            if let Ok(nodes) = list.query_selector_all(".drop-target") {
                for i in 0..nodes.length() {
                    if let Some(n) = nodes.item(i).and_then(|n| n.dyn_into::<Element>().ok()) {
                        let _ = n.class_list().remove_1("drop-target");
                    }
                }
            }
        };
        {
            let l = self.list.clone();
            out.push(Listener::typed(
                list,
                "dragover",
                None,
                move |e: DragEvent| {
                    e.prevent_default();
                    clear_drop(&l);
                    let target = target_closest(&e, "li.group").unwrap_or(l.clone());
                    let _ = target.class_list().add_1("drop-target");
                },
            ));
        }
        {
            let l = self.list.clone();
            out.push(Listener::typed(
                list,
                "dragleave",
                None,
                move |_: DragEvent| {
                    clear_drop(&l);
                },
            ));
        }
        {
            let p = self.clone();
            out.push(Listener::typed(list, "drop", None, move |e: DragEvent| {
                e.prevent_default();
                clear_drop(&p.list);
                let Some(payload) = e
                    .data_transfer()
                    .and_then(|dt| dt.get_data("text/plain").ok())
                else {
                    return;
                };
                let into = target_closest(&e, "li.group")
                    .and_then(|g| data_u32(&g, "group"))
                    .map(GroupId);
                let result = match payload.split_once(':') {
                    Some(("entity", id)) => match id.parse() {
                        Ok(id) => p.regroup(|s| s.move_to_group(&[EntityId(id)], into)),
                        Err(_) => Ok(()),
                    },
                    Some(("group", g)) => match g.parse::<u32>() {
                        Ok(g) if Some(GroupId(g)) != into => {
                            p.regroup(|s| s.move_group(GroupId(g), into))
                        }
                        _ => Ok(()),
                    },
                    _ => Ok(()),
                };
                p.error(result);
            }));
        }
        {
            let (p, menu) = (self.clone(), el::<Element>("group-by"));
            out.push(Listener::new(
                menu.clone().as_ref(),
                "change",
                None,
                move |_| {
                    p.group_by(&value_of(&menu));
                    // Give the keyboard back, for undo.
                    let _ = html(menu.clone()).blur();
                },
            ));
        }
        {
            let p = self.clone();
            out.push(Listener::new(list, "scroll", None, move |_| p.scrolled()));
        }
        let detail: HtmlElement = el("entity-detail");
        // A mouse opens a menu before it has the focus; the keyboard only after.
        for event in ["pointerdown", "focusin"] {
            let p = self.clone();
            out.push(Listener::new(detail.as_ref(), event, None, move |e| {
                if let Some(menu) = target_closest(&e, "[data-field=add-pred]") {
                    p.list_predecessors(&menu);
                }
            }));
        }
        {
            let p = self.clone();
            out.push(Listener::new(detail.as_ref(), "change", None, move |e| {
                if let Some(t) = e.target().and_then(|t| t.dyn_into::<Element>().ok()) {
                    p.on_change(&t);
                }
            }));
        }
        {
            let p = self.clone();
            out.push(Listener::new(detail.as_ref(), "click", None, move |e| {
                if let Some(t) = target_closest(&e, "[data-action]") {
                    p.on_action(&t);
                }
            }));
        }
        {
            // Enter commits a text field (by leaving it), or adds the new system.
            let p = self.clone();
            out.push(Listener::typed(
                detail.as_ref(),
                "keydown",
                None,
                move |e: web_sys::KeyboardEvent| {
                    if e.key() == "Enter"
                        && let Some(t) = e
                            .target()
                            .and_then(|t| t.dyn_into::<HtmlInputElement>().ok())
                    {
                        if t.get_attribute("data-field").as_deref() == Some("new-system-name") {
                            p.add_system();
                        } else {
                            let _ = t.blur();
                        }
                    }
                },
            ));
        }
        {
            let (p, d) = (self.clone(), detail.clone());
            out.push(Listener::typed(
                detail.as_ref(),
                "focusout",
                None,
                move |e: FocusEvent| {
                    let inside = e
                        .related_target()
                        .and_then(|t| t.dyn_into::<web_sys::Node>().ok())
                        .is_some_and(|n| d.contains(Some(&n)));
                    if !inside && p.stale.get() {
                        p.render_detail();
                    }
                },
            ));
        }
        {
            let p = self.clone();
            out.push(on_click("detail-close", move || {
                report(p.viewer.perform(&Action::ClearSelection));
            }));
        }
        out
    }

    /// The editor's size fields follow the selected element (a scale drag) without rebuilding
    /// the editor: only values that differ change, and never one being typed in.
    pub fn sync_size(&self) {
        let Some(id) = self.viewer.selection() else {
            return;
        };
        let size = id_size(&self.viewer, id);
        let Ok(inputs) = document().query_selector_all("#entity-detail [data-field=size]") else {
            return;
        };
        let active = document().active_element();
        for i in 0..inputs.length() {
            let Some(input) = inputs
                .item(i)
                .and_then(|n| n.dyn_into::<HtmlInputElement>().ok())
            else {
                continue;
            };
            let axis = data_u32(&input, "axis").unwrap_or(0).min(2) as usize;
            let value = format!("{:.3}", size[axis]);
            let typing = active
                .as_ref()
                .is_some_and(|a| a == input.as_ref() as &Element);
            if !typing && input.value() != value {
                input.set_value(&value);
            }
        }
    }

    /// Esc: deselect the group too.
    pub fn clear_group(&self) {
        self.select_group(None);
    }
}
