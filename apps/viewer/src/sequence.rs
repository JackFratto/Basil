//! The Sequence panel, which is also the 4D timeline: a node editor over the session's
//! [`sequence::layout`]. Every element is a node, left to right by install date in lanes by
//! group; links run from each predecessor's connection dot (●, at its right end) to its
//! successor's left edge: gray, or in their system's color when both are in the same system. The playhead (the current date) runs down through the lanes, so playback sweeps
//! through the sequence and nodes turn from hatched (upcoming) to solid (installed) as it passes.
//!
//! It is drawn as a grid: a column per day (weekends shaded, week and month lines), flush rows
//! in each lane, today's column picked out, and each node starting on its install day with that
//! cell filled in its building system's color (the legend is under the grid). Work installed
//! back to back sits flush, with no gap.
//!
//! - Drag along the ruler (or focus it and use Home/End/arrows): scrub the schedule.
//! - Drag from a node's ● onto another node: that node installs after this one (dates follow).
//! - Drag a node sideways: reschedule it (successors follow).
//! - Click a link, then Delete: remove it.
//! - A group's arrow: show it as one bar, or what is in it. Its bar links to others the same way.
//! - Hover or click a node: highlight or select the element in 3D.
//! - ⌘/Ctrl + wheel: zoom the time axis.

use crate::dock;
use crate::ui::{append, create, data_u32, document, el, hex, report, svg, target_closest, with};
use basil_core::{EngineError, EntityId, GroupId};
use basil_web::session::phase::lag_text;
use basil_web::session::sequence::{
    self, Folds, LANE_TOP, LEFT, Layout, NODE_H, Node, ROW, RULER_H,
};
use basil_web::{Listener, WebViewer};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement, PointerEvent, WheelEvent};

/// With more elements than this, only those in view (and [`MARGIN`] px around) are drawn.
const DRAW_ALL: usize = 400;
const MARGIN: f64 = 600.0;

/// What a link joins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    Element(EntityId),
    Group(GroupId),
}

impl End {
    /// The node or bar that `e` is in.
    fn at(e: &Element) -> Option<End> {
        if let Ok(Some(node)) = e.closest(".seq-node") {
            return data_u32(&node, "id").map(|id| End::Element(EntityId(id)));
        }
        let bar = e.closest(".seq-bar").ok().flatten()?;
        data_u32(&bar, "group").map(|id| End::Group(GroupId(id)))
    }
}

#[derive(Clone)]
enum Drag {
    /// Scrubbing the schedule along the ruler.
    Scrub,
    /// Drawing a new link from `from`'s out-port.
    Link { from: End, start: (f64, f64) },
    /// Moving a node: `moved` once past the click slop.
    Node {
        id: EntityId,
        node: HtmlElement,
        grab: f64,
        x0: f64,
        moved: bool,
    },
}

pub struct Sequence {
    viewer: WebViewer,
    canvas: HtmlElement,
    zoom: Cell<f64>,
    layout: RefCell<Option<Layout>>,
    link: Cell<Option<(End, End)>>,
    folds: RefCell<Folds>,
    /// How many links ran between bars when last drawn.
    bar_links: Cell<usize>,
    /// The top and bottom of what is drawn.
    drawn: Cell<(f64, f64)>,
    drag: RefCell<Option<Drag>>,
    hovered: Cell<Option<EntityId>>,
}

fn pointer_in(canvas: &HtmlElement, e: &web_sys::MouseEvent) -> (f64, f64) {
    let r = canvas.get_bounding_client_rect();
    (
        e.client_x() as f64 - r.left(),
        e.client_y() as f64 - r.top(),
    )
}

fn px(v: f64) -> String {
    format!("{v:.1}px")
}

impl Sequence {
    pub fn new(viewer: WebViewer) -> Rc<Sequence> {
        Rc::new(Sequence {
            viewer,
            canvas: el("seq-canvas"),
            zoom: Cell::new(sequence::PX_PER_DAY),
            layout: RefCell::new(None),
            link: Cell::new(None),
            folds: RefCell::default(),
            bar_links: Cell::new(0),
            drawn: Cell::new((0.0, 0.0)),
            drag: RefCell::new(None),
            hovered: Cell::new(None),
        })
    }

    /// On screen: its slot is open (see [`crate::dock`]).
    pub fn is_open(&self) -> bool {
        dock::is_shown(dock::Kind::Sequence)
    }

    /// Shown again, or somewhere new: redraw for the slot's size and bring the selection into
    /// view.
    pub fn shown(&self) {
        if self.is_open() {
            self.render();
            self.reveal(self.viewer.selection());
        }
    }

    fn message(&self, text: &str, error: bool) {
        let m: HtmlElement = el("seq-message");
        m.set_text_content(Some(text));
        m.set_class_name(if error {
            "seq-message error"
        } else {
            "seq-message"
        });
    }

