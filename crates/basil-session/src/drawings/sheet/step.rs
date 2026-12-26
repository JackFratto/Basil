//! The sheet of one phase: its plans, what changes, notes and legend.

use super::{ACCENT, FAINT, GREY, Sketch, colors, day, feet, plural, scale, span};
use crate::Kind;
use crate::annotate::format_length;
use crate::describe::money;
use crate::drawings::Drawings;
use crate::drawings::check::PARTS;
use crate::drawings::outline::P2;
use crate::drawings::page::{At, BLACK, Hatch, Item, Look, Pen, WHITE, fit, width, wrap};
use crate::drawings::plan::{self, Drawn, Plan, flat};
use crate::drawings::steps::{Half, Part, Step, between};
use crate::drawings::table::Row;
use basil_core::schedule::DAY;
use basil_core::{EntityId, Lifespan, Timestamp};

impl Sketch<'_> {
    pub(super) fn step(&mut self, index: usize, half: Half, foot: f64) {
        let k = self.k;
        let set = self.set;
        let step = &set.steps[index];
        let (plans, more) = set.plans(index, half);
        let [x, y] = self.min;

        // Across the top: which phase this is and when.
        self.badge([x + 9.0 * k, y + 9.0 * k], index);
        let label = self.step_label(index).to_uppercase();
        self.text([x + 15.0 * k, y + 6.4 * k], label, 2.3)
            .color(GREY);
        let room = self.column - x - 100.0 * k;
        let name = fit(&half.title(&step.name), 6.0 * k, true, room);
        self.text([x + 15.0 * k, y + 12.8 * k], name, 6.0).bold();
        let right = self.column - 6.0 * k;
        self.text([right, y + 7.0 * k], span(step.from, step.to), 3.6)
            .bold()
            .right();
        let mut when = plural(step.days() as usize, "day");
        if let [first, rest @ ..] = &step.after[..] {
            when = format!("{when}, after {first}");
            if !rest.is_empty() {
                when = format!("{when} and {}", plural(rest.len(), "other phase"));
            }
        }
        self.text(
            [right, y + 12.0 * k],
            fit(&when, 2.6 * k, false, 90.0 * k),
            2.6,
        )
        .color(GREY)
        .right();
        let head = y + 16.5 * k;
        let thin = Pen::new(BLACK, 0.25 * k);
        self.page.line([x, head], [self.column, head], thin);

        // Along the foot: when it is in the program.
        let strip = self.max[1] - 14.0 * k;
        self.page.line([x, strip], [self.column, strip], thin);
        self.strip(index, strip);

        let notes = keynotes(set, step, &plans);
        self.plans(&plans, &notes, [x, head], [self.column - x, strip - head]);

        self.column((index, half), &plans, &notes, &more, foot);
    }

    /// The program in small, with one step picked out.
    fn strip(&mut self, index: usize, top: f64) {
        let k = self.k;
        let steps = &self.set.steps;
        let (first, last) = steps
            .iter()
            .fold((steps[0].from, steps[0].to), |(a, b), s| {
                (a.min(s.from), b.max(s.to))
            });
        let (left, right) = (self.min[0] + 26.0 * k, self.column - 26.0 * k);
        self.text([self.min[0] + 6.0 * k, top + 8.2 * k], day(first), 2.2)
            .color(GREY);
        self.text([self.column - 6.0 * k, top + 8.2 * k], day(last), 2.2)
            .color(GREY)
            .right();
        // Steps that overlap go on lines of their own.
        let mut lanes: Vec<Timestamp> = Vec::new();
        let places: Vec<usize> = steps
            .iter()
            .map(|s| {
                let free = lanes.iter().position(|end| *end < s.from);
                let lane = free.unwrap_or(lanes.len());
                if free.is_none() {
                    lanes.push(s.to);
                }
                lanes[lane] = s.to;
                lane
            })
            .collect();
        let row = (10.0 * k / lanes.len() as f64).min(4.0 * k);
        let y0 = top + 7.0 * k - row * lanes.len() as f64 * 0.5;
        let total = between(first, last) + DAY as f64;
        let at = |t: Timestamp| left + between(first, t) / total * (right - left);
        for (i, step) in steps.iter().enumerate() {
            let on = i == index;
            let from = at(step.from);
            let to = at(Timestamp(step.to.0.saturating_add(DAY))).max(from + 0.6 * k);
            let color = match (on, self.mono()) {
                (true, true) => BLACK,
                (true, false) => ACCENT,
                (false, _) => FAINT,
            };
            let y = y0 + row * places[i] as f64;
            self.page
                .rect([from, y], [to - from, row * 0.8], Look::fill(color));
            if row > 2.6 * k && to - from > 4.0 * k {
                let color = if on { WHITE } else { GREY };
                let base = y + row * 0.4 + 0.75 * k;
                self.text([(from + to) * 0.5, base], (i + 1).to_string(), 2.1)
                    .color(color)
                    .middle();
            }
        }
    }

    /// The plans side by side at one scale, in the box from `at`.
    fn plans(&mut self, plans: &[Plan], notes: &[Keynote], at: At, size: [f64; 2]) {
        if plans.is_empty() {
            return;
        }
        let k = self.k;
        let set = self.set;
        let real = [set.frame.size().x, set.frame.size().y];
        // Room for the dimensions, the edge of a work area and the title of each.
        let (side, below) = (12.0 * k, 21.0 * k);
        let fit_in = |columns: usize| {
            let rows = plans.len().div_ceil(columns);
            let cell = [size[0] / columns as f64, size[1] / rows as f64];
            let (w, h) = (cell[0] - side * 2.0, cell[1] - below - 6.0 * k);
            (columns, cell, (real[0] / w).max(real[1] / h) * 1000.0)
        };
        let layouts = (1..=plans.len()).map(fit_in);
        let best = layouts.min_by(|a, b| a.2.total_cmp(&b.2));
        let Some((columns, cell, ratio)) = best else {
            return;
        };
        let (scale, label) = scale(ratio, self.us());
        let per_meter = 1000.0 / scale;
        let middle = set.frame.center();
        for (i, plan) in plans.iter().enumerate() {
            let corner = [
                at[0] + cell[0] * (i % columns) as f64,
                at[1] + cell[1] * (i / columns) as f64,
            ];
            let center = [
                corner[0] + cell[0] * 0.5,
                corner[1] + (cell[1] - below + 6.0 * k) * 0.5,
            ];
            let to_page = |p: P2| {
                [
                    center[0] + (p[0] - middle.x) * per_meter,
                    center[1] - (p[1] - middle.y) * per_meter,
                ]
            };
            let clip = Item::Clip {
                at: [corner[0] + 1.0 * k, corner[1] + 1.0 * k],
                size: [cell[0] - 2.0 * k, cell[1] - below + 11.0 * k],
            };
            self.page.items.push(clip);
            self.plan(plan, &to_page, per_meter);
            self.page.items.push(Item::Unclip);
            self.dimensions(plan, &to_page, plan::AROUND * per_meter + 4.5 * k);
            self.bubbles(plan, notes, &to_page);

            let base = corner[1] + cell[1] - 5.0 * k;
            let left = corner[0] + 9.0 * k;
            let name = fit(&set.floors[plan.floor].name, 3.6 * k, true, cell[0] * 0.5);
            let end = left + width(&name, 3.6 * k, true);
            self.text([left, base], name, 3.6).bold();
            self.page.line(
                [left, base + 1.3 * k],
                [end, base + 1.3 * k],
                Pen::new(BLACK, 0.35 * k),
            );
            let paper = set.options.paper.label();
            self.text([end + 4.0 * k, base], format!("{label} on {paper}"), 2.6)
                .color(GREY);
            if i + 1 == plans.len() {
                let right = corner[0] + cell[0] - 9.0 * k;
                self.north([right, base - 4.0 * k]);
                self.scale_bar([right - 10.0 * k, base], per_meter);
            }
        }
    }

    fn plan(&mut self, plan: &Plan, to_page: &dyn Fn(P2) -> At, per_meter: f64) {
        let k = self.k;
        let mono = self.mono();
        let place = |loops: &[Vec<P2>]| -> Vec<Vec<At>> {
            let points = |l: &Vec<P2>| l.iter().map(|p| to_page(*p)).collect();
            loops.iter().map(points).collect()
        };
        for d in &plan.drawn {
            let below = place(&d.seen);
            if !below.is_empty() {
                self.page.shape(below, seen(d, mono, k));
            }
            if !d.cut.is_empty() {
                self.page.shape(place(&d.cut), cut(d, mono, k));
            }
        }
        for d in plan.drawn.iter().filter(|d| !d.over.is_empty()) {
            let pen = over_pen(d.part, mono, k);
            self.page.shape(place(&d.over), Look::line(pen));
        }
        for (center, reach) in &plan.cranes {
            let look = Look::line(reach_pen(mono, k));
            self.page.circle(to_page(*center), reach * per_meter, look);
        }
        for area in &plan.work_areas {
            let area = place(std::slice::from_ref(area));
            self.page.shape(area, Look::line(work_pen(mono, k)));
        }
        self.room_names(plan, to_page);
    }

    /// The name of each room, where no line runs through it if there is such a place.
    fn room_names(&mut self, plan: &Plan, to_page: &dyn Fn(P2) -> At) {
        let k = self.k;
        let mut lines: Vec<[At; 2]> = Vec::new();
        for d in &plan.drawn {
            // What is only below, such as the floor, is fine to write on.
            let below = d.part != Part::Existing && !flat(d.kind);
            let seen = if below { &d.seen[..] } else { &[] };
            for points in d.cut.iter().chain(&d.over).chain(seen) {
                let all = points.iter().map(|p| to_page(*p));
                let bounds = all.fold([[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]], |b, p| {
                    [
                        [b[0][0].min(p[0]), b[0][1].min(p[1])],
                        [b[1][0].max(p[0]), b[1][1].max(p[1])],
                    ]
                });
                lines.push(bounds);
            }
        }
        for (name, [min, max]) in &plan.rooms {
            let (a, b) = (to_page(*min), to_page(*max));
            let half = width(name, 2.3 * k, false) * 0.5 + 0.6 * k;
            let at = |[across, down]: [f64; 2]| {
                [a[0] + (b[0] - a[0]) * across, b[1] + (a[1] - b[1]) * down]
            };
            let clear = |[x, y]: &At| {
                let (left, right) = (x - half, x + half);
                let (top, foot) = (y - 2.3 * k, y + 0.9 * k);
                left > a[0]
                    && right < b[0]
                    && !lines.iter().any(|[min, max]| {
                        min[0] < right && max[0] > left && min[1] < foot && max[1] > top
                    })
            };
            // The middle first, then ever farther from it.
            let mut places: Vec<[f64; 2]> = Vec::new();
            for across in [0.5, 0.35, 0.65, 0.25, 0.75] {
                places.extend([0.5, 0.35, 0.65, 0.2, 0.8].map(|down| [across, down]));
            }
            places.sort_by(|p, q| {
                let far = |p: &[f64; 2]| (p[0] - 0.5).abs() + (p[1] - 0.5).abs();
                far(p).total_cmp(&far(q))
            });
            let place = places.into_iter().map(at).find(clear);
            self.text(place.unwrap_or_else(|| at([0.5; 2])), name.as_str(), 2.3)
                .color(GREY)
                .middle();
        }
    }

    /// How wide and deep the building is by then, `away` from it: outside any work area.
    fn dimensions(&mut self, plan: &Plan, to_page: &dyn Fn(P2) -> At, away: f64) {
        let k = self.k;
        let Some([min, max]) = plan.building() else {
            return;
        };
        let write = |m: f64| {
            if self.set.options.paper.is_us() {
                feet(m)
            } else {
                format_length(m)
            }
        };
        let (wide, deep) = (write(max[0] - min[0]), write(max[1] - min[1]));
        let (low, high) = (to_page(min), to_page(max));
        let pen = Pen::new([90; 3], 0.15 * k);
        // Past the site fence and the scaffold too.
        let outer = to_page([self.set.frame.min.x, self.set.frame.min.y]);
        let y = (low[1] + away).max(outer[1] + 4.5 * k);
        let x = (low[0] - away).min(outer[0] - 4.5 * k);
        let tick = 0.9 * k;
        let slash = |[x, y]: At| vec![[x - tick, y + tick], [x + tick, y - tick]];
        self.page.lines(
            vec![
                vec![[low[0], y], [high[0], y]],
                vec![[x, low[1]], [x, high[1]]],
                slash([low[0], y]),
                slash([high[0], y]),
                slash([x, low[1]]),
                slash([x, high[1]]),
            ],
            pen,
        );
        self.text([(low[0] + high[0]) * 0.5, y - 0.9 * k], wide, 2.3)
            .middle();
        self.text([x - 0.9 * k, (low[1] + high[1]) * 0.5], deep, 2.3)
            .middle()
            .upwards();
    }

    /// The number of each note beside the element it is on.
    fn bubbles(&mut self, plan: &Plan, notes: &[Keynote], to_page: &dyn Fn(P2) -> At) {
        let k = self.k;
        let radius = 2.5 * k;
        let mut taken: Vec<(usize, At)> = Vec::new();
        for d in &plan.drawn {
            let Some(n) = notes.iter().position(|n| n.on.contains(&d.id)) else {
                continue;
            };
            let from = to_page(d.center);
            let near = |a: At, b: At, r: f64| (a[0] - b[0]).hypot(a[1] - b[1]) < r;
            // Panels in a row with the same note need it once.
            if taken
                .iter()
                .any(|(m, at)| *m == n && near(*at, from, 22.0 * k))
            {
                continue;
            }
            let spots = [(1.0, -1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
            let spots = [6.0, 10.0]
                .into_iter()
                .flat_map(|r| spots.map(|(x, y)| [from[0] + x * r * k, from[1] + y * r * k]));
            let free = |at: &At| taken.iter().all(|(_, t)| !near(*t, *at, radius * 2.2));
            let Some(at) = spots.into_iter().find(free) else {
                continue;
            };
            taken.push((n, at));
            self.page.line(from, at, Pen::new(BLACK, 0.18 * k));
            self.page.circle(from, 0.5 * k, Look::fill(BLACK));
            self.bubble(at, n, radius);
        }
    }

    fn bubble(&mut self, at: At, n: usize, radius: f64) {
        let k = self.k;
        self.page.circle(
            at,
            radius,
            Look::fill(WHITE).with(Pen::new(BLACK, 0.25 * k)),
        );
        self.text([at[0], at[1] + 0.9 * k], (n + 1).to_string(), 2.5)
            .bold()
            .middle();
    }

    fn north(&mut self, [x, y]: At) {
        let k = self.k;
        let pen = Pen::new(BLACK, 0.2 * k);
        self.page.circle([x, y], 4.0 * k, Look::line(pen));
        let tip = [x, y - 4.0 * k];
        let half = |side: f64| vec![vec![tip, [x + side * k, y + 2.6 * k], [x, y + 1.4 * k]]];
        self.page.shape(half(2.0), Look::fill(BLACK));
        self.page.shape(half(-2.0), Look::fill(WHITE).with(pen));
        self.text([x, y - 5.0 * k], "N", 2.6).bold().middle();
    }

    /// Four lengths of a round number, ending at `right`.
    fn scale_bar(&mut self, [right, y]: At, per_meter: f64) {
        let k = self.k;
        let (unit, name) = if self.us() {
            (0.3048, "ft")
        } else {
            (1.0, "m")
        };
        let most = 9.0 * k / (per_meter * unit);
        let round = [
            0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0,
        ];
        let step = round.into_iter().rfind(|s| *s <= most).unwrap_or(0.1);
        let wide = step * unit * per_meter;
        let left = right - wide * 4.0;
        for i in 0..4 {
            let color = if i % 2 == 0 { BLACK } else { WHITE };
            self.page.rect(
                [left + wide * f64::from(i), y - 1.4 * k],
                [wide, 1.4 * k],
                Look::fill(color).with(Pen::new(BLACK, 0.15 * k)),
            );
        }
        for i in [0, 2, 4] {
            let value = step * f64::from(i);
            let text = if i == 4 {
                format!("{value} {name}")
            } else {
                value.to_string()
            };
            self.text([left + wide * f64::from(i), y - 2.4 * k], text, 2.0)
                .middle();
        }
    }

    // -------------------------------------------------------------- a phase's column

    fn column(
        &mut self,
        (index, half): (usize, Half),
        plans: &[Plan],
        notes: &[Keynote],
        more: &[&str],
        foot: f64,
    ) {
        let k = self.k;
        let set = self.set;
        let step = &set.steps[index];
        let (left, right) = (self.column + 4.0 * k, self.max[0] - 4.0 * k);
        let wide = right - left;
        let top = self.min[1];
        let tall = 58.0 * k;
        self.picture(
            Some((index, half)),
            [self.column + 1.0 * k, top + 1.0 * k],
            [self.max[0] - self.column - 2.0 * k, tall],
        );
        let mut y = top + tall + 3.0 * k;
        let end = self.key(plans, foot);

        // Notes are why the drawing is read, so they get their room before the quantities do.
        let mut written: Vec<(Option<usize>, String)> = Vec::new();
        for line in wrap(&step.note, 2.6 * k, wide) {
            written.push((None, line));
        }
        if !more.is_empty() {
            let text = format!("There is also work on {}.", more.join(", "));
            written.extend(wrap(&text, 2.6 * k, wide).into_iter().map(|l| (None, l)));
        }
        for (n, note) in notes.iter().enumerate() {
            for (i, line) in wrap(&note.text, 2.6 * k, wide - 7.0 * k)
                .into_iter()
                .enumerate()
            {
                let number = if i == 0 { n } else { usize::MAX };
                written.push((Some(number), line));
            }
        }
        let line = 4.1 * k;
        let heading = 9.0 * k;
        let mut rows = set.quantities(index);
        rows.retain(|r| half.counts(r.part));
        let least = heading + line * rows.len().min(4) as f64 + 5.0 * k;
        let room = ((end - y - least - heading) / line).max(0.0) as usize;
        let cut_short = written.len() > room;
        written.truncate(if cut_short {
            room.saturating_sub(1)
        } else {
            room
        });
        let notes_tall = if written.is_empty() {
            0.0
        } else {
            heading + line * (written.len() + usize::from(cut_short)) as f64
        };

        y = self.quantities(index, &rows, y, end - notes_tall);
        if !written.is_empty() {
            y = self.heading(y + 1.0 * k, "NOTES");
            for (number, text) in written {
                match number {
                    None => {
                        self.text([left, y], text, 2.6);
                    }
                    Some(n) => {
                        if n != usize::MAX {
                            self.bubble([left + 2.0 * k, y - 0.9 * k], n, 1.8 * k);
                        }
                        self.text([left + 7.0 * k, y], text, 2.6);
                    }
                }
                y += line;
            }
            if cut_short {
                self.text([left, y], "The rest doesn’t fit on this sheet.", 2.4)
                    .color(GREY);
            }
        }
    }

    /// The table of what changes, from `y` down to `end` at most. Returns where it stops.
    fn quantities(&mut self, index: usize, rows: &[Row], y: f64, end: f64) -> f64 {
        let k = self.k;
        let (left, right) = (self.column + 4.0 * k, self.max[0] - 4.0 * k);
        let mut y = self.heading(y, "WHAT CHANGES");
        let line = 3.8 * k;
        // What the new work costs isn't what the removal does.
        let goes_in = rows.iter().any(|r| !r.part.comes_out());
        let total = self.set.cost(index).filter(|_| goes_in);
        let mut part = None;
        let last = end - if total.is_some() { 6.0 * k } else { 0.0 };
        for (i, row) in rows.iter().enumerate() {
            let starts = part != Some(row.part);
            let needs = line * if starts { 2.0 } else { 1.0 };
            let more = rows.len() - i;
            // Keep a line to say what is missing.
            if y + needs > last && more > 1 {
                let text = format!("and {} in the table", plural(more, "more line"));
                self.text([left, y], text, 2.4).color(GREY);
                y += line;
                break;
            }
            if starts {
                part = Some(row.part);
                let name = row.part.label().to_uppercase();
                let color = colors(row.part, self.mono()).line;
                self.text([left, y], name, 2.1).bold().color(color);
                y += line * 0.95;
            }
            self.text([left + 7.0 * k, y], row.count.to_string(), 2.5)
                .right();
            let cost = row.cost.as_ref().map(|(n, c)| money(*n, c));
            let quantity = row.quantity.as_ref().map(|(n, unit)| {
                let n = if *n >= 100.0 {
                    crate::describe::thousands(*n)
                } else {
                    let s = format!("{n:.1}");
                    s.trim_end_matches(".0").to_string()
                };
                format!("{n} {unit}")
            });
            let mut name = row.kind.label().to_string();
            if !row.material.is_empty() {
                name = format!("{name}, {}", row.material);
            }
            let name = fit(&name, 2.5 * k, false, 42.0 * k);
            self.text([left + 9.0 * k, y], name, 2.5);
            self.text([right - 17.0 * k, y], quantity.unwrap_or_default(), 2.3)
                .color(GREY)
                .right();
            self.text([right, y], cost.unwrap_or_default(), 2.3).right();
            y += line;
        }
        if let Some((cost, currency)) = total {
            self.page.line(
                [left, y - 2.2 * k],
                [right, y - 2.2 * k],
                Pen::new(FAINT, 0.18 * k),
            );
            self.text([left + 9.0 * k, y + 1.4 * k], "Cost of this work", 2.5)
                .bold();
            self.text([right, y + 1.4 * k], money(cost, &currency), 2.5)
                .bold()
                .right();
            y += 6.0 * k;
        }
        y
    }

    /// The legend for the plans on a sheet.
    fn key(&mut self, plans: &[Plan], foot: f64) -> f64 {
        let drawn = || plans.iter().flat_map(|p| &p.drawn);
        let parts: Vec<Part> = PARTS
            .into_iter()
            .filter(|part| drawn().any(|d| d.part == *part))
            .collect();
        let mut lines = Vec::new();
        if plans.iter().any(|p| !p.work_areas.is_empty()) {
            lines.push(Sign::WorkArea);
        }
        if drawn().any(|d| !d.over.is_empty()) {
            lines.push(Sign::Overhead);
        }
        if plans.iter().any(|p| !p.cranes.is_empty()) {
            lines.push(Sign::Reach);
        }
        self.legend(foot, &parts, &lines)
    }

    /// What the colors and lines mean, on top of the title block. Returns where it starts.
    pub(super) fn legend(&mut self, foot: f64, parts: &[Part], lines: &[Sign]) -> f64 {
        let k = self.k;
        let mono = self.mono();
        let row = 5.2 * k;
        let rows = (parts.len() + lines.len()).div_ceil(2);
        let top = foot - 11.0 * k - row * rows as f64;
        let y = self.heading(top, "LEGEND") - 1.0 * k;
        let left = self.column + 4.0 * k;
        let half = (self.max[0] - self.column) * 0.5;
        let signs = parts.iter().map(|p| Sign::Part(*p));
        for (i, sign) in signs.chain(lines.iter().copied()).enumerate() {
            let at = [left + half * (i % 2) as f64, y + row * (i / 2) as f64];
            let size = [9.0 * k, 3.4 * k];
            let line = vec![[at[0], at[1] + 1.7 * k], [at[0] + 9.0 * k, at[1] + 1.7 * k]];
            let (name, pen) = match sign {
                Sign::Part(part) => {
                    let sample = Drawn::sample(part);
                    self.page.rect(at, size, seen(&sample, mono, k));
                    self.page
                        .rect(at, [2.6 * k, 3.4 * k], cut(&sample, mono, k));
                    (part.label(), None)
                }
                Sign::WorkArea => ("Work area", Some(work_pen(mono, k))),
                Sign::Overhead => ("Overhead", Some(over_pen(Part::New, mono, k))),
                Sign::Reach => ("Crane reach", Some(reach_pen(mono, k))),
            };
            if let Some(pen) = pen {
                self.page.lines(vec![line], pen);
            }
            self.text([at[0] + 11.0 * k, at[1] + 2.6 * k], name, 2.4);
        }
        top - 2.0 * k
    }
}

/// Something a legend explains.
#[derive(Clone, Copy)]
pub(super) enum Sign {
    Part(Part),
    WorkArea,
    Overhead,
    Reach,
}

fn work_pen(mono: bool, k: f64) -> Pen {
    let color = if mono { BLACK } else { [200, 40, 40] };
    Pen::new(color, 0.45 * k).dashed(&[4.0, 1.4, 0.8, 1.4])
}

fn over_pen(part: Part, mono: bool, k: f64) -> Pen {
    Pen::new(colors(part, mono).line, 0.2 * k).dashed(&[1.6, 0.9])
}

fn reach_pen(mono: bool, k: f64) -> Pen {
    let line = colors(Part::Temporary, mono).line;
    Pen::new(line, 0.3 * k).dashed(&[5.0, 1.2, 1.0, 1.2])
}

/// How an element looks below the cut.
fn seen(d: &Drawn, mono: bool, k: f64) -> Look {
    let c = colors(d.part, mono);
    let look = Look::fill(c.seen);
    let width = if d.part == Part::Existing { 0.1 } else { 0.22 };
    let pen = Pen::new(c.line, width * k);
    match d.part {
        Part::Removed => look.with(pen.dashed(&[1.4, 0.8])).hatched(Hatch {
            pen: Pen::new(c.line, 0.12 * k),
            gap: 1.8 * k,
            back: false,
        }),
        Part::Temporary | Part::TakenDown => {
            let pen = if d.part == Part::TakenDown {
                pen.dashed(&[1.4, 0.8])
            } else {
                pen
            };
            look.with(pen).hatched(Hatch {
                pen: Pen::new(c.line, 0.09 * k),
                gap: 1.5 * k,
                back: true,
            })
        }
        _ => look.with(pen),
    }
}

/// How an element looks where it is cut.
fn cut(d: &Drawn, mono: bool, k: f64) -> Look {
    let c = colors(d.part, mono);
    let opening = matches!(d.kind, Kind::Door | Kind::Window | Kind::CurtainWall);
    if d.part == Part::Removed {
        let pen = Pen::new(c.line, 0.35 * k).dashed(&[1.8, 0.8]);
        return Look::fill(WHITE).with(pen).hatched(Hatch {
            pen: Pen::new(c.line, 0.18 * k),
            gap: 1.0 * k,
            back: false,
        });
    }
    let width = if d.part == Part::Existing { 0.18 } else { 0.35 };
    let pen = Pen::new(c.line, width * k);
    if d.part == Part::TakenDown {
        return Look::fill(c.seen).with(pen.dashed(&[1.8, 0.8]));
    }
    Look::fill(if opening { WHITE } else { c.cut }).with(pen)
}

impl Drawn {
    /// Something to show a part's look in the legend.
    fn sample(part: Part) -> Drawn {
        Drawn {
            id: EntityId(0),
            part,
            kind: Kind::Wall,
            cut: Vec::new(),
            seen: Vec::new(),
            over: Vec::new(),
            top: 0.0,
            center: [0.0; 2],
        }
    }
}

/// A note, and the elements it is on.
struct Keynote {
    text: String,
    on: Vec<EntityId>,
}

/// The notes on what a sheet's plans show, each once. A note on something that goes in or comes
/// out is for then; one on what always stays is for every phase.
fn keynotes(set: &Drawings, step: &Step, plans: &[Plan]) -> Vec<Keynote> {
    let now = |d: &&Drawn| {
        let e = set.scene.get(d.id);
        d.part == Part::Temporary
            || e.is_some_and(|e| step.changes(e) || e.lifespan == Lifespan::default())
    };
    let mut ids: Vec<(EntityId, &str)> = plans
        .iter()
        .flat_map(|p| &p.drawn)
        .filter(now)
        .filter_map(|d| Some((d.id, set.note_on(d.id)?)))
        .collect();
    ids.sort_unstable();
    let mut notes: Vec<Keynote> = Vec::new();
    for (id, text) in ids {
        match notes.iter_mut().find(|n| n.text == text) {
            Some(note) => note.on.push(id),
            None => notes.push(Keynote {
                text: text.into(),
                on: vec![id],
            }),
        }
    }
    notes
}
