//! What goes where on a sheet. Every sheet has a column on its right with the title block at the
//! foot, as drawings are folded and filed.

mod cover;
mod step;

use super::axo::{self, Solid};
use super::outline::triangles;
use super::page::{At, BLACK, Item, Look, Page, Pen, Rgb, Text, WHITE, fit};
use super::steps::{Half, MONTHS, Part};
use super::{Content, Drawings, Sheet, Split};
use crate::describe::civil;
use basil_core::{EntityId, Timestamp, props};
use std::sync::Arc;

const GREY: Rgb = [110, 110, 110];
const FAINT: Rgb = [205, 205, 205];
const ACCENT: Rgb = [31, 78, 140];
/// Pixels of an axonometric for each millimeter of paper: about 250 to the inch.
const PIXELS: f64 = 10.0;

/// The page being drawn, with the sizes that grow with the paper.
struct Sketch<'a> {
    set: &'a Drawings,
    page: Page,
    /// How much larger than on A3.
    k: f64,
    /// The corners of the area inside the border.
    min: At,
    max: At,
    /// Where the column on the right starts.
    column: f64,
}

pub(super) fn draw(set: &Drawings, sheet: &Sheet) -> Page {
    let size = set.options.paper.size();
    let k = (size[0] / 420.0).max(0.9).sqrt();
    let margin = 9.0 * k;
    let mut s = Sketch {
        set,
        page: Page {
            size,
            items: Vec::new(),
        },
        k,
        min: [margin; 2],
        max: [size[0] - margin, size[1] - margin],
        column: size[0] - margin - 92.0 * k,
    };
    let border = [s.max[0] - s.min[0], s.max[1] - s.min[1]];
    let pen = Pen::new(BLACK, 0.5 * k);
    s.page.rect(s.min, border, Look::line(pen));
    let line = [[s.column, s.min[1]], [s.column, s.max[1]]];
    s.page.line(line[0], line[1], pen);
    let foot = s.title_block(sheet);
    match sheet.content {
        Content::Cover => s.cover(foot),
        Content::Story(from, to) => s.story(from, to, foot),
        Content::Step(i, half) => s.step(i, half, foot),
    }
    s.page
}

/// `"Mar 21, 2027"`.
fn day(t: Timestamp) -> String {
    let (y, m, d) = civil(t);
    let month = MONTHS[m as usize - 1];
    format!("{} {d}, {y}", month.get(..3).unwrap_or(month))
}

