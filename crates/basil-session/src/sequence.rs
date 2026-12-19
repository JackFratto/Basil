//! Layout of the install-sequence node editor: every entity is a node, placed left to right by
//! install date (a time-scaled logic diagram) in horizontal lanes by group, with a link from
//! each predecessor's out-port to its successor's in-port. Platform-neutral: hosts draw it and
//! map pointer positions back to dates with [`Layout::date_at`].
//!
//! It is laid out on a grid: every day is a column of whole pixels ([`Layout::days`], weekends
//! marked), every lane a stack of rows [`ROW`] px apart with no gap, and every node starts on
//! its install day's cell and spans whole days ([`Layout::node_w`]), so work installed back to
//! back sits flush. Each node carries its building system's color ([`Node::color`];
//! [`Layout::systems`] is the legend), and a link between two elements of one system carries
//! that system's color ([`Link::color`]); other links are neutral.

use crate::describe::{self, Status, civil, days_from_civil};
use basil_core::schedule::DAY;
use basil_core::{Engine, EntityId, GroupId, Timestamp};
use std::collections::HashMap;

/// Narrowest a node gets (px); it is widened to a whole number of days ([`Layout::node_w`]).
pub const NODE_W: f64 = 156.0;
pub const NODE_H: f64 = 24.0;
/// Row pitch within a lane: rows are flush, one node tall.
pub const ROW: f64 = NODE_H;
/// Where links leave a node: its one connection dot, this far in from its right edge.
pub const DOT_INSET: f64 = 8.0;
/// Height of the date ruler above the lanes: months over days.
pub const RULER_H: f64 = 38.0;
/// Room for the lane title above its rows.
pub const LANE_TOP: f64 = 22.0;
const LANE_BOTTOM: f64 = 6.0;
/// Left margin before the earliest date.
pub const LEFT: f64 = 24.0;
/// Default zoom (whole pixels per day, so day cells stay crisp).
pub const PX_PER_DAY: f64 = 18.0;
/// Day cells are drawn from this zoom up, numbered from [`NUMBERED_FROM`] up (Mondays only
/// below that, while a week is wide enough for a label).
pub const CELLS_FROM: f64 = 5.0;
pub const NUMBERED_FROM: f64 = 16.0;
/// The color of a node whose element has no (known) system.
pub const NO_SYSTEM_COLOR: [f32; 3] = [0.49, 0.52, 0.56];

/// A horizontal band holding one group's entities.
#[derive(Clone, Debug, PartialEq)]
pub struct Lane {
    /// `None`: entities without a group.
    pub group: Option<GroupId>,
    /// `"Level 2 › Services"`.
    pub title: String,
    pub y: f64,
    pub height: f64,
    /// Node rows, from `y + LANE_TOP`, [`ROW`] px apart.
    pub rows: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: EntityId,
    /// Top-left corner, px: the left edge of the install day's cell.
    pub x: f64,
    pub y: f64,
    /// Width (px, whole days; [`Layout::node_w`]). Height is [`NODE_H`].
    pub w: f64,
    pub name: String,
    /// Install date, `YYYY-MM-DD` (empty for entities that already exist).
    pub date: String,
    /// The same, short: `"Jul 19"`.
    pub short_date: String,
    /// Its building system, if it names one.
    pub system: Option<String>,
    /// That system's color (sRGB 0..1), or [`NO_SYSTEM_COLOR`].
    pub color: [f32; 3],
    pub status: Status,
    pub lane: usize,
    /// Hidden from the 3D view.
    pub hidden: bool,
}

impl Node {
    /// Where links leave this node: its connection dot, just inside the right edge.
    pub fn out_port(&self) -> (f64, f64) {
        (self.x + self.w - DOT_INSET, self.y + NODE_H * 0.5)
    }

    /// Where links arrive (left edge).
    pub fn in_port(&self) -> (f64, f64) {
        (self.x, self.y + NODE_H * 0.5)
    }
}

