//! Three 4D samples on a gently rolling site: the default three-storey frame
//! ([`reference_project`]), a counter with two service connections ([`cafe_project`]) and a
//! renovation in phases ([`clinic_project`]).

mod clinic;

pub use clinic::clinic_project;

use basil_core::props::systems::{
    ARCHITECTURAL, COLD_WATER, ELECTRICAL, HOT_WATER, HVAC, STRUCTURAL, TEMPORARY, WASTE,
};
use basil_core::props::types;
use basil_core::{
    Appearance, Attachment, Entity, EntityId, Group, GroupId, Lifespan, Predecessor, ProjectInfo,
    PropertyValue, Route, RouteEnd, Terrain, Timestamp, props,
};
use glam::DVec3;
use std::collections::BTreeMap;

pub const DAY: i64 = 86_400;
/// 2027-03-01T00:00:00Z.
pub const PROJECT_START: i64 = 1_803_859_200;
pub const PROJECT_END: i64 = PROJECT_START + 200 * DAY;
/// A survey-scale (UTM-like) site origin for the model, in multiples of 100 m so grid lines land
/// in the same place relative to the model.
pub const SURVEY_OFFSET: DVec3 = DVec3::new(612_300.0, 4_123_400.0, 0.0);

// Display colors (inspect mode).
const FOUNDATION: [f32; 3] = [0.52, 0.54, 0.57];
const STEEL: [f32; 3] = [0.86, 0.46, 0.24];
const SLAB: [f32; 3] = [0.74, 0.75, 0.77];
const CORE: [f32; 3] = [0.33, 0.55, 0.82];
const CRANE: [f32; 3] = [0.96, 0.78, 0.2];
const COLD: [f32; 3] = [0.25, 0.55, 0.95];
const HOT: [f32; 3] = [0.92, 0.32, 0.26];
const WASTE_C: [f32; 3] = [0.58, 0.44, 0.28];
const DUCT: [f32; 3] = [0.55, 0.78, 0.80];
const TRAY: [f32; 3] = [0.88, 0.76, 0.30];
const PARTITION: [f32; 3] = [0.86, 0.84, 0.80];
const TIMBER_C: [f32; 3] = [0.62, 0.45, 0.30];

// Render materials.
const CONCRETE: Appearance = Appearance::new([0.66, 0.65, 0.62], 0.9, 0.0);
const PRIMED_STEEL: Appearance = Appearance::new([0.58, 0.27, 0.17], 0.55, 0.15);
const CRANE_PAINT: Appearance = Appearance::new([0.95, 0.74, 0.12], 0.45, 0.1);
const COPPER: Appearance = Appearance::new([0.93, 0.62, 0.52], 0.35, 1.0);
const PVC: Appearance = Appearance::new([0.86, 0.86, 0.84], 0.55, 0.0);
const GALVANIZED: Appearance = Appearance::new([0.78, 0.80, 0.83], 0.4, 1.0);
const GYPSUM: Appearance = Appearance::new([0.92, 0.91, 0.88], 0.95, 0.0);
const TIMBER: Appearance = Appearance::new([0.62, 0.42, 0.25], 0.7, 0.0);

/// Installed unit rates (USD), so costs follow quantities.
const CONCRETE_FOUNDATION_PER_M3: f64 = 350.0;
const CONCRETE_SLAB_PER_M3: f64 = 450.0;
const CONCRETE_CORE_PER_M3: f64 = 600.0;
const STEEL_PER_KG: f64 = 4.5;
/// W12×65 column mass per meter.
const W12X65_KG_PER_M: f64 = 96.7;
const COPPER_PIPE_PER_M: f64 = 45.0;
const INSULATED_COPPER_PER_M: f64 = 55.0;
const PVC_WASTE_PER_M: f64 = 70.0;
const DUCT_MAIN_PER_M: f64 = 250.0;
const DUCT_SHAFT_PER_M: f64 = 300.0;
const CABLE_TRAY_PER_M: f64 = 60.0;
const ELECTRICAL_RISER_PER_M: f64 = 150.0;
const PARTITION_PER_M2: f64 = 90.0;
const FEATURE_WALL_PER_M2: f64 = 450.0;

/// What an element is, what it's made of, and what it costs.
#[derive(Clone, Copy)]
struct Spec {
    /// Element type ([`props::types`]).
    kind: &'static str,
    system: &'static str,
    material: &'static str,
    /// `(value, unit)`
    quantity: (f64, &'static str),
    cost: f64,
    color: [f32; 3],
    appearance: Option<Appearance>,
}

impl Spec {
    fn priced(
        kind: &'static str,
        system: &'static str,
        material: &'static str,
        quantity: (f64, &'static str),
        rate: f64,
        color: [f32; 3],
        appearance: Option<Appearance>,
    ) -> Spec {
        Spec {
            kind,
            system,
            material,
            quantity,
            cost: (quantity.0 * rate).round(),
            color,
            appearance,
        }
    }

    fn properties(&self) -> BTreeMap<String, PropertyValue> {
        let mut p = BTreeMap::new();
        p.insert(props::TYPE.into(), PropertyValue::text(self.kind));
        p.insert(props::SYSTEM.into(), PropertyValue::text(self.system));
        p.insert(props::MATERIAL.into(), PropertyValue::text(self.material));
        p.insert(props::COST.into(), PropertyValue::money(self.cost, "USD"));
        let (value, unit) = self.quantity;
        p.insert(
            props::QUANTITY.into(),
            PropertyValue::number((value * 10.0).round() / 10.0, unit),
        );
        p
    }
}

/// The sample project: groups, then entities that reference them, and the site they stand on.
pub struct Project {
    /// What goes in the title block of its drawings.
    pub info: ProjectInfo,
    pub groups: Vec<Group>,
    pub entities: Vec<Entity>,
    pub terrain: Terrain,
}

/// Default lag between a task and what follows it: the next day.
const NEXT_DAY: i64 = DAY;

struct Builder {
    offset: DVec3,
    groups: Vec<Group>,
    out: Vec<Entity>,
    /// Group new entities go into.
    group: Option<GroupId>,
}

impl Builder {
    fn group(&mut self, name: &str, parent: Option<GroupId>) -> GroupId {
        let id = GroupId(self.groups.len() as u32 + 1);
        self.groups.push(Group {
            id,
            name: name.into(),
            parent,
            elevation: None,
            predecessors: vec![],
            note: String::new(),
        });
        id
    }