    /// Rebuild the drawer from the scene (after entities, groups or links change).
    pub fn render(&self) {
        if !self.is_open() || self.drag.borrow().is_some() {
            return;
        }
        let layout = sequence::layout(&self.viewer.engine(), self.zoom.get(), &self.folds.borrow());
        let c = &self.canvas;
        c.set_inner_html("");
        let style = c.style();
        let _ = style.set_property("width", &px(layout.width));
        let _ = style.set_property("height", &px(layout.height));
        // The day grid is CSS gradients from these: a line per day, weekends shaded, a
        // stronger line on Mondays.
        let day = layout.px_per_day;
        let monday = layout
            .days
            .iter()
            .find(|d| d.weekday == 0)
            .map_or(LEFT, |d| d.x);
        for (k, v) in [
            ("--day", day),
            ("--grid-x", LEFT),
            ("--monday-x", monday),
            ("--weekend-x", monday + 5.0 * day),
            ("--row", ROW),
            ("--ruler", RULER_H),
        ] {
            let _ = style.set_property(k, &px(v));
        }
        let _ = c.toggle_attribute_with_force("data-cells", !layout.days.is_empty());

        for lane in &layout.lanes {
            let band = with(
                create("div", "seq-lane", ""),
                &[(
                    "style",
                    &format!("top:{};height:{}", px(lane.y), px(lane.height)),
                )],
            );
            let bar = lane.group.filter(|_| lane.rows == 0);
            let title = create("span", "seq-lane-title", "");
            if let Some(g) = lane.group {
                let open = bar.and_then(|g| layout.bar(g)).is_none_or(|b| b.open);
                let _ = title.append_child(&with(
                    create("button", "seq-fold", if open { "▾" } else { "▸" }),
                    &[
                        ("type", "button"),
                        ("data-fold", &g.0.to_string()),
                        ("aria-expanded", &open.to_string()),
                        ("aria-label", &format!("Show what is in {}", lane.title)),
                    ],
                ));
                let _ = title.set_attribute("data-group", &g.0.to_string());
                let _ = title.set_attribute("title", "Select this group");
            }
            let _ = title.append_child(&create("span", "", &lane.title));
            // A group with a bar has its title there, not again on what is in it.
            if bar.is_some() || lane.group.and_then(|g| layout.bar(g)).is_none() {
                let _ = band.append_child(&title);
            }
            if bar.is_some() {
                let _ = c.append_child(&band);
                continue;
            }
            let rows = with(
                create("div", "seq-rows", ""),
                &[(
                    "style",
                    &format!("top:{};height:{}", px(LANE_TOP), px(lane.rows as f64 * ROW)),
                )],
            );
            let _ = band.append_child(&rows);
            let _ = c.append_child(&band);
        }
        // Month lines down through the lanes, and today's column.
        for t in &layout.ticks {
            let _ = c.append_child(&with(
                create("div", "seq-month", ""),
                &[("style", &format!("left:{}", px(t.x)))],
            ));
        }
        let _ = c.append_child(&create("div", "seq-today", ""));
        // The ruler is the scrubber: a slider over the schedule.
        let (lo, hi) = self.range();
        let ruler = with(
            create("div", "seq-ruler", ""),
            &[
                ("role", "slider"),
                ("tabindex", "0"),
                ("aria-label", "Project date (drag, or Home/End/arrow keys)"),
                ("aria-valuemin", &lo.0.to_string()),
                ("aria-valuemax", &hi.0.to_string()),
            ],
        );
        for t in &layout.ticks {
            let tick = with(
                create(
                    "span",
                    if t.major { "tick major" } else { "tick" },
                    &t.label,
                ),
                &[("style", &format!("left:{}", px(t.x)))],
            );
            let _ = ruler.append_child(&tick);
        }
        // Under the months, a cell per day.
        for d in &layout.days {
            let class = match (d.is_weekend(), d.weekday == 0) {
                (true, _) => "day weekend",
                (false, true) => "day monday",
                _ => "day",
            };
            let cell = with(
                create("span", class, d.label.as_deref().unwrap_or("")),
                &[
                    ("style", &format!("left:{}", px(d.x))),
                    ("data-i", &d.index.to_string()),
                ],
            );
            let _ = ruler.append_child(&cell);
        }
        let _ = ruler.append_child(&create("span", "seq-playhead", ""));
        let _ = c.append_child(&ruler);
        let _ = c.append_child(&create("div", "seq-now", ""));

        let links = with(
            svg("svg"),
            &[
                ("class", "seq-links"),
                ("width", &layout.width.to_string()),
                ("height", &layout.height.to_string()),
            ],
        );
        let selected = self.link.get();
        let _ = links.append_child(&with(svg("g"), &[("id", "seq-element-links")]));
        for l in &layout.bar_links {
            let on = selected == Some((End::Group(l.from), End::Group(l.to)));
            let path = with(
                svg("path"),
                &[
                    ("d", &l.path),
                    ("data-from-group", &l.from.0.to_string()),
                    ("data-to-group", &l.to.0.to_string()),
                    (
                        "class",
                        if on {
                            "seq-link groups selected"
                        } else {
                            "seq-link groups"
                        },
                    ),
                ],
            );
            let title = svg("title");
            title.set_text_content(Some(&lag_text(l.lag)));
            let _ = path.append_child(&title);
            let _ = links.append_child(&path);
        }
        let _ = links.append_child(&with(
            svg("path"),
            &[("id", "seq-temp"), ("class", "seq-temp")],
        ));
        let _ = c.append_child(&links);
        let _ = c.append_child(&with(create("div", "", ""), &[("id", "seq-nodes")]));

        for b in &layout.bars {
            let count = format!("{} element{}", b.count, if b.count == 1 { "" } else { "s" });
            let bar = with(
                create("div", "seq-bar", ""),
                &[
                    ("data-group", &b.group.0.to_string()),
                    (
                        "style",
                        &format!("left:{};top:{};width:{}", px(b.x), px(b.y), px(b.w)),
                    ),
                    (
                        "title",
                        &format!("{} · {count} · {}", b.title, b.date_text()),
                    ),
                ],
            );
            append(
                &bar,
                &[
                    &create("span", "seq-name", &count),
                    &create("span", "seq-date", &b.date_text()),
                    &with(
                        create("span", "port out", ""),
                        &[(
                            "title",
                            "Drag onto another group's bar: it installs after this group",
                        )],
                    ),
                ],
            );
            let _ = c.append_child(&bar);
        }
        self.draw_legend(&layout);
        self.draw_rows(&layout);
        let links = layout.bar_links.len();
        *self.layout.borrow_mut() = Some(layout);
        self.time_changed();
        if links > self.bar_links.replace(links) {
            self.reveal_group();
        }
    }

