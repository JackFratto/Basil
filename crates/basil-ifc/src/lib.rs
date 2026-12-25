//! Reads IFC, the open format architects export their models in from tools such as Revit or Rhino.
//!
//! It takes a file's bytes, not its path, so the same code runs natively and in the browser.
//! The parsing is ifc-lite's ([ADR 0009](../../../docs/decisions/0009-read-ifc-with-ifc-lite.md));
//! every public type here is Basil's own, so an ifc-lite upgrade stays inside this crate.

mod color;
mod import;
mod properties;

pub use import::import;
pub use properties::{ProductProperties, product_properties};

use basil_core::props::types;
use ifc_lite_core::{
    EntityDecoder, EntityScanner, SchemaVersion, declared_schema_bounded, entity_info_for_schema,
    is_subtype_of_for_schema,
};
use std::collections::{BTreeMap, BTreeSet};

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

/// The element type ([`basil_core::props::TYPE`]) of each IFC class that has one. IFC4's
/// `StandardCase` and `ElementedCase` classes are the same element to a person.
const ELEMENT_TYPES: &[(&str, &str)] = &[
    ("IFCFOOTING", types::FOOTING),
    ("IFCCOLUMN", types::COLUMN),
    ("IFCCOLUMNSTANDARDCASE", types::COLUMN),
    ("IFCBEAM", types::BEAM),
    ("IFCBEAMSTANDARDCASE", types::BEAM),
    ("IFCSLAB", types::SLAB),
    ("IFCSLABSTANDARDCASE", types::SLAB),
    ("IFCSLABELEMENTEDCASE", types::SLAB),
    ("IFCWALL", types::WALL),
    ("IFCWALLSTANDARDCASE", types::WALL),
    ("IFCWALLELEMENTEDCASE", types::WALL),
    ("IFCSTAIR", types::STAIR),
    ("IFCSTAIRFLIGHT", types::STAIR),
    ("IFCDOOR", types::DOOR),
    ("IFCDOORSTANDARDCASE", types::DOOR),
    ("IFCWINDOW", types::WINDOW),
    ("IFCWINDOWSTANDARDCASE", types::WINDOW),
    ("IFCCURTAINWALL", types::CURTAIN_WALL),
    ("IFCROOF", types::ROOF),
    ("IFCRAILING", types::RAILING),
    ("IFCCOVERING", types::COVERING),
    ("IFCFURNITURE", types::FURNITURE),
    ("IFCFURNISHINGELEMENT", types::FURNITURE),
    ("IFCSYSTEMFURNITUREELEMENT", types::FURNITURE),
    ("IFCSPACE", types::SPACE),
    ("IFCDUCTSEGMENT", types::DUCT),
    ("IFCDUCTFITTING", types::DUCT),
    ("IFCPIPESEGMENT", types::PIPE),
    ("IFCPIPEFITTING", types::PIPE),
    ("IFCCABLECARRIERSEGMENT", types::CABLE_TRAY),
    ("IFCCABLECARRIERFITTING", types::CABLE_TRAY),
    ("IFCELECTRICDISTRIBUTIONBOARD", types::PANEL),
];

impl Product {
    /// The value for the entity's [`basil_core::props::TYPE`] property: Basil's type for the
    /// product's class, or the class name when Basil has none.
    pub fn element_type(&self) -> &str {
        ELEMENT_TYPES
            .iter()
            .find(|(class, _)| *class == self.class)
            .map_or(self.class.as_str(), |(_, element_type)| element_type)
    }