    /// Add a box from its min/max corners (local coordinates, meters), in the current group.
    fn add(
        &mut self,
        name: impl Into<String>,
        min: [f64; 3],
        max: [f64; 3],
        spec: Spec,
        start: i64,
        end: Option<i64>,
    ) -> EntityId {
        let (min, max) = (DVec3::from(min), DVec3::from(max));
        let id = self.out.len() as u32 + 1;
        self.out.push(Entity {
            lifespan: Lifespan {
                start: Some(Timestamp(start)),
                end: end.map(Timestamp),
            },
            properties: spec.properties().into(),
            appearance: spec.appearance,
            group: self.group,
            ..Entity::boxed(
                id,
                name,
                self.offset + (min + max) * 0.5,
                max - min,
                spec.color,
            )
        });
        EntityId(id)
    }

    /// Install logic: `id` installs after each of `predecessors` (the next day at the earliest).
    fn after(&mut self, id: EntityId, predecessors: &[EntityId]) {
        let e = self
            .out
            .iter_mut()
            .find(|e| e.id == id)
            .expect("after() names an element added earlier");
        e.predecessors
            .extend(predecessors.iter().map(|p| Predecessor {
                id: *p,
                lag: NEXT_DAY,
            }));
    }
}

fn named(name: &str) -> ProjectInfo {
    ProjectInfo {
        name: name.into(),
        ..ProjectInfo::default()
    }
}

const fn day(n: i64) -> i64 {
    PROJECT_START + n * DAY
}

/// The reference project's entities, shifted by `offset` (for example to UTM coordinates).
/// They reference the groups of [`reference_project`].
pub fn reference_scene(offset: DVec3) -> Vec<Entity> {
    reference_project(offset).entities
}

/// The reference project, shifted by `offset` (for example to UTM coordinates).
///
/// Members never share a face plane (coplanar faces z-fight): columns, cores and services stop
/// short of the slab above them, and the foundation sits 0.1 m above grade (the z = 0 grid).
pub fn reference_project(offset: DVec3) -> Project {
    let mut b = Builder {
        offset,
        groups: Vec::new(),
        out: Vec::new(),
        group: None,
    };
    let substructure = b.group("Substructure", None);
    let temporary = b.group("Temporary works", None);
    let levels: Vec<[GroupId; 3]> = (1..=3)
        .map(|n| {
            let level = b.group(&format!("Level {n}"), None);
            [
                b.group("Structure", Some(level)),
                b.group("Services", Some(level)),
                b.group("Finishes", Some(level)),
            ]
        })
        .collect();
    let roof_group = b.group("Roof", None);
    let risers = b.group("Risers & shafts", None);
    const STRUCTURE: usize = 0;
    const SERVICES: usize = 1;
    const FINISHES: usize = 2;
    let grade = 0.1;
    let level_height = 4.0;
    let slab = 0.3;
    let clear = level_height - slab;
    let roof = grade + 3.0 * level_height;

    // ---------------------------------------------------------------- site & structure
    b.group = Some(substructure);
    let foundation = b.add(
        "Foundation slab",
        [-14.0, -10.0, grade - 0.6],
        [14.0, 10.0, grade],
        Spec::priced(
            types::FOOTING,
            STRUCTURAL,
            "Concrete C30/37, reinforced",
            (28.0 * 20.0 * 0.6, "m³"),
            CONCRETE_FOUNDATION_PER_M3,
            FOUNDATION,
            Some(CONCRETE),
        ),
        day(0),
        None,
    );
    b.group = Some(temporary);
    let mast = b.add(
        "Tower crane mast",
        [-21.0, 11.0, 0.0],
        [-19.0, 13.0, 34.0],
        Spec {
            kind: types::CRANE,
            system: TEMPORARY,
            material: "Steel lattice tower (rental)",
            quantity: (34.0, "m"),
            cost: 132_000.0,
            color: CRANE,
            appearance: Some(CRANE_PAINT),
        },
        day(5),
        Some(day(170)),
    );
    b.after(mast, &[foundation]);
    let jib = b.add(
        "Tower crane jib",
        [-28.0, 11.4, 34.0],
        [16.0, 12.6, 35.2],
        Spec {
            kind: types::CRANE,
            system: TEMPORARY,
            material: "Steel lattice jib (rental)",
            quantity: (44.0, "m"),
            cost: 18_000.0,
            color: CRANE,
            appearance: Some(CRANE_PAINT),
        },
        day(6),
        Some(day(168)),
    );
    b.after(jib, &[mast]);

    // Each level: columns and core on the slab below, then the slab above on all of them.
    let mut slab_below = foundation;
    let mut slabs = Vec::new();
    for level in 0..3i64 {
        let base = grade + level as f64 * level_height;
        let start = day(20 + level * 40);
        b.group = Some(levels[level as usize][STRUCTURE]);
        let mut n = 0;
        let mut supports = Vec::new();
        for (gx, x) in ["A", "B", "C", "D"]
            .into_iter()
            .zip([-12.0, -4.0, 4.0, 12.0])
        {
            for (gy, y) in [-8.0, 0.0, 8.0].into_iter().enumerate() {
                n += 1;
                let kg = W12X65_KG_PER_M * clear;
                let column = b.add(
                    format!("Column {gx}{}", gy + 1),
                    [x - 0.25, y - 0.25, base],
                    [x + 0.25, y + 0.25, base + clear],
                    Spec {
                        kind: types::COLUMN,
                        system: STRUCTURAL,
                        material: "Structural steel S355, W12×65",
                        quantity: (kg, "kg"),
                        cost: (kg * STEEL_PER_KG).round(),
                        color: STEEL,
                        appearance: Some(PRIMED_STEEL),
                    },
                    start + n * DAY,
                    None,
                );
                b.after(column, &[slab_below]);
                supports.push(column);
            }
        }
        // Core walls: 6 m square, 0.3 m thick.
        let core = b.add(
            "Core walls",
            [1.0, -3.0, base],
            [7.0, 3.0, base + clear],
            Spec::priced(
                types::WALL,
                STRUCTURAL,
                "Concrete C40/50 shear walls",
                (4.0 * 6.0 * 0.3 * clear, "m³"),
                CONCRETE_CORE_PER_M3,
                CORE,
                Some(CONCRETE),
            ),
            start + 4 * DAY,
            None,
        );
        b.after(core, &[slab_below]);
        supports.push(core);
        // The slab above belongs to the next level up (or the roof).
        b.group = Some(match levels.get(level as usize + 1) {
            Some(next) => next[STRUCTURE],
            None => roof_group,
        });
        let slab = b.add(
            if level < 2 { "Floor slab" } else { "Roof slab" },
            [-13.0, -9.0, base + clear],
            [13.0, 9.0, base + level_height],
            Spec::priced(
                types::SLAB,
                STRUCTURAL,
                "Concrete C30/37 on composite deck",
                (26.0 * 18.0 * slab, "m³"),
                CONCRETE_SLAB_PER_M3,
                SLAB,
                Some(CONCRETE),
            ),
            start + 22 * DAY,
            None,
        );
        b.after(slab, &supports);
        slabs.push(slab);
        slab_below = slab;
    }
    let roof_slab = slab_below;
    b.group = Some(roof_group);
    let plant = b.add(
        "Roof plant",
        [-9.0, -4.5, roof],
        [-3.0, 0.5, roof + 2.5],
        // No render material: lit rendering falls back to the display color.
        Spec {
            kind: types::EQUIPMENT,
            system: HVAC,
            material: "Packaged rooftop air handler",
            quantity: (1.0, "ea"),
            cost: 85_000.0,
            color: FOUNDATION,
            appearance: None,
        },
        day(150),
        None,
    );
    b.after(plant, &[roof_slab]);

    // ---------------------------------------------------------------- vertical services
    // Risers run the full height, so they follow the roof slab.
    let top = roof - 0.4;
    b.group = Some(risers);
    let mut riser_ids = vec![b.add(
        "Cold water riser",
        [1.94, -3.66, grade],
        [2.06, -3.54, top],
        Spec::priced(
            types::PIPE,
            COLD_WATER,
            "Copper pipe, 28 mm",
            (top - grade, "m"),
            COPPER_PIPE_PER_M,
            COLD,
            Some(COPPER),
        ),
        day(124),
        None,
    )];
    riser_ids.push(b.add(
        "Hot water riser",
        [2.34, -3.66, grade],
        [2.46, -3.54, top],
        Spec::priced(
            types::PIPE,
            HOT_WATER,
            "Insulated copper pipe, 28 mm",
            (top - grade, "m"),
            INSULATED_COPPER_PER_M,
            HOT,
            Some(COPPER),
        ),
        day(125),
        None,
    ));
    riser_ids.push(b.add(
        "Waste stack",
        [2.9, -3.8, grade - 0.5],
        [3.1, -3.6, roof + 1.0],
        Spec::priced(
            types::PIPE,
            WASTE,
            "PVC-U soil stack, 110 mm",
            (roof + 1.5 - grade, "m"),
            PVC_WASTE_PER_M,
            WASTE_C,
            Some(PVC),
        ),
        day(126),
        None,
    ));
    riser_ids.push(b.add(
        "Electrical riser",
        [1.35, 3.1, grade],
        [1.65, 3.25, top],
        Spec::priced(
            types::BUSBAR,
            ELECTRICAL,
            "Rising busbar with cabling",
            (top - grade, "m"),
            ELECTRICAL_RISER_PER_M,
            TRAY,
            Some(GALVANIZED),
        ),
        day(128),
        None,
    ));
    riser_ids.push(b.add(
        "Supply air shaft",
        [-7.0, -6.0, grade],
        [-6.0, -5.2, roof + 0.2],
        Spec::priced(
            types::DUCT,
            HVAC,
            "Galvanized steel duct, 1000×800",
            (roof + 0.1 - grade, "m"),
            DUCT_SHAFT_PER_M,
            DUCT,
            Some(GALVANIZED),
        ),
        day(140),
        None,
    ));
    for r in riser_ids {
        b.after(r, &[roof_slab]);
    }

    // ---------------------------------------------------------------- per-floor services & finishes
    let mut first_office_partition = None;
    for level in 0..3i64 {
        let base = grade + level as f64 * level_height;
        // Services follow the slab above them; finishes follow all of the level's services.
        let rough_in = 70 + level * 30;
        let ceiling = slabs[level as usize];
        b.group = Some(levels[level as usize][SERVICES]);
        let mut services = vec![b.add(
            "Cold water branch",
            [-11.0, -3.64, base + 3.26],
            [1.94, -3.56, base + 3.34],
            Spec::priced(
                types::PIPE,
                COLD_WATER,
                "Copper pipe, 22 mm",
                (12.94, "m"),
                COPPER_PIPE_PER_M,
                COLD,
                Some(COPPER),
            ),
            day(rough_in),
            None,
        )];
        services.push(b.add(
            "Hot water branch",
            [-11.0, -3.64, base + 3.13],
            [2.34, -3.56, base + 3.21],
            Spec::priced(
                types::PIPE,
                HOT_WATER,
                "Insulated copper pipe, 22 mm",
                (13.34, "m"),
                INSULATED_COPPER_PER_M,
                HOT,
                Some(COPPER),
            ),
            day(rough_in + 1),
            None,
        ));
        services.push(b.add(
            "Waste branch",
            [-11.0, -3.78, base + 2.82],
            [2.9, -3.62, base + 2.98],
            Spec::priced(
                types::PIPE,
                WASTE,
                "PVC-U waste pipe, 110 mm",
                (13.9, "m"),
                PVC_WASTE_PER_M,
                WASTE_C,
                Some(PVC),
            ),
            day(rough_in + 2),
            None,
        ));
        services.push(b.add(
            "Supply air main",
            [-11.0, -5.8, base + 3.2],
            [9.0, -5.2, base + 3.6],
            Spec::priced(
                types::DUCT,
                HVAC,
                "Galvanized steel duct, 600×400",
                (20.0, "m"),
                DUCT_MAIN_PER_M,
                DUCT,
                Some(GALVANIZED),
            ),
            day(rough_in + 6),
            None,
        ));
        services.push(b.add(
            "Cable tray",
            [-11.0, 4.35, base + 3.4],
            [11.0, 4.65, base + 3.5],
            Spec::priced(
                types::CABLE_TRAY,
                ELECTRICAL,
                "Galvanized cable tray, 300 mm",
                (22.0, "m"),
                CABLE_TRAY_PER_M,
                TRAY,
                Some(GALVANIZED),
            ),
            day(rough_in + 8),
            None,
        ));
        for s in &services {
            b.after(*s, &[ceiling]);
        }
        let finishes = 150 + level * 8;
        b.group = Some(levels[level as usize][FINISHES]);
        let corridor = b.add(
            "Corridor partition",
            [-11.0, -2.05, base],
            [0.5, -1.95, base + 3.6],
            Spec::priced(
                types::PARTITION,
                ARCHITECTURAL,
                "Gypsum board on steel studs",
                (11.5 * 3.6, "m²"),
                PARTITION_PER_M2,
                PARTITION,
                Some(GYPSUM),
            ),
            day(finishes),
            None,
        );
        b.after(corridor, &services);
        let office = b.add(
            "Office partition",
            [-8.05, -8.8, base],
            [-7.95, -2.05, base + 3.6],
            Spec::priced(
                types::PARTITION,
                ARCHITECTURAL,
                "Gypsum board on steel studs",
                (6.75 * 3.6, "m²"),
                PARTITION_PER_M2,
                PARTITION,
                Some(GYPSUM),
            ),
            day(finishes + 2),
            None,
        );
        b.after(office, &[corridor]);
        first_office_partition.get_or_insert(office);
    }
    b.group = Some(levels[0][FINISHES]);
    let lobby = b.add(
        "Lobby feature wall",
        [-3.0, 6.4, grade],
        [3.0, 6.55, grade + 3.0],
        Spec::priced(
            types::CLADDING,
            ARCHITECTURAL,
            "Oak slatted timber cladding",
            (18.0, "m²"),
            FEATURE_WALL_PER_M2,
            TIMBER_C,
            Some(TIMBER),
        ),
        day(175),
        None,
    );
    let first_office_partition =
        first_office_partition.expect("every office floor adds partitions");
    b.after(lobby, &[first_office_partition]);
    let terrain = site_around(&b.out).translated(offset);
    Project {
        info: named("Three-storey building"),
        groups: b.groups,
        entities: b.out,
        terrain,
    }
}

/// A small café on the reference site. The service wall runs along X. Move the
/// counter group 1 m in +X to separate both fixtures from their fixed runs.
///
/// In local metres, the centres of the sink and outlet's back (+Y) faces meet
/// the front (-Y) faces of the waste run and cable tray at (-1.2, 0.2, 1.2)
/// and (0.4, 0.2, 1.2). Each path starts at the wall and ends at the counter.
/// The straight runs have one editable midpoint. The two links to
/// the counter describe installation order only.
pub fn cafe_project(offset: DVec3) -> Project {
    let mut b = Builder {
        offset,
        groups: Vec::new(),
        out: Vec::new(),
        group: None,
    };
    let room = b.group("Room", None);
    let services = b.group("Fixed services", None);
    let counter = b.group("Counter assembly", None);

    b.group = Some(room);
    b.add(
        "Café floor",
        [-3.0, -2.2, 0.02],
        [3.0, 1.8, 0.2],
        Spec::priced(
            types::SLAB,
            STRUCTURAL,
            "Concrete",
            (6.0 * 4.0 * 0.18, "m³"),
            CONCRETE_SLAB_PER_M3,
            SLAB,
            Some(CONCRETE),
        ),
        day(0),
        None,
    );
    b.add(
        "Service wall",
        [-3.0, 1.6, 0.2],
        [3.0, 1.8, 2.8],
        Spec::priced(
            types::WALL,
            ARCHITECTURAL,
            "Gypsum board",
            (6.0 * 2.6, "m²"),
            PARTITION_PER_M2,
            PARTITION,
            Some(GYPSUM),
        ),
        day(1),
        None,
    );

    b.group = Some(services);
    let drain = b.add(
        "Fixed drain",
        [-1.30, 1.4, 0.2],
        [-1.10, 1.6, 1.3],
        Spec::priced(
            types::PIPE,
            WASTE,
            "PVC waste stack",
            (1.1, "m"),
            PVC_WASTE_PER_M,
            WASTE_C,
            Some(PVC),
        ),
        day(2),
        None,
    );
    let panel = b.add(
        "Electrical panel",
        [0.15, 1.4, 1.0],
        [0.65, 1.6, 1.8],
        Spec::priced(
            types::PANEL,
            ELECTRICAL,
            "Painted steel",
            (1.0, "ea"),
            600.0,
            TRAY,
            Some(GALVANIZED),
        ),
        day(2),
        None,
    );
    let waste = b.add(
        "Waste run",
        [-1.24, 0.2, 1.16],
        [-1.16, 1.4, 1.24],
        Spec::priced(
            types::PIPE,
            WASTE,
            "PVC waste pipe",
            (1.2, "m"),
            PVC_WASTE_PER_M,
            WASTE_C,
            Some(PVC),
        ),
        day(5),
        None,
    );
    let tray = b.add(
        "Cable tray",
        [0.33, 0.2, 1.17],
        [0.47, 1.4, 1.23],
        Spec::priced(
            types::CABLE_TRAY,
            ELECTRICAL,
            "Galvanized steel",
            (1.2, "m"),
            CABLE_TRAY_PER_M,
            TRAY,
            Some(GALVANIZED),
        ),
        day(7),
        None,
    );
    b.after(waste, &[drain]);
    b.after(tray, &[panel]);

    b.group = Some(counter);
    let cabinet = b.add(
        "Service counter",
        [-1.8, -0.6, 0.2],
        [1.0, 0.2, 1.1],
        Spec::priced(
            types::EQUIPMENT,
            ARCHITECTURAL,
            "Oak",
            (1.0, "ea"),
            1800.0,
            TIMBER_C,
            Some(TIMBER),
        ),
        day(8),
        None,
    );
    let sink = b.add(
        "Sink",
        [-1.48, -0.28, 1.1],
        [-0.92, 0.2, 1.3],
        Spec::priced(
            types::EQUIPMENT,
            WASTE,
            "Stainless steel",
            (1.0, "ea"),
            450.0,
            DUCT,
            Some(GALVANIZED),
        ),
        day(9),
        None,
    );
    let outlet = b.add(
        "Power outlet",
        [0.30, 0.06, 1.1],
        [0.50, 0.2, 1.3],
        Spec::priced(
            types::EQUIPMENT,
            ELECTRICAL,
            "Polycarbonate",
            (1.0, "ea"),
            80.0,
            TRAY,
            None,
        ),
        day(9),
        None,
    );
    b.after(cabinet, &[waste, tray]);
    b.after(sink, &[cabinet]);
    b.after(outlet, &[cabinet]);

    // Offsets in each component's own frame. Keep the contacts independent of survey origin.
    for (run, source, height, fixture, depth) in [
        (waste, drain, 0.45, sink, 0.24),
        (tray, panel, -0.2, outlet, 0.07),
    ] {
        let entity = b
            .out
            .iter_mut()
            .find(|e| e.id == run)
            .expect("both runs were added");
        entity.route = Some(Box::new(Route {
            start: RouteEnd {
                point: DVec3::Y * 0.6,
                attach: Some(Attachment {
                    entity: source,
                    at: DVec3::new(0.0, -0.1, height),
                }),
            },
            bends: vec![DVec3::ZERO],
            end: RouteEnd {
                point: -DVec3::Y * 0.6,
                attach: Some(Attachment {
                    entity: fixture,
                    at: DVec3::Y * depth,
                }),
            },
        }));
    }

    Project {
        info: named("Café"),
        groups: b.groups,
        entities: b.out,
        terrain: reference_terrain(offset),
    }
}

/// The site around the reference project, shifted by `offset` (see [`site_around`]).
pub fn reference_terrain(offset: DVec3) -> Terrain {
    reference_project(offset).terrain
}

/// A neutral, gently rolling site for `entities` (given at the origin): 240 m square at 2 m
/// cells, rising a few meters toward the north-east with a low roll and a soft swale to the
/// south, never steeper than 1:8, with a flat pad at z = 0 under every element (plus 6 m) that
/// eases into the slope over 30 m. Context, not design: nothing about it draws the eye.
fn site_around(entities: &[Entity]) -> Terrain {
    let (mut x0, mut y0, mut x1, mut y1) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for e in entities {
        let b = e.world_bounds();
        (x0, y0) = (x0.min(b.min.x), y0.min(b.min.y));
        (x1, y1) = (x1.max(b.max.x), y1.max(b.max.y));
    }
    let margin = 6.0;
    let pad = [x0 - margin, y0 - margin, x1 + margin, y1 + margin];
    let blend = 30.0;
    let natural = |x: f64, y: f64| {
        let rise = 0.022 * (0.6 * x + 0.8 * y);
        let roll = 0.9 * (x / 41.0).sin() * (y / 53.0).cos();
        let swale = -1.4 * (-((y + 72.0) / 22.0).powi(2)).exp() * (1.0 + 0.3 * (x / 30.0).sin());
        rise + roll + swale
    };
    let height = |x: f64, y: f64| {
        let dx = (pad[0] - x).max(x - pad[2]).max(0.0);
        let dy = (pad[1] - y).max(y - pad[3]).max(0.0);
        let t = (dx.hypot(dy) / blend).clamp(0.0, 1.0);
        let ease = t * t * (3.0 - 2.0 * t);
        ease * natural(x, y)
    };
    Terrain::from_fn([-120.0, -120.0], 2.0, 121, 121, height)
}

#[cfg(test)]
mod cafe_tests {
    use super::*;
    use basil_core::{
        BrokenConnection, Command, Engine, EntityPatch, EntityPose, RouteSide, Scene,
    };