    /// Bring the first bar in the selected group into view: it was just sequenced.
    fn reveal_group(&self) {
        let session = self.viewer.session();
        let Some(selected) = session.selected_group() else {
            return;
        };
        let scene = session.engine().scene();
        let layout = self.layout.borrow();
        let mut bars = layout.iter().flat_map(|l| &l.bars);
        if let Some(b) = bars.find(|b| scene.is_within(b.group, selected)) {
            self.center_on(b.x + b.w * 0.5, b.y);
        }
    }

    /// Draw the nodes in view and their links: all of them, unless there are many.
    fn draw_rows(&self, layout: &Layout) {
        let scroll: HtmlElement = el("seq-scroll");
        let (top, bottom) = if layout.nodes.len() > DRAW_ALL {
            let top = f64::from(scroll.scroll_top());
            let bottom = top + f64::from(scroll.client_height());
            (top - MARGIN, bottom + MARGIN)
        } else {
            (f64::MIN, f64::MAX)
        };
        self.drawn.set((top, bottom));
        let shown = |n: &Node| n.y + NODE_H >= top && n.y <= bottom;
        let ids: HashSet<EntityId> = layout
            .nodes
            .iter()
            .filter(|n| shown(n))
            .map(|n| n.id)
            .collect();

        let links: Element = el("seq-element-links");
        links.set_inner_html("");
        let selected = self.link.get();
        for l in &layout.links {
            if !ids.contains(&l.from) && !ids.contains(&l.to) {
                continue;
            }
            let on = if selected == Some((End::Element(l.from), End::Element(l.to))) {
                " selected"
            } else {
                ""
            };
            let path = with(
                svg("path"),
                &[
                    ("d", &l.path),
                    ("data-from", &l.from.0.to_string()),
                    ("data-to", &l.to.0.to_string()),
                ],
            );
            // Within one system, in its color; across systems, neutral gray.
            match l.color {
                Some(c) => {
                    let _ = path.set_attribute("class", &format!("seq-link system{on}"));
                    let _ = path.set_attribute("style", &format!("--link:{}", hex(c)));
                }
                None => {
                    let _ = path.set_attribute("class", &format!("seq-link{on}"));
                }
            }
            let _ = links.append_child(&path);
        }

        let nodes: Element = el("seq-nodes");
        nodes.set_inner_html("");
        let selection = self.viewer.selected();
        for n in layout.nodes.iter().filter(|n| shown(n)) {
            let hidden = if n.hidden { " hidden-node" } else { "" };
            let system = n.system.as_deref().unwrap_or("No system");
            let node = with(
                create("div", &format!("seq-node {}{hidden}", n.status.id()), ""),
                &[
                    ("data-id", &n.id.0.to_string()),
                    (
                        "style",
                        &format!(
                            "left:{};top:{};width:{};--sys:{}",
                            px(n.x),
                            px(n.y),
                            px(n.w),
                            hex(n.color)
                        ),
                    ),
                    ("data-system", system),
                    ("aria-selected", &selection.contains(&n.id).to_string()),
                    ("title", &format!("{} · {system} · {}", n.name, n.date)),
                ],
            );
            append(
                &node,
                &[
                    &create("span", "cell", ""),
                    &create("span", "seq-name", &n.name),
                    &create("span", "seq-date", &n.short_date),
                    &with(
                        create("span", "port out", ""),
                        &[(
                            "title",
                            "Drag onto another element: it installs after this one",
                        )],
                    ),
                ],
            );
            let _ = nodes.append_child(&node);
        }
        self.sync_bars();
        self.sync_hover(self.hovered.get());
    }