/// "`to` installs after `from`".
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub from: EntityId,
    pub to: EntityId,
    /// Seconds.
    pub lag: i64,
    /// SVG path data: a cubic curve from `from`'s out-port to `to`'s in-port.
    pub path: String,
    /// The curve's midpoint (for a delete handle or label).
    pub mid: (f64, f64),
    /// The system both ends belong to, as its color (sRGB 0..1); `None` across systems (or
    /// without one), drawn neutral.
    pub color: Option<[f32; 3]>,
}

/// A ruler mark: a month's start.
#[derive(Clone, Debug, PartialEq)]
pub struct Tick {
    pub x: f64,
    pub label: String,
    /// Always true (month starts); kept for hosts that also draw minor marks.
    pub major: bool,
}

/// One day's column of the grid.
#[derive(Clone, Debug, PartialEq)]
pub struct Day {
    /// Left edge (px); the column is [`Layout::px_per_day`] wide.
    pub x: f64,
    /// Days since [`Layout::origin`].
    pub index: i64,
    /// Day of the month, 1..=31.
    pub day: u32,
    /// 0 = Monday … 6 = Sunday.
    pub weekday: u32,
    /// Its number, when the zoom leaves room for it.
    pub label: Option<String>,
}

impl Day {
    pub fn is_weekend(&self) -> bool {
        self.weekday >= 5
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// The date at `x = LEFT`.
    pub origin: Timestamp,
    pub px_per_day: f64,
    pub width: f64,
    pub height: f64,
    pub lanes: Vec<Lane>,
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    /// Month starts.
    pub ticks: Vec<Tick>,
    /// Every day's column, when the zoom is at least [`CELLS_FROM`].
    pub days: Vec<Day>,
    /// Node width at this zoom: [`NODE_W`] rounded up to whole days.
    pub node_w: f64,
    /// The systems the nodes are colored by, in project order (no-system last), for a legend.
    pub systems: Vec<(String, [f32; 3])>,
    /// x of the current time (the 4D cursor).
    pub now: f64,
}

impl Layout {
    pub fn x_of(&self, t: Timestamp) -> f64 {
        LEFT + (t.0 - self.origin.0) as f64 / DAY as f64 * self.px_per_day
    }

    /// The date (whole days, UTC midnight) at `x`.
    pub fn date_at(&self, x: f64) -> Timestamp {
        let days = ((x - LEFT) / self.px_per_day).round() as i64;
        Timestamp(self.origin.0 + days * DAY)
    }

    /// Index (days since [`Layout::origin`]) of the day cell holding `t`.
    pub fn day_index(&self, t: Timestamp) -> i64 {
        (t.0 - self.origin.0).div_euclid(DAY)
    }