    const WASTE_RUN: EntityId = EntityId(5);
    const CABLE_TRAY: EntityId = EntityId(6);
    const COUNTER: EntityId = EntityId(7);
    const SINK: EntityId = EntityId(8);
    const OUTLET: EntityId = EntityId(9);
    const EPS: f64 = 1e-8; // Metres, including roundoff at SURVEY_OFFSET.

    fn load(offset: DVec3) -> Engine {
        let p = cafe_project(offset);
        let mut engine = Engine::new();
        for command in [
            Command::UpsertGroups {
                groups: p.groups.clone(),
            },
            Command::UpsertEntities {
                entities: p.entities.clone(),
            },
            Command::SetTerrain {
                terrain: Some(p.terrain),
            },
        ] {
            engine.dispatch(&command).unwrap();
        }
        assert_eq!(engine.scene().groups(), p.groups);
        assert_eq!(
            engine.scene().entities(),
            p.entities,
            "no dates pushed on load"
        );
        engine
    }

    fn contacts(scene: &Scene) -> [(DVec3, DVec3); 2] {
        [(SINK, WASTE_RUN), (OUTLET, CABLE_TRAY)].map(|(fixture, run)| {
            let a = scene.get(fixture).unwrap().world_bounds();
            let b = scene.get(run).unwrap().world_bounds();
            (a.center().with_y(a.max.y), b.center().with_y(b.min.y))
        })
    }

