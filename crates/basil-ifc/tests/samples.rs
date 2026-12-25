//! Basil's two-storey model and buildingSMART's sample house in three schemas (see
//! `data/README.md`). The same tests run natively (`cargo xtask test --native`) and in headless Chrome
//! (`cargo xtask test --browser`), because the viewer reads IFC in the browser.
//!
//! The expected classes and counts were checked against the files' own text, not just copied
//! from the parser's output.

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

use basil_ifc::{IfcError, Product, SpatialKind, global_id_overlap, products, spatial_structure};
use std::collections::BTreeMap;

const IFC2X3: &[u8] = include_bytes!("data/Building-Architecture-IFC2X3.ifc");
const IFC4: &[u8] = include_bytes!("data/Building-Architecture-IFC4.ifc");
const IFC4X3: &[u8] = include_bytes!("data/Building-Architecture-IFC4X3.ifc");
const TWO_STOREYS: &[u8] = include_bytes!("data/TwoStoreys.ifc");

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn groups_walls_by_storey_in_metres_before_tessellation() {
    let tree = spatial_structure(TWO_STOREYS).expect("the two-storey model is valid");
    let groups: Vec<_> = tree
        .groups
        .iter()
        .map(|g| {
            (
                g.kind,
                g.global_id.as_deref(),
                g.name.as_str(),
                g.parent,
                g.elevation_m,
            )
        })
        .collect();
    assert_eq!(
        groups,
        [
            (
                SpatialKind::Site,
                Some("0Basil0000000000000002"),
                "Courtyard",
                None,
                None
            ),
            (
                SpatialKind::Building,
                Some("0Basil0000000000000003"),
                "Studio",
                Some(0),
                None
            ),
            (
                SpatialKind::Storey,
                Some("0Basil0000000000000005"),
                "Ground",
                Some(1),
                Some(0.0)
            ),
            (
                SpatialKind::Storey,
                Some("0Basil0000000000000004"),
                "Upper",
                Some(1),
                Some(3.0)
            ),
        ]
    );
    assert_eq!(
        tree.membership,
        BTreeMap::from([
            ("0Basil0000000000000009".into(), 2),
            ("0Basil0000000000000011".into(), 3),
        ])
    );
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn a_group_without_a_name_says_what_it_is() {
    let text = str::from_utf8(TWO_STOREYS).expect("the sample is text");
    for blank in ["''", "' '", "$"] {
        let file = text
            .replace("'Courtyard'", blank)
            .replace("'Studio'", blank)
            .replace("'Ground'", blank);
        let tree = spatial_structure(file.as_bytes()).expect("a name isn't needed");
        let names: Vec<_> = tree.groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["Site", "Building", "Storey", "Upper"], "{blank}");
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn walks_through_spaces_without_creating_room_groups() {
    for bytes in [IFC2X3, IFC4, IFC4X3] {
        let tree = spatial_structure(bytes).expect("the sample house is valid");
        for (i, group) in tree.groups.iter().enumerate() {
            // Every parent exists and precedes its children, ruling out cycles (GRP-001).
            assert!(group.parent.is_none_or(|parent| parent < i));
        }
        let kitchen = tree.membership["2e9pghUJbBqR4jTInsONQT"];
        let ground = &tree.groups[kitchen];
        assert_eq!(ground.kind, SpatialKind::Storey);
        assert_eq!(ground.global_id.as_deref(), Some("1Ano2ZUxnEIvVQ_beukl8b"));
        let building = &tree.groups[ground.parent.expect("storey has a building")];
        assert_eq!(building.global_id.as_ref(), Some(&house().global_id));
        let site = &tree.groups[building.parent.expect("building has a site")];
        assert_eq!(site.kind, SpatialKind::Site);
        if bytes != IFC2X3 {
            let outer = &tree.groups[site.parent.expect("IFC4 samples have nested sites")];
            assert_eq!(outer.kind, SpatialKind::Site);
            assert_eq!(outer.parent, None);
        }
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn sorts_equal_elevations_by_id_and_missing_elevations_last() {
    let model = include_str!("data/TwoStoreys.ifc");
    for (value, first) in [("0.", "Upper"), ("$", "Ground"), ("-1000.", "Upper")] {
        let edited = model.replace(".ELEMENT.,3000.", &format!(".ELEMENT.,{value}"));
        let tree = spatial_structure(edited.as_bytes()).expect("valid elevation");
        assert_eq!(tree.groups[2].name, first);
        if value == "$" {
            assert_eq!(tree.groups[3].elevation_m, None);
        }
    }
    // Reverse just the ID order at equal elevation, keeping the STEP order fixed.
    let reversed = model
        .replace(".ELEMENT.,3000.", ".ELEMENT.,0.")
        .replace("0Basil0000000000000004", "0Basil0000000000000015");
    let tree = spatial_structure(reversed.as_bytes()).expect("equal elevations are allowed");
    assert_eq!(tree.groups[2].name, "Ground");
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn prunes_empty_branches_and_shares_one_unplaced_root() {
    let model = include_str!("data/TwoStoreys.ifc")
        .lines()
        .filter(|line| !line.contains("IFCRELCONTAINEDINSPATIALSTRUCTURE"))
        .collect::<Vec<_>>()
        .join("\n");
    let tree = spatial_structure(model.as_bytes()).expect("unplaced products are allowed");
    assert_eq!(tree.groups.len(), 1);
    assert_eq!(tree.groups[0].name, "Unplaced");
    assert_eq!(tree.groups[0].kind, SpatialKind::Unplaced);
    assert_eq!(tree.groups[0].parent, None);
    assert_eq!(tree.membership.len(), 2);
    assert!(tree.membership.values().all(|&group| group == 0));
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn rejects_cycles_conflicting_parents_and_ambiguous_global_ids() {
    let model = include_str!("data/TwoStoreys.ifc");
    for edited in [
        model.replace("#7,(#11)", "#19,(#11)"),
        model.replace("(#47),#17", "(#37,#47),#17"),
        model.replace("0Basil0000000000000011", "0Basil0000000000000009"),
    ] {
        assert!(matches!(
            spatial_structure(edited.as_bytes()),
            Err(IfcError::InvalidStructure(_))
        ));
        assert_eq!(
            products(edited.as_bytes())
                .expect("can still list products")
                .len(),
            6
        );
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn lists_both_storeys_and_walls_in_file_order() {
    let expected = [
        ("IFCSITE", "Courtyard", "0Basil0000000000000002"),
        ("IFCBUILDING", "Studio", "0Basil0000000000000003"),
        ("IFCBUILDINGSTOREY", "Upper", "0Basil0000000000000004"),
        ("IFCBUILDINGSTOREY", "Ground", "0Basil0000000000000005"),
        ("IFCWALL", "Lobby wall", "0Basil0000000000000009"),
        ("IFCWALL", "Gallery wall", "0Basil0000000000000011"),
    ];
    assert_eq!(
        products(TWO_STOREYS).expect("the two-storey sample is valid IFC"),
        expected.map(|(class, name, global_id)| Product {
            class: class.into(),
            name: Some(name.into()),
            global_id: global_id.into(),
        })
    );
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn matches_the_house_across_exports() {
    // The IFC4 house has one additional site compared with IFC2X3.
    for (old, shared) in [(IFC2X3, 19), (IFC4, 20), (IFC4X3, 20)] {
        let overlap = global_id_overlap(old, IFC4).expect("both samples are valid IFC");
        assert_eq!((overlap.old_products, overlap.new_products), (shared, 20));
        assert_eq!(overlap.matched.len(), shared);
        assert!(overlap.matched.contains(&house().global_id));
        assert_eq!(overlap.new_only.len(), 20 - shared);
        assert!(overlap.old_only.is_empty());
        assert!(overlap.ambiguous.is_empty());
    }
}

/// The same building has the same `GlobalId` in every export.
fn house() -> Product {
    Product {
        global_id: "0c$N1CTon2BB2Sp89385G8".into(),
        name: Some("Single-family house".into()),
        class: "IFCBUILDING".into(),
    }
}

fn classes(products: &[Product]) -> BTreeMap<&str, usize> {
    let mut classes = BTreeMap::new();
    for p in products {
        *classes.entry(p.class.as_str()).or_default() += 1;
    }
    classes
}

fn check(bytes: &[u8], expected: &[(&str, usize)]) {
    let products = products(bytes).expect("the sample is valid IFC");
    assert_eq!(classes(&products), expected.iter().copied().collect());
    assert!(products.contains(&house()));
    for p in &products {
        assert_eq!(p.global_id.len(), 22, "{p:?} has a malformed GlobalId");
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn reads_the_sample_house_in_ifc2x3() {
    check(
        IFC2X3,
        &[
            ("IFCBUILDING", 1),
            ("IFCBUILDINGELEMENTPROXY", 5),
            ("IFCBUILDINGSTOREY", 1),
            ("IFCFURNISHINGELEMENT", 1),
            ("IFCROOF", 1),
            ("IFCSITE", 1),
            ("IFCSLAB", 3),
            ("IFCSPACE", 2),
            ("IFCWALL", 4),
        ],
    );
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn reads_the_sample_house_in_ifc4() {
    check(
        IFC4,
        &[
            ("IFCBUILDING", 1),
            ("IFCBUILDINGELEMENTPROXY", 3),
            ("IFCBUILDINGSTOREY", 1),
            ("IFCCHIMNEY", 1),
            ("IFCFURNITURE", 1),
            ("IFCROOF", 1),
            ("IFCSITE", 2),
            ("IFCSLAB", 3),
            ("IFCSPACE", 2),
            ("IFCSPATIALZONE", 1),
            ("IFCWALL", 4),
        ],
    );
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn reads_the_sample_house_in_ifc4x3() {
    check(
        IFC4X3,
        &[
            ("IFCBUILDING", 1),
            ("IFCBUILDINGELEMENTPROXY", 2),
            ("IFCBUILDINGSTOREY", 1),
            ("IFCCHIMNEY", 1),
            ("IFCEARTHWORKSFILL", 1),
            ("IFCFURNITURE", 1),
            ("IFCROOF", 1),
            ("IFCSITE", 2),
            ("IFCSLAB", 3),
            ("IFCSPACE", 2),
            ("IFCSPATIALZONE", 1),
            ("IFCWALL", 4),
        ],
    );
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn types_the_sample_house_and_hides_its_rooms() {
    for bytes in [IFC2X3, IFC4, IFC4X3] {
        let products = products(bytes).expect("the sample is valid IFC");
        let count = |kind: &str| products.iter().filter(|p| p.element_type() == kind).count();
        // IFC2X3 calls furniture a furnishing element; people see one type.
        let counts = ["Wall", "Slab", "Roof", "Furniture", "Space"].map(count);
        assert_eq!(counts, [4, 3, 1, 1, 2]);
        assert_eq!(products.iter().filter(|p| p.starts_hidden()).count(), 2);
    }
}

/// Types (`IFCWALLTYPE`), groups (`IFCZONE`) and the project aren't products, though each file
/// has them.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn types_groups_and_the_project_are_not_products() {
    for bytes in [IFC2X3, IFC4, IFC4X3] {
        let products = products(bytes).expect("the sample is valid IFC");
        assert!(products.iter().all(|p| !p.class.ends_with("TYPE")
            && p.class != "IFCZONE"
            && p.class != "IFCPROJECT"));
    }
}
