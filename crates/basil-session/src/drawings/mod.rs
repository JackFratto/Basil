//! Phase drawings: a set of sheets that shows how a building goes up, made from the model and its
//! dates. A cover has the program, a storyboard has a picture of every phase, and each phase has a
//! sheet with its plans, quantities and notes.
//!
//! Every page is described once ([`page::Page`]) and written as SVG, PDF or DXF (ADR 0016).

mod axo;
mod check;
mod dxf;
mod outline;
pub mod page;
mod pdf;
mod plan;
mod sheet;
pub mod steps;
mod svg;
mod table;

pub use pdf::PdfWriter;
pub use sheet::span;
pub use steps::{Part, Split, Step};
pub use table::Row;

use crate::{Kind, Session};
use axo::Window;
use basil_core::{Aabb, Entity, EntityId, ProjectInfo, Scene, Timestamp, Vec3};
use page::Page;
use plan::{Floor, Placed, Plan};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use steps::Half;

/// The size of a sheet. All of them are on their side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Paper {
    #[default]
    A3,
    A2,
    A1,
    /// 11 × 17 in.
    Tabloid,
    /// 24 × 36 in.
    ArchD,
}

impl Paper {
    pub const ALL: [Paper; 5] = [
        Paper::A3,
        Paper::A2,
        Paper::A1,
        Paper::Tabloid,
        Paper::ArchD,
    ];

    /// Its name in files and calls.
    pub fn id(self) -> &'static str {
        match self {
            Paper::A3 => "a3",
            Paper::A2 => "a2",
            Paper::A1 => "a1",
            Paper::Tabloid => "tabloid",
            Paper::ArchD => "archD",
        }
    }

    pub fn from_id(id: &str) -> Option<Paper> {
        Paper::ALL.into_iter().find(|p| p.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Paper::A3 => "A3",
            Paper::A2 => "A2",
            Paper::A1 => "A1",
            Paper::Tabloid => "11 × 17 in",
            Paper::ArchD => "24 × 36 in",
        }
    }

    /// Width and height (mm).
    pub fn size(self) -> [f64; 2] {
        match self {
            Paper::A3 => [420.0, 297.0],
            Paper::A2 => [594.0, 420.0],
            Paper::A1 => [841.0, 594.0],
            Paper::Tabloid => [431.8, 279.4],
            Paper::ArchD => [914.4, 609.6],
        }
    }

    /// Whether it goes with feet and inches.
    pub fn is_us(self) -> bool {
        matches!(self, Paper::Tabloid | Paper::ArchD)
    }
}

/// How to draw a set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Options {
    pub paper: Paper,
    pub split: Split,
    /// Whether what comes out has a sheet of its own, where a step also puts in new work.
    pub removal_apart: bool,
    /// Black, white and grey only.
    pub mono: bool,
    /// The date on the title block.
    pub issued: Option<Timestamp>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Content {
    Cover,
    /// Pictures of the steps from the first to before the second.
    Story(usize, usize),
    Step(usize, Half),
}

/// A sheet in the set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sheet {
    /// `"P-101"`.
    pub number: String,
    pub title: String,
    /// When its phase runs.
    pub dates: Option<(Timestamp, Timestamp)>,
    content: Content,
}

impl Sheet {
    /// The phase it is about, as an index into [`Drawings::steps`].
    pub fn step(&self) -> Option<usize> {
        match self.content {
            Content::Step(i, _) => Some(i),
            _ => None,
        }
    }

    fn half(&self) -> Half {
        match self.content {
            Content::Step(_, half) => half,
            _ => Half::Both,
        }
    }
}

/// A set of phase drawings, as the project was when it was made. Pages are drawn when asked for.
pub struct Drawings {
    options: Options,
    scene: Scene,
    hidden: BTreeSet<EntityId>,
    /// Where the drawings' own coordinates start, near the building so none are large.
    origin: Vec3,
    /// What the plans show, in those coordinates.
    frame: Aabb,
    window: Window,
    steps: Vec<Step>,
    floors: Vec<Floor>,
    sheets: Vec<Sheet>,
    checks: Vec<String>,
}

/// Pictures on a storyboard, at most.
const PER_STORY: usize = 12;

impl Drawings {
    pub fn new(session: &Session, options: Options) -> Drawings {
        let engine = session.engine();
        let scene = engine.scene().clone();
        let hidden = engine.hidden().iter().copied().collect();
        let steps = steps::steps(&scene, options.split);
        let mut set = Drawings {
            options,
            scene,
            hidden,
            origin: Vec3::ZERO,
            frame: Aabb::new(Vec3::splat(-1.0), Vec3::splat(1.0)),
            window: Window::around(std::iter::empty()),
            steps,
            floors: Vec::new(),
            sheets: Vec::new(),
            checks: Vec::new(),
        };
        if let Some(bounds) = set.extent() {
            let c = bounds.center();
            set.origin = Vec3::new(c.x.round(), c.y.round(), 0.0);
            set.frame = bounds.translated(-set.origin);
        }
        let all = set.placed();
        let floors = plan::floors(&set.scene, &all);
        // A crane runs out of the picture, so the building isn't small in it.
        let building = all.iter().filter(|p| p.kind != Kind::Crane);
        let corners = building.flat_map(|p| p.entity.world_corners());
        let window = Window::around(corners.map(|c| c - set.origin));
        drop(all);
        set.floors = floors;
        set.window = window;
        set.sheets = set.list();
        set.checks = check::checks(&set);
        set
    }

