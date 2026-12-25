//! One pass over a file, for everything that is read from it: going through a large file costs more
//! than reading the few records that matter.

use crate::{IfcError, Product};
use ifc_lite_core::{
    DecodedEntity, EntityDecoder, EntityIndex, EntityScanner, SchemaVersion,
    declared_schema_bounded, entity_info_for_schema, is_subtype_of_for_schema,
};
use std::collections::HashMap;
use std::sync::Arc;

/// The records that are kept besides the products: what links them, describes them and colors them.
const LINKS: &[&str] = &[
    "IFCRELAGGREGATES",
    "IFCRELCONTAINEDINSPATIALSTRUCTURE",
    "IFCRELDEFINESBYPROPERTIES",
    "IFCRELDEFINESBYTYPE",
    "IFCRELASSOCIATESMATERIAL",
    "IFCSTYLEDITEM",
    "IFCMATERIALDEFINITIONREPRESENTATION",
];

pub struct File<'a> {
    pub bytes: &'a [u8],
    pub schema: String,
    /// Every product by STEP ID, in the file's order.
    pub products: Vec<(u32, Product)>,
    links: Vec<Link>,
    /// Where each record is.
    index: Arc<EntityIndex>,
    decoder: EntityDecoder<'a>,
}

/// Where a record of one of the classes in [`LINKS`] is.
struct Link {
    id: u32,
    class: &'static str,
    start: usize,
    end: usize,
}

/// What a record's class makes of it.
enum Kind {
    Product(String),
    Link(&'static str),
    Other,
}

impl Kind {
    fn of(schema: &str, keyword: &str) -> Kind {
        if let Some(class) = LINKS.iter().find(|c| keyword.eq_ignore_ascii_case(c)) {
            return Kind::Link(class);
        }
        if !is_subtype_of_for_schema(schema, keyword, "IfcProduct") {
            return Kind::Other;
        }
        Kind::Product(
            entity_info_for_schema(schema, keyword)
                .map_or_else(|| keyword.to_ascii_uppercase(), |info| info.name.to_owned()),
        )
    }
}

impl<'a> File<'a> {
    /// # Errors
    ///
    /// When the bytes aren't IFC, the schema isn't one Basil reads, or a product can't be decoded
    /// or has no `GlobalId`. A broken link is for whoever reads it to report.
    pub fn open(bytes: &'a [u8]) -> Result<File<'a>, IfcError> {
        let schema = declared_schema_bounded(bytes).ok_or(IfcError::NotIfc)?;
        if SchemaVersion::from_file_schema(&schema).is_none() {
            return Err(IfcError::UnsupportedSchema(schema));
        }
        let decoder = EntityDecoder::new(bytes);
        let mut products = Vec::new();
        let mut links = Vec::new();
        let mut index = EntityIndex::default();
        // Records are some 50 bytes long.
        index.reserve(bytes.len() / 50);
        // A file has millions of records of a hundred classes.
        let mut kinds: HashMap<&str, Kind> = HashMap::new();
        let mut scanner = EntityScanner::new(bytes);
        while let Some((id, keyword, start, end)) = scanner.next_entity() {
            index.insert(id, (start, end));
            let kind = kinds
                .entry(keyword)
                .or_insert_with(|| Kind::of(&schema, keyword));
            match kind {
                Kind::Product(class) => {
                    let product = product(&decoder, id, class, start, end)?;
                    products.push((id, product));
                }
                Kind::Link(class) => links.push(Link {
                    id,
                    class,
                    start,
                    end,
                }),
                Kind::Other => {}
            }
        }
        let index = Arc::new(index);
        Ok(File {
            bytes,
            schema,
            products,
            links,
            decoder: EntityDecoder::with_arc_index(bytes, Arc::clone(&index)),
            index,
        })
    }

    /// A decoder that remembers what it reads.
    pub fn decoder(&self) -> EntityDecoder<'a> {
        EntityDecoder::with_arc_index(self.bytes, Arc::clone(&self.index))
    }

    /// Record `id`, without keeping a copy. What elements share is kept by its reader, so copies of
    /// every record would only cost memory and time.
    pub fn record(&self, id: u32) -> Option<DecodedEntity> {
        let (start, end) = *self.index.get(&id)?;
        self.decoder.decode_at_uncached(start, end).ok()
    }

    /// The records of `classes`, which are some of [`LINKS`], in the file's order: the ID and class
    /// of each, and the record or why it can't be read.
    pub fn links(
        &self,
        classes: &[&str],
    ) -> impl Iterator<Item = (u32, &'static str, Result<DecodedEntity, String>)> {
        self.links
            .iter()
            .filter(|link| classes.contains(&link.class))
            .map(|link| {
                let record = self.decoder.decode_at_uncached(link.start, link.end);
                (link.id, link.class, record.map_err(|e| e.to_string()))
            })
    }
}

fn product(
    decoder: &EntityDecoder<'_>,
    id: u32,
    class: &str,
    start: usize,
    end: usize,
) -> Result<Product, IfcError> {
    let entity = decoder
        .decode_at_uncached(start, end)
        .map_err(|e| IfcError::BadEntity {
            id,
            class: class.to_owned(),
            reason: e.to_string(),
        })?;
    // IfcRoot's attributes come first in every product: GlobalId, OwnerHistory, Name.
    let Some(global_id) = entity.get_string(0) else {
        return Err(IfcError::NoGlobalId {
            id,
            class: class.to_owned(),
        });
    };
    Ok(Product {
        global_id: global_id.to_owned(),
        name: entity.get_string(2).map(str::to_owned),
        class: class.to_owned(),
    })
}