    /// Scrolled: draw what came into view.
    fn scrolled(&self) {
        let scroll: HtmlElement = el("seq-scroll");
        let top = f64::from(scroll.scroll_top());
        let bottom = top + f64::from(scroll.client_height());
        let (from, to) = self.drawn.get();
        if (top < from.max(0.0) || bottom > to)
            && self.drag.borrow().is_none()
            && let Some(layout) = self.layout.borrow().as_ref()
            && bottom <= layout.height + MARGIN
        {
            self.draw_rows(layout);
        }
    }

    /// Another project is open, whose groups may reuse the IDs of ones opened or closed here.
    pub fn forget_project(&self) {
        self.folds.borrow_mut().clear();
        self.clear_link();
    }

    /// Mark the bar of the selected group, and those of closed groups holding a selected element.
    fn sync_bars(&self) {
        let session = self.viewer.session();
        let scene = session.engine().scene();
        let mut on: HashSet<GroupId> = HashSet::new();
        if session.selected().is_empty() {
            on.extend(session.selected_group());
        }
        for g in session
            .selected()
            .iter()
            .filter_map(|id| scene.get(*id)?.group)
        {
            on.extend(scene.group_path(g).iter().map(|g| g.id));
        }
        if let Some(layout) = self.layout.borrow().as_ref()
            && !session.selected().is_empty()
        {
            on.retain(|g| layout.bar(*g).is_some_and(|b| !b.open));
        }
        if let Ok(bars) = self.canvas.query_selector_all(".seq-bar") {
            for i in 0..bars.length() {
                if let Some(bar) = bars.item(i).and_then(|b| b.dyn_into::<Element>().ok()) {
                    let on = data_u32(&bar, "group").is_some_and(|g| on.contains(&GroupId(g)));
                    let _ = bar.set_attribute("aria-selected", &on.to_string());
                }
            }
        }
    }

    /// The legend: the systems the nodes are colored by.
    fn draw_legend(&self, layout: &Layout) {
        let legend: HtmlElement = el("seq-legend");
        legend.set_inner_html("");
        for (name, color) in &layout.systems {
            let chip = create("span", "chip", "");
            let swatch = with(
                create("i", "", ""),
                &[("style", &format!("--sys:{}", hex(*color)))],
            );
            append(&chip, &[&swatch, &create("span", "", name)]);
            let _ = legend.append_child(&chip);
        }
        if !layout.links.is_empty() {
            let chip = with(
                create("span", "chip links", ""),
                &[(
                    "title",
                    "A link between two elements of the same system is drawn in its color",
                )],
            );
            append(
                &chip,
                &[
                    &create("i", "line", ""),
                    &create("span", "", "Link across systems"),
                ],
            );
            let _ = legend.append_child(&chip);
        }
    }

    /// The schedule the timeline covers.
    fn range(&self) -> (basil_core::Timestamp, basil_core::Timestamp) {
        let t = self.viewer.time();
        self.viewer.session().schedule_range().unwrap_or((t, t))
    }