/// `"Mar 21 – Jun 2, 2027"`.
pub fn span(from: Timestamp, to: Timestamp) -> String {
    let (a, b) = (day(from), day(to));
    if a == b {
        return a;
    }
    match a.split_once(", ").filter(|_| civil(from).0 == civil(to).0) {
        Some((short, _)) => format!("{short} – {b}"),
        None => format!("{a} – {b}"),
    }
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

/// Feet and inches, to the inch: `91'-10"`.
fn feet(meters: f64) -> String {
    let inches = (meters / 0.0254).round() as i64;
    format!("{}'-{}\"", inches / 12, inches % 12)
}

/// The scales drawings are made at. The first that fits is used.
const METRIC: [u32; 13] = [
    10, 20, 50, 100, 200, 250, 500, 1000, 1250, 2500, 5000, 10_000, 25_000,
];
const US: [(u32, &str); 13] = [
    (16, "3/4\" = 1'-0\""),
    (24, "1/2\" = 1'-0\""),
    (48, "1/4\" = 1'-0\""),
    (64, "3/16\" = 1'-0\""),
    (96, "1/8\" = 1'-0\""),
    (128, "3/32\" = 1'-0\""),
    (192, "1/16\" = 1'-0\""),
    (384, "1/32\" = 1'-0\""),
    (480, "1\" = 40'"),
    (600, "1\" = 50'"),
    (1200, "1\" = 100'"),
    (2400, "1\" = 200'"),
    (6000, "1\" = 500'"),
];

/// The scale for something `ratio` times too large for its place, and how to write it.
fn scale(ratio: f64, us: bool) -> (f64, String) {
    if us {
        let fits = US.iter().find(|(s, _)| f64::from(*s) >= ratio);
        if let Some((s, label)) = fits {
            return (f64::from(*s), (*label).into());
        }
    }
    let fits = METRIC.iter().find(|s| f64::from(**s) >= ratio);
    let s = fits.map_or_else(|| ratio.ceil(), |s| f64::from(*s));
    (s, format!("1:{s}"))
}

/// How a part of the work looks.
#[derive(Clone, Copy)]
struct Colors {
    cut: Rgb,
    seen: Rgb,
    line: Rgb,
}

fn colors(part: Part, mono: bool) -> Colors {
    let c = |cut, seen, line| Colors { cut, seen, line };
    match (part, mono) {
        (Part::New, false) => c(ACCENT, [208, 223, 242], [20, 52, 100]),
        (Part::New, true) => c([25; 3], [214; 3], BLACK),
        (Part::Removed, false) => c(WHITE, WHITE, [200, 40, 40]),
        (Part::Removed, true) => c(WHITE, WHITE, BLACK),
        (Part::Temporary | Part::TakenDown, false) => {
            c([236, 150, 44], [253, 234, 206], [166, 94, 0])
        }
        (Part::Temporary | Part::TakenDown, true) => c([150; 3], [244; 3], [40; 3]),
        (Part::Other, false) => c([148, 164, 148], [236, 241, 235], [104, 122, 104]),
        (Part::Other, true) => c([190; 3], WHITE, [90; 3]),
        (Part::Existing, _) => c([184; 3], [247; 3], [140; 3]),
    }
}

/// Colors for the phases on the cover, far enough apart to tell neighbors in the program and in
/// the building from each other.
const PHASES: [Rgb; 8] = [
    [96, 146, 205],
    [232, 162, 78],
    [110, 176, 110],
    [205, 104, 112],
    [148, 126, 192],
    [86, 174, 176],
    [216, 188, 84],
    [166, 130, 104],
];

fn phase_color(set: &Drawings, index: usize) -> Rgb {
    if set.options.mono {
        return [[110; 3], [190; 3], [150; 3], [225; 3]][index % 4];
    }
    PHASES[index % PHASES.len()]
}

impl Drawings {
    /// What someone wrote on an element for the drawings.
    pub(super) fn note_on(&self, id: EntityId) -> Option<&str> {
        let note = self.scene.get(id)?.text(props::NOTE)?.trim();
        (!note.is_empty()).then_some(note)
    }
}

impl Sketch<'_> {
    fn us(&self) -> bool {
        self.set.options.paper.is_us()
    }

    fn mono(&self) -> bool {
        self.set.options.mono
    }

    fn text(&mut self, at: At, text: impl Into<String>, size: f64) -> &mut Text {
        self.page.text(at, text, size * self.k)
    }

    /// A heading over a rule across the column. Returns where the next line goes.
    fn heading(&mut self, y: f64, text: &str) -> f64 {
        let k = self.k;
        let (x, right) = (self.column + 4.0 * k, self.max[0] - 4.0 * k);
        self.text([x, y + 3.0 * k], text, 2.6).bold();
        self.page.line(
            [x, y + 4.4 * k],
            [right, y + 4.4 * k],
            Pen::new(BLACK, 0.25 * k),
        );
        y + 8.6 * k
    }

    // -------------------------------------------------------------- title block

    /// The title block. Returns how high up the column it reaches.
    fn title_block(&mut self, sheet: &Sheet) -> f64 {
        let k = self.k;
        let set = self.set;
        let info = set.info();
        let (left, right, bottom) = (self.column, self.max[0], self.max[1]);
        let (x, wide) = (left + 4.0 * k, right - left - 8.0 * k);
        let half = left + (right - left) * 0.5;
        let height = 58.0 * k;
        let top = bottom - height;
        let thin = Pen::new(BLACK, 0.25 * k);
        let rule = |s: &mut Self, y: f64| s.page.line([left, y], [right, y], thin);
        self.page
            .line([left, top], [right, top], Pen::new(BLACK, 0.5 * k));

        let name = fit(&set.title(), 4.6 * k, true, wide);
        self.text([x, top + 7.0 * k], name, 4.6).bold();
        let address = fit(info.address.trim(), 2.5 * k, false, wide);
        self.text([x, top + 11.2 * k], address, 2.5).color(GREY);

        let mut y = top + 14.0 * k;
        let pairs = [
            [("CLIENT", &info.client), ("ARCHITECT", &info.architect)],
            [("PROJECT NO.", &info.number), ("STATUS", &info.status)],
        ];
        for pair in pairs {
            rule(self, y);
            for (at, (label, value)) in [x, half + 2.0 * k].into_iter().zip(pair) {
                self.text([at, y + 2.9 * k], label, 1.8).color(GREY);
                let value = fit(value.trim(), 2.6 * k, false, half - left - 5.0 * k);
                self.text([at, y + 6.6 * k], value, 2.6);
            }
            self.page.line([half, y], [half, y + 8.4 * k], thin);
            y += 8.4 * k;
        }
        rule(self, y);
        self.text([x, y + 2.9 * k], "DRAWING", 1.8).color(GREY);
        let title = match sheet.step() {
            Some(i) => format!("{}: {}", self.step_label(i), sheet.title),
            None => sheet.title.clone(),
        };
        let title = fit(&title, 3.4 * k, true, wide);
        self.text([x, y + 7.6 * k], title, 3.4).bold();
        y += 10.4 * k;
        rule(self, y);
        let third = (right - left) / 3.0;
        let issued = set.options.issued.map(day).unwrap_or_default();
        let last: [(&str, &str, f64); 3] = [
            ("DATE", &issued, 2.6),
            ("REVISION", info.revision.trim(), 2.6),
            ("SHEET", &sheet.number, 6.0),
        ];
        for (i, (label, value, size)) in last.into_iter().enumerate() {
            let at = left + third * i as f64;
            self.text([at + 4.0 * k, y + 2.9 * k], label, 1.8)
                .color(GREY);
            let value = fit(value, size * k, size > 3.0, third - 5.0 * k);
            let text = self.text([at + 4.0 * k, y + 11.0 * k], value, size);
            if size > 3.0 {
                text.bold();
            }
            if i > 0 {
                self.page.line([at, y], [at, bottom], thin);
            }
        }
        top
    }

    /// `"Phase 2"`, or nothing before a month's own name.
    fn step_label(&self, index: usize) -> String {
        match self.set.options.split {
            Split::Phases => format!("Phase {}", index + 1),
            Split::Months => format!("Month {}", index + 1),
            Split::Weeks => format!("Week {}", index + 1),
        }
    }

    // -------------------------------------------------------------- pictures

    /// The building during a step, or all of it in its phases' colors.
    fn picture(&mut self, step: Option<(usize, Half)>, at: At, size: [f64; 2]) {
        let set = self.set;
        let mono = self.mono();
        let top = set.top(step.map(|(i, _)| i));
        let above = |e: &basil_core::Entity| e.world_bounds().min.z > top - 0.5;
        let solids = set.drawable().filter_map(|e| {
            let (color, line, ghost) = match step {
                Some((i, half)) => {
                    // Another phase's work would hide this one's, or look as if it came first.
                    let shows = |p: &Part| *p != Part::Other && half.shows(*p);
                    let part = set.steps[i].part(e).filter(shows)?;
                    if part == Part::Existing && above(e) {
                        return None;
                    }
                    let c = colors(part, mono);
                    let color = match part {
                        Part::New if mono => [120; 3],
                        Part::New => [112, 158, 214],
                        Part::Removed if mono => [150; 3],
                        Part::Removed => [235, 130, 122],
                        Part::Temporary | Part::TakenDown if mono => [190; 3],
                        Part::Temporary | Part::TakenDown => [246, 190, 108],
                        Part::Other | Part::Existing => [234; 3],
                    };
                    (color, c.line, part == Part::Removed)
                }
                None => {
                    let own = set.steps.iter().position(|s| s.goes_in(e));
                    let color = own.map_or([234; 3], |i| phase_color(set, i));
                    // What comes out isn't part of the finished building.
                    if e.lifespan.end.is_some() || (own.is_none() && above(e)) {
                        return None;
                    }
                    (color, [70; 3], false)
                }
            };
            Some(Solid {
                triangles: triangles(e, set.origin),
                color,
                line,
                ghost,
            })
        });
        let solids: Vec<Solid> = solids.collect();
        // A large sheet isn't looked at from as near.
        let pixels = size.map(|mm| (mm * PIXELS / self.k).round().max(1.0) as usize);
        let picture = Arc::new(axo::picture(&solids, set.window, pixels[0], pixels[1]));
        self.page.items.push(Item::Picture { at, size, picture });
    }

    // -------------------------------------------------------------- the cover
}