    pub fn node(&self, id: EntityId) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// The node whose box contains `(x, y)`.
    pub fn node_at(&self, x: f64, y: f64) -> Option<&Node> {
        self.nodes
            .iter()
            .find(|n| x >= n.x && x <= n.x + n.w && y >= n.y && y <= n.y + NODE_H)
    }
}

fn curve(a: (f64, f64), b: (f64, f64)) -> (String, (f64, f64)) {
    let dx = ((b.0 - a.0).abs() * 0.5).max(36.0);
    let (c1, c2) = ((a.0 + dx, a.1), (b.0 - dx, b.1));
    let path = format!(
        "M{:.1},{:.1} C{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}",
        a.0, a.1, c1.0, c1.1, c2.0, c2.1, b.0, b.1
    );
    // Cubic Bézier at t = 1/2.
    let mid = (
        (a.0 + 3.0 * c1.0 + 3.0 * c2.0 + b.0) / 8.0,
        (a.1 + 3.0 * c1.1 + 3.0 * c2.1 + b.1) / 8.0,
    );
    (path, mid)
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `"Jul 19"`.
pub fn short_date(t: Timestamp) -> String {
    let (_, m, d) = civil(t);
    format!("{} {d}", MONTHS[m as usize - 1])
}

pub fn layout(engine: &Engine, px_per_day: f64) -> Layout {
    let scene = engine.scene();
    let px_per_day = px_per_day.clamp(1.0, 200.0).round();
    let node_w = (NODE_W / px_per_day).ceil() * px_per_day;
    // Lanes in outline order: each group with entities of its own, then the ungrouped.
    let mut lane_order: Vec<Option<GroupId>> = Vec::new();
    let mut entity_lane: HashMap<EntityId, Option<GroupId>> = HashMap::new();
    for row in describe::outline(engine) {
        if let describe::OutlineRow::Entity { row, .. } = row {
            let g = scene
                .get(row.id)
                .and_then(|e| e.group)
                .filter(|g| scene.group(*g).is_some());
            if !lane_order.contains(&g) {
                lane_order.push(g);
            }
            entity_lane.insert(row.id, g);
        }
    }
    if let Some(i) = lane_order.iter().position(Option::is_none) {
        let ungrouped = lane_order.remove(i);
        lane_order.push(ungrouped);
    }

    let starts: Vec<Timestamp> = scene
        .entities()
        .iter()
        .filter_map(|e| e.lifespan.start)
        .collect();
    let first = starts.iter().min().copied().unwrap_or(engine.time());
    let last = starts.iter().max().copied().unwrap_or(first);
    let origin = Timestamp((first.0.div_euclid(DAY) - 3) * DAY);
    let mut out = Layout {
        origin,
        px_per_day,
        width: 0.0,
        height: 0.0,
        lanes: Vec::new(),
        nodes: Vec::new(),
        links: Vec::new(),
        ticks: Vec::new(),
        days: Vec::new(),
        node_w,
        systems: Vec::new(),
        now: 0.0,
    };
    let system_of = |e: &basil_core::Entity| -> (Option<String>, [f32; 3]) {
        let name = e.text(basil_core::props::SYSTEM).map(str::to_string);
        let color = name
            .as_deref()
            .and_then(|n| scene.system(n))
            .map_or(NO_SYSTEM_COLOR, |s| s.color);
        (name, color)
    };

    let order: HashMap<EntityId, usize> = scene
        .installation_order()
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id, i))
        .collect();
    let mut y = RULER_H;
    for group in lane_order {
        let mut members: Vec<_> = scene
            .entities()
            .iter()
            .filter(|e| entity_lane.get(&e.id) == Some(&group))
            .collect();
        members.sort_by_key(|e| order[&e.id]);
        // Pack nodes into rows: each goes in the first row with room at its date.
        let mut rows: Vec<f64> = Vec::new();
        let lane = out.lanes.len();
        for e in members {
            let x = e.lifespan.start.map_or(LEFT, |t| out.x_of(t));
            // Nodes sit edge to edge on the grid, never overlapping.
            let row = match rows.iter().position(|right| *right <= x) {
                Some(r) => r,
                None => {
                    rows.push(f64::MIN);
                    rows.len() - 1
                }
            };
            rows[row] = x + node_w;
            let (system, color) = system_of(e);
            out.nodes.push(Node {
                id: e.id,
                x,
                y: y + LANE_TOP + row as f64 * ROW,
                w: node_w,
                name: e.name.clone(),
                date: e.lifespan.start.map_or(String::new(), describe::date),
                short_date: e.lifespan.start.map_or(String::new(), short_date),
                system,
                color,
                status: Status::of(e, engine.time()),
                lane,
                hidden: engine.is_hidden(e.id),
            });
        }
        let height = LANE_TOP + rows.len() as f64 * ROW + LANE_BOTTOM;
        out.lanes.push(Lane {
            group,
            title: group
                .and_then(|g| scene.group_label(g))
                .unwrap_or_else(|| "Ungrouped".into()),
            y,
            height,
            rows: rows.len(),
        });
        y += height;
    }

