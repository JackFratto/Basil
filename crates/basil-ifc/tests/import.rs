//! What becomes of each product in a file: an element at its place, with its shape, color, group
//! and properties, or a line in the report. `tests/data/README.md` has the files' measurements.

#![expect(clippy::panic, reason = "a panic is a failed test")]

use basil_core::{Entity, Geometry, ImportedModel, PropertyValue, Ray, Timestamp, Vec3, props};
use basil_ifc::{IfcError, import};
use glam::DQuat;

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

const TURNED: &[u8] = include_bytes!("data/TurnedStudio.ifc");
const TWO_STOREYS: &[u8] = include_bytes!("data/TwoStoreys.ifc");
const HOUSES: [&[u8]; 3] = [
    include_bytes!("data/Building-Architecture-IFC2X3.ifc"),
    include_bytes!("data/Building-Architecture-IFC4.ifc"),
    include_bytes!("data/Building-Architecture-IFC4X3.ifc"),
];
const INSTALLED: Timestamp = Timestamp(1_750_000_000);

fn read(bytes: &[u8]) -> ImportedModel {
    import(bytes, INSTALLED).expect("the sample is valid IFC")
}

fn element<'a>(model: &'a ImportedModel, name: &str) -> &'a Entity {
    model
        .entities
        .iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("no element is called {name}"))
}

/// The names of the groups an element is in, outermost first.
fn path(model: &ImportedModel, entity: &Entity) -> Vec<String> {
    let mut names = Vec::new();
    let mut at = entity.group;
    while let Some(id) = at {
        let group = model.groups.iter().find(|g| g.id == id).expect("it exists");
        names.push(group.name.clone());
        at = group.parent;
    }
    names.reverse();
    names
}

fn text<'a>(entity: &'a Entity, key: &str) -> Option<&'a str> {
    match entity.properties.get(key)? {
        PropertyValue::Text { value } => Some(value),
        _ => None,
    }
}