    /// Whether the product should be hidden when its file is first opened. A space is the air in
    /// a room: drawn, it would cover the building around it.
    pub fn starts_hidden(&self) -> bool {
        self.class == "IFCSPACE"
    }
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
    #[error("invalid IFC spatial structure: {0}")]
    InvalidStructure(&'static str),
}

/// Every product in an IFC file (each entity whose class is a subtype of `IfcProduct` in the
/// file's own schema), in the order the file lists them.
///
/// # Errors
///
/// When the bytes aren't IFC, the schema isn't one Basil reads, or a product can't be decoded or
/// has no `GlobalId`.
pub fn products(bytes: &[u8]) -> Result<Vec<Product>, IfcError> {
    let mut products = Vec::new();
    scan(bytes, None, |_, product, _| {
        products.push(product);
        Ok(())
    })?;
    Ok(products)
}

// Only the spatial reader needs relationships and unit conversion. The product
// listing must still work when the hierarchy is broken or IDs are ambiguous.
fn scan(
    bytes: &[u8],
    mut parents: Option<&mut BTreeMap<u32, u32>>,
    mut visit: impl FnMut(u32, Product, Option<f64>) -> Result<(), IfcError>,
) -> Result<(), IfcError> {
    let schema = declared_schema_bounded(bytes).ok_or(IfcError::NotIfc)?;
    if SchemaVersion::from_file_schema(&schema).is_none() {
        return Err(IfcError::UnsupportedSchema(schema));
    }
    let mut decoder = EntityDecoder::new(bytes);
    let mut scanner = EntityScanner::new(bytes);
    while let Some((id, keyword, start, end)) = scanner.next_entity() {
        let aggregate = keyword.eq_ignore_ascii_case("IFCRELAGGREGATES");
        let links = parents.as_deref_mut().filter(|_| {
            aggregate || keyword.eq_ignore_ascii_case("IFCRELCONTAINEDINSPATIALSTRUCTURE")
        });
        if links.is_none() && !is_subtype_of_for_schema(&schema, keyword, "IfcProduct") {
            continue;
        }
        let class = entity_info_for_schema(&schema, keyword)
            .map_or_else(|| keyword.to_ascii_uppercase(), |info| info.name.to_owned());
        let entity = decoder
            .decode_at_uncached(start, end)
            .map_err(|e| IfcError::BadEntity {
                id,
                class: class.clone(),
                reason: e.to_string(),
            })?;
        if let Some(links) = links {
            // Aggregation stores parent then children. Containment reverses those attributes.
            let (one, many) = if aggregate { (4, 5) } else { (5, 4) };
            let (Some(parent), Some(children)) = (entity.get_ref(one), entity.get_refs(many))
            else {
                return Err(IfcError::BadEntity {
                    id,
                    class,
                    reason: "missing parent or children".into(),
                });
            };
            for child in children {
                if links
                    .insert(child, parent)
                    .is_some_and(|prior| prior != parent)
                {
                    return Err(IfcError::InvalidStructure("conflicting parents"));
                }
            }
            continue;
        }
        // IfcRoot's attributes come first in every product: GlobalId, OwnerHistory, Name.
        let Some(global_id) = entity.get_string(0) else {
            return Err(IfcError::NoGlobalId { id, class });
        };
        let elevation = if parents.is_some() && class == "IFCBUILDINGSTOREY" {
            let metres = entity.get_float(9).map(|z| z * decoder.length_unit_scale());
            if metres.is_some_and(|z| !z.is_finite()) {
                return Err(IfcError::InvalidStructure("non-finite storey elevation"));
            }
            metres
        } else {
            None
        };
        let product = Product {
            global_id: global_id.to_owned(),
            name: entity.get_string(2).map(str::to_owned),
            class,
        };
        visit(id, product, elevation)?;
    }
    Ok(())
}

/// The IFC spatial levels used for grouping, plus a root for products outside the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpatialKind {
    Site,
    Building,
    Storey,
    Unplaced,
}

/// A nonempty spatial branch. Parent indices refer to earlier entries in the same list.
#[derive(Debug, PartialEq)]
pub struct SpatialGroup {
    pub kind: SpatialKind,
    /// Only the synthetic Unplaced group lacks a `GlobalId`.
    pub global_id: Option<String>,
    pub name: String,
    pub parent: Option<usize>,
    /// Storey elevation in metres when supplied by the exporter.
    pub elevation_m: Option<f64>,
}

