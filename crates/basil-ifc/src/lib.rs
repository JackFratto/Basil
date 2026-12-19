//! Reads IFC, the open format architects export their models in from tools such as Revit or Rhino.
//!
//! It takes a file's bytes, not its path, so the same code runs natively and in the browser.
//! The parsing is ifc-lite's ([ADR 0009](../../../docs/decisions/0009-read-ifc-with-ifc-lite.md));
//! every public type here is Basil's own, so an ifc-lite upgrade stays inside this crate.

use ifc_lite_core::{
    EntityDecoder, EntityScanner, SchemaVersion, declared_schema_bounded, entity_info_for_schema,
    is_subtype_of_for_schema,
};
use std::collections::BTreeMap;

/// One product in an IFC file: a physical element such as a wall or a slab, a space, or a part of
/// the spatial structure (site, building, storey).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Product {
    /// IFC's 22-character `GlobalId`. It identifies the product across exports of the same model.
    pub global_id: String,
    /// The product's name, when the file gives one.
    pub name: Option<String>,
    /// The IFC class in upper case, as STEP writes it: `IFCWALL`.
    pub class: String,
}

/// Why a file couldn't be read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum IfcError {
    #[error("not an IFC file: its header declares no schema (FILE_SCHEMA)")]
    NotIfc,
    #[error("the file declares the {0} schema; Basil reads IFC2X3, IFC4 and IFC4X3")]
    UnsupportedSchema(String),
    #[error("entity #{id} ({class}) couldn't be read: {reason}")]
    BadEntity {
        id: u32,
        class: String,
        reason: String,
    },
    #[error("entity #{id} ({class}) has no GlobalId")]
    NoGlobalId { id: u32, class: String },
}

/// Every product in an IFC file (each entity whose class is a subtype of `IfcProduct` in the
/// file's own schema), in the order the file lists them.
///
/// # Errors
///
/// When the bytes aren't IFC, the schema isn't one Basil reads, or a product can't be decoded or
/// has no `GlobalId`.
pub fn products(bytes: &[u8]) -> Result<Vec<Product>, IfcError> {
    let schema = declared_schema_bounded(bytes).ok_or(IfcError::NotIfc)?;
    if SchemaVersion::from_file_schema(&schema).is_none() {
        return Err(IfcError::UnsupportedSchema(schema));
    }
    let mut decoder = EntityDecoder::new(bytes);
    let mut scanner = EntityScanner::new(bytes);
    let mut products = Vec::new();
    while let Some((id, keyword, start, end)) = scanner.next_entity() {
        if !is_subtype_of_for_schema(&schema, keyword, "IfcProduct") {
            continue;
        }
        let class = entity_info_for_schema(&schema, keyword)
            .map_or_else(|| keyword.to_ascii_uppercase(), |info| info.name.to_owned());
        let entity = decoder
            .decode_at(start, end)
            .map_err(|e| IfcError::BadEntity {
                id,
                class: class.clone(),
                reason: e.to_string(),
            })?;
        // IfcRoot's attributes come first in every product: GlobalId, OwnerHistory, Name.
        let Some(global_id) = entity.get_string(0) else {
            return Err(IfcError::NoGlobalId { id, class });
        };
        products.push(Product {
            global_id: global_id.to_owned(),
            name: entity.get_string(2).map(str::to_owned),
            class,
        });
    }
    Ok(products)
}

/// Product totals include duplicates. Each distinct, case-sensitive `GlobalId` occurs
/// in exactly one of the four lists, sorted by ID regardless of STEP record order.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct GlobalIdOverlap {
    pub old_products: usize,
    pub new_products: usize,
    /// Exactly one product on each side. Its name, class or geometry may have changed.
    pub matched: Vec<String>,
    /// Exactly one product in the old export and none in the new one.
    pub old_only: Vec<String>,
    /// Exactly one product in the new export and none in the old one.
    pub new_only: Vec<String>,
    /// Repeated in either export, even if missing from the other.
    pub ambiguous: Vec<String>,
}

