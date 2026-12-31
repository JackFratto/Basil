//! Phase drawings: complete, to scale, the same every time, and safe to open. To look at them:
//! `cargo test -p basil-session --test drawings -- --ignored`, then `target/gallery/drawings/`.

#![cfg(not(target_arch = "wasm32"))]
#![expect(clippy::unwrap_used, reason = "test helpers: a panic is a failed test")]

use basil_core::{
    Command, Entity, EntityId, Geometry, Group, GroupId, Lifespan, PropertyValue, Timestamp, props,
};
use basil_sample::{DAY, PROJECT_START, Project, SURVEY_OFFSET, clinic_project, reference_project};
use basil_session::drawings::page::Item;
use basil_session::drawings::{Drawings, Options, Paper, Part, Split};
use basil_session::{Kind, SelectMode, Session, project};
use glam::DVec3;
use proptest::prelude::*;
use std::collections::BTreeMap;
use std::path::Path;

fn session(project: Project) -> Session {
    let mut s = Session::new();
    for command in [
        Command::SetProjectInfo { info: project.info },
        Command::UpsertGroups {
            groups: project.groups,
        },
        Command::UpsertEntities {
            entities: project.entities,
        },
    ] {
        s.dispatch(&command).unwrap();
    }
    s
}

fn clinic() -> Session {
    session(clinic_project(DVec3::ZERO))
}

fn day(n: i64) -> Timestamp {
    Timestamp(PROJECT_START + n * DAY)
}

fn issued() -> Options {
    Options {
        issued: Some(day(0)),
        ..Options::default()
    }
}

/// Each element that goes in or comes out does so on one sheet, which counts it and shows it on
/// a plan, unless it is hidden or the sheet says which floors it had no room for.
fn complete(s: &Session, split: Split) {
    for removal_apart in [false, true] {
        let set = s.drawings(Options {
            split,
            removal_apart,
            ..issued()
        });
        complete_in(s, &set, removal_apart);
    }
}

fn complete_in(s: &Session, set: &Drawings, apart: bool) {
    let sheets = 0..set.sheets().len();
    let steps: Vec<(usize, usize)> = sheets
        .filter_map(|i| Some((i, set.sheets()[i].step()?)))
        .collect();
    if !apart {
        assert_eq!(steps.len(), set.steps().len(), "a sheet for each step");
    }
    let shown: Vec<BTreeMap<EntityId, Part>> = steps
        .iter()
        .map(|(sheet, _)| set.on_plans(*sheet).into_iter().collect())
        .collect();
    let left_out: Vec<bool> = steps
        .iter()
        .map(|(sheet, _)| !set.left_out(*sheet).is_empty())
        .collect();
    let mut changes = 0;
    for e in s.engine().scene().entities() {
        let real = Kind::of(e) != Kind::Space;
        let mut parts = Vec::new();
        for (i, step) in set.steps().iter().enumerate() {
            let Some(part) = step.part(e).filter(|_| step.changes(e)) else {
                continue;
            };
            parts.push(part);
            // On a sheet of its phase. Temporary work can be on both of them.
            let own = || (0..steps.len()).filter(|n| steps[*n].1 == i);
            let drawn = own().any(|n| shown[n].get(&e.id) == Some(&part));
            let named = own().any(|n| left_out[n]);
            let hidden = s.engine().hidden().contains(&e.id);
            assert_eq!(drawn || named, !hidden, "{} in {}", e.name, step.name);
        }
        let ins = parts.iter().filter(|p| !p.comes_out()).count();
        let outs = parts.len() - ins;
        let life = e.lifespan;
        assert_eq!(ins, usize::from(real && life.start.is_some()), "{}", e.name);
        // What comes out in the phase it goes in is only drawn as there meanwhile.
        assert!(
            outs <= usize::from(real && life.end.is_some()),
            "{}",
            e.name
        );
        changes += parts.len();
    }
    let rows = steps.iter().flat_map(|(sheet, _)| set.work_on(*sheet));
    assert_eq!(
        rows.map(|r| r.count).sum::<usize>(),
        changes,
        "counted once"
    );
}

