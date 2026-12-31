//! A clinic renovated in five phases while it stays open: what stands, what comes out, what goes
//! in, and the hoardings and scaffold that are only up meanwhile. It has no roof, to see inside.

use super::{
    Builder, CONCRETE, CONCRETE_FOUNDATION_PER_M3, CONCRETE_SLAB_PER_M3, CORE, DAY, DUCT,
    DUCT_MAIN_PER_M, FOUNDATION, GALVANIZED, GYPSUM, PARTITION, PARTITION_PER_M2, PRIMED_STEEL,
    Project, SLAB, STEEL, STEEL_PER_KG, Spec, TIMBER, TIMBER_C, TRAY, day, site_around,
};
use basil_core::props::systems::{ARCHITECTURAL, ELECTRICAL, HVAC, STRUCTURAL, TEMPORARY};
use basil_core::props::types;
use basil_core::{
    Appearance, Entity, GroupId, GroupLink, Lifespan, ProjectInfo, PropertyValue, Timestamp, props,
};
use glam::DVec3;

/// Top of the floor (m).
const FLOOR: f64 = 0.2;
/// Top of the walls.
const TOP: f64 = 3.6;
/// Top of doors and windows.
const HEAD: f64 = FLOOR + 2.1;
const SILL: f64 = FLOOR + 0.9;
const GLASS: [f32; 3] = [0.62, 0.78, 0.86];
const PLYWOOD: [f32; 3] = [0.93, 0.62, 0.24];

/// The days something goes in and comes out, from the start of the work.
type Days = (Option<i64>, Option<i64>);
const STAYS: Days = (None, None);

const fn from(day: i64) -> Days {
    (Some(day), None)
}

const fn until(day: i64) -> Days {
    (None, Some(day))
}

const fn between(start: i64, end: i64) -> Days {
    (Some(start), Some(end))
}

/// A door or window: its middle along the wall, its width, and whether it is a door.
type Opening = (f64, f64, bool);

struct Clinic {
    b: Builder,
}

fn concrete(kind: &'static str, volume: f64, rate: f64) -> Spec {
    let look = Some(CONCRETE);
    Spec::priced(
        kind,
        STRUCTURAL,
        "Concrete",
        (volume, "m³"),
        rate,
        SLAB,
        look,
    )
}

fn steel_column(mass: f64) -> Spec {
    let (material, look) = ("Structural steel", Some(PRIMED_STEEL));
    let mass = (mass, "kg");
    Spec::priced(
        types::COLUMN,
        STRUCTURAL,
        material,
        mass,
        STEEL_PER_KG,
        STEEL,
        look,
    )
}