/// Compare product `GlobalId` values across two IFC exports without tessellating either.
///
/// # Errors
///
/// Returns the first error from [`products`], reading the old export first.
pub fn global_id_overlap(old: &[u8], new: &[u8]) -> Result<GlobalIdOverlap, IfcError> {
    let mut counts = BTreeMap::<String, (usize, usize)>::new();
    let mut overlap = GlobalIdOverlap::default();
    for product in products(old)? {
        overlap.old_products += 1;
        counts.entry(product.global_id).or_default().0 += 1;
    }
    for product in products(new)? {
        overlap.new_products += 1;
        counts.entry(product.global_id).or_default().1 += 1;
    }
    for (id, occurrences) in counts {
        match occurrences {
            (1, 1) => overlap.matched.push(id),
            (1, 0) => overlap.old_only.push(id),
            (0, 1) => overlap.new_only.push(id),
            _ => overlap.ambiguous.push(id),
        }
    }
    Ok(overlap)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    fn ifc(schema: &str, data: &str) -> Vec<u8> {
        format!(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
             FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('{schema}'));\nENDSEC;\n\
             DATA;\n{data}\nENDSEC;\nEND-ISO-10303-21;\n"
        )
        .into_bytes()
    }

    #[test]
    fn lists_products_and_skips_everything_else() {
        let bytes = ifc(
            "IFC4",
            "#1=IFCPROPERTYSET('2O2Fr$t4X7Zf8NOew3FLOH',$,'Pset_WallCommon',$,());\n\
             #2=IfcWall('0EbM7nB2r0vR5Pq8kJx3aD',$,'W\\X2\\00C4\\X0\\nd',$,$,$,$,$,$);\n\
             #3=IFCSLAB('1kTvXnbbzCWw8lcMd1dR4o',$,$,$,$,$,$,$,$);",
        );
        assert_eq!(
            products(&bytes),
            Ok(vec![
                Product {
                    global_id: "0EbM7nB2r0vR5Pq8kJx3aD".into(),
                    name: Some("W\u{c4}nd".into()),
                    class: "IFCWALL".into(),
                },
                Product {
                    global_id: "1kTvXnbbzCWw8lcMd1dR4o".into(),
                    name: None,
                    class: "IFCSLAB".into(),
                },
            ])
        );
    }

    #[test]
    fn refuses_what_it_cannot_read() {
        assert_eq!(products(b""), Err(IfcError::NotIfc));
        assert_eq!(products(b"not an IFC file"), Err(IfcError::NotIfc));
        assert_eq!(
            products(&ifc("IFC9", "")),
            Err(IfcError::UnsupportedSchema("IFC9".into()))
        );
        assert_eq!(
            products(&ifc("IFC4", "#7=IFCWALL($,$,$,$,$,$,$,$,$);")),
            Err(IfcError::NoGlobalId {
                id: 7,
                class: "IFCWALL".into()
            })
        );
    }

    fn walls(rows: &[(&str, &str)]) -> Vec<u8> {
        use std::fmt::Write;
        let mut data = String::new();
        for (i, (id, name)) in rows.iter().enumerate() {
            writeln!(data, "#{}=IFCWALL('{id}',$,'{name}',$,$,$,$,$,$);", i + 1)
                .expect("writing to a String cannot fail");
        }
        ifc("IFC4", &data)
    }

    #[test]
    fn matches_exact_ids_across_renames_and_reordering() {
        let a = "0EbM7nB2r0vR5Pq8kJx3aD";
        let b = "1kTvXnbbzCWw8lcMd1dR4o";
        let c = "2O2Fr$t4X7Zf8NOew3FLOH";
        let changed_case = "2O2Fr$t4X7Zf8NOew3FLOh";
        let d = "0c$N1CTon2BB2Sp89385G8";
        let old = walls(&[(b, "East"), (a, "West"), (c, "South"), (d, "North")]);
        let new = walls(&[
            (a, "West wing"),
            (changed_case, "South"),
            (b, "East"),
            (d, "North"),
            (d, "North copy"),
        ]);
        assert_eq!(
            global_id_overlap(&old, &new).unwrap(),
            GlobalIdOverlap {
                old_products: 4,
                new_products: 5,
                matched: vec![a.into(), b.into()],
                old_only: vec![c.into()],
                new_only: vec![changed_case.into()],
                ambiguous: vec![d.into()],
            }
        );
    }

    #[test]
    fn duplicate_ids_are_ambiguous_even_when_absent_from_the_other_export() {
        let id = "0EbM7nB2r0vR5Pq8kJx3aD";
        let row = (id, "Wall");
        for (old_count, new_count) in [(2, 0), (0, 2), (2, 1), (1, 3), (2, 2)] {
            let old = walls(&vec![row; old_count]);
            let new = walls(&vec![row; new_count]);
            assert_eq!(
                global_id_overlap(&old, &new).unwrap(),
                GlobalIdOverlap {
                    old_products: old_count,
                    new_products: new_count,
                    ambiguous: vec![id.into()],
                    ..Default::default()
                }
            );
        }
    }

    #[test]
    fn distinguishes_empty_exports_from_unreadable_inputs() {
        let empty = walls(&[]);
        assert_eq!(
            global_id_overlap(&empty, &empty),
            Ok(GlobalIdOverlap::default())
        );
        assert_eq!(global_id_overlap(b"", &empty), Err(IfcError::NotIfc));
        assert_eq!(
            global_id_overlap(&empty, &ifc("IFC9", "")),
            Err(IfcError::UnsupportedSchema("IFC9".into()))
        );
    }
}