    /// How high the pictures go: to the top of the storey a step works on, or of the highest one
    /// for all of them. A roof would hide the work under it.
    fn top(&self, step: Option<usize>) -> f64 {
        let all = self.placed();
        let changes = |p: &&Placed<'_>| {
            let mut steps = self.steps.iter().enumerate();
            p.kind != Kind::Crane
                && steps.any(|(i, s)| step.is_none_or(|own| own == i) && s.changes(p.entity))
        };
        let work = all.iter().filter(changes);
        let (floor, top) = work.fold((0, f64::NEG_INFINITY), |(floor, top), p| {
            let own = plan::floor_at(&self.floors, &p.bounds);
            (floor.max(own), top.max(p.bounds.max.z))
        });
        let stands = |p: &&Placed<'_>| {
            matches!(p.kind, Kind::Wall | Kind::Column | Kind::Partition)
                && plan::floor_at(&self.floors, &p.bounds) == floor
        };
        let storey = all.iter().filter(stands).map(|p| p.bounds.max.z);
        storey.fold(top, f64::max)
    }

    /// The bounds of what is drawn. A crane's jib reaches far past the building, and isn't
    /// counted.
    fn extent(&self) -> Option<Aabb> {
        let all = || self.drawable().map(|e| (Kind::of(e), e.world_bounds()));
        let low = all().map(|(_, b)| b.min.z).reduce(f64::min)?;
        let counts = |(kind, b): &(Kind, Aabb)| *kind != Kind::Crane || b.min.z < low + 3.0;
        let bounds = all().filter(counts).map(|(_, b)| b);
        bounds.reduce(|a, b| a.union(&b))
    }

    fn list(&self) -> Vec<Sheet> {
        if self.steps.is_empty() {
            return Vec::new();
        }
        let mut sheets = vec![Sheet {
            number: "P-001".into(),
            title: "Program".into(),
            dates: None,
            content: Content::Cover,
        }];
        let count = self.steps.len();
        let pages = count.div_ceil(PER_STORY);
        for page in 0..pages {
            let title = match pages {
                1 => "Storyboard".into(),
                n => format!("Storyboard {} of {n}", page + 1),
            };
            sheets.push(Sheet {
                number: format!("P-{:03}", page + 2),
                title,
                dates: None,
                content: Content::Story(page * PER_STORY, count.min((page + 1) * PER_STORY)),
            });
        }
        for (i, step) in self.steps.iter().enumerate() {
            let does = |part| {
                let mut all = self.scene.entities().iter();
                all.any(|e| step.changes(e) && step.part(e) == Some(part))
            };
            let apart = self.options.removal_apart && does(Part::Removed) && does(Part::New);
            let halves = if apart {
                &[(Half::Out, "A"), (Half::In, "B")][..]
            } else {
                &[(Half::Both, "")]
            };
            sheets.extend(halves.iter().map(|(half, letter)| Sheet {
                number: format!("P-{}{letter}", 101 + i),
                title: half.title(&step.name),
                dates: Some((step.from, step.to)),
                content: Content::Step(i, *half),
            }));
        }
        sheets
    }

    /// The sheets in order. None if nothing in the project has a date.
    pub fn sheets(&self) -> &[Sheet] {
        &self.sheets
    }

    /// The phases, or months or weeks, in order.
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// What to look at before the drawings go out, most important first.
    pub fn checks(&self) -> &[String] {
        &self.checks
    }

    pub fn options(&self) -> &Options {
        &self.options
    }

    fn info(&self) -> &ProjectInfo {
        self.scene.info()
    }

    /// What is drawn: everything shown, but the air in a room.
    fn drawable(&self) -> impl Iterator<Item = &Entity> {
        let entities = self.scene.entities().iter();
        entities.filter(|e| Kind::of(e) != Kind::Space && !self.hidden.contains(&e.id))
    }

    fn place<'a>(&self, e: &'a Entity) -> Placed<'a> {
        Placed {
            entity: e,
            kind: Kind::of(e),
            bounds: e.world_bounds().translated(-self.origin),
        }
    }

    fn placed(&self) -> Vec<Placed<'_>> {
        self.drawable().map(|e| self.place(e)).collect()
    }

    /// The plans on a step's sheet, lowest floor first, and the names of floors with work that
    /// there was no room for.
    fn plans(&self, step: usize, half: Half) -> (Vec<Plan>, Vec<&str>) {
        const MOST: usize = 4;
        let step = &self.steps[step];
        let mut all = self.placed();
        all.retain(|p| step.part(p.entity).is_none_or(|part| half.shows(part)));
        let rooms = self.scene.entities().iter();
        let rooms = rooms.filter(|e| Kind::of(e) == Kind::Space);
        let rooms: Vec<Placed<'_>> = rooms.map(|e| self.place(e)).collect();
        let mut work = plan::floors_with_work(&self.floors, &all, step);
        // The floors with the most work, then back in order of height.
        work.sort_by_key(|(floor, n)| (std::cmp::Reverse(*n), *floor));
        let left_out = work.split_off(work.len().min(MOST));
        work.sort_unstable();
        // What is to come out stands in the rooms there were before.
        let day = if half == Half::Out {
            Timestamp(step.from.0.saturating_sub(1))
        } else {
            step.to
        };
        let there = |p: &Placed<'_>| {
            let life = p.entity.lifespan;
            life.start.is_none_or(|s| s <= day) && life.end.is_none_or(|t| t > day)
        };
        let rooms: Vec<Placed<'_>> = rooms.into_iter().filter(there).collect();
        let plans = work
            .iter()
            .map(|(floor, _)| plan::plan(&self.floors, *floor, &all, &rooms, step, self.origin))
            .map(|mut plan| {
                // Hoarding comes down after the new work, so it stands through the removal.
                let down = plan.drawn.iter_mut();
                for d in down.filter(|d| half == Half::Out && d.part == Part::TakenDown) {
                    d.part = Part::Temporary;
                }
                plan
            });
        let names = left_out.iter().map(|(f, _)| self.floors[*f].name.as_str());
        (plans.collect(), names.collect())
    }

    /// What the plans on sheet `index` show, and what each element is to its phase.
    pub fn on_plans(&self, index: usize) -> Vec<(EntityId, Part)> {
        let plans = self.plans_on(index).0;
        let shows = |d: &&plan::Drawn| [&d.cut, &d.seen, &d.over].iter().any(|l| !l.is_empty());
        let drawn = plans.iter().flat_map(|p| p.drawn.iter().filter(shows));
        let all: BTreeSet<_> = drawn.map(|d| (d.id, d.part)).collect();
        all.into_iter().collect()
    }

    /// The floors with work that sheet `index` has no plan of. It says so.
    pub fn left_out(&self, index: usize) -> Vec<&str> {
        self.plans_on(index).1
    }

    /// The plans on sheet `index`, and the floors it has no plan of.
    fn plans_on(&self, index: usize) -> (Vec<Plan>, Vec<&str>) {
        match self.sheets.get(index).map(|s| s.content) {
            Some(Content::Step(step, half)) => self.plans(step, half),
            _ => (Vec::new(), Vec::new()),
        }
    }

    /// What sheet `index` counts as going in and coming out.
    pub fn work_on(&self, index: usize) -> Vec<Row> {
        let Some(Content::Step(step, half)) = self.sheets.get(index).map(|s| s.content) else {
            return Vec::new();
        };
        let mut rows = self.quantities(step);
        rows.retain(|r| half.counts(r.part));
        rows
    }

    /// What the work that goes in on sheet `index` costs, if everything with a price is in one
    /// currency.
    pub fn cost_on(&self, index: usize) -> Option<(f64, String)> {
        let sheet = self.sheets.get(index)?;
        let step = sheet.step().filter(|_| sheet.half() != Half::Out)?;
        self.cost(step)
    }

    /// Draw sheet `index`. An empty page if there isn't one.
    pub fn page(&self, index: usize) -> Page {
        self.sheets
            .get(index)
            .map_or_else(Page::default, |sheet| sheet::draw(self, sheet))
    }

    /// Sheet `index` as a standalone SVG, sized in millimeters.
    pub fn svg(&self, index: usize) -> String {
        svg::write(&self.page(index))
    }

    /// The whole set as a PDF, one page a sheet.
    pub fn pdf(&self) -> Vec<u8> {
        let mut pdf = self.start_pdf();
        for i in 0..self.sheets.len() {
            self.add_to_pdf(&mut pdf, i);
        }
        pdf.finish()
    }

    /// An empty PDF for this set, for a host that adds sheets one at a time and stays responsive.
    pub fn start_pdf(&self) -> PdfWriter {
        PdfWriter::new(&self.title())
    }

    pub fn add_to_pdf(&self, pdf: &mut PdfWriter, index: usize) {
        if let Some(sheet) = self.sheets.get(index) {
            let page = self.page(index);
            pdf.add(&page, &format!("{} {}", sheet.number, sheet.title));
        }
    }

    /// The plans on sheet `index` for CAD, at the model's own coordinates in meters, on layers
    /// that say what is new, existing, demolished and temporary. `None` for a sheet without plans.
    pub fn dxf(&self, index: usize) -> Option<String> {
        self.sheets.get(index)?.step()?;
        Some(dxf::write(self, &self.plans_on(index).0))
    }

    /// What goes in and comes out in each phase, with quantities and costs, as a table that
    /// spreadsheets open.
    pub fn csv(&self) -> String {
        table::csv(self)
    }

    /// What the project is called on its drawings.
    pub fn title(&self) -> String {
        let name = self.info().name.trim();
        if name.is_empty() {
            "Untitled project".into()
        } else {
            name.into()
        }
    }
}

impl Session {
    /// The project's phase drawings.
    pub fn drawings(&self, options: Options) -> Drawings {
        Drawings::new(self, options)
    }
}
