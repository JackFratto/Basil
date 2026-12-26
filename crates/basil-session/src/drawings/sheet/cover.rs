//! The cover and the storyboard: the whole program on a page.

use super::{ACCENT, FAINT, GREY, Sketch, phase_color, plural, span};
use crate::describe::{civil, days_from_civil, money};
use crate::drawings::Split;
use crate::drawings::check::PARTS;
use crate::drawings::page::{At, BLACK, Look, Pen, WHITE, fit, wrap};
use crate::drawings::steps::{Half, MONTHS, Part, between};
use basil_core::Timestamp;
use basil_core::schedule::DAY;

impl Sketch<'_> {
    pub(super) fn cover(&mut self, foot: f64) {
        let k = self.k;
        let set = self.set;
        let (x, top) = (self.min[0] + 8.0 * k, self.min[1]);
        let wide = self.column - self.min[0] - 16.0 * k;
        self.text(
            [x, top + 15.0 * k],
            fit(&set.title(), 9.0 * k, true, wide),
            9.0,
        )
        .bold();
        let (first, last) = set
            .steps
            .iter()
            .fold((set.steps[0].from, set.steps[0].to), |(a, b), s| {
                (a.min(s.from), b.max(s.to))
            });
        let what = format!(
            "Phase drawings. {} of work, {}.",
            match set.options.split {
                Split::Phases => plural(set.steps.len(), "phase"),
                Split::Months => plural(set.steps.len(), "month"),
                Split::Weeks => plural(set.steps.len(), "week"),
            },
            span(first, last)
        );
        self.text([x, top + 21.5 * k], what, 3.2).color(GREY);

        // The program at the foot, and the building in what is left.
        let count = set.steps.len();
        let most = ((self.max[1] - top) * 0.5 / (3.8 * k)) as usize;
        let shown = count.min(most);
        let row = (6.2 * k)
            .min((self.max[1] - top) * 0.42 / shown as f64)
            .max(3.8 * k);
        let table = self.max[1] - row * shown as f64 - 16.0 * k;
        self.picture(None, [x, top + 26.0 * k], [wide, table - top - 32.0 * k]);
        self.program(table, row, shown, first, last);

        // The column: what is in the set.
        let mut y = self.heading(top + 4.0 * k, "SHEETS");
        let right = self.max[0] - 4.0 * k;
        let from = self.column + 4.0 * k;
        let room = ((foot - y - 34.0 * k) / (4.4 * k)) as usize;
        for sheet in set.sheets.iter().take(room) {
            self.text([from, y], sheet.number.as_str(), 2.6).bold();
            let name = fit(&sheet.title, 2.6 * k, false, right - from - 14.0 * k);
            self.text([from + 14.0 * k, y], name, 2.6);
            y += 4.4 * k;
        }
        if set.sheets.len() > room {
            let more = format!("and {} more", set.sheets.len() - room);
            self.text([from, y], more, 2.6).color(GREY);
        }
        let mut y = foot - 30.0 * k;
        y = self.heading(y, "HOW TO READ THEM");
        let about = "Each sheet shows one phase from its first day to its last: what is there, \
                     what goes in, what comes out and what is only up meanwhile. Plans are cut \
                     1.2 m above the floor. Pictures leave out what is above the work, such \
                     as a roof.";
        let about = if self.us() {
            about.replace("1.2 m", "4 ft")
        } else {
            about.into()
        };
        for line in wrap(&about, 2.4 * k, right - from) {
            self.text([from, y], line, 2.4);
            y += 3.6 * k;
        }
    }

    /// The program as bars over months, from `y` down.
    fn program(&mut self, y: f64, row: f64, shown: usize, first: Timestamp, last: Timestamp) {
        let k = self.k;
        let set = self.set;
        let (x, right) = (self.min[0] + 8.0 * k, self.column - 8.0 * k);
        let (bars, end) = (x + 98.0 * k, right - 22.0 * k);
        let total = between(first, last).max(DAY as f64) + DAY as f64;
        let at = |t: Timestamp| bars + between(first, t) / total * (end - bars);
        let bottom = y + 6.0 * k + row * shown as f64;

        // A line at the start of each month, named where there is room.
        let (year, month, _) = civil(first);
        let mut named = f64::NEG_INFINITY;
        for i in 0..600 {
            let months = i64::from(month) - 1 + i;
            let (y0, m0) = (year + months / 12, (months % 12) as u32 + 1);
            let t = Timestamp(days_from_civil(y0, m0, 1).saturating_mul(DAY));
            if t > last {
                break;
            }
            let start = at(t.max(first));
            if t >= first {
                self.page.line(
                    [start, y + 4.6 * k],
                    [start, bottom],
                    Pen::new(FAINT, 0.18 * k),
                );
            }
            if start - named > 12.0 * k {
                let name = MONTHS[m0 as usize - 1];
                let name = name.get(..3).unwrap_or(name);
                let name = if m0 == 1 || i == 0 {
                    format!("{name} {y0}")
                } else {
                    name.into()
                };
                self.text([start, y + 3.2 * k], name, 2.2).color(GREY);
                named = start;
            }
        }
        self.text([x, y + 3.2 * k], "Phase", 2.2).color(GREY);
        self.text([x + 57.0 * k, y + 3.2 * k], "Dates", 2.2)
            .color(GREY);
        self.text([right, y + 3.2 * k], "Cost", 2.2)
            .right()
            .color(GREY);
        self.page.line(
            [x, y + 5.0 * k],
            [right, y + 5.0 * k],
            Pen::new(BLACK, 0.25 * k),
        );
        for (i, step) in set.steps.iter().take(shown).enumerate() {
            let base = y + 6.0 * k + row * (i as f64 + 0.5) + 1.0 * k;
            let color = phase_color(set, i);
            self.text([x, base], (i + 1).to_string(), 2.7).bold();
            let name = fit(&step.name, 2.7 * k, false, 48.0 * k);
            self.text([x + 7.0 * k, base], name, 2.7);
            self.text([x + 57.0 * k, base], span(step.from, step.to), 2.4)
                .color(GREY);
            let from = at(step.from);
            let to = at(Timestamp(step.to.0.saturating_add(DAY))).max(from + 0.8 * k);
            let bar = row * 0.5;
            let pen = Pen::new([70; 3], 0.18 * k);
            self.page.rect(
                [from, base - 1.0 * k - bar * 0.5],
                [to - from, bar],
                Look::fill(color).with(pen),
            );
            if let Some((cost, currency)) = set.cost(i) {
                self.text([right, base], money(cost, &currency), 2.4)
                    .right()
                    .color(GREY);
            }
        }
        if set.steps.len() > shown {
            let more = format!("and {} more", set.steps.len() - shown);
            self.text([x, bottom + 3.0 * k], more, 2.4).color(GREY);
        }
    }

    // -------------------------------------------------------------- the storyboard

    pub(super) fn story(&mut self, from: usize, to: usize, foot: f64) {
        let k = self.k;
        let set = self.set;
        let count = to - from;
        let [x, y] = self.min;
        // As many across as makes the pictures largest.
        let [wide, tall] = set.window.size;
        let largest = |columns: &usize| {
            let rows = count.div_ceil(*columns) as f64;
            let w = (self.column - x) / *columns as f64 - 6.0 * k;
            let h = (self.max[1] - y) / rows - 18.0 * k;
            (w / wide).min(h / tall)
        };
        let columns = (1..=count).max_by(|a, b| largest(a).total_cmp(&largest(b)));
        let columns = columns.unwrap_or(1);
        let rows = count.div_ceil(columns);
        let cell = [
            (self.column - x) / columns as f64,
            (self.max[1] - y) / rows as f64,
        ];
        for (n, i) in (from..to).enumerate() {
            let at = [
                x + cell[0] * (n % columns) as f64,
                y + cell[1] * (n / columns) as f64,
            ];
            self.scene(i, at, cell);
        }
        for c in 1..columns {
            let at = x + cell[0] * c as f64;
            self.page
                .line([at, y], [at, self.max[1]], Pen::new(FAINT, 0.18 * k));
        }
        for r in 1..rows {
            let at = y + cell[1] * r as f64;
            self.page
                .line([x, at], [self.column, at], Pen::new(FAINT, 0.18 * k));
        }

        let mut y = self.heading(y + 4.0 * k, "PHASES");
        let (left, right) = (self.column + 4.0 * k, self.max[0] - 4.0 * k);
        for i in from..to {
            let step = &self.set.steps[i];
            self.text([left, y], (i + 1).to_string(), 2.6).bold();
            let name = fit(&step.name, 2.6 * k, true, right - left - 7.0 * k);
            self.text([left + 7.0 * k, y], name, 2.6).bold();
            let when = format!(
                "{}, {}",
                span(step.from, step.to),
                plural(step.days() as usize, "day")
            );
            self.text([left + 7.0 * k, y + 3.6 * k], when, 2.3)
                .color(GREY);
            y += 9.0 * k;
        }
        let shown = |part: &Part| {
            let mut steps = set.steps[from..to].iter();
            *part != Part::Other && steps.any(|s| set.drawable().any(|e| s.part(e) == Some(*part)))
        };
        let parts: Vec<Part> = PARTS.into_iter().filter(shown).collect();
        self.legend(foot, &parts, &[]);
    }

    /// A small picture of a step with its name and dates.
    fn scene(&mut self, index: usize, [x, y]: At, [w, h]: [f64; 2]) {
        let k = self.k;
        let step = &self.set.steps[index];
        let words = 15.0 * k;
        self.picture(
            Some((index, Half::Both)),
            [x + 3.0 * k, y + 3.0 * k],
            [w - 6.0 * k, h - words - 3.0 * k],
        );
        let base = y + h - words + 5.0 * k;
        self.badge([x + 6.5 * k, base - 0.6 * k], index);
        let room = w - 14.0 * k;
        let name = fit(&step.name, 3.4 * k, true, room);
        self.text([x + 11.5 * k, base + 0.6 * k], name, 3.4).bold();
        let counts = fit(&self.counts(index), 2.4 * k, false, room);
        self.text(
            [x + 11.5 * k, base + 4.6 * k],
            span(step.from, step.to),
            2.4,
        )
        .color(GREY);
        self.text([x + 11.5 * k, base + 8.0 * k], counts, 2.4)
            .color(GREY);
    }

    /// A phase's number in a disc.
    pub(super) fn badge(&mut self, at: At, index: usize) {
        let color = if self.mono() { BLACK } else { ACCENT };
        let k = self.k;
        self.page.circle(at, 3.1 * k, Look::fill(color));
        self.text([at[0], at[1] + 1.1 * k], (index + 1).to_string(), 3.0)
            .bold()
            .color(WHITE)
            .middle();
    }

    /// `"42 new, 3 removed"`.
    fn counts(&self, index: usize) -> String {
        let rows = self.set.quantities(index);
        let of = |part: Part| {
            rows.iter()
                .filter(|r| r.part == part)
                .map(|r| r.count)
                .sum()
        };
        let counts: [(usize, &str); 4] = [
            (of(Part::New), "new"),
            (of(Part::Removed), "removed"),
            (of(Part::Temporary), "temporary"),
            (of(Part::TakenDown), "taken down"),
        ];
        let counts = counts.iter().filter(|(n, _)| *n > 0);
        let counts: Vec<String> = counts.map(|(n, what)| format!("{n} {what}")).collect();
        counts.join(", ")
    }

    // -------------------------------------------------------------- a phase
}