#[track_caller]
fn assert_near(a: Vec3, b: Vec3) {
    assert!(a.distance(b) < 0.001, "{a} is not within 1 mm of {b}");
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn walls_have_their_documented_size_place_group_and_properties() {
    let model = read(TWO_STOREYS);
    assert_eq!(model.entities.len(), 2);
    for (name, storey, min, max) in [
        ("Lobby wall", "Ground", [0.0, 0.0, 0.0], [4.0, 0.2, 2.8]),
        ("Gallery wall", "Upper", [0.5, 1.0, 3.0], [3.5, 1.2, 5.6]),
    ] {
        let wall = element(&model, name);
        let bounds = wall.world_bounds();
        assert_near(bounds.min, min.into());
        assert_near(bounds.max, max.into());
        assert_eq!(path(&model, wall), ["Courtyard", "Studio", storey]);
        assert_eq!(text(wall, props::STOREY), Some(storey));
        assert_eq!(text(wall, props::TYPE), Some("Wall"));
        assert_eq!(wall.lifespan.start, Some(INSTALLED));
        assert_eq!(wall.lifespan.end, None);
        assert!(wall.predecessors.is_empty());
    }
    let lobby = element(&model, "Lobby wall");
    assert_eq!(
        text(lobby, props::GLOBAL_ID),
        Some("0Basil0000000000000009")
    );
    assert_eq!(text(lobby, "Pset_WallCommon.FireRating"), Some("REI60"));
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn a_turned_wall_keeps_its_own_axes() {
    let model = read(TURNED);
    let wall = element(&model, "Turned wall");
    assert_near(wall.size(), Vec3::new(5.0, 0.2, 3.0));
    assert_near(wall.origin, Vec3::new(10.0, 5.0, 1.5));
    let turn = DQuat::from_rotation_z(30f64.to_radians());
    assert!(
        wall.rotation.angle_between(turn) < 1e-6,
        "{}",
        wall.rotation
    );
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn openings_are_cut_out_of_a_wall() {
    let model = read(TURNED);
    let wall = element(&model, "Turned wall");
    // Straight at the wall from in front of it, `along` meters from its middle and `up` from the
    // ground.
    let hits = |along: f64, up: f64| {
        let turn = DQuat::from_rotation_z(30f64.to_radians());
        let at = Vec3::new(10.0, 5.0, up) + turn * Vec3::new(along, -3.0, 0.0);
        let ray = Ray::new(at, turn * Vec3::Y);
        wall.intersect_ray(&ray).is_some()
    };
    for (what, along, up) in [("doorway", -1.2, 1.0), ("window", 1.0, 1.4)] {
        assert!(!hits(along, up), "the wall fills its {what}");
    }
    for (what, along, up) in [
        ("above the door", -1.2, 2.2),
        ("beside the door", -1.7, 1.0),
        ("between them", 0.0, 1.0),
        ("under the window", 1.0, 0.8),
        ("above the window", 1.0, 2.0),
    ] {
        assert!(hits(along, up), "the wall is missing {what}");
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn a_shape_the_file_repeats_is_shared() {
    let model = read(TURNED);
    let mesh = |name| match &element(&model, name).geometry {
        Geometry::Mesh(mesh) => mesh,
        Geometry::Box { .. } => panic!("{name} is a box"),
    };
    // One is turned 45 degrees, and each is written out in full.
    assert!(mesh("Column 1").shares_data_with(mesh("Column 2")));
    assert!(!mesh("Column 1").shares_data_with(mesh("Turned wall")));
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn elements_take_the_color_of_their_largest_surface() {
    let model = read(TURNED);
    // Its pane is larger than its wooden sill.
    let window = element(&model, "North window");
    assert_eq!(window.color, [0.5, 0.7, 0.8]);
    let glass = window.appearance.expect("glass is see-through");
    assert!((glass.opacity - 0.25).abs() < 1e-6, "{glass:?}");
    // Its own, though its openings are cut.
    assert_eq!(element(&model, "Turned wall").color, [0.9, 0.85, 0.8]);
    // From the material, and opaque.
    let column = element(&model, "Column 1");
    assert_eq!(column.color, [0.7, 0.7, 0.65]);
    assert_eq!(column.appearance, None);
}

/// Every product is shown or counted.
#[track_caller]
fn assert_reconciled(model: &ImportedModel) {
    let report = &model.report;
    assert_eq!(
        report.products,
        model.entities.len() + report.not_parts + report.without_shape + report.failed.len(),
        "{report:?}"
    );
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn every_product_is_accounted_for() {
    let model = read(TURNED);
    let report = &model.report;
    assert_reconciled(&model);
    let names: Vec<_> = model.entities.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Turned wall",
            "Front door",
            "North window",
            "Column 1",
            "Column 2",
            "Room 1",
            "Wall with a bad opening",
            "Shelf 1",
            "Shelf 2"
        ]
    );
    // The site, building and storey are groups; the rest are three openings and a note.
    assert_eq!(report.not_parts, 3 + 3 + 1);
    assert_eq!(report.without_shape, 1, "the chair");
    let failed: Vec<_> = report
        .failed
        .iter()
        .map(|p| (p.global_id.as_str(), p.name.as_str(), p.reason.as_str()))
        .collect();
    assert_eq!(
        failed,
        [(
            "0Turned000000000000027",
            "Broken beam",
            "its shape couldn't be read"
        )]
    );
    // These are shown, but not as the file has them.
    let incomplete: Vec<_> = report.incomplete.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        incomplete,
        ["Wall with a bad opening", "Shelf 1", "Shelf 2"]
    );
    // The air in a room would cover the building around it.
    assert_eq!(model.hidden, [element(&model, "Room 1").id]);
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn the_same_file_reads_the_same_every_time() {
    for bytes in [TURNED, TWO_STOREYS, HOUSES[1]] {
        assert_eq!(read(bytes), read(bytes));
        let ids: Vec<_> = read(bytes).entities.iter().map(|e| e.id.0).collect();
        assert_eq!(ids, (1..=ids.len() as u32).collect::<Vec<_>>());
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn the_sample_house_reads_in_every_schema() {
    for bytes in HOUSES {
        let model = read(bytes);
        assert_reconciled(&model);
        assert!(model.report.failed.is_empty(), "{:?}", model.report);
        let count = |kind: &str| {
            let of_kind = |e: &&Entity| text(e, props::TYPE) == Some(kind);
            model.entities.iter().filter(of_kind).count()
        };
        assert_eq!((count("Wall"), count("Slab"), count("Space")), (4, 3, 2));
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn a_repeated_global_id_is_refused() {
    let twice = std::str::from_utf8(TWO_STOREYS)
        .expect("the sample is ASCII")
        .replace("0Basil0000000000000011", "0Basil0000000000000009");
    assert_eq!(
        import(twice.as_bytes(), INSTALLED),
        Err(IfcError::InvalidStructure("duplicate product GlobalId"))
    );
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn a_material_list_that_names_itself_still_gives_its_color() {
    let looped = std::str::from_utf8(TURNED)
        .expect("the sample is ASCII")
        .replace("(#87,#98),#100);", "(#87,#98),#180);")
        .replace(
            "#100=IFCMATERIAL(",
            "#180=IFCMATERIALLIST((#180,#180,#100));\n#100=IFCMATERIAL(",
        );
    let model = read(looped.as_bytes());
    assert_eq!(element(&model, "Column 1").color, [0.7, 0.7, 0.65]);
}