    /// The 4D cursor moved: move the playhead and restyle statuses without a rebuild. During
    /// playback the playhead stays in view.
    pub fn time_changed(&self) {
        if !self.is_open() {
            return;
        }
        let playing = self.viewer.session().is_playing();
        let engine = self.viewer.engine();
        let t = engine.time();
        if let Some(layout) = self.layout.borrow().as_ref() {
            let x = layout.x_of(t);
            for sel in [".seq-now", ".seq-playhead"] {
                if let Ok(Some(e)) = self.canvas.query_selector(sel) {
                    let _ = e.set_attribute("style", &format!("left:{}", px(x)));
                }
            }
            // Today's column, and its cell on the ruler.
            let i = layout.day_index(t);
            let today_x = LEFT + i as f64 * layout.px_per_day;
            if let Ok(Some(e)) = self.canvas.query_selector(".seq-today") {
                let _ = e.set_attribute("style", &format!("left:{}", px(today_x)));
            }
            let current = format!(".day[data-i=\"{i}\"]");
            if let Ok(Some(old)) = self.canvas.query_selector(".day.today")
                && !old.matches(&current).unwrap_or(false)
            {
                let _ = old.class_list().remove_1("today");
            }
            if let Ok(Some(cell)) = self.canvas.query_selector(&current) {
                let _ = cell.class_list().add_1("today");
            }
            if let Ok(Some(ruler)) = self.canvas.query_selector(".seq-ruler") {
                let _ = ruler.set_attribute("aria-valuenow", &t.0.to_string());
                let _ =
                    ruler.set_attribute("aria-valuetext", &basil_web::session::describe::date(t));
            }
            if playing {
                let scroll: HtmlElement = el("seq-scroll");
                let (left, width) = (scroll.scroll_left() as f64, scroll.client_width() as f64);
                if x < left + 40.0 || x > left + width - 80.0 {
                    scroll.set_scroll_left((x - width * 0.3).max(0.0) as i32);
                }
            }
        }
        if let Some(layout) = self.layout.borrow().as_ref() {
            for b in &layout.bars {
                let selector = format!(".seq-bar[data-group=\"{}\"]", b.group.0);
                if let Ok(Some(bar)) = self.canvas.query_selector(&selector) {
                    let status = b.status(t).map_or("active", |s| s.id());
                    bar.set_class_name(&format!("seq-bar {status}"));
                }
            }
        }
        if let Ok(nodes) = self.canvas.query_selector_all(".seq-node") {
            for i in 0..nodes.length() {
                let Some(n) = nodes.item(i).and_then(|n| n.dyn_into::<Element>().ok()) else {
                    continue;
                };
                if let Some(e) = data_u32(&n, "id").and_then(|id| engine.scene().get(EntityId(id)))
                {
                    let status = basil_web::session::describe::Status::of(e, t);
                    let hidden = if engine.is_hidden(e.id) {
                        " hidden-node"
                    } else {
                        ""
                    };
                    n.set_class_name(&format!("seq-node {}{hidden}", status.id()));
                }
            }
        }
    }

    pub fn sync_selection(&self) {
        let selection = self.viewer.selection();
        let selected = self.viewer.selected();
        if let Ok(nodes) = self.canvas.query_selector_all(".seq-node") {
            for i in 0..nodes.length() {
                if let Some(n) = nodes.item(i).and_then(|n| n.dyn_into::<Element>().ok()) {
                    let on = data_u32(&n, "id").is_some_and(|id| selected.contains(&EntityId(id)));
                    let _ = n.set_attribute("aria-selected", &on.to_string());
                }
            }
        }
        self.sync_bars();
        self.reveal(selection);
    }

    fn reveal(&self, id: Option<EntityId>) {
        let Some(id) = id else { return };
        let node = format!(".seq-node[data-id=\"{}\"]", id.0);
        // Not drawn while out of view.
        let missing = self.canvas.query_selector(&node).is_ok_and(|n| n.is_none());
        if missing
            && let Some(layout) = self.layout.borrow().as_ref()
            && let Some(n) = layout.node(id)
        {
            self.center_on(n.x + n.w * 0.5, n.y);
            self.draw_rows(layout);
        }
        // In a closed group, its bar stands for it.
        let bar = ".seq-bar[aria-selected=\"true\"]";
        if let Ok(Some(n)) = self.canvas.query_selector(&format!("{node}, {bar}")) {
            let opts = web_sys::ScrollIntoViewOptions::new();
            opts.set_block(web_sys::ScrollLogicalPosition::Nearest);
            opts.set_inline(web_sys::ScrollLogicalPosition::Nearest);
            n.scroll_into_view_with_scroll_into_view_options(&opts);
        }
    }

    /// Mark the node of the entity hovered in 3D (or here).
    pub fn sync_hover(&self, id: Option<EntityId>) {
        self.hovered.set(id);
        if let Ok(nodes) = self.canvas.query_selector_all(".seq-node") {
            for i in 0..nodes.length() {
                if let Some(n) = nodes.item(i).and_then(|n| n.dyn_into::<Element>().ok()) {
                    if id.is_some() && data_u32(&n, "id") == id.map(|s| s.0) {
                        let _ = n.set_attribute("data-hovered", "true");
                    } else {
                        let _ = n.remove_attribute("data-hovered");
                    }
                }
            }
        }
    }

    /// Delete or Backspace: remove the selected link. Returns true if there was one.
    pub fn delete_selected_link(&self) -> bool {
        if !self.is_open() {
            return false;
        }
        let Some((from, to)) = self.link.take() else {
            return false;
        };
        let r = self.viewer.update(|s| match (from, to) {
            (End::Element(from), End::Element(to)) => s.unlink(from, to),
            (End::Group(from), End::Group(to)) => s.unlink_groups(from, to),
            _ => Ok(()),
        });
        match r {
            Ok(()) => self.message("Link removed (⌘Z to undo)", false),
            Err(e) => self.message(&e.to_string(), true),
        }
        self.render();
        true
    }