    #[test]
    fn cafe_loads_with_level_ground_and_two_service_contacts() {
        for offset in [DVec3::ZERO, SURVEY_OFFSET] {
            let engine = load(offset);
            let scene = engine.scene();
            assert!(basil_core::scene::groups_form_forest(scene.groups()));
            assert!(basil_core::scene::systems_are_valid(scene.systems()));
            let parts = [
                ("Café floor", 1, STRUCTURAL, 0),
                ("Service wall", 1, ARCHITECTURAL, 1),
                ("Fixed drain", 2, WASTE, 2),
                ("Electrical panel", 2, ELECTRICAL, 2),
                ("Waste run", 2, WASTE, 5),
                ("Cable tray", 2, ELECTRICAL, 7),
                ("Service counter", 3, ARCHITECTURAL, 8),
                ("Sink", 3, WASTE, 9),
                ("Power outlet", 3, ELECTRICAL, 9),
            ];
            assert_eq!(scene.len(), parts.len());
            for (id, (name, group, system, start)) in (1..).zip(parts) {
                let e = scene.get(EntityId(id)).unwrap();
                assert_eq!(e.name, name);
                assert_eq!(e.group, Some(GroupId(group)));
                assert!(scene.group(GroupId(group)).is_some());
                assert_eq!(e.text(props::SYSTEM), Some(system));
                assert!(scene.system(system).is_some());
                assert_eq!(e.lifespan.start, Some(Timestamp(day(start))));
                for point in e.world_corners() {
                    assert_eq!(
                        scene.terrain().unwrap().height_at(point.x, point.y),
                        Some(0.0)
                    );
                }
            }
            let counter = scene.get(COUNTER).unwrap();
            let wall = scene.get(EntityId(2)).unwrap().world_bounds();
            assert!(counter.world_bounds().max.x + 1.0 <= wall.max.x);
            assert_eq!(counter.predecessors.len(), 2);
            for run in [WASTE_RUN, CABLE_TRAY] {
                assert_eq!(counter.predecessor(run).unwrap().lag, DAY);
            }
            for ((fixture, run), x) in contacts(scene).into_iter().zip([-1.2, 0.4]) {
                assert!(fixture.distance(offset + DVec3::new(x, 0.2, 1.2)) < EPS);
                assert!(fixture.distance(run) < EPS);
            }
        }
    }

