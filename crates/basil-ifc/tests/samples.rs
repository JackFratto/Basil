//! buildingSMART's sample house in two schemas (see `data/README.md` for its licence).

use basil_ifc::{Product, products};

fn house() -> Product {
    Product {
        global_id: "0c$N1CTon2BB2Sp89385G8".into(),
        name: Some("Single-family house".into()),
        class: "IFCBUILDING".into(),
    }
}

fn count(products: &[Product], class: &str) -> usize {
    products.iter().filter(|p| p.class == class).count()
}

#[test]
fn reads_the_sample_house_in_ifc4() {
    let products = products(include_bytes!("data/Building-Architecture-IFC4.ifc"))
        .expect("the sample is valid IFC4");
    assert_eq!(products.len(), 20);
    assert!(products.contains(&house()));
    assert_eq!(count(&products, "IFCWALL"), 4);
    assert_eq!(count(&products, "IFCBUILDINGSTOREY"), 1);
}

#[test]
fn reads_the_sample_house_in_ifc2x3() {
    let products = products(include_bytes!("data/Building-Architecture-IFC2X3.ifc"))
        .expect("the sample is valid IFC2X3");
    assert_eq!(products.len(), 19);
    assert!(products.contains(&house()));
    assert_eq!(count(&products, "IFCWALL"), 4);
}