#[test]
fn drw_001_every_change_is_on_its_sheet_once() {
    for split in [Split::Phases, Split::Months, Split::Weeks] {
        complete(&clinic(), split);
        complete(&session(reference_project(SURVEY_OFFSET)), split);
        let mut s = clinic();
        s.set_hidden(&[EntityId(3), EntityId(90)], true).unwrap();
        complete(&s, split);
    }
}

prop_compose! {
    fn any_element()(
        kind in proptest::sample::select(Kind::ALL.to_vec()),
        at in prop::array::uniform3(-15.0..15.0f64),
        size in prop::array::uniform3(0.05..8.0f64),
        turn in 0.0..3.0f64,
        start in prop::option::of(0..90i64),
        lasts in prop::option::of(1..60i64),
        group in 0..4u32,
    ) -> Entity {
        let end = lasts.map(|n| day(start.unwrap_or(0) + n));
        let mut e = Entity {
            lifespan: Lifespan { start: start.map(day), end },
            group: (group > 0).then_some(GroupId(group)),
            ..Entity::boxed(0, kind.label(), at.into(), size.into(), [0.5; 3])
        };
        e.rotation = glam::DQuat::from_rotation_z(turn);
        let name = PropertyValue::text(kind.label());
        e.properties.insert(props::TYPE.into(), name);
        e
    }
}