    pub fn clear_link(&self) {
        if self.link.take().is_some() {
            self.render();
        }
    }

    fn name(&self, id: EntityId) -> String {
        self.end_name(End::Element(id))
    }

    fn end_name(&self, end: End) -> String {
        let engine = self.viewer.engine();
        let scene = engine.scene();
        match end {
            End::Element(id) => scene.get(id).map(|e| e.name.clone()),
            End::Group(id) => scene.group(id).map(|g| g.name.clone()),
        }
        .unwrap_or_default()
    }

    /// Install dates of every entity, to report how many a change moved.
    fn starts(&self) -> Vec<(EntityId, Option<basil_core::Timestamp>)> {
        self.viewer
            .engine()
            .scene()
            .entities()
            .iter()
            .map(|e| (e.id, e.lifespan.start))
            .collect()
    }

    fn moved_since(&self, before: &[(EntityId, Option<basil_core::Timestamp>)]) -> usize {
        let after = self.starts();
        before.iter().zip(&after).filter(|(a, b)| a != b).count()
    }

    fn on_down(&self, e: &PointerEvent) {
        if e.button() != 0 {
            return;
        }
        let at = pointer_in(&self.canvas, e);
        if target_closest(e, ".seq-ruler").is_some() {
            let _ = self.canvas.set_pointer_capture(e.pointer_id());
            *self.drag.borrow_mut() = Some(Drag::Scrub);
            self.scrub_to(at.0);
            return;
        }
        if let Some(port) = target_closest(e, ".port.out") {
            let from = End::at(&port);
            let start = self.layout.borrow().as_ref().and_then(|l| match from? {
                End::Element(id) => l.node(id).map(Node::out_port),
                End::Group(id) => l.bar(id).map(sequence::Bar::out_port),
            });
            if let Some((from, start)) = from.zip(start) {
                e.prevent_default();
                let _ = self.canvas.set_pointer_capture(e.pointer_id());
                *self.drag.borrow_mut() = Some(Drag::Link { from, start });
                let what = match from {
                    End::Element(_) => "element",
                    End::Group(_) => "group",
                };
                self.message(
                    &format!("Drop on the {what} that installs after this one"),
                    false,
                );
            }
            return;
        }
        if let Some(node) = target_closest(e, ".seq-node") {
            if let (Some(id), Ok(node)) = (
                data_u32(&node, "id").map(EntityId),
                node.dyn_into::<HtmlElement>(),
            ) {
                let x0 = self
                    .layout
                    .borrow()
                    .as_ref()
                    .and_then(|l| l.node(id).map(|n| n.x))
                    .unwrap_or(0.0);
                let _ = self.canvas.set_pointer_capture(e.pointer_id());
                *self.drag.borrow_mut() = Some(Drag::Node {
                    id,
                    node,
                    grab: at.0,
                    x0,
                    moved: false,
                });
            }
            return;
        }
        if let Some(g) = target_closest(e, "[data-fold]").and_then(|b| data_u32(&b, "fold")) {
            e.prevent_default();
            let g = GroupId(g);
            // What it is now: a closed bar, or open.
            let open = {
                let layout = self.layout.borrow();
                let bar = layout.as_ref().and_then(|l| l.bar(g));
                bar.is_none_or(|b| b.open)
            };
            self.folds.borrow_mut().insert(g, !open);
            self.render();
            return;
        }
        if let Some(title) = target_closest(e, ".seq-lane-title[data-group], .seq-bar") {
            let g = data_u32(&title, "group").map(GroupId);
            self.viewer.update(|s| s.select_group(g));
            return;
        }
        if let Some(path) = target_closest(e, ".seq-link") {
            let element = |key| data_u32(&path, key).map(|id| End::Element(EntityId(id)));
            let group = |key| data_u32(&path, key).map(|id| End::Group(GroupId(id)));
            let elements = element("from").zip(element("to"));
            let link = elements.or_else(|| group("from-group").zip(group("to-group")));
            self.link.set(link);
            if let Some((a, b)) = link {
                self.message(
                    &format!(
                        "{} installs after {} · Delete to remove",
                        self.end_name(b),
                        self.end_name(a)
                    ),
                    false,
                );
            }
            self.render();
            return;
        }
        self.clear_link();
    }