    #[test]
    fn cafe_counter_move_opens_a_one_metre_gap_at_each_contact() {
        for offset in [DVec3::ZERO, SURVEY_OFFSET] {
            let mut engine = load(offset);
            let original = engine.scene().clone();
            let assembly = original.get(COUNTER).unwrap().group;
            let poses = |delta| {
                original
                    .entities()
                    .iter()
                    .filter(|e| e.group == assembly)
                    .map(|e| {
                        let mut pose = e.pose();
                        pose.origin += delta;
                        EntityPose { id: e.id, pose }
                    })
                    .collect()
            };

            engine
                .dispatch(&Command::SetPoses {
                    poses: poses(DVec3::X),
                })
                .unwrap();
            let moved = engine.scene();
            for (fixture, run) in contacts(moved) {
                assert!((fixture - run).distance(DVec3::X) < EPS);
            }
            // Only these three origins change. Compare complete entities so a
            // move cannot silently change links, dates, IDs, sizes or systems.
            assert_eq!(moved.entities().len(), original.len());
            for part in original.entities() {
                let mut expected = part.clone();
                if [COUNTER, SINK, OUTLET].contains(&part.id) {
                    expected.origin += DVec3::X;
                }
                assert_eq!(moved.get(part.id), Some(&expected), "{}", part.name);
            }
            assert_eq!(moved.systems(), original.systems());
            assert_eq!(moved.groups(), original.groups());

            engine
                .dispatch(&Command::SetPoses {
                    poses: poses(DVec3::ZERO),
                })
                .unwrap();
            assert_eq!(engine.scene(), &original);
            for (fixture, run) in contacts(engine.scene()) {
                assert!(fixture.distance(run) < EPS);
            }
        }
    }

