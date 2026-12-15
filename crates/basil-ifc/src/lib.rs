//! Reads IFC, the open format architects export their models in from tools such as Revit or Rhino.
//!
//! It takes a file's bytes, not its path, so the same code runs natively and in the browser.
//! The parsing is ifc-lite's ([ADR 0009](../../../docs/decisions/0009-read-ifc-with-ifc-lite.md));
//! every public type here is Basil's own, so an ifc-lite upgrade stays inside this crate.

use ifc_lite_core::{
    EntityDecoder, EntityScanner, SchemaVersion, declared_schema_bounded, entity_info_for_schema,
    is_subtype_of_for_schema,
};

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
}