    fn on_move(&self, e: &PointerEvent) {
        let at = pointer_in(&self.canvas, e);
        let mut drag = self.drag.borrow_mut();
        match drag.as_mut() {
            Some(Drag::Scrub) => {
                drop(drag);
                self.scrub_to(at.0);
            }
            Some(Drag::Link { start, .. }) => {
                let (a, b) = (*start, at);
                let dx = ((b.0 - a.0).abs() * 0.5).max(36.0);
                if let Ok(Some(temp)) = self.canvas.query_selector("#seq-temp") {
                    let _ = temp.set_attribute(
                        "d",
                        &format!(
                            "M{:.1},{:.1} C{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}",
                            a.0,
                            a.1,
                            a.0 + dx,
                            a.1,
                            b.0 - dx,
                            b.1,
                            b.0,
                            b.1
                        ),
                    );
                }
            }
            Some(Drag::Node {
                node,
                grab,
                x0,
                moved,
                ..
            }) => {
                let dx = at.0 - *grab;
                *moved |= dx.abs() > 3.0;
                if *moved && let Some(layout) = self.layout.borrow().as_ref() {
                    // Snap to whole days, and show the date it would move to.
                    let t = layout.date_at(*x0 + dx);
                    let _ = node.style().set_property("left", &px(layout.x_of(t)));
                    let _ = node.class_list().add_1("dragging");
                    if let Ok(Some(date)) = node.query_selector(".seq-date") {
                        date.set_text_content(Some(&sequence::short_date(t)));
                    }
                }
            }
            None => {
                drop(drag);
                let id = target_closest(e, ".seq-node")
                    .and_then(|n| data_u32(&n, "id"))
                    .map(EntityId);
                if id != self.hovered.get() {
                    self.viewer.set_hover(id);
                }
            }
        }
    }

    fn on_up(&self, e: &PointerEvent) {
        let Some(drag) = self.drag.borrow_mut().take() else {
            return;
        };
        let before = self.starts();
        match drag {
            // Scrubbing changes only the date: nothing to rebuild.
            Drag::Scrub => return,
            Drag::Link { from, .. } => {
                let target = document()
                    .element_from_point(e.client_x() as f32, e.client_y() as f32)
                    .and_then(|t| End::at(&t));
                match target {
                    Some(to) if to != from => {
                        let r = self.viewer.update(|s| match (from, to) {
                            (End::Element(from), End::Element(to)) => s.link(from, to),
                            (End::Group(from), End::Group(to)) => {
                                s.link_groups(from, to, basil_core::schedule::DEFAULT_LAG)
                            }
                            _ => Err(EngineError::InvalidEdit {
                                reason: "link two elements, or two groups".into(),
                            }),
                        });
                        match r {
                            Ok(()) => {
                                let moved = self.moved_since(&before);
                                let note = match moved {
                                    0 => String::new(),
                                    1 => " · 1 date moved".into(),
                                    n => format!(" · {n} dates moved"),
                                };
                                self.message(
                                    &format!(
                                        "{} now installs after {}{note}",
                                        self.end_name(to),
                                        self.end_name(from)
                                    ),
                                    false,
                                );
                            }
                            Err(err) => self.message(&format!("Can't link: {err}"), true),
                        }
                    }
                    _ => self.message("", false),
                }
            }
            Drag::Node {
                id,
                grab,
                x0,
                moved,
                ..
            } => {
                if moved {
                    let dx = pointer_in(&self.canvas, e).0 - grab;
                    let t = self.layout.borrow().as_ref().map(|l| l.date_at(x0 + dx));
                    if let Some(t) = t {
                        let r = self.viewer.update(|s| s.set_install_date(id, t));
                        match r {
                            Ok(()) => {
                                let moved = self.moved_since(&before);
                                let start = self
                                    .viewer
                                    .engine()
                                    .scene()
                                    .get(id)
                                    .and_then(|e| e.lifespan.start)
                                    .map_or(String::new(), basil_web::session::describe::date);
                                let others = moved.saturating_sub(1);
                                self.message(
                                    &format!(
                                        "{} installs {start}{}",
                                        self.name(id),
                                        if others > 0 {
                                            format!(" · {others} after it moved too")
                                        } else {
                                            String::new()
                                        }
                                    ),
                                    false,
                                );
                            }
                            Err(err) => self.message(&err.to_string(), true),
                        }
                    }
                } else {
                    self.viewer
                        .select((self.viewer.selection() != Some(id)).then_some(id));
                }
            }
        }
        self.render();
    }

    /// Set the date to the day under drawer x-position `x`.
    fn scrub_to(&self, x: f64) {
        let t = self.layout.borrow().as_ref().map(|l| l.date_at(x));
        if let Some(t) = t {
            report(self.viewer.set_time(t));
        }
    }

    /// Keyboard on the focused ruler: Home/End jump to the ends of the schedule, arrows step a
    /// day, Page Up/Down a week. Returns true if the key was used.
    fn on_key(&self, key: &str) -> bool {
        use basil_core::schedule::DAY;
        let (lo, hi) = self.range();
        let now = self.viewer.time().0;
        let t = match key {
            "Home" => lo.0,
            "End" => hi.0,
            "ArrowLeft" | "ArrowDown" => now - DAY,
            "ArrowRight" | "ArrowUp" => now + DAY,
            "PageDown" => now - 7 * DAY,
            "PageUp" => now + 7 * DAY,
            _ => return false,
        };
        report(
            self.viewer
                .set_time(basil_core::Timestamp(t.clamp(lo.0, hi.0.max(lo.0)))),
        );
        true
    }