    #[test]
    fn cafe_broken_connections_follow_intent_through_one_repair() {
        for offset in [DVec3::ZERO, SURVEY_OFFSET] {
            let mut engine = load(offset);
            let original = engine.scene().clone();
            assert!(original.broken_connections().is_empty());
            let assembly = vec![COUNTER, SINK, OUTLET];
            engine
                .dispatch(&Command::MoveEntities {
                    ids: assembly.clone(),
                    delta: DVec3::X,
                })
                .unwrap();
            let moved = engine.scene().clone();
            let reports = engine.scene().broken_connections();
            assert_eq!(reports.len(), 2);
            for (b, (run, component)) in reports
                .iter()
                .zip([(WASTE_RUN, SINK), (CABLE_TRAY, OUTLET)])
            {
                assert_eq!(
                    (b.run, b.side, b.component),
                    (run, RouteSide::End, component)
                );
                assert!((b.gap.unwrap() - 1.0).abs() < EPS);
            }
            assert_eq!(engine.scene(), &moved);

            // A different sink at the old contact cannot stand in for the intended one.
            let mut other = original.get(SINK).unwrap().clone();
            other.id = EntityId(10);
            engine
                .dispatch(&Command::UpsertEntities {
                    entities: vec![other],
                })
                .unwrap();
            assert_eq!(engine.scene().broken_connections(), reports);
            engine
                .dispatch(&Command::RemoveEntities {
                    ids: vec![EntityId(10)],
                })
                .unwrap();

            let initial = original.get(WASTE_RUN).unwrap().route.as_deref().unwrap();
            let mut repair = initial.clone();
            repair.end.point += DVec3::X;
            let set = |route| Command::SetRoute {
                id: WASTE_RUN,
                route: Some(route),
            };
            engine.dispatch(&set(repair)).unwrap();
            assert_eq!(engine.scene().broken_connections(), reports[1..]);
            engine.dispatch(&set(initial.clone())).unwrap();
            assert_eq!(engine.scene(), &moved);
            engine
                .dispatch(&Command::MoveEntities {
                    ids: assembly,
                    delta: -DVec3::X,
                })
                .unwrap();
            assert!(engine.scene().broken_connections().is_empty());

            let sink = original.get(SINK).unwrap().clone();
            engine
                .dispatch(&Command::RemoveEntities { ids: vec![SINK] })
                .unwrap();
            assert_eq!(
                engine.scene().broken_connections(),
                [BrokenConnection {
                    run: WASTE_RUN,
                    side: RouteSide::End,
                    component: SINK,
                    gap: None,
                }]
            );
            engine
                .dispatch(&Command::UpsertEntities {
                    entities: vec![sink],
                })
                .unwrap();
            assert!(engine.scene().broken_connections().is_empty());
        }
    }

