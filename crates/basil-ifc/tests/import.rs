//! What becomes of each product in a file: an element at its place, with its shape, color, group
//! and properties, or a line in the report. `tests/data/README.md` has the files' measurements.

#![expect(clippy::panic, reason = "a panic is a failed test")]

use basil_core::{
    Entity, Geometry, ImportedModel, Lifespan, Mesh, PropertyValue, Ray, Timestamp, Vec3, props,
};
use basil_ifc::{IfcError, import, import_with_progress};
use glam::DQuat;
use std::fmt::Write;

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
    // In meters, though the file is in millimeters.
    let elevations = model.groups.iter().map(|g| (g.name.as_str(), g.elevation));
    assert_eq!(
        elevations.collect::<Vec<_>>(),
        [
            ("Courtyard", None),
            ("Studio", None),
            ("Ground", Some(0.0)),
            ("Upper", Some(3.0))
        ]
    );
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

/// How a file says where a wall's opening is.
#[derive(Clone, Copy, Debug)]
enum Placed {
    InTheWall,
    InTheStorey,
    /// It has no place, and its shape is in the building's coordinates.
    Nowhere,
}

/// A 4 × 0.2 × 3 m wall whose middle is at (`x`, 0) m, turned by `turn` radians, with a window
/// opening 1.2 m wide and 1 m high. The opening's middle is `along` meters from the wall's, and its
/// sill is at 0.9 m.
#[derive(Clone, Copy)]
struct WallWithWindow {
    x: f64,
    turn: f64,
    along: f64,
}

/// A file with `walls` in it: "Wall 1" and so on. `more` is added to its records. The solid of
/// wall `n` is record `n25`.
fn file_of(walls: &[WallWithWindow], placed: Placed, more: &str) -> String {
    let mut data = String::from(
        "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
         #3=IFCDIRECTION((0.,0.,1.));\n\
         #4=IFCGEOMETRICREPRESENTATIONCONTEXT($,'Model',3,0.00001,#2,$);\n\
         #5=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n#6=IFCUNITASSIGNMENT((#5));\n\
         #7=IFCPROJECT('0Walls0000000000000001',$,'Walls',$,$,$,$,(#4),#6);\n\
         #9=IFCDIRECTION((1.,0.,0.));\n#10=IFCLOCALPLACEMENT($,#2);\n",
    );
    for (i, WallWithWindow { x, turn, along }) in walls.iter().enumerate() {
        let n = i + 1;
        let (cos, sin) = (turn.cos(), turn.sin());
        let in_wall = format!("{along:.12},0.,0.9");
        let in_world = format!("{:.12},{:.12},0.9", x + along * cos, along * sin);
        let turned = format!("#{n}21");
        // Where the opening is and faces, what that is in, the axes of its solid and its place.
        let (at, toward, within, solid, place) = match placed {
            Placed::InTheWall => (
                in_wall,
                "#9",
                format!("#{n}23"),
                "#2".into(),
                format!("#{n}42"),
            ),
            Placed::InTheStorey => (
                in_world,
                &*turned,
                "#10".into(),
                "#2".into(),
                format!("#{n}42"),
            ),
            Placed::Nowhere => (
                in_world,
                &*turned,
                "#10".into(),
                format!("#{n}41"),
                "$".into(),
            ),
        };
        let _ = write!(
            data,
            "#{n}20=IFCCARTESIANPOINT(({x:.12},0.,0.));\n\
             #{n}21=IFCDIRECTION(({cos:.15},{sin:.15},0.));\n\
             #{n}22=IFCAXIS2PLACEMENT3D(#{n}20,#3,#{n}21);\n\
             #{n}23=IFCLOCALPLACEMENT(#10,#{n}22);\n\
             #{n}24=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,4.,0.2);\n\
             #{n}25=IFCEXTRUDEDAREASOLID(#{n}24,#2,#3,3.);\n\
             #{n}26=IFCSHAPEREPRESENTATION(#4,'Body','SweptSolid',(#{n}25));\n\
             #{n}27=IFCPRODUCTDEFINITIONSHAPE($,$,(#{n}26));\n\
             #{n}28=IFCWALL('0Walls{n:013}100',$,'Wall {n}',$,$,#{n}23,#{n}27,$,$);\n\
             #{n}40=IFCCARTESIANPOINT(({at}));\n\
             #{n}41=IFCAXIS2PLACEMENT3D(#{n}40,#3,{toward});\n\
             #{n}42=IFCLOCALPLACEMENT({within},#{n}41);\n\
             #{n}43=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,1.2,0.4);\n\
             #{n}44=IFCEXTRUDEDAREASOLID(#{n}43,{solid},#3,1.);\n\
             #{n}45=IFCSHAPEREPRESENTATION(#4,'Body','SweptSolid',(#{n}44));\n\
             #{n}46=IFCPRODUCTDEFINITIONSHAPE($,$,(#{n}45));\n\
             #{n}47=IFCOPENINGELEMENT('0Walls{n:013}200',$,$,$,$,{place},#{n}46,$,$);\n\
             #{n}48=IFCRELVOIDSELEMENT('0Walls{n:013}300',$,$,$,#{n}28,#{n}47);\n",
        );
    }
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\n\
         DATA;\n{data}{more}ENDSEC;\nEND-ISO-10303-21;\n"
    )
}

