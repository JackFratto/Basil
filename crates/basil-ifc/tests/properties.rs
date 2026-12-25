//! Property sets and materials: the sample house as exported, then each kind of property and
//! material definition in a small file of its own. Runs natively and in headless Chrome.

#[cfg(target_arch = "wasm32")]
wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

use basil_core::{PropertyValue, props};
use basil_ifc::{IfcError, ProductProperties, product_properties, products};

const HOUSES: [&[u8]; 3] = [
    include_bytes!("data/Building-Architecture-IFC2X3.ifc"),
    include_bytes!("data/Building-Architecture-IFC4.ifc"),
    include_bytes!("data/Building-Architecture-IFC4X3.ifc"),
];
const WALL: &str = "0EbM7nB2r0vR5Pq8kJx3aD";

fn text<'a>(read: &'a ProductProperties, id: &str, key: &str) -> Option<&'a str> {
    read.products[id].get(key).map(|value| match value {
        PropertyValue::Text { value } => value.as_str(),
        _ => "(not text)",
    })
}

/// A wall (#10) in a millimetre project, plus `data`.
fn read(data: &str) -> ProductProperties {
    product_properties(file(data).as_bytes()).expect("the file is valid")
}

fn file(data: &str) -> String {
    format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
         FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n\
         #1=IFCPROJECT('0Basil0000000000000001',$,'P',$,$,$,$,$,#2);\n\
         #2=IFCUNITASSIGNMENT((#3));\n\
         #3=IFCSIUNIT(*,.LENGTHUNIT.,.MILLI.,.METRE.);\n\
         #10=IFCWALL('{WALL}',$,'W',$,$,$,$,$,$);\n{data}\nENDSEC;\nEND-ISO-10303-21;\n"
    )
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn reads_what_the_architect_specified_for_the_floor() {
    let floor = "3zR0BOEcLADRKln4HYporH";
    for bytes in HOUSES {
        let read = product_properties(bytes).expect("the sample is valid");
        // The slab says REI30 and its type REI60: the slab's own value wins.
        assert_eq!(
            text(&read, floor, "Pset_SlabCommon.FireRating"),
            Some("REI30")
        );
        // Only the type says this one.
        assert_eq!(
            text(&read, floor, "Pset_SlabCommon.SurfaceSpreadOfFlame"),
            Some("A2 s1 d0")
        );
        assert_eq!(
            text(&read, floor, "Pset_SlabCommon.IsExternal"),
            Some("Yes")
        );
        assert_eq!(
            text(&read, floor, "Pset_SlabCommon.LoadBearing"),
            Some("No")
        );
        assert_eq!(
            text(&read, floor, props::MATERIAL),
            Some("concrete_reinforced_in-situ")
        );
        assert_eq!(text(&read, floor, props::TYPE), Some("Slab"));
        assert_eq!(text(&read, floor, props::GLOBAL_ID), Some(floor));
        // Quantities are out of scope, and nothing else in these files is unreadable.
        assert!(!read.products[floor].keys().any(|k| k.starts_with("Qto_")));
        assert_eq!(read.skipped, 0);
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn every_product_has_properties_and_shared_materials_reach_each_wall() {
    for bytes in HOUSES {
        let read = product_properties(bytes).expect("the sample is valid");
        let listed = products(bytes).expect("the sample is valid");
        assert_eq!(read.products.len(), listed.len());
        for product in &listed {
            assert_eq!(
                text(&read, &product.global_id, props::TYPE),
                Some(product.element_type())
            );
        }
        for wall in [
            "1AQAupaRP1txwK1AGiN61V",
            "3wdauVJT5Fx9drrREiDqA$",
            "0OfZwWc8j9QP5uX8xPTxDH",
        ] {
            assert_eq!(text(&read, wall, props::MATERIAL), Some("stone_sand-lime"));
        }
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn reads_each_kind_of_value_with_its_unit() {
    let read = read(
        "#20=IFCPROPERTYSINGLEVALUE('Width',$,IFCPOSITIVELENGTHMEASURE(200.),$);\n\
         #21=IFCPROPERTYSINGLEVALUE('Length',$,IFCLENGTHMEASURE(1.5),#30);\n\
         #22=IFCPROPERTYSINGLEVALUE('Count',$,IFCINTEGER(3),$);\n\
         #23=IFCPROPERTYENUMERATEDVALUE('Status',$,(IFCLABEL('NEW'),IFCLABEL('EXISTING')),$);\n\
         #24=IFCPROPERTYLISTVALUE('Heights',$,(IFCLENGTHMEASURE(1.),IFCLENGTHMEASURE(2.)),#30);\n\
         #25=IFCPROPERTYBOUNDEDVALUE('Gap',$,IFCLENGTHMEASURE(8.),IFCLENGTHMEASURE(2.),$,$);\n\
         #26=IFCPROPERTYBOUNDEDVALUE('Limit',$,IFCLENGTHMEASURE(8.),$,$,$);\n\
         #27=IFCPROPERTYSINGLEVALUE('Known',$,IFCLOGICAL(.U.),$);\n\
         #28=IFCPROPERTYSINGLEVALUE('Blank',$,$,$);\n\
         #30=IFCSIUNIT(*,.LENGTHUNIT.,$,.METRE.);\n\
         #31=IFCPROPERTYSET('0Basil0000000000000031',$,'Set',$,(#20,#21,#22,#23,#24,#25,#26,#27,#28));\n\
         #32=IFCRELDEFINESBYPROPERTIES('0Basil0000000000000032',$,$,$,(#10),#31);",
    );
    for (key, expected) in [
        ("Set.Width", Some("200 mm")),
        ("Set.Length", Some("1.5 m")),
        ("Set.Count", Some("3")),
        ("Set.Status", Some("NEW, EXISTING")),
        ("Set.Heights", Some("1 m, 2 m")),
        ("Set.Gap", Some("2 mm to 8 mm")),
        ("Set.Limit", Some("at most 8 mm")),
        ("Set.Known", Some("Unknown")),
        ("Set.Blank", None),
    ] {
        assert_eq!(text(&read, WALL, key), expected, "{key}");
    }
    assert_eq!(read.skipped, 0, "a blank property is not a loss");
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn counts_what_it_cannot_read_and_keeps_the_rest() {
    let read = read(
        "#20=IFCPROPERTYSINGLEVALUE('Kept',$,IFCLABEL('yes'),$);\n\
         #21=IFCCOMPLEXPROPERTY('Nested',$,'Use',(#20));\n\
         #22=IFCPROPERTYSINGLEVALUE('BadUnit',$,IFCLENGTHMEASURE(1.),#99);\n\
         #31=IFCPROPERTYSET('0Basil0000000000000031',$,'Set',$,(#20,#21,#22,#98));\n\
         #32=IFCRELDEFINESBYPROPERTIES('0Basil0000000000000032',$,$,$,(#10),#31);\n\
         #33=IFCRELDEFINESBYPROPERTIES('0Basil0000000000000033',$,$,$,(#10),#97);\n\
         #34=IFCRELASSOCIATESMATERIAL('0Basil0000000000000034',$,$,$,(#10),#96);",
    );
    assert_eq!(text(&read, WALL, "Set.Kept"), Some("yes"));
    // Nested, BadUnit, the missing #98, the missing set and the missing material.
    assert_eq!(read.skipped, 5);
    assert_eq!(read.products[WALL].len(), 3, "Kept, type and GlobalId");
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn conflicting_sets_keep_the_first_value_and_say_so() {
    let set = |id: u32, value: &str| {
        format!(
            "#{id}0=IFCPROPERTYSINGLEVALUE('Rating',$,IFCLABEL('{value}'),$);\n\
             #{id}1=IFCPROPERTYSET('0Basil00000000000000{id}1',$,'Set',$,(#{id}0));\n\
             #{id}2=IFCRELDEFINESBYPROPERTIES('0Basil00000000000000{id}2',$,$,$,(#10),#{id}1);\n"
        )
    };
    let same = read(&(set(2, "A") + &set(3, "A")));
    assert_eq!(same.skipped, 0);
    let differ = read(&(set(2, "A") + &set(3, "B")));
    assert_eq!(text(&differ, WALL, "Set.Rating"), Some("A"));
    assert_eq!(differ.skipped, 1);
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn names_the_material_of_every_kind_of_definition() {
    let layers = "#40=IFCMATERIAL('Brick',$,$);\n#41=IFCMATERIAL('Wool',$,$);\n\
         #42=IFCMATERIALLAYER(#40,100.,$,$,$,$,$);\n#43=IFCMATERIALLAYER($,50.,.T.,$,$,$,$);\n\
         #44=IFCMATERIALLAYER(#41,80.,$,$,$,$,$);\n#45=IFCMATERIALLAYER(#40,100.,$,$,$,$,$);\n\
         #46=IFCMATERIALLAYERSET((#42,#43,#44,#45),'Cavity wall',$);\n\
         #47=IFCMATERIALLAYERSETUSAGE(#46,.AXIS2.,.POSITIVE.,0.,$);\n\
         #48=IFCMATERIALLIST((#40,#41));\n\
         #49=IFCMATERIALCONSTITUENT('Skin',$,#40,$,$);\n\
         #50=IFCMATERIALCONSTITUENT('Core',$,#41,$,$);\n\
         #51=IFCMATERIALCONSTITUENTSET('Panel',$,(#49,#50));\n\
         #52=IFCMATERIALPROFILE('Post',$,#41,$,$,$);\n\
         #53=IFCMATERIALPROFILESET('Posts',$,(#52),$);\n\
         #54=IFCMATERIALPROFILESETUSAGE(#53,5,$);\n";
    for (definition, expected) in [
        (40, "Brick"),
        (46, "Brick, Wool"),
        (47, "Brick, Wool"),
        (48, "Brick, Wool"),
        (51, "Brick, Wool"),
        (54, "Wool"),
    ] {
        let read = read(&format!(
            "{layers}#60=IFCRELASSOCIATESMATERIAL('0Basil0000000000000060',$,$,$,(#10),#{definition});"
        ));
        assert_eq!(text(&read, WALL, props::MATERIAL), Some(expected));
        assert_eq!(read.skipped, 0, "#{definition}");
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn a_type_gives_its_material_and_a_cycle_ends() {
    let read_type = read(
        "#20=IFCWALLTYPE('0Basil0000000000000020',$,'T',$,$,$,$,$,$,.STANDARD.);\n\
         #21=IFCRELDEFINESBYTYPE('0Basil0000000000000021',$,$,$,(#10),#20);\n\
         #40=IFCMATERIAL('Brick',$,$);\n\
         #41=IFCRELASSOCIATESMATERIAL('0Basil0000000000000041',$,$,$,(#20),#40);",
    );
    assert_eq!(text(&read_type, WALL, props::MATERIAL), Some("Brick"));
    let cycle = read(
        "#40=IFCMATERIALLAYERSET((#40),$,$);\n\
         #41=IFCRELASSOCIATESMATERIAL('0Basil0000000000000041',$,$,$,(#10),#40);",
    );
    assert_eq!(text(&cycle, WALL, props::MATERIAL), None);
    assert_eq!(cycle.skipped, 1);
    let two = read(
        "#40=IFCMATERIAL('Brick',$,$);\n#41=IFCMATERIAL('Wool',$,$);\n\
         #42=IFCRELASSOCIATESMATERIAL('0Basil0000000000000042',$,$,$,(#10),#40);\n\
         #43=IFCRELASSOCIATESMATERIAL('0Basil0000000000000043',$,$,$,(#10),#41);",
    );
    assert_eq!(two.skipped, 1, "one of two materials is lost, and counted");
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn refuses_products_that_share_a_global_id() {
    let twice = file(&format!("#11=IFCWALL('{WALL}',$,'Copy',$,$,$,$,$,$);"));
    assert!(matches!(
        product_properties(twice.as_bytes()),
        Err(IfcError::InvalidStructure(_))
    ));
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn sets_that_say_the_same_count_once() {
    // Revit writes a set for each element, though most say the same as another.
    let read = read(
        "#20=IFCPROPERTYSINGLEVALUE('Kept',$,IFCLABEL('yes'),$);\n\
         #21=IFCCOMPLEXPROPERTY('Nested',$,'Use',(#20));\n\
         #30=IFCPROPERTYSET('0Basil0000000000000030',$,'Set',$,(#20,#21));\n\
         #31=IFCPROPERTYSET('0Basil0000000000000031',$,'Set',$,(#20,#21));\n\
         #32=IFCPROPERTYSET('0Basil0000000000000032',$,'Other',$,(#20));\n\
         #33=IFCRELDEFINESBYPROPERTIES('0Basil0000000000000033',$,$,$,(#10),#30);\n\
         #34=IFCRELDEFINESBYPROPERTIES('0Basil0000000000000034',$,$,$,(#10),#31);\n\
         #35=IFCRELDEFINESBYPROPERTIES('0Basil0000000000000035',$,$,$,(#10),#32);",
    );
    for key in ["Set.Kept", "Other.Kept"] {
        assert_eq!(text(&read, WALL, key), Some("yes"), "{key}");
    }
    assert_eq!(read.skipped, 1);
}