fn group(id: u32) -> Group {
    Group {
        id: GroupId(id),
        name: format!("Phase {id}"),
        parent: None,
        elevation: None,
        predecessors: vec![],
        note: String::new(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn drw_001_holds_in_any_building(
        mut entities in prop::collection::vec(any_element(), 1..40)
    ) {
        for (i, e) in entities.iter_mut().enumerate() {
            e.id = EntityId(i as u32 + 1);
        }
        let mut s = Session::new();
        let groups = (1..=3).map(group).collect();
        s.dispatch(&Command::SetGroups { groups }).unwrap();
        s.dispatch(&Command::UpsertEntities { entities }).unwrap();
        for split in [Split::Phases, Split::Months] {
            complete(&s, split);
        }
    }
}

/// The filled shapes on a page, as how wide and high each is (mm).
fn sizes(set: &Drawings, sheet: usize) -> Vec<[f64; 2]> {
    let page = set.page(sheet);
    let shapes = page.items.iter().filter_map(|item| match item {
        Item::Shape { loops, look } if look.fill.is_some() => Some(loops),
        _ => None,
    });
    let size = |loops: &Vec<Vec<[f64; 2]>>| {
        let points = || loops.iter().flatten();
        [0, 1].map(|i| {
            let most = points().map(|p| p[i]).fold(f64::NEG_INFINITY, f64::max);
            let least = points().map(|p| p[i]).fold(f64::INFINITY, f64::min);
            most - least
        })
    };
    shapes.map(size).collect()
}

/// The values of a DXF group code, such as every X.
fn values(dxf: &str, code: &str) -> Vec<f64> {
    let lines: Vec<&str> = dxf.lines().collect();
    let pairs = lines.chunks(2).filter(|pair| pair[0] == code);
    pairs.map(|pair| pair[1].parse().unwrap()).collect()
}

#[test]
fn drw_002_plans_are_to_scale_and_dxf_keeps_the_model_coordinates() {
    // The floor of the clinic is 30 m by 16 m.
    for (paper, scale) in [
        (Paper::A3, 200.0),
        (Paper::A1, 100.0),
        (Paper::Tabloid, 128.0),
        (Paper::ArchD, 64.0),
    ] {
        let set = clinic().drawings(Options { paper, ..issued() });
        let floor = [30_000.0 / scale, 16_000.0 / scale];
        let close = |s: &[f64; 2]| (0..2).all(|i| (s[i] - floor[i]).abs() < 0.01);
        assert!(sizes(&set, 3).iter().any(close), "{paper:?} at 1:{scale}");
    }
    for offset in [DVec3::ZERO, SURVEY_OFFSET] {
        let set = session(clinic_project(offset)).drawings(issued());
        assert!(set.dxf(0).is_none(), "a cover has no plan");
        let dxf = set.dxf(3).unwrap();
        for (code, at, low, high) in [("10", offset.x, -21.0, 15.0), ("20", offset.y, -9.0, 9.0)] {
            // A line starts with zeros before its points.
            let all = values(&dxf, code).into_iter().filter(|v| *v != 0.0);
            let (least, most) = all.fold((f64::INFINITY, f64::NEG_INFINITY), |r, v| {
                (r.0.min(v), r.1.max(v))
            });
            assert!((least - at - low).abs() < 0.001, "{least}");
            assert!((most - at - high).abs() < 0.001, "{most}");
        }
        for layer in ["A-WALL-N", "A-WALL-E", "A-WALL-D", "A-HOAR-T", "A-DOOR-D"] {
            assert!(dxf.contains(&format!("\n{layer}\n")), "{layer}");
        }
    }
}

#[test]
fn drw_003_drawing_changes_nothing() {
    let mut s = clinic();
    s.set_group_note(GroupId(3), "Keep the lab open.").unwrap();
    s.select_many(&[EntityId(5)], SelectMode::Replace);
    s.set_hidden(&[EntityId(7)], true).unwrap();
    let state = |s: &Session| {
        let (engine, file) = (s.engine(), project::save(s).unwrap());
        (
            file,
            engine.time(),
            engine.hidden().clone(),
            s.selected().to_vec(),
            (s.can_undo(), s.can_redo()),
        )
    };
    let before = state(&s);
    let again = project::load(&project::save(&s).unwrap()).unwrap();
    // What is hidden isn't saved.
    let mut again = again;
    again.set_hidden(&[EntityId(7)], true).unwrap();
    let (a, b) = (s.drawings(issued()), again.drawings(issued()));
    assert_eq!(a.sheets(), b.sheets());
    assert_eq!(a.checks(), b.checks());
    assert!(a.pdf() == b.pdf(), "the PDF differs");
    assert_eq!(a.csv(), b.csv());
    for i in 0..a.sheets().len() {
        assert!(a.svg(i) == b.svg(i), "sheet {i} differs");
        assert_eq!(a.dxf(i), b.dxf(i));
    }
    assert!(state(&s) == before, "drawing changed the project");
    s.undo().unwrap();
    assert_ne!(state(&s).0, before.0, "the note was the last thing done");
}

#[test]
fn text_from_the_model_stays_text() {
    let mut s = clinic();
    let nasty = "=1+1 <script>&\"'(\\) \n0\nSECTION";
    s.rename_group(GroupId(3), nasty).unwrap();
    s.set_group_note(GroupId(3), nasty).unwrap();
    let mut info = s.engine().scene().info().clone();
    info.name = nasty.into();
    s.set_project_info(info).unwrap();
    let wall = s.engine().scene().entities().iter();
    let wall = wall
        .rev()
        .find(|e| e.name.starts_with("Exam room"))
        .unwrap();
    let mut patch = basil_core::EntityPatch::default();
    for key in [props::NOTE, props::MATERIAL] {
        let text = Some(PropertyValue::text(nasty));
        patch.properties.insert(key.into(), text);
    }
    let id = wall.id;
    s.update_entity(id, patch).unwrap();

    let set = s.drawings(issued());
    for i in 0..set.sheets().len() {
        let svg = set.svg(i);
        assert!(!svg.contains("<script"), "sheet {i}");
        assert!(!svg.contains("&\"'"), "sheet {i}");
    }
    let dxf = set.dxf(3).unwrap();
    assert_eq!(dxf.lines().filter(|l| *l == "SECTION").count(), 3);
    assert_eq!(dxf.lines().count() % 2, 0, "codes and values pair up");
    for line in set.csv().lines() {
        assert!(!line.contains(",=") && !line.contains(",\"="), "{line}");
    }
    let pdf = String::from_utf8_lossy(&set.pdf()).into_owned();
    assert!(pdf.contains(r"\("), "brackets are escaped");
}

/// Excel splits at semicolons where a comma is the decimal sign, and at tabs when pasted.
#[test]
fn no_value_in_the_table_runs_as_a_formula() {
    for nasty in [
        "=1+1",
        " +1",
        "x;=1+1",
        "x\t=1+1",
        "x\";\"=1+1",
        "x\n=1+1",
        "\0=1+1",
    ] {
        let mut s = clinic();
        s.rename_group(GroupId(3), nasty).unwrap();
        let csv = s.drawings(issued()).csv();
        assert!(!csv.contains([';', '\t', '\0']), "{nasty:?}");
        // A comma in quotes is part of the value.
        let mut quoted = false;
        let values = csv.split(|c| {
            quoted ^= c == '"';
            !quoted && matches!(c, ',' | '\n')
        });
        for value in values {
            let value = value.trim_start_matches([' ', '"']);
            assert!(
                !value.starts_with(['=', '+', '-', '@']),
                "{nasty:?}: {value}"
            );
        }
    }
}

/// A file can say anything about size and dates. It mustn't hang the window or fill the memory.
#[test]
fn a_strange_file_still_draws() {
    let (first, last) = (Some(Timestamp(i64::MIN)), Some(Timestamp(i64::MAX)));
    for (start, end, split) in [
        (None, Some(day(5)), Split::Phases),
        (first, None, Split::Months),
        (first, last, Split::Weeks),
        (None, last, Split::Phases),
    ] {
        let mut huge = dated(1, 1, 0.0, None, None);
        huge.lifespan = Lifespan { start, end };
        huge.geometry = Geometry::Box {
            size: DVec3::splat(1e12),
        };
        let small = dated(2, 1, 0.0, Some(3), None);
        let options = Options { split, ..issued() };
        let set = small_project(vec![huge, small]).drawings(options);
        assert!(set.pdf().len() < 5_000_000, "{start:?} to {end:?}");
        for i in 0..set.sheets().len() {
            assert!(set.svg(i).len() < 5_000_000, "{start:?} to {end:?}, {i}");
        }
    }
}

/// Every object is where the PDF's table says, or a reader has to guess.
#[test]
fn the_pdf_is_well_formed() {
    let set = clinic().drawings(issued());
    let bytes = set.pdf();
    let find = |what: &[u8]| {
        let mut places = bytes.windows(what.len()).enumerate().rev();
        places.find(|(_, w)| *w == what).unwrap().0
    };
    let table = find(b"\nxref\n") + 1;
    let start = String::from_utf8_lossy(&bytes[find(b"startxref\n") + 10..]).into_owned();
    assert_eq!(
        start.lines().next().unwrap().parse::<usize>().unwrap(),
        table
    );
    let text = String::from_utf8_lossy(&bytes[table..]).into_owned();
    let entries = text.lines().filter(|l| l.trim_end().ends_with(" n"));
    let mut count = 0;
    for (i, entry) in entries.enumerate() {
        let at: usize = entry.get(..10).unwrap().parse().unwrap();
        let object = format!("{} 0 obj", i + 1);
        assert!(
            bytes[at..].starts_with(object.as_bytes()),
            "object {}",
            i + 1
        );
        count += 1;
    }
    assert!(count > set.sheets().len() * 2);
}

fn dated(id: u32, group: u32, at: f64, start: Option<i64>, end: Option<i64>) -> Entity {
    Entity {
        lifespan: Lifespan {
            start: start.map(day),
            end: end.map(day),
        },
        group: Some(GroupId(group)),
        ..Entity::boxed(
            id,
            format!("Wall {id}"),
            DVec3::X * at,
            DVec3::ONE,
            [0.5; 3],
        )
    }
}

/// `entities` in up to three phases.
fn small_project(entities: Vec<Entity>) -> Session {
    let mut s = Session::new();
    let groups = (1..=3).map(group).collect();
    s.dispatch(&Command::SetGroups { groups }).unwrap();
    s.dispatch(&Command::UpsertEntities { entities }).unwrap();
    s
}

fn checks(entities: Vec<Entity>) -> String {
    let set = small_project(entities).drawings(issued());
    set.checks().join("\n")
}

#[test]
fn checks_say_what_to_look_at_first() {
    assert_eq!(clinic().drawings(issued()).checks(), [""; 0]);
    let nothing = checks(vec![dated(1, 1, 0.0, None, None)]);
    assert!(nothing.contains("no phases to draw"), "{nothing}");
    let together = checks(vec![
        dated(1, 1, 0.0, Some(0), None),
        dated(2, 2, 5.0, Some(0), None),
    ]);
    assert!(together.contains("same day"), "{together}");
    let clash = checks(vec![
        dated(1, 1, 0.0, None, Some(9)),
        dated(2, 2, 0.5, Some(4), None),
        dated(3, 2, 1.0, Some(4), None),
    ]);
    assert!(clash.contains("“Wall 2” goes in before"), "{clash}");
    let after = checks(vec![
        dated(1, 1, 0.0, None, Some(4)),
        dated(2, 2, 0.5, Some(4), None),
    ]);
    assert!(!after.contains("goes in before"), "{after}");
    let overlap = checks(vec![
        dated(1, 1, 0.0, Some(0), None),
        dated(2, 1, 5.0, Some(20), None),
        dated(3, 2, 9.0, Some(10), None),
        dated(4, 2, 15.0, Some(30), None),
    ]);
    assert!(overlap.contains("overlap by 11 days"), "{overlap}");
    assert!(overlap.contains("no name"), "{overlap}");
}

#[test]
fn notes_and_the_title_block_are_saved_and_undone() {
    let mut s = clinic();
    s.set_group_note(GroupId(3), " Quiet after 9 am. ").unwrap();
    let mut info = s.engine().scene().info().clone();
    info.revision = "B".into();
    s.set_project_info(info).unwrap();
    let again = project::load(&project::save(&s).unwrap()).unwrap();
    for s in [&s, &again] {
        let scene = s.engine().scene();
        assert_eq!(scene.info().revision, "B");
        assert_eq!(scene.group(GroupId(3)).unwrap().note, "Quiet after 9 am.");
        let sheet = s.drawings(issued()).svg(3);
        assert!(sheet.contains(">Quiet after 9 am.<"));
        assert!(sheet.contains(">B<"));
    }
    s.undo().unwrap();
    assert_eq!(s.engine().scene().info().revision, "A");
    s.undo().unwrap();
    let note = &s.engine().scene().group(GroupId(3)).unwrap().note;
    assert!(note.starts_with("Noisy work"), "{note}");
}

#[test]
fn removal_can_have_a_sheet_of_its_own() {
    let s = clinic();
    let set = s.drawings(Options {
        removal_apart: true,
        ..issued()
    });
    let named = |s: &basil_session::drawings::Sheet| format!("{} {}", s.number, s.title);
    let names: Vec<String> = set.sheets().iter().map(named).collect();
    assert_eq!(
        names[2..6],
        [
            "P-101 Set up",
            "P-102A West wing: removal",
            "P-102B West wing: new work",
            "P-103A East wing: removal",
        ],
        "a phase that removes nothing keeps one sheet"
    );
    let parts = |sheet| -> Vec<Part> { set.on_plans(sheet).iter().map(|(_, p)| *p).collect() };
    assert!(!parts(3).contains(&Part::New));
    assert!(!parts(4).contains(&Part::Removed));
    let hoarding = s.engine().scene().entities().iter();
    let hoarding = hoarding.map(|e| (&e.name, e.id));
    let hoarding = hoarding.filter(|(name, _)| *name == "West wing hoarding");
    let hoarding = hoarding.map(|(_, id)| id).next().unwrap();
    assert!(set.on_plans(3).contains(&(hoarding, Part::Temporary)));
    assert!(set.on_plans(4).contains(&(hoarding, Part::TakenDown)));
    // Nor does the picture show the other half's work.
    let shown = |sheet: usize, color: [u8; 3]| {
        let page = set.page(sheet);
        let pictures = page.items.iter().filter_map(|item| match item {
            Item::Picture { picture, .. } => Some(picture),
            _ => None,
        });
        pictures.flat_map(|p| &p.palette).any(|c| *c == color)
    };
    let new = [112, 158, 214];
    assert!(!shown(3, new) && shown(4, new));
    // The price of the new work isn't what the removal costs.
    assert!(set.cost_on(3).is_none() && set.cost_on(4).is_some());
    assert!(!set.svg(3).contains("Cost of this work"));
    assert!(set.svg(4).contains("Cost of this work"));
}

#[test]
fn temporary_works_are_not_drawn_as_demolition() {
    let s = clinic();
    let set = s.drawings(issued());
    let hoarding = s.engine().scene().entities().iter();
    let hoarding = hoarding
        .filter(|e| e.name == "West wing hoarding")
        .map(|e| e.id)
        .next()
        .unwrap();
    let parts: Vec<Option<Part>> = (2..7)
        .map(|sheet| {
            let shown = set.on_plans(sheet);
            shown
                .iter()
                .find(|(id, _)| *id == hoarding)
                .map(|(_, p)| *p)
        })
        .collect();
    use Part::{TakenDown, Temporary};
    assert_eq!(
        parts,
        [Some(Temporary), Some(TakenDown), None, None, None],
        "up in the first phase, down at the end of the second"
    );
}

/// Every sheet of a set as files to look at, in `target/gallery/drawings/`.
fn show(name: &str, set: &Drawings) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/gallery/drawings");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{name}.pdf")), set.pdf()).unwrap();
    std::fs::write(dir.join(format!("{name}.csv")), set.csv()).unwrap();
    for (i, sheet) in set.sheets().iter().enumerate() {
        let file = dir.join(format!("{name}-{}.svg", sheet.number));
        std::fs::write(file, set.svg(i)).unwrap();
        if let Some(dxf) = set.dxf(i) {
            let file = dir.join(format!("{name}-{}.dxf", sheet.number));
            std::fs::write(file, dxf).unwrap();
        }
    }
}