    #[test]
    fn cafe_tolerance_is_inclusive_at_both_offsets() {
        for offset in [DVec3::ZERO, SURVEY_OFFSET] {
            let mut engine = load(offset);
            let initial = engine.scene().get(SINK).unwrap().pose();
            for (metres, gap, broken) in [
                (0.0, 0.0, false),
                (0.0, 0.000_001, true),
                (0.001, 0.000_999, false),
                (0.001, 0.001, false),
                (0.001, 0.001_001, true),
            ] {
                engine
                    .dispatch(&Command::SetConnectionTolerance { metres })
                    .unwrap();
                let mut pose = initial;
                pose.origin.y += gap;
                engine
                    .dispatch(&Command::SetPose { id: SINK, pose })
                    .unwrap();
                let warnings = engine.scene().broken_connections();
                assert_eq!(warnings.len(), usize::from(broken), "{offset:?} at {gap}");
                if broken {
                    assert_eq!(warnings[0].component, SINK);
                    assert!((warnings[0].gap.unwrap() - gap).abs() < EPS);
                }
            }
            engine
                .dispatch(&Command::SetPose {
                    id: SINK,
                    pose: initial,
                })
                .unwrap();
            engine
                .dispatch(&Command::SetConnectionTolerance { metres: 0.0 })
                .unwrap();
            engine
                .dispatch(&Command::MoveEntities {
                    ids: vec![EntityId(3), WASTE_RUN, SINK],
                    delta: DVec3::new(1.0, 0.3, 0.2),
                })
                .unwrap();
            assert!(engine.scene().broken_connections().is_empty());
        }
    }