    let positions: HashMap<EntityId, usize> = out
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id, i))
        .collect();
    for e in scene.entities() {
        for p in &e.predecessors {
            if let (Some(&a), Some(&b)) = (positions.get(&p.id), positions.get(&e.id)) {
                let (from, to) = (&out.nodes[a], &out.nodes[b]);
                let (path, mid) = curve(from.out_port(), to.in_port());
                let same = |x: &Node, y: &Node| match (&x.system, &y.system) {
                    (Some(p), Some(q)) => p.trim().eq_ignore_ascii_case(q.trim()),
                    _ => false,
                };
                let color = (same(from, to) && from.color != NO_SYSTEM_COLOR).then_some(from.color);
                out.links.push(Link {
                    from: p.id,
                    to: e.id,
                    lag: p.lag,
                    path,
                    mid,
                    color,
                });
            }
        }
    }

    // Ruler: month starts, plus Mondays when there's room for them.
    let end = Timestamp(last.0 + 30 * DAY);
    let (mut yr, mut mo, _) = civil(origin);
    loop {
        let t = Timestamp(days_from_civil(yr, mo, 1) * DAY);
        if t > end {
            break;
        }
        if t >= origin {
            out.ticks.push(Tick {
                x: out.x_of(t),
                label: format!("{} {yr}", MONTHS[mo as usize - 1]),
                major: true,
            });
        }
        (yr, mo) = if mo == 12 { (yr + 1, 1) } else { (yr, mo + 1) };
    }
    if px_per_day >= CELLS_FROM {
        let first = origin.0.div_euclid(DAY);
        for index in 0..=(end.0.div_euclid(DAY) - first) {
            let t = Timestamp((first + index) * DAY);
            let (_, _, day) = civil(t);
            // 1970-01-01 was a Thursday.
            let weekday = (first + index + 3).rem_euclid(7) as u32;
            let numbered =
                px_per_day >= NUMBERED_FROM || (weekday == 0 && px_per_day * 7.0 >= 28.0);
            out.days.push(Day {
                x: out.x_of(t),
                index,
                day,
                weekday,
                label: numbered.then(|| day.to_string()),
            });
        }
    }
    // The legend: systems in project order, as used.
    for s in scene.systems() {
        let named = |n: &Node| {
            n.system
                .as_deref()
                .is_some_and(|x| x.trim().eq_ignore_ascii_case(&s.name))
        };
        if out.nodes.iter().any(named) {
            out.systems.push((s.name.clone(), s.color));
        }
    }
    if out.nodes.iter().any(|n| n.color == NO_SYSTEM_COLOR) {
        out.systems.push(("No system".into(), NO_SYSTEM_COLOR));
    }
    out.now = out.x_of(engine.time());
    let right = out.nodes.iter().map(|n| n.x + n.w).fold(0.0, f64::max);
    out.width = right.max(out.x_of(end)) + 40.0;
    out.height = y + 12.0;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use basil_core::Command;

    fn sample() -> Engine {
        let p = basil_sample::reference_project(glam::DVec3::ZERO);
        let mut e = Engine::new();
        e.dispatch(&Command::UpsertGroups { groups: p.groups })
            .unwrap();
        e.dispatch(&Command::UpsertEntities {
            entities: p.entities,
        })
        .unwrap();
        e
    }

    #[test]
    fn every_entity_is_a_node_in_its_groups_lane() {
        let e = sample();
        let l = layout(&e, PX_PER_DAY);
        assert_eq!(l.nodes.len(), e.scene().len());
        assert_eq!(
            l.links.len(),
            e.scene()
                .entities()
                .iter()
                .map(|x| x.predecessors.len())
                .sum::<usize>()
        );
        for n in &l.nodes {
            let lane = &l.lanes[n.lane];
            let entity = e.scene().get(n.id).unwrap();
            assert_eq!(lane.group, entity.group);
            assert!(
                n.y >= lane.y && n.y + NODE_H <= lane.y + lane.height,
                "{} leaves its lane",
                n.name
            );
            if let Some(t) = entity.lifespan.start {
                assert_eq!(n.x, l.x_of(t), "x is the install date");
                assert_eq!(l.date_at(n.x), t);
            }
        }
        assert_eq!(l.lanes[0].title, "Substructure");
        assert!(l.lanes.iter().any(|x| x.title == "Level 2 › Services"));
    }

    #[test]
    fn nodes_sit_on_a_grid_of_day_cells_colored_by_system() {
        let e = sample();
        let l = layout(&e, 17.6);
        assert_eq!(l.px_per_day, 18.0, "whole pixels per day");
        assert_eq!(l.node_w % l.px_per_day, 0.0, "nodes span whole days");
        assert!(l.node_w >= NODE_W);
        // One column per day, edge to edge.
        for w in l.days.windows(2) {
            assert_eq!(w[1].x - w[0].x, l.px_per_day);
            assert_eq!(w[1].index, w[0].index + 1);
            assert_eq!(w[1].weekday, (w[0].weekday + 1) % 7);
        }
        let monday = l
            .days
            .iter()
            .find(|d| l.date_at(d.x) == Timestamp(days_from_civil(2027, 3, 1) * DAY))
            .expect("1 March 2027 is on the grid");
        assert_eq!(
            (monday.weekday, monday.day),
            (0, 1),
            "1 March 2027 is a Monday"
        );
        assert!(
            l.days.iter().all(|d| d.label.is_some()),
            "numbered at this zoom"
        );
        for n in &l.nodes {
            let lane = &l.lanes[n.lane];
            // Centered in its row.
            let row = (n.y - lane.y - LANE_TOP - (ROW - NODE_H) * 0.5) / ROW;
            assert!(
                (row - row.round()).abs() < 1e-9 && row >= 0.0,
                "{} is off its row",
                n.name
            );
            if let Some(t) = e.scene().get(n.id).unwrap().lifespan.start {
                let cell = &l.days[l.day_index(t) as usize];
                assert_eq!(n.x, cell.x, "{} starts on its install day's cell", n.name);
            }
            let want = n
                .system
                .as_deref()
                .and_then(|s| e.scene().system(s))
                .map_or(NO_SYSTEM_COLOR, |s| s.color);
            assert_eq!(n.color, want, "{}", n.name);
        }
        // Rows are flush: a lane's nodes sit exactly on its row lines.
        assert_eq!(ROW, NODE_H);
        // Links within one system carry its color; links across systems are neutral.
        let node = |id| l.node(id).unwrap();
        let mut within = 0;
        for k in &l.links {
            let (a, b) = (node(k.from), node(k.to));
            let shared = a.system.is_some() && a.system == b.system && a.color != NO_SYSTEM_COLOR;
            assert_eq!(
                k.color,
                shared.then_some(a.color),
                "{} → {}",
                a.name,
                b.name
            );
            within += shared as usize;
            assert_eq!(
                k.path.split(' ').next().unwrap(),
                format!("M{:.1},{:.1}", a.out_port().0, a.out_port().1),
                "links leave from the dot"
            );
        }
        assert!(
            within > 0 && within < l.links.len(),
            "{within} of {}",
            l.links.len()
        );
        // The legend lists the systems in use, in project order.
        let names: Vec<&str> = l.systems.iter().map(|(n, _)| n.as_str()).collect();
        assert!(
            names.contains(&"Structural") && names.contains(&"HVAC"),
            "{names:?}"
        );
        let order: Vec<&str> = e
            .scene()
            .systems()
            .iter()
            .map(|s| s.name.as_str())
            .filter(|s| names.contains(s))
            .collect();
        assert_eq!(&names[..order.len()], &order[..]);
        // Zoomed far out: months only, no cells.
        let far = layout(&e, 2.0);
        assert!(far.days.is_empty() && !far.ticks.is_empty());
        let mid = layout(&e, 8.0);
        assert!(
            mid.days
                .iter()
                .all(|d| d.label.is_some() == (d.weekday == 0)),
            "Mondays"
        );
        assert_eq!(
            short_date(Timestamp(days_from_civil(2027, 7, 19) * DAY)),
            "Jul 19"
        );
    }

    #[test]
    fn nodes_never_overlap_and_lanes_stack() {
        let l = layout(&sample(), PX_PER_DAY);
        for w in l.lanes.windows(2) {
            assert!((w[0].y + w[0].height - w[1].y).abs() < 1e-9);
        }
        for (i, a) in l.nodes.iter().enumerate() {
            for b in &l.nodes[i + 1..] {
                let apart = a.x + a.w <= b.x
                    || b.x + b.w <= a.x
                    || a.y + NODE_H <= b.y
                    || b.y + NODE_H <= a.y;
                assert!(apart, "{} overlaps {}", a.name, b.name);
            }
        }
        assert!(l.ticks.iter().any(|t| t.major && t.label == "Mar 2027"));
        let hit = &l.nodes[5];
        assert_eq!(
            l.node_at(hit.x + 3.0, hit.y + 3.0).map(|n| n.id),
            Some(hit.id)
        );
    }
}