#[test]
#[ignore = "writes files to look at"]
fn gallery() {
    let building = session(reference_project(DVec3::ZERO));
    show("building", &building.drawings(issued()));
    let s = clinic();
    show("clinic", &s.drawings(issued()));
    let large = Options {
        paper: Paper::A1,
        mono: true,
        ..issued()
    };
    show("clinic-a1-black", &s.drawings(large));
    let american = Options {
        paper: Paper::Tabloid,
        split: Split::Months,
        ..issued()
    };
    show("clinic-11x17-months", &s.drawings(american));
    let apart = Options {
        paper: Paper::Tabloid,
        removal_apart: true,
        ..issued()
    };
    show("clinic-11x17-apart", &s.drawings(apart));
}

/// For the numbers: `cargo test --release -p basil-session --test drawings large -- --nocapture`.
#[test]
fn a_large_building_draws() {
    const STOREYS: u32 = 20;
    let each = if cfg!(debug_assertions) { 25 } else { 500 };
    let mut s = Session::new();
    let groups = (1..=STOREYS).map(group).collect();
    s.dispatch(&Command::SetGroups { groups }).unwrap();
    let entities = (0..STOREYS * each).map(|i| {
        let (storey, n) = (i / each, i % each);
        let at = DVec3::new(
            f64::from(n % 25) * 2.0,
            f64::from(n / 25) * 2.0,
            f64::from(storey) * 3.5 + 1.5,
        );
        let mut e = dated(i + 1, storey + 1, 0.0, Some(i64::from(storey) * 7), None);
        e.properties
            .insert(props::TYPE.into(), PropertyValue::text("Wall"));
        Entity {
            geometry: basil_core::Geometry::Box {
                size: DVec3::new(1.8, 0.2, 3.0),
            },
            origin: at,
            ..e
        }
    });
    let entities = entities.collect();
    s.dispatch(&Command::UpsertEntities { entities }).unwrap();
    let time = std::time::Instant::now();
    let set = s.drawings(issued());
    let made = time.elapsed();
    let time = std::time::Instant::now();
    assert!(set.svg(1).len() > 1000);
    let story = time.elapsed();
    let time = std::time::Instant::now();
    assert!(set.svg(12).len() > 1000);
    println!(
        "{} elements: set {made:?}, storyboard {story:?}, sheet {:?}",
        STOREYS * each,
        time.elapsed()
    );
}