fn architectural(
    kind: &'static str,
    material: &'static str,
    quantity: (f64, &'static str),
    rate: f64,
    color: [f32; 3],
    look: Option<Appearance>,
) -> Spec {
    Spec::priced(kind, ARCHITECTURAL, material, quantity, rate, color, look)
}

/// The spec for a wall of an area. Thick ones are the outside of the building.
fn wall_spec(outside: bool, area: f64) -> Spec {
    let area = (area, "m²");
    if outside {
        architectural(types::WALL, "Brick cavity wall", area, 260.0, CORE, None)
    } else {
        let material = "Gypsum board on steel studs";
        let look = Some(GYPSUM);
        architectural(
            types::PARTITION,
            material,
            area,
            PARTITION_PER_M2,
            PARTITION,
            look,
        )
    }
}

impl Clinic {
    fn add(&mut self, name: &str, min: [f64; 3], max: [f64; 3], spec: Spec, when: Days) {
        self.b.add(name, min, max, spec, 0, None);
        let at = |days: Option<i64>| days.map(|d| Timestamp(day(d)));
        self.last().lifespan = Lifespan {
            start: at(when.0),
            end: at(when.1),
        };
    }

    fn last(&mut self) -> &mut Entity {
        self.b.out.last_mut().expect("something was just added")
    }

    /// Say something about the last element on the drawings.
    fn note(&mut self, text: &str) {
        let note = PropertyValue::text(text);
        self.last().properties.insert(props::NOTE.into(), note);
    }

    /// A wall from `a` to `b`, along x or y, in pieces around its openings.
    fn wall(
        &mut self,
        name: &str,
        [a, b]: [[f64; 2]; 2],
        thick: f64,
        openings: &[Opening],
        when: Days,
    ) {
        let along = usize::from(a[0] == b[0]);
        let across = a[1 - along];
        let outside = thick > 0.25;
        let mut piece = |name: &str, [low, high]: [f64; 2], z: [f64; 2], spec: Spec| {
            let mut min = [across - thick * 0.5, across - thick * 0.5, z[0]];
            let mut max = [across + thick * 0.5, across + thick * 0.5, z[1]];
            (min[along], max[along]) = (low, high);
            self.add(name, min, max, spec, when);
        };
        let wall =
            |[low, high]: [f64; 2], z: [f64; 2]| wall_spec(outside, (high - low) * (z[1] - z[0]));
        let mut start = a[along];
        for &(middle, width, door) in openings {
            let span = [middle - width * 0.5, middle + width * 0.5];
            let (before, tall) = ([start, span[0]], [FLOOR, TOP]);
            piece(name, before, tall, wall(before, tall));
            piece(name, span, [HEAD, TOP], wall(span, [HEAD, TOP]));
            if door {
                let material = "Oak veneer, solid core";
                let one = (1.0, "ea");
                let look = Some(TIMBER);
                let spec = architectural(types::DOOR, material, one, 1150.0, TIMBER_C, look);
                piece(&format!("{name} door"), span, [FLOOR, HEAD], spec);
            } else {
                piece(name, span, [FLOOR, SILL], wall(span, [FLOOR, SILL]));
                let material = "Aluminum, double glazed";
                let area = (width * (HEAD - SILL), "m²");
                let spec = architectural(types::WINDOW, material, area, 620.0, GLASS, None);
                piece(&format!("{name} window"), span, [SILL, HEAD], spec);
            }
            start = span[1];
        }
        let (rest, tall) = ([start, b[along]], [FLOOR, TOP]);
        piece(name, rest, tall, wall(rest, tall));
    }

    /// Boards on a frame: around the site, or inside from floor to ceiling.
    fn hoarding(&mut self, name: &str, min: [f64; 2], max: [f64; 2], inside: bool, when: Days) {
        let length = f64::max(max[0] - min[0], max[1] - min[1]);
        let spec = Spec::priced(
            types::HOARDING,
            TEMPORARY,
            "Plywood on timber frame",
            (length, "m"),
            85.0,
            PLYWOOD,
            Some(TIMBER),
        );
        let (low, high) = if inside { (FLOOR, TOP) } else { (0.0, 2.0) };
        let (min, max) = ([min[0], min[1], low], [max[0], max[1], high]);
        self.add(name, min, max, spec, when);
    }

    fn fitting(&mut self, name: &str, at: [f64; 2], size: [f64; 3], spec: Spec, when: Days) {
        let min = [at[0], at[1], FLOOR];
        let max = [at[0] + size[0], at[1] + size[1], FLOOR + size[2]];
        self.add(name, min, max, spec, when);
    }

    fn duct(&mut self, name: &str, xs: [f64; 2], ys: [f64; 2], when: Days) {
        let spec = Spec::priced(
            types::DUCT,
            HVAC,
            "Galvanized steel, 500×300",
            (xs[1] - xs[0], "m"),
            DUCT_MAIN_PER_M,
            DUCT,
            Some(GALVANIZED),
        );
        self.add(name, [xs[0], ys[0], 3.0], [xs[1], ys[1], 3.3], spec, when);
    }

    fn room(&mut self, name: &str, xs: [f64; 2], ys: [f64; 2], when: Days) {
        let area = ((xs[1] - xs[0]) * (ys[1] - ys[0]), "m²");
        let spec = architectural(types::SPACE, "", area, 0.0, SLAB, None);
        let (min, max) = ([xs[0], ys[0], FLOOR], [xs[1], ys[1], TOP - 0.4]);
        self.add(name, min, max, spec, when);
        let properties = &mut self.last().properties;
        properties.remove(props::COST);
        properties.remove(props::MATERIAL);
    }

    /// Start a group, with what its sheet says about it and the phase it follows.
    fn group(&mut self, name: &str, note: &str, after: Option<(GroupId, i64)>) -> GroupId {
        let id = self.b.group(name, None);
        let group = self.b.groups.last_mut().expect("a group was just added");
        group.note = note.into();
        let link = after.map(|(id, days)| GroupLink {
            id,
            lag: days * DAY,
        });
        group.predecessors.extend(link);
        self.b.group = Some(id);
        id
    }

    /// Rooms either side of the corridor of a wing. `xs` are the walls between them, from the
    /// outer end in; `when` gives the days of the first wall, the second and so on.
    fn wing(&mut self, xs: &[f64], [north, south]: [&str; 2], when: impl Fn(i64) -> Days) {
        let mut n = 0;
        for (corridor, far, name) in [(1.2, 7.7, north), (-1.2, -7.7, south)] {
            for pair in xs.windows(2) {
                let (low, high) = (pair[0].min(pair[1]), pair[0].max(pair[1]));
                let name = format!("{name} {}", n + 1);
                let front = [[low, corridor], [high, corridor]];
                let door = (low + 0.9, 0.9, true);
                self.wall(&name, front, 0.12, &[door], when(n));
                let ys = [corridor + 0.06_f64.copysign(far), far];
                let side = [[pair[1], ys[0].min(ys[1])], [pair[1], ys[0].max(ys[1])]];
                self.wall(&name, side, 0.12, &[], when(n));
                n += 1;
            }
        }
    }

    fn rooms(&mut self, xs: &[f64], [north, south]: [&str; 2], when: Days) {
        let mut n = 0;
        for (ys, name) in [([1.3, 7.7], north), ([-7.7, -1.3], south)] {
            for pair in xs.windows(2) {
                n += 1;
                let (low, high) = (pair[0].min(pair[1]), pair[0].max(pair[1]));
                self.room(&format!("{name} {n}"), [low + 0.1, high - 0.1], ys, when);
            }
        }
    }

    // ------------------------------------------------------------------ the project

    fn existing(&mut self) {
        self.group("Existing clinic", "", None);
        let slab = concrete(types::SLAB, 30.0 * 16.0 * 0.2, CONCRETE_SLAB_PER_M3);
        let (min, max) = ([-15.0, -8.0, 0.0], [15.0, 8.0, FLOOR]);
        self.add("Ground floor", min, max, slab, STAYS);
        let windows =
            |xs: &[f64]| -> Vec<Opening> { xs.iter().map(|x| (*x, 1.8, false)).collect() };
        let north = windows(&[-12.5, -7.5, -2.5, 2.5, 7.5, 12.5]);
        let line = |y: f64, a: f64, b: f64| [[a, y], [b, y]];
        self.wall("North wall", line(7.85, -15.0, 15.0), 0.3, &north, STAYS);
        let west = windows(&[-12.5, -7.5]);
        self.wall("South wall", line(-7.85, -15.0, -3.0), 0.3, &west, STAYS);
        let east = windows(&[7.5, 12.5]);
        self.wall("South wall", line(-7.85, 3.0, 15.0), 0.3, &east, STAYS);
        let end = [(0.0, 1.2, true)];
        for (name, x) in [("West wall", -14.85), ("East wall", 14.85)] {
            self.wall(name, [[x, -7.7], [x, 7.7]], 0.3, &end, STAYS);
            let door = self.b.out.iter_mut().rev();
            let door = door.take(4).find(|e| e.name.ends_with("door"));
            let door = door.expect("the wall has a door");
            let note = "Fire exit. Keep it clear in every phase.";
            door.properties
                .insert(props::NOTE.into(), PropertyValue::text(note));
        }
        let corners = [(-5.0, -3.0), (-5.0, 3.0), (5.0, -3.0), (5.0, 3.0)];
        for (i, (x, y)) in corners.into_iter().enumerate() {
            let min = [x - 0.12, y - 0.12, FLOOR];
            let max = [x + 0.12, y + 0.12, TOP];
            let name = format!("Column {}", i + 1);
            self.add(&name, min, max, steel_column(180.0), STAYS);
        }
        // The middle of the building stays as it is.
        let doors = [(-2.4, 0.9, true), (2.4, 0.9, true)];
        self.wall("Middle wall", line(1.2, -4.6, 4.6), 0.12, &doors, STAYS);
        self.wall("Middle wall", [[0.0, 1.26], [0.0, 7.7]], 0.12, &[], STAYS);
        self.room("Lab", [-4.6, -0.1], [1.3, 7.7], STAYS);
        self.room("Staff", [0.1, 4.6], [1.3, 7.7], STAYS);
        self.room("Waiting", [-4.6, 4.6], [-7.7, -1.4], STAYS);
    }

    fn set_up(&mut self) -> GroupId {
        let id = self.group(
            "Set up",
            "The clinic stays open. Patients use the south door and staff the east door.\n\
             Hoardings go up outside opening hours.",
            None,
        );
        let (min, max) = ([-4.75, -7.7], [-4.65, 7.7]);
        self.hoarding("West wing hoarding", min, max, true, between(1, 69));
        self.note("Dust-tight, with a lockable door for the contractor.");
        for (name, min, max) in [
            ("Site fence, west", [-21.0, -9.0], [-20.9, 9.0]),
            ("Site fence, north", [-20.9, 8.9], [-15.0, 9.0]),
            ("Site fence, south", [-20.9, -9.0], [-15.0, -8.9]),
        ] {
            self.hoarding(name, min, max, false, between(0, 182));
        }
        let one = (1.0, "ea");
        let look = Some(TIMBER);
        let desk = architectural(types::FURNITURE, "Plywood", one, 900.0, TIMBER_C, look);
        let when = between(2, 172);
        self.fitting(
            "Temporary reception desk",
            [1.2, -5.0],
            [2.4, 0.7, 1.1],
            desk,
            when,
        );
        self.note("Reception runs from here until the last phase.");
        let skip = Spec::priced(
            types::EQUIPMENT,
            TEMPORARY,
            "Steel waste container",
            one,
            480.0,
            FOUNDATION,
            None,
        );
        let (min, max) = ([-19.5, 3.0, 0.0], [-17.7, 6.6, 1.3]);
        self.add("Skip", min, max, skip, between(2, 182));
        id
    }

    fn west_wing(&mut self, set_up: GroupId) -> GroupId {
        let id = self.group(
            "West wing",
            "Noisy work from 7 to 9 am only.\n\
             The lab next door stays in use: check for dust every day.",
            Some((set_up, 3)),
        );
        let old = [-14.7, -9.8, -5.0];
        self.wing(&old, ["Old office", "Old office"], |n| until(8 + n));
        self.note("Make good the floor and ceiling where this wall comes out.");
        self.duct("Old duct, west", [-14.0, -5.0], [-0.6, -0.2], until(12));
        let new = [-14.7, -11.5, -8.3, -5.0];
        self.wing(&new, ["Exam room", "Exam room"], |n| from(22 + n * 3));
        self.duct("Supply duct, west", [-14.0, -5.0], [-0.25, 0.25], from(24));
        let mut days = 60..;
        for x in [-13.9, -10.7, -7.5] {
            for (y, side) in [(5.2, "north"), (-7.1, "south")] {
                let spec = architectural(
                    types::FURNITURE,
                    "Vinyl on steel",
                    (1.0, "ea"),
                    1650.0,
                    TIMBER_C,
                    Some(TIMBER),
                );
                let when = from(days.next().unwrap_or(60));
                let name = format!("Exam couch, {side}");
                self.fitting(&name, [x, y], [0.75, 1.9, 0.6], spec, when);
            }
        }
        self.rooms(&new, ["Exam", "Exam"], from(66));
        id
    }

    fn east_wing(&mut self, west: GroupId) {
        self.group(
            "East wing",
            "Patients use the new exam rooms in the west wing from this phase on.",
            Some((west, 5)),
        );
        let (min, max) = ([4.65, -7.7], [4.75, 7.7]);
        self.hoarding("East wing hoarding", min, max, true, between(74, 109));
        let old = [14.7, 9.8, 5.0];
        self.wing(&old, ["Old exam room", "Old exam room"], |n| until(78 + n));
        self.duct("Old duct, east", [5.0, 14.0], [-0.6, -0.2], until(80));
        let new = [14.7, 9.0, 5.0];
        self.wing(&new, ["Consulting room", "Treatment room"], |n| {
            from(90 + n * 4)
        });
        self.duct("Supply duct, east", [5.0, 14.0], [-0.25, 0.25], from(94));
        let panel = Spec::priced(
            types::PANEL,
            ELECTRICAL,
            "Painted steel",
            (1.0, "ea"),
            2400.0,
            TRAY,
            Some(GALVANIZED),
        );
        let (min, max) = ([14.45, 2.0, 1.0], [14.7, 2.8, 2.0]);
        self.add("Distribution board", min, max, panel, from(98));
        self.note("Change over at night. The lab needs its supply back by 6 am.");
        self.rooms(&new, ["Consulting", "Treatment"], from(108));
    }

    fn entrance(&mut self, west: GroupId) -> GroupId {
        let id = self.group(
            "New entrance",
            "Patients use the east door while the south door is closed.",
            Some((west, 38)),
        );
        for (name, low, high) in [
            ("Old entrance wall, west", -3.0, -0.9),
            ("Old entrance wall, east", 0.9, 3.0),
        ] {
            let spec = wall_spec(true, (high - low) * (TOP - FLOOR));
            self.add(
                name,
                [low, -8.0, FLOOR],
                [high, -7.7, TOP],
                spec,
                until(140),
            );
        }
        self.note("Prop the lintel before this wall comes out. See the structural drawings.");
        let door =
            |material, cost| architectural(types::DOOR, material, (1.0, "ea"), cost, GLASS, None);
        let (min, max) = ([-0.9, -7.9, FLOOR], [0.9, -7.8, TOP]);
        self.add(
            "Old entrance door",
            min,
            max,
            door("Aluminum, glazed", 3200.0),
            until(139),
        );

        let footing = concrete(types::FOOTING, 9.0 * 4.6 * 0.4, CONCRETE_FOUNDATION_PER_M3);
        let (min, max) = ([-4.5, -12.6, -0.4], [4.5, -8.0, 0.0]);
        self.add("Entrance foundation", min, max, footing, from(112));
        let slab = concrete(types::SLAB, 9.0 * 4.6 * 0.2, CONCRETE_SLAB_PER_M3);
        let (min, max) = ([-4.5, -12.6, 0.0], [4.5, -8.0, FLOOR]);
        self.add("Entrance floor", min, max, slab, from(120));
        for (i, x) in [-4.2, 0.0, 4.2].into_iter().enumerate() {
            let (min, max) = ([x - 0.1, -12.3, FLOOR], [x + 0.1, -12.1, TOP]);
            let name = format!("Entrance column {}", i + 1);
            self.add(&name, min, max, steel_column(160.0), from(125));
        }
        for (name, min, max) in [
            (
                "Entrance glazing, south-west",
                [-4.5, -12.6],
                [-1.0, -12.45],
            ),
            ("Entrance glazing, south-east", [1.0, -12.6], [4.5, -12.45]),
            ("Entrance glazing, west", [-4.5, -12.45], [-4.35, -8.0]),
            ("Entrance glazing, east", [4.35, -12.45], [4.5, -8.0]),
        ] {
            let area = f64::max(max[0] - min[0], max[1] - min[1]) * (TOP - FLOOR);
            let material = "Aluminum and glass";
            let kind = types::CURTAIN_WALL;
            let spec = architectural(kind, material, (area, "m²"), 780.0, GLASS, None);
            let (min, max) = ([min[0], min[1], FLOOR], [max[0], max[1], TOP]);
            self.add(name, min, max, spec, from(132));
        }
        let (min, max) = ([-1.0, -12.6, FLOOR], [1.0, -12.45, TOP]);
        let sliding = door("Automatic sliding door", 9800.0);
        self.add("Entrance door", min, max, sliding, from(138));
        self.note("Step-free, with a clear width of 1.6 m.");
        let scaffold = Spec::priced(
            types::SCAFFOLD,
            TEMPORARY,
            "Tube and board",
            (11.0, "m"),
            140.0,
            TRAY,
            Some(GALVANIZED),
        );
        let (min, max) = ([-5.5, -14.0, 0.0], [5.5, -12.8, 4.2]);
        self.add("Entrance scaffold", min, max, scaffold, between(122, 142));
        self.room("Entrance", [-4.3, 4.3], [-12.4, -8.1], from(138));
        id
    }

    fn reception(&mut self, entrance: GroupId) {
        self.group(
            "Reception",
            "The new reception opens on a Monday. The desk moves the weekend before.",
            Some((entrance, 10)),
        );
        let one = (1.0, "ea");
        let look = Some(TIMBER);
        let furniture =
            |material, cost| architectural(types::FURNITURE, material, one, cost, TIMBER_C, look);
        let desk = furniture("Oak and solid surface", 7800.0);
        let size = [3.6, 0.8, 1.1];
        self.fitting("Reception desk", [-3.8, -4.6], size, desk, from(168));
        for i in 0..3 {
            let at = [2.6, -7.0 + 1.0 * f64::from(i)];
            let name = format!("Waiting bench {}", i + 1);
            let size = [1.6, 0.6, 0.45];
            self.fitting(&name, at, size, furniture("Oak", 640.0), from(176));
        }
    }
}

/// A clinic that stays open while it is renovated: a phase to set up, one for each wing, a new
/// entrance, and the reception. [`Project::info`] has what goes in its title block.
pub fn clinic_project(offset: DVec3) -> Project {
    let mut c = Clinic {
        b: Builder {
            offset,
            groups: Vec::new(),
            out: Vec::new(),
            group: None,
        },
    };
    c.existing();
    let set_up = c.set_up();
    let west = c.west_wing(set_up);
    c.east_wing(west);
    let entrance = c.entrance(west);
    c.reception(entrance);

    let mut local = c.b.out.clone();
    for e in &mut local {
        e.origin -= offset;
    }
    Project {
        info: ProjectInfo {
            name: "Harbor Street Clinic".into(),
            address: "14 Harbor Street".into(),
            client: "Harbor Street Health".into(),
            architect: "Example Architects".into(),
            number: "2701".into(),
            status: "For review".into(),
            revision: "A".into(),
        },
        groups: c.b.groups,
        entities: c.b.out,
        terrain: site_around(&local).translated(offset),
    }
}