/// `count` walls that are the same but for where they are and how far they are turned.
fn repeated(count: u32) -> Vec<WallWithWindow> {
    (0..count)
        .map(f64::from)
        .map(|i| WallWithWindow {
            x: i * 7.31,
            turn: i * 0.7,
            along: 0.8,
        })
        .collect()
}

/// Each of `walls` has its size, is where it should be and has a hole where its window goes, and
/// nowhere else.
#[track_caller]
fn assert_windows(model: &ImportedModel, walls: &[WallWithWindow]) {
    assert_eq!(model.entities.len(), walls.len(), "{:?}", model.report);
    assert!(model.report.incomplete.is_empty(), "{:?}", model.report);
    for (wall, WallWithWindow { x, turn, along }) in model.entities.iter().zip(walls) {
        assert_near(wall.size(), Vec3::new(4.0, 0.2, 3.0));
        assert_near(wall.origin, Vec3::new(*x, 0.0, 1.5));
        let turn = DQuat::from_rotation_z(*turn);
        assert!(
            wall.rotation.angle_between(turn) < 1e-6,
            "{} is turned",
            wall.name
        );
        let filled = |along: f64, up: f64| {
            let from = Vec3::new(*x, 0.0, up) + turn * Vec3::new(along, -3.0, 0.0);
            let ray = Ray::new(from, turn * Vec3::Y);
            wall.intersect_ray(&ray).is_some()
        };
        // 2 cm inside the edges of the hole, and 2 cm outside them.
        for (dx, dz) in [(-0.58, 0.02), (0.58, 0.98), (0.0, 0.5)] {
            assert!(!filled(along + dx, 0.9 + dz), "{} has no window", wall.name);
        }
        for (dx, dz) in [(-0.62, 0.5), (0.62, 0.5), (0.0, -0.02), (0.0, 1.02)] {
            assert!(filled(along + dx, 0.9 + dz), "{} lacks a piece", wall.name);
        }
    }
}