/// The spatial tree before geometry import. Indices are local to this result.
#[derive(Debug, Default, PartialEq)]
pub struct SpatialStructure {
    /// Parent first, with sibling storeys ordered by elevation (missing last), then ID.
    pub groups: Vec<SpatialGroup>,
    /// Each non-group product's `GlobalId` maps to its nearest group's index.
    pub membership: BTreeMap<String, usize>,
}

struct Node {
    product: Product,
    kind: Option<SpatialKind>,
    elevation_m: Option<f64>,
}

impl SpatialStructure {
    fn push_group(&mut self, group: SpatialGroup) -> usize {
        let index = self.groups.len();
        self.groups.push(group);
        index
    }
}

/// Follow aggregation and spatial containment, including through spaces and assemblies.
/// Only sites, buildings and storeys become groups. Products with no spatial ancestor
/// go under Unplaced. File order and placement coordinates do not decide membership.
///
/// # Errors
///
/// Returns a reader error or rejects ambiguous product identities, conflicting parents
/// and cycles, which cannot form a group forest (GRP-001).
pub fn spatial_structure(bytes: &[u8]) -> Result<SpatialStructure, IfcError> {
    let mut nodes = BTreeMap::new();
    let mut parents = BTreeMap::new();
    scan(bytes, Some(&mut parents), |id, product, elevation_m| {
        let kind = match product.class.as_str() {
            "IFCSITE" => Some(SpatialKind::Site),
            "IFCBUILDING" => Some(SpatialKind::Building),
            "IFCBUILDINGSTOREY" => Some(SpatialKind::Storey),
            _ => None,
        };
        let node = Node {
            product,
            kind,
            elevation_m,
        };
        if nodes.insert(id, node).is_some() {
            return Err(IfcError::InvalidStructure("duplicate product STEP ID"));
        }
        Ok(())
    })?;

    build_tree(nodes, &parents)
}