    #[test]
    fn cafe_restoring_each_service_link_pushes_the_counter_behind_it() {
        let mut engine = load(DVec3::ZERO);
        let original = engine.scene().clone();
        for from in [WASTE_RUN, CABLE_TRAY] {
            engine
                .dispatch(&Command::Unlink { from, to: COUNTER })
                .unwrap();
        }
        let start = |e: &Engine| e.scene().get(COUNTER).unwrap().lifespan.start.unwrap();
        assert_eq!(start(&engine), Timestamp(day(8)), "unlink keeps dates");
        engine
            .dispatch(&Command::UpdateEntity {
                id: COUNTER,
                patch: EntityPatch {
                    lifespan: Some(Lifespan::from(Timestamp(day(3)))),
                    ..EntityPatch::default()
                },
            })
            .unwrap();
        assert_eq!(start(&engine), Timestamp(day(3)));

        // Restoring the earlier run first makes each link's effect observable.
        for (from, expected_day) in [(WASTE_RUN, 6), (CABLE_TRAY, 8)] {
            engine
                .dispatch(&Command::Link {
                    from,
                    to: COUNTER,
                    lag: Some(DAY),
                })
                .unwrap();
            assert_eq!(start(&engine), Timestamp(day(expected_day)));
        }
        assert_eq!(engine.scene(), &original);
        let order = engine.scene().installation_order();
        let rank = |id| order.iter().position(|e| e.id == id).unwrap();
        for run in [WASTE_RUN, CABLE_TRAY] {
            assert!(rank(run) < rank(COUNTER));
        }
        assert!(
            engine
                .dispatch(&Command::Link {
                    from: COUNTER,
                    to: WASTE_RUN,
                    lag: Some(DAY),
                })
                .is_err()
        );
        assert_eq!(engine.scene(), &original, "cycle rejected atomically");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use basil_core::Scene;

    fn scene() -> Scene {
        let mut s = Scene::new();
        for e in reference_scene(DVec3::ZERO) {
            s.upsert(e);
        }
        s
    }

    #[test]
    fn the_site_is_gentle_and_level_under_the_building() {
        let p = reference_project(DVec3::ZERO);
        let t = &p.terrain;
        assert!(t.is_valid());
        // Flat at z = 0 under every element's footprint.
        for e in &p.entities {
            for c in e.world_corners() {
                assert_eq!(t.height_at(c.x, c.y), Some(0.0), "{} at {c:?}", e.name);
            }
        }
        // Never steeper than 1:8 between neighboring nodes.
        let mut steepest = 0.0f64;
        for r in 0..t.rows - 1 {
            for c in 0..t.columns - 1 {
                let h = t.height(c, r);
                steepest = steepest
                    .max((t.height(c + 1, r) - h).abs() / t.cell)
                    .max((t.height(c, r + 1) - h).abs() / t.cell);
            }
        }
        assert!(steepest <= 1.0 / 8.0, "steepest grade {steepest}");
        // Some relief: a few meters across the site, but gentle.
        let b = t.bounds();
        let relief = b.max.z - b.min.z;
        assert!((3.0..12.0).contains(&relief), "relief {relief} m");
        // It moves with the project.
        let far = reference_terrain(SURVEY_OFFSET);
        assert_eq!(
            far.origin,
            [t.origin[0] + 612_300.0, t.origin[1] + 4_123_400.0]
        );
    }

    #[test]
    fn project_is_grouped_and_its_logic_already_holds() {
        let p = reference_project(DVec3::ZERO);
        assert!(basil_core::scene::groups_form_forest(&p.groups));
        let mut entities = p.entities.clone();
        assert!(
            basil_core::schedule::reschedule(&mut entities, &p.groups) == Some(vec![]),
            "the dates satisfy every link, so loading moves nothing"
        );
        // Loads through the engine as-is.
        let mut e = basil_core::Engine::new();
        e.dispatch(&basil_core::Command::UpsertGroups {
            groups: p.groups.clone(),
        })
        .unwrap();
        e.dispatch(&basil_core::Command::UpsertEntities {
            entities: p.entities.clone(),
        })
        .unwrap();
        assert_eq!(e.scene().entities(), &p.entities[..]);

        let mut seen = std::collections::BTreeSet::new();
        for x in &p.entities {
            let g = x.group.expect("every element is in a group");
            assert!(p.groups.iter().any(|y| y.id == g));
            assert!(
                seen.insert((g, x.name.clone())),
                "{} is not unique in its group",
                x.name
            );
        }
        let label = |name: &str, group: &str| {
            p.entities
                .iter()
                .find(|x| {
                    x.name == name && e.scene().group_label(x.group.unwrap()).unwrap() == group
                })
                .unwrap()
        };
        // Many to one: the level 2 floor slab waits for all twelve columns and the core below.
        assert_eq!(
            label("Floor slab", "Level 2 › Structure")
                .predecessors
                .len(),
            13
        );
        assert_eq!(
            label("Corridor partition", "Level 3 › Finishes")
                .predecessors
                .len(),
            5
        );
        assert_eq!(
            label("Column B2", "Level 1 › Structure").predecessors.len(),
            1
        );
    }

    #[test]
    fn schedule_shape() {
        let s = scene();
        assert_eq!(s.len(), 73);
        assert_eq!(
            s.visible_at(Timestamp(PROJECT_START)).count(),
            1,
            "only the foundation on day 0"
        );
        assert_eq!(
            s.visible_at(Timestamp(PROJECT_END)).count(),
            71,
            "crane dismantled by the end"
        );
    }

    #[test]
    fn every_entity_has_material_and_cost() {
        let total: f64 = reference_scene(DVec3::ZERO)
            .iter()
            .map(|e| {
                assert!(
                    matches!(
                        e.property(props::MATERIAL),
                        Some(PropertyValue::Text { .. })
                    ),
                    "{}",
                    e.name
                );
                match e.property(props::COST) {
                    Some(PropertyValue::Money { amount, currency })
                        if currency == "USD" && *amount > 0.0 =>
                    {
                        *amount
                    }
                    other => panic!("{}: cost {other:?}", e.name),
                }
            })
            .sum();
        assert_eq!(total, 707_193.0);
    }

    #[test]
    fn every_entity_has_a_known_system() {
        let known = [
            STRUCTURAL,
            COLD_WATER,
            HOT_WATER,
            WASTE,
            HVAC,
            ELECTRICAL,
            ARCHITECTURAL,
            TEMPORARY,
        ];
        let mut used = std::collections::BTreeSet::new();
        for e in reference_scene(DVec3::ZERO) {
            let system = e
                .text(props::SYSTEM)
                .unwrap_or_else(|| panic!("{} has no system", e.name));
            assert!(
                known.contains(&system),
                "{}: unknown system {system}",
                e.name
            );
            used.insert(system.to_string());
            if e.name != "Roof plant" {
                assert!(e.appearance.is_some(), "{} has no render material", e.name);
            }
        }
        assert_eq!(
            used.len(),
            known.len(),
            "the demo should exercise every system"
        );
    }

    #[test]
    fn everything_is_scheduled_within_the_project() {
        for e in reference_scene(DVec3::ZERO) {
            let start = e.lifespan.start.unwrap().0;
            assert!(
                (PROJECT_START..PROJECT_END).contains(&start),
                "{} starts outside the project",
                e.name
            );
        }
    }

    #[test]
    fn project_start_is_march_2027() {
        // 2027-03-01: 57 years after 1970 with 14 leap days, plus 59 days into 2027.
        assert_eq!(PROJECT_START, ((57 * 365 + 14) + 59) * DAY);
    }

    #[test]
    fn no_coplanar_horizontal_faces() {
        // Top faces of members never coincide with the top face of a slab.
        let s = scene();
        let tops = |pred: &dyn Fn(&str) -> bool| -> Vec<f64> {
            s.entities()
                .iter()
                .filter(|e| pred(&e.name))
                .map(|e| e.world_bounds().max.z)
                .collect()
        };
        let slab_tops = tops(&|n| n.contains("slab"));
        for t in tops(&|n| n.contains("column") || n.contains("core")) {
            assert!(
                slab_tops.iter().all(|s| (s - t).abs() > 0.01),
                "member top at {t} is coplanar with a slab"
            );
        }
    }
}
