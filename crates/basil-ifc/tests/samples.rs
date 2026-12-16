//! Basil's two-storey model and buildingSMART's sample house in three schemas (see
//! `data/README.md`). The same tests run natively (`cargo xtask test --native`) and in headless Chrome
//! (`cargo xtask test --browser`), because the viewer reads IFC in the browser.
//!
//! The expected classes and counts were checked against the files' own text, not just copied
//! from the parser's output.

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

use basil_ifc::{Product, global_id_overlap, products};
use std::collections::BTreeMap;

const IFC2X3: &[u8] = include_bytes!("data/Building-Architecture-IFC2X3.ifc");
const IFC4: &[u8] = include_bytes!("data/Building-Architecture-IFC4.ifc");
const IFC4X3: &[u8] = include_bytes!("data/Building-Architecture-IFC4X3.ifc");
const TWO_STOREYS: &[u8] = include_bytes!("data/TwoStoreys.ifc");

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