fn build_tree(
    mut nodes: BTreeMap<u32, Node>,
    parents: &BTreeMap<u32, u32>,
) -> Result<SpatialStructure, IfcError> {
    // The project itself is not a product. Its children start the forest.
    let mut children = BTreeMap::<Option<u32>, Vec<u32>>::new();
    let mut populated = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for (&id, node) in &nodes {
        if !ids.insert(&node.product.global_id) {
            return Err(IfcError::InvalidStructure("duplicate product GlobalId"));
        }
        let parent = parents.get(&id).copied().filter(|p| nodes.contains_key(p));
        children.entry(parent).or_default().push(id);
        // Mark ancestors once, even when thousands of walls share a storey.
        if node.kind.is_none() {
            let mut at = parent;
            while let Some(ancestor) = at {
                if !populated.insert(ancestor) {
                    break;
                }
                at = parents.get(&ancestor).copied();
            }
        }
    }
    for siblings in children.values_mut() {
        siblings.sort_unstable_by(|a, b| {
            let (a, b) = (&nodes[a], &nodes[b]);
            a.elevation_m
                .unwrap_or(f64::INFINITY)
                .partial_cmp(&b.elevation_m.unwrap_or(f64::INFINITY))
                .expect("storey elevations are finite or absent")
                .then_with(|| a.product.global_id.cmp(&b.product.global_id))
        });
    }

    // Traverse iteratively so a deeply nested export cannot overflow the WASM stack.
    let mut tree = SpatialStructure::default();
    let mut unplaced = None;
    let roots = children.remove(&None).unwrap_or_default();
    let mut pending: Vec<_> = roots.into_iter().rev().map(|id| (id, None)).collect();
    while let Some((id, parent)) = pending.pop() {
        let node = nodes.remove(&id).expect("each product has one parent");
        let group = match node.kind {
            Some(kind) if populated.contains(&id) => Some(tree.push_group(SpatialGroup {
                kind,
                global_id: Some(node.product.global_id),
                name: node.product.name.unwrap_or(node.product.class),
                parent,
                elevation_m: node.elevation_m,
            })),
            Some(_) => parent, // Empty branch, still visited to check for cycles.
            None => {
                let index = match parent {
                    Some(index) => index,
                    None => *unplaced.get_or_insert_with(|| {
                        tree.push_group(SpatialGroup {
                            kind: SpatialKind::Unplaced,
                            global_id: None,
                            name: "Unplaced".into(),
                            parent: None,
                            elevation_m: None,
                        })
                    }),
                };
                tree.membership.insert(node.product.global_id, index);
                Some(index)
            }
        };
        if let Some(branch) = children.remove(&Some(id)) {
            pending.extend(branch.into_iter().rev().map(|child| (child, group)));
        }
    }
    if !nodes.is_empty() {
        return Err(IfcError::InvalidStructure("cycle in spatial relationships"));
    }
    Ok(tree)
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

    fn product(class: &str) -> Product {
        Product {
            global_id: "0EbM7nB2r0vR5Pq8kJx3aD".into(),
            name: None,
            class: class.into(),
        }
    }

    #[test]
    fn every_class_in_the_table_gets_its_type() {
        // Written out again rather than read from the table, so a wrong row fails.
        let expected: &[(&str, &[&str])] = &[
            ("Footing", &["IFCFOOTING"]),
            ("Column", &["IFCCOLUMN", "IFCCOLUMNSTANDARDCASE"]),
            ("Beam", &["IFCBEAM", "IFCBEAMSTANDARDCASE"]),
            (
                "Slab",
                &["IFCSLAB", "IFCSLABSTANDARDCASE", "IFCSLABELEMENTEDCASE"],
            ),
            (
                "Wall",
                &["IFCWALL", "IFCWALLSTANDARDCASE", "IFCWALLELEMENTEDCASE"],
            ),
            ("Stair", &["IFCSTAIR", "IFCSTAIRFLIGHT"]),
            ("Door", &["IFCDOOR", "IFCDOORSTANDARDCASE"]),
            ("Window", &["IFCWINDOW", "IFCWINDOWSTANDARDCASE"]),
            ("Curtain wall", &["IFCCURTAINWALL"]),
            ("Roof", &["IFCROOF"]),
            ("Railing", &["IFCRAILING"]),
            ("Covering", &["IFCCOVERING"]),
            (
                "Furniture",
                &[
                    "IFCFURNITURE",
                    "IFCFURNISHINGELEMENT",
                    "IFCSYSTEMFURNITUREELEMENT",
                ],
            ),
            ("Space", &["IFCSPACE"]),
            ("Duct", &["IFCDUCTSEGMENT", "IFCDUCTFITTING"]),
            ("Pipe", &["IFCPIPESEGMENT", "IFCPIPEFITTING"]),
            (
                "Cable tray",
                &["IFCCABLECARRIERSEGMENT", "IFCCABLECARRIERFITTING"],
            ),
            ("Electrical panel", &["IFCELECTRICDISTRIBUTIONBOARD"]),
        ];
        let mut checked = 0;
        for (kind, classes) in expected {
            for class in *classes {
                assert_eq!(product(class).element_type(), *kind, "{class}");
                assert!(
                    ["IFC2X3", "IFC4", "IFC4X3"]
                        .iter()
                        .any(|schema| is_subtype_of_for_schema(schema, class, "IfcProduct")),
                    "{class} is not a product in any schema Basil reads"
                );
                checked += 1;
            }
        }
        assert_eq!(checked, ELEMENT_TYPES.len(), "a table row has no check");
    }

    #[test]
    fn other_classes_keep_their_name_and_only_spaces_start_hidden() {
        assert_eq!(product("IFCCHIMNEY").element_type(), "IFCCHIMNEY");
        assert!(product("IFCSPACE").starts_hidden());
        for class in ["IFCWALL", "IFCCHIMNEY", "IFCSPATIALZONE"] {
            assert!(!product(class).starts_hidden(), "{class}");
        }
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