fn mesh(entity: &Entity) -> &Mesh {
    match &entity.geometry {
        Geometry::Mesh(mesh) => mesh,
        Geometry::Box { .. } => panic!("{} is a box", entity.name),
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn walls_that_repeat_share_a_shape_however_they_are_turned() {
    let walls = repeated(20);
    let model = read(file_of(&walls, Placed::InTheWall, "").as_bytes());
    assert_windows(&model, &walls);
    let first = mesh(&model.entities[0]);
    for wall in &model.entities {
        assert!(mesh(wall).shares_data_with(first), "{} differs", wall.name);
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn an_opening_is_cut_wherever_the_file_places_it_from() {
    let walls = repeated(5);
    let model = |placed| read(file_of(&walls, placed, "").as_bytes());
    assert_windows(&model(Placed::InTheWall), &walls);
    assert_windows(&model(Placed::InTheStorey), &walls);
    assert_windows(&model(Placed::Nowhere), &walls);
}

/// `file`, on a site 300 m east, 200 m north and 10 m up from where it was, and turned.
fn on_a_site(file: &str) -> String {
    file.replace(
        "#10=IFCLOCALPLACEMENT($,#2);",
        "#80=IFCCARTESIANPOINT((300.,200.,10.));\n#81=IFCDIRECTION((0.8,0.6,0.));\n\
         #82=IFCAXIS2PLACEMENT3D(#80,#3,#81);\n#10=IFCLOCALPLACEMENT($,#82);\n\
         #83=IFCSITE('0Walls0000000000000002',$,'Site',$,$,#10,$,$,$,$,$,$,$,$);",
    )
}

/// Each part of `on_site` has the size of the one in `plain`, and is where the site puts it.
#[track_caller]
fn assert_moved_with_the_site(on_site: &ImportedModel, plain: &ImportedModel) {
    let turn = DQuat::from_rotation_z(0.6f64.atan2(0.8));
    assert_eq!(on_site.entities.len(), plain.entities.len());
    for (moved, plain) in on_site.entities.iter().zip(&plain.entities) {
        assert_near(moved.size(), plain.size());
        let place = Vec3::new(300.0, 200.0, 10.0) + turn * plain.origin;
        assert_near(moved.origin, place);
        assert!(moved.rotation.angle_between(turn * plain.rotation) < 1e-6);
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn a_building_turned_on_its_site_has_the_same_shapes() {
    let walls = repeated(5);
    for placed in [Placed::InTheWall, Placed::InTheStorey] {
        let file = file_of(&walls, placed, "");
        let plain = read(file.as_bytes());
        assert_windows(&plain, &walls);
        let on_site = read(on_a_site(&file).as_bytes());
        assert_moved_with_the_site(&on_site, &plain);
        for (moved, plain) in on_site.entities.iter().zip(&plain.entities) {
            assert_eq!(mesh(moved), mesh(plain), "{} {placed:?}", moved.name);
        }
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn a_wall_with_an_opening_that_is_not_in_the_file_stays_in_its_place() {
    let missing = "#90=IFCRELVOIDSELEMENT('0Walls0000000000000003',$,$,$,#228,#999);\n";
    let file = file_of(&repeated(3), Placed::InTheWall, missing);
    let plain = read(file_of(&repeated(3), Placed::InTheWall, "").as_bytes());
    assert_moved_with_the_site(&read(on_a_site(&file).as_bytes()), &plain);
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn walls_that_differ_in_one_thing_keep_it() {
    // The same wall three times, but the window of the second is elsewhere.
    let mut walls = repeated(3);
    walls[1].along = -0.8;
    // The first two are red, and the third is blue.
    let colors = "#60=IFCCOLOURRGB($,1.,0.,0.);\n#61=IFCSURFACESTYLESHADING(#60,0.);\n\
         #62=IFCSURFACESTYLE($,.BOTH.,(#61));\n#63=IFCSTYLEDITEM(#125,(#62),$);\n\
         #64=IFCSTYLEDITEM(#225,(#62),$);\n\
         #70=IFCCOLOURRGB($,0.,0.,1.);\n#71=IFCSURFACESTYLESHADING(#70,0.);\n\
         #72=IFCSURFACESTYLE($,.BOTH.,(#71));\n#73=IFCSTYLEDITEM(#325,(#72),$);\n";
    let model = read(file_of(&walls, Placed::InTheWall, colors).as_bytes());
    assert_windows(&model, &walls);
    let [one, two, three] = &model.entities[..] else {
        panic!("there are three walls")
    };
    assert!(mesh(one).shares_data_with(mesh(three)));
    assert!(!mesh(one).shares_data_with(mesh(two)));
    let (red, blue) = ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
    assert_eq!([one.color, two.color, three.color], [red, red, blue]);
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn every_wall_with_the_same_problem_is_reported() {
    let file = file_of(&repeated(3), Placed::InTheWall, "");
    for (what, from, to) in [
        (
            "no profile",
            "44=IFCEXTRUDEDAREASOLID(#",
            "44=IFCEXTRUDEDAREASOLID(#9",
        ),
        ("a profile with no width", ",1.2,0.4);", ",$,0.4);"),
    ] {
        let model = read(file.replace(from, to).as_bytes());
        let incomplete: Vec<_> = model.report.incomplete.iter().map(|p| &p.name).collect();
        assert_eq!(incomplete, ["Wall 1", "Wall 2", "Wall 3"], "{what}");
    }
}

/// `file`, with `items` as the shape of its first wall instead of what it has.
fn with_shape(file: &str, kind: &str, items: &str) -> String {
    file.replace(
        "#126=IFCSHAPEREPRESENTATION(#4,'Body','SweptSolid',(#125));",
        &format!("#126=IFCSHAPEREPRESENTATION(#4,{kind},({items}));"),
    )
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn a_wall_that_is_only_a_line_has_no_shape() {
    let line = "#60=IFCCARTESIANPOINT((4.,0.));\n#61=IFCCARTESIANPOINT((0.,0.));\n\
         #62=IFCPOLYLINE((#61,#60));\n";
    let file = file_of(&repeated(2), Placed::InTheWall, line);
    let model = read(with_shape(&file, "'Axis','Curve2D'", "#62").as_bytes());
    assert_eq!(model.report.without_shape, 1, "{:?}", model.report);
    assert!(model.report.failed.is_empty(), "{:?}", model.report);
    assert_eq!(model.entities.len(), 1);
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn a_cut_that_misses_its_wall_is_not_a_problem() {
    let far = "#60=IFCCARTESIANPOINT((0.,0.,50.));\n#61=IFCAXIS2PLACEMENT3D(#60,$,$);\n\
         #62=IFCEXTRUDEDAREASOLID(#124,#61,#3,1.);\n\
         #63=IFCBOOLEANRESULT(.DIFFERENCE.,#125,#62);\n";
    let walls = repeated(1);
    let file = file_of(&walls, Placed::InTheWall, far);
    let model = read(with_shape(&file, "'Body','CSG'", "#63").as_bytes());
    assert_windows(&model, &walls);
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn faces_the_file_has_backwards_face_out() {
    // A ceiling as Revit writes it: its top and bottom go around the same way, and so do two of
    // its sides.
    let ceiling = "#60=IFCCARTESIANPOINT((0.,0.,0.));\n#61=IFCCARTESIANPOINT((3.,0.,0.));\n\
         #62=IFCCARTESIANPOINT((3.,2.,0.));\n#63=IFCCARTESIANPOINT((0.,2.,0.));\n\
         #64=IFCCARTESIANPOINT((0.,0.,0.1));\n#65=IFCCARTESIANPOINT((3.,0.,0.1));\n\
         #66=IFCCARTESIANPOINT((3.,2.,0.1));\n#67=IFCCARTESIANPOINT((0.,2.,0.1));\n\
         #70=IFCPOLYLOOP((#60,#61,#62,#63));\n#71=IFCPOLYLOOP((#64,#65,#66,#67));\n\
         #72=IFCPOLYLOOP((#60,#61,#65,#64));\n#73=IFCPOLYLOOP((#61,#62,#66,#65));\n\
         #74=IFCPOLYLOOP((#62,#66,#67,#63));\n#75=IFCPOLYLOOP((#63,#67,#64,#60));\n\
         #80=IFCFACEOUTERBOUND(#70,.T.);\n#81=IFCFACEOUTERBOUND(#71,.T.);\n\
         #82=IFCFACEOUTERBOUND(#72,.T.);\n#83=IFCFACEOUTERBOUND(#73,.T.);\n\
         #84=IFCFACEOUTERBOUND(#74,.T.);\n#85=IFCFACEOUTERBOUND(#75,.T.);\n\
         #90=IFCFACE((#80));\n#91=IFCFACE((#81));\n#92=IFCFACE((#82));\n#93=IFCFACE((#83));\n\
         #94=IFCFACE((#84));\n#95=IFCFACE((#85));\n\
         #96=IFCCONNECTEDFACESET((#90,#91,#92,#93,#94,#95));\n\
         #97=IFCFACEBASEDSURFACEMODEL((#96));\n";
    let file = file_of(&repeated(1), Placed::InTheWall, ceiling).replace("IFCRELVOIDS", "IFCREL");
    let model = read(with_shape(&file, "'Body','SurfaceModel'", "#97").as_bytes());
    let ceiling = mesh(&model.entities[0]);
    assert_near(ceiling.size(), Vec3::new(3.0, 2.0, 0.1));
    let corner = |i: u32| Vec3::from_array(ceiling.positions()[i as usize].map(f64::from));
    assert_eq!(ceiling.triangles().len(), 12);
    for t in ceiling.triangles() {
        let [a, b, c] = t.map(corner);
        // The middle of the ceiling is at zero.
        assert!((b - a).cross(c - a).dot(a) > 0.0, "{t:?} faces in");
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn progress_counts_every_product() {
    let mut steps = Vec::new();
    let model = import_with_progress(TURNED, Timestamp(0), |done, total| {
        steps.push((done, total));
    });
    let products = model.expect("the sample is valid").report.products;
    let expected: Vec<_> = (1..=products).map(|done| (done, products)).collect();
    assert_eq!(steps, expected);
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn a_file_that_is_cut_off_is_not_half_a_building() {
    let end = TURNED.len() * 9 / 10;
    assert_eq!(import(&TURNED[..end], INSTALLED), Err(IfcError::CutOff));
    // Some tools add blank lines after the end.
    let padded = [TURNED, b"\r\n\r\n"].concat();
    assert!(import(&padded, INSTALLED).is_ok());
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn a_file_with_nothing_to_show_is_an_error() {
    let file = std::str::from_utf8(TWO_STOREYS).expect("the sample is text");
    let shapeless = file
        .replace("#32,#36,", "#32,$,")
        .replace("#42,#46,", "#42,$,");
    let read = import(shapeless.as_bytes(), INSTALLED);
    assert_eq!(read, Err(IfcError::NothingToShow));
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn every_group_has_something_in_it() {
    let names = |model: &ImportedModel| -> Vec<String> {
        model.groups.iter().map(|g| g.name.clone()).collect()
    };
    // The openings are on no storey, and aren't elements.
    assert_eq!(names(&read(TURNED)), ["Yard", "Studio", "Ground"]);
    // Without its only wall, the storey goes too.
    let file = std::str::from_utf8(TWO_STOREYS).expect("the sample is text");
    let model = read(file.replace("#42,#46,", "#42,$,").as_bytes());
    assert_eq!(names(&model), ["Courtyard", "Studio", "Ground"]);
    assert_eq!(path(&model, &model.entities[0]), names(&model));
}

/// The standard's words for what a renovation does with an element, and those of `ArchiCAD`.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn a_renovation_says_what_is_there_and_what_comes_out() {
    let (new, existing, removed) = (
        Lifespan::from(INSTALLED),
        Lifespan::default(),
        Lifespan {
            start: None,
            end: Some(INSTALLED),
        },
    );
    let standard = |value: &str| {
        (
            "Pset_WallCommon",
            format!("IFCPROPERTYENUMERATEDVALUE('Status',$,(IFCLABEL('{value}')),$)"),
        )
    };
    let archicad = |value: &str| {
        (
            "AC_Pset_RenovationAndPhasing",
            format!("IFCPROPERTYSINGLEVALUE('Renovation Status',$,IFCLABEL('{value}'),$)"),
        )
    };
    let other = (
        "Approvals",
        "IFCPROPERTYSINGLEVALUE('Status',$,IFCLABEL('Existing'),$)".to_string(),
    );
    let cases = [
        (standard("EXISTING"), existing),
        (standard("DEMOLISH"), removed),
        (standard("NEW"), new),
        (standard("TEMPORARY"), new),
        (standard("NOTKNOWN"), new),
        (archicad("Existing"), existing),
        (archicad("To Be Demolished"), removed),
        (archicad("New"), new),
        // Someone's own property of that name can mean anything.
        (other, new),
    ];
    let mut more = String::new();
    for (i, ((set, property), _)) in cases.iter().enumerate() {
        let n = i + 1;
        let _ = write!(
            more,
            "#{n}60={property};\n\
             #{n}61=IFCPROPERTYSET('0Walls{n:013}400',$,'{set}',$,(#{n}60));\n\
             #{n}62=IFCRELDEFINESBYPROPERTIES('0Walls{n:013}500',$,$,$,(#{n}28),#{n}61);\n",
        );
    }
    let walls = repeated(cases.len() as u32);
    let model = read(file_of(&walls, Placed::InTheWall, &more).as_bytes());
    for (i, ((_, property), lifespan)) in cases.iter().enumerate() {
        let wall = element(&model, &format!("Wall {}", i + 1));
        assert_eq!(wall.lifespan, *lifespan, "{property}");
        let temporary = text(wall, props::SYSTEM) == Some(props::systems::TEMPORARY);
        assert_eq!(temporary, property.contains("TEMPORARY"), "{property}");
    }
}

/// Revit writes the phases an element goes in and comes out in, not what that makes it.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn revit_phases_say_what_is_there_and_what_comes_out() {
    let new = Lifespan::from(INSTALLED);
    let existing = Lifespan::default();
    let removed = Lifespan {
        start: None,
        end: Some(INSTALLED),
    };
    let created = |phase| ("Phasing", "Phase Created", phase);
    let demolished = |phase| ("Phasing", "Phase Demolished", phase);
    let standard = |status| ("Pset_WallCommon", "Status", status);
    // Each property is in a set of its own. Then the dates they give, and whether it is temporary.
    let cases = [
        (vec![created("New Construction")], new, false),
        (vec![created("Existing")], existing, false),
        (vec![created(" EXISTING conditions")], existing, false),
        (vec![created("Existingness")], new, false),
        (
            vec![created("Existing"), demolished("New Construction")],
            removed,
            false,
        ),
        (vec![demolished("New Construction")], removed, false),
        // What goes in and comes out again is only there for the work.
        (vec![created("Phase 1"), demolished("Phase 1")], new, true),
        (vec![created("Phase 1"), demolished("Phase 2")], new, true),
        // Never demolished.
        (
            vec![created("Existing"), demolished("None")],
            existing,
            false,
        ),
        (vec![created("Existing"), demolished("")], existing, false),
        // The standard's own word decides, where it is one.
        (vec![standard("NEW"), created("Existing")], new, false),
        (
            vec![standard("New Construction"), created("Existing")],
            existing,
            false,
        ),
        // Someone's own property of that name can mean anything.
        (vec![("Approvals", "Phase Created", "Existing")], new, false),
    ];
    let mut more = String::new();
    for (i, (properties, ..)) in cases.iter().enumerate() {
        let n = i + 1;
        for (j, (set, name, value)) in properties.iter().enumerate() {
            let _ = write!(
                more,
                "#{n}6{j}=IFCPROPERTYSINGLEVALUE('{name}',$,IFCLABEL('{value}'),$);\n\
                 #{n}7{j}=IFCPROPERTYSET('0Walls{n:013}40{j}',$,'{set}',$,(#{n}6{j}));\n\
                 #{n}8{j}=IFCRELDEFINESBYPROPERTIES('0Walls{n:013}50{j}',$,$,$,(#{n}28),#{n}7{j});\n",
            );
        }
    }
    let walls = repeated(cases.len() as u32);
    let model = read(file_of(&walls, Placed::InTheWall, &more).as_bytes());
    for (i, (properties, lifespan, temporary)) in cases.iter().enumerate() {
        let wall = element(&model, &format!("Wall {}", i + 1));
        assert_eq!(wall.lifespan, *lifespan, "{properties:?}");
        let system = text(wall, props::SYSTEM) == Some(props::systems::TEMPORARY);
        assert_eq!(system, *temporary, "{properties:?}");
    }
}