    fn zoom_by(&self, factor: f64) {
        self.zoom.set((self.zoom.get() * factor).clamp(2.0, 80.0));
        self.render();
    }

    pub fn install(self: &Rc<Self>) -> Vec<Listener> {
        let mut out = Vec::new();
        let canvas: &web_sys::EventTarget = self.canvas.as_ref();
        {
            let s = self.clone();
            out.push(Listener::typed(
                canvas,
                "pointerdown",
                None,
                move |e: PointerEvent| s.on_down(&e),
            ));
        }
        {
            let s = self.clone();
            out.push(Listener::typed(
                canvas,
                "pointermove",
                None,
                move |e: PointerEvent| s.on_move(&e),
            ));
        }
        {
            let s = self.clone();
            out.push(Listener::typed(
                canvas,
                "pointerup",
                None,
                move |e: PointerEvent| s.on_up(&e),
            ));
        }
        {
            let s = self.clone();
            out.push(Listener::typed(
                canvas,
                "pointercancel",
                None,
                move |_: PointerEvent| {
                    s.drag.borrow_mut().take();
                    s.render();
                },
            ));
        }
        {
            let s = self.clone();
            out.push(Listener::new(canvas, "pointerleave", None, move |_| {
                if s.drag.borrow().is_none() && s.hovered.get().is_some() {
                    s.viewer.set_hover(None);
                }
            }));
        }
        {
            // Ctrl/⌘ + wheel zooms the time axis.
            let s = self.clone();
            let scroll: HtmlElement = el("seq-scroll");
            out.push(Listener::typed(
                scroll.as_ref(),
                "wheel",
                Some(false),
                move |e: WheelEvent| {
                    if e.ctrl_key() || e.meta_key() {
                        e.prevent_default();
                        s.zoom_by(if e.delta_y() > 0.0 { 1.0 / 1.25 } else { 1.25 });
                    }
                },
            ));
            let s = self.clone();
            out.push(Listener::new(scroll.as_ref(), "scroll", None, move |_| {
                s.scrolled();
            }));
        }
        {
            let s = self.clone();
            out.push(Listener::typed(
                canvas,
                "keydown",
                None,
                move |e: web_sys::KeyboardEvent| {
                    if target_closest(&e, ".seq-ruler").is_some() && s.on_key(&e.key()) {
                        e.prevent_default();
                        e.stop_propagation();
                    }
                },
            ));
        }
        out
    }

    /// Scroll so the drawer's content point `(x, y)` is centered.
    fn center_on(&self, x: f64, y: f64) {
        let scroll: HtmlElement = el("seq-scroll");
        scroll.set_scroll_left((x - scroll.client_width() as f64 / 2.0).max(0.0) as i32);
        scroll.set_scroll_top((y - scroll.client_height() as f64 / 2.0).max(0.0) as i32);
    }

    /// Scroll so the given nodes' midpoint is in the middle of the drawer.
    pub fn focus(&self, ids: &[EntityId]) {
        let centers: Vec<(f64, f64)> = {
            let layout = self.layout.borrow();
            let Some(layout) = layout.as_ref() else {
                return;
            };
            ids.iter()
                .filter_map(|id| layout.node(*id))
                .map(|n| (n.x + n.w * 0.5, n.y + NODE_H * 0.5))
                .collect()
        };
        if centers.is_empty() {
            return;
        }
        let k = centers.len() as f64;
        let (x, y) = centers
            .iter()
            .fold((0.0, 0.0), |(ax, ay), (x, y)| (ax + x / k, ay + y / k));
        self.center_on(x, y);
    }

    /// For tests: the client position of a node's out-port, in-port or center.
    pub fn point(&self, id: EntityId, part: &str) -> Option<(f64, f64)> {
        let (x, y) = {
            let layout = self.layout.borrow();
            let n = layout.as_ref()?.node(id)?;
            match part {
                "in" => n.in_port(),
                "out" => n.out_port(),
                _ => (n.x + n.w * 0.5, n.y + NODE_H * 0.5),
            }
        };
        let r = self.canvas.get_bounding_client_rect();
        Some((r.left() + x, r.top() + y))
    }

    /// For tests: scroll a link's midpoint into view and return its client position.
    pub fn link_point(&self, from: EntityId, to: EntityId) -> Option<(f64, f64)> {
        let mid = {
            let layout = self.layout.borrow();
            layout
                .as_ref()?
                .links
                .iter()
                .find(|l| l.from == from && l.to == to)?
                .mid
        };
        self.center_on(mid.0, mid.1);
        let r = self.canvas.get_bounding_client_rect();
        Some((r.left() + mid.0, r.top() + mid.1))
    }
}
