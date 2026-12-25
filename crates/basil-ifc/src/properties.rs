//! What an architect specified about each product: property sets, materials and identity, as the
//! property map its Basil entity will carry (IFC-06).

use crate::IfcError;
use crate::file::File;
use basil_core::{PropertyValue, props};
use ifc_lite_core::{
    AttributeValue, EntityDecoder, Logical, ProjectUnits, find_project_id, resolve_unit_by_ref,
};
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

/// The properties of every product in a file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProductProperties {
    /// Each product's properties, by `GlobalId`:
    ///
    /// - `Pset_WallCommon.FireRating` and so on: the property set's name, a dot and the
    ///   property's name. The value is text, with its unit when IFC gives one.
    /// - [`props::MATERIAL`] is the material's name, or the distinct names of its layers.
    /// - [`props::TYPE`] is [`Product::element_type`].
    /// - [`props::GLOBAL_ID`] is the `GlobalId` itself, to find the element in a later export.
    pub products: BTreeMap<String, BTreeMap<String, PropertyValue>>,
    /// How many properties, sets and materials the file gives that are not in `products`,
    /// because their kind isn't supported or they couldn't be read. For a warning to the person
    /// opening the file. One shared by many products counts once. Quantities
    /// (`IfcElementQuantity`) and properties left blank are not counted.
    pub skipped: usize,
}

/// Read every product's property sets and materials. A product's own value replaces the one its
/// type (`IfcWallType` and so on) gives.
///
/// # Errors
///
/// When the products can't be listed ([`crate::products`]) or two share a `GlobalId`. A property
/// that can't be read is counted in [`ProductProperties::skipped`] instead.
pub fn product_properties(bytes: &[u8]) -> Result<ProductProperties, IfcError> {
    properties_of(&File::open(bytes)?)
}

pub(crate) fn properties_of(file: &File<'_>) -> Result<ProductProperties, IfcError> {
    let mut reader = Reader::new(file);
    let links = reader.links();

    let mut products = BTreeMap::new();
    for (id, product) in &file.products {
        let kind = links.kinds.get(id).copied();
        let mut properties: BTreeMap<String, PropertyValue> = BTreeMap::new();
        for set in links.sets.get(id).into_iter().flatten() {
            for (key, value) in reader.set(*set).iter() {
                match properties.entry(key.clone()) {
                    Entry::Vacant(place) => {
                        place.insert(value.clone());
                    }
                    // Two sets of the same name can disagree. Keep the first and say so.
                    Entry::Occupied(prior) if prior.get() != value => reader.skipped += 1,
                    Entry::Occupied(_) => {}
                }
            }
        }
        // Then what its type gives, of which the last value counts.
        let type_sets = kind.map(|k| reader.type_sets(k)).unwrap_or_default();
        for set in type_sets.into_iter().rev() {
            for (key, value) in reader.set(set).iter().rev() {
                let place = properties.entry(key.clone());
                place.or_insert_with(|| value.clone());
            }
        }
        let material = links
            .materials
            .get(id)
            .or_else(|| links.materials.get(&kind?))
            .and_then(|m| reader.material(*m));
        if let Some(name) = material {
            properties.insert(props::MATERIAL.into(), PropertyValue::text(name));
        }
        for (key, value) in [
            (props::TYPE, product.element_type()),
            (props::GLOBAL_ID, &product.global_id),
        ] {
            properties.insert(key.into(), PropertyValue::text(value));
        }
        let id = product.global_id.clone();
        if products.insert(id, properties).is_some() {
            return Err(IfcError::InvalidStructure("duplicate product GlobalId"));
        }
    }
    Ok(ProductProperties {
        products,
        skipped: reader.skipped,
    })
}

/// Who has what, by STEP ID.
#[derive(Default)]
struct Links {
    /// Property set definitions of each product.
    sets: BTreeMap<u32, Vec<u32>>,
    /// The type of each product.
    kinds: BTreeMap<u32, u32>,
    /// The material definition of each product or type.
    materials: BTreeMap<u32, u32>,
}

/// The properties in a set, by set and name.
type Set = Rc<Vec<(String, PropertyValue)>>;

/// A property whose kind isn't supported, or whose record is broken.
struct Unreadable;

struct Reader<'a> {
    file: &'a File<'a>,
    decoder: EntityDecoder<'a>,
    units: ProjectUnits,
    /// Exporters share one set or material between thousands of elements: read each once.
    sets: BTreeMap<u32, Set>,
    /// The sets by their name and the properties they list. Revit writes a set for each element,
    /// and most say the same as another.
    alike: HashMap<(String, Vec<u32>), Set>,
    type_sets: BTreeMap<u32, Vec<u32>>,
    materials: BTreeMap<u32, Option<String>>,
    skipped: usize,
}

impl<'a> Reader<'a> {
    fn new(file: &'a File<'a>) -> Self {
        let mut decoder = file.decoder();
        let units = find_project_id(file.bytes)
            .map(|project| ProjectUnits::resolve(&mut decoder, project))
            .unwrap_or_default();
        Reader {
            file,
            decoder,
            units,
            sets: BTreeMap::new(),
            alike: HashMap::new(),
            type_sets: BTreeMap::new(),
            materials: BTreeMap::new(),
            skipped: 0,
        }
    }

    fn links(&mut self) -> Links {
        let mut links = Links::default();
        for (_, class, record) in self.file.links(&[
            "IFCRELDEFINESBYPROPERTIES",
            "IFCRELDEFINESBYTYPE",
            "IFCRELASSOCIATESMATERIAL",
        ]) {
            // All three list the related objects, then what they share.
            let ends = record
                .ok()
                .and_then(|r| Some((r.get_refs(4)?, r.get_refs(5)?)));
            let Some((objects, shared)) = ends else {
                self.skipped += 1;
                continue;
            };
            for object in objects {
                match class {
                    "IFCRELDEFINESBYPROPERTIES" => {
                        links.sets.entry(object).or_default().extend(&shared);
                    }
                    "IFCRELDEFINESBYTYPE" => {
                        links.kinds.insert(object, shared[0]);
                    }
                    _ => {
                        let prior = links.materials.insert(object, shared[0]);
                        if prior.is_some_and(|prior| prior != shared[0]) {
                            self.skipped += 1;
                        }
                    }
                }
            }
        }
        links
    }

    /// The property sets a type gives its products.
    fn type_sets(&mut self, kind: u32) -> Vec<u32> {
        if let Some(sets) = self.type_sets.get(&kind) {
            return sets.clone();
        }
        let sets = if let Some(kind) = self.file.record(kind) {
            kind.get_refs(5).unwrap_or_default()
        } else {
            self.skipped += 1;
            Vec::new()
        };
        self.type_sets.insert(kind, sets.clone());
        sets
    }

    fn set(&mut self, id: u32) -> Set {
        if let Some(set) = self.sets.get(&id) {
            return Rc::clone(set);
        }
        let set = match self.file.record(id) {
            Some(set) if set.ifc_type.as_str() == "IFCPROPERTYSET" => {
                let name = set.get_string(2).unwrap_or("Properties").to_owned();
                self.listed(name, set.get_refs(4).unwrap_or_default())
            }
            Some(set) if set.ifc_type.as_str() == "IFCELEMENTQUANTITY" => Set::default(),
            _ => {
                self.skipped += 1;
                Set::default()
            }
        };
        self.sets.insert(id, Rc::clone(&set));
        set
    }

    /// The properties `listed` in a set called `name`.
    fn listed(&mut self, name: String, listed: Vec<u32>) -> Set {
        let key = (name, listed);
        if let Some(set) = self.alike.get(&key) {
            return Rc::clone(set);
        }
        let (name, listed) = &key;
        let mut read = Vec::new();
        for property in listed {
            match self.property(*property) {
                Ok((key, Some(value))) => {
                    read.push((format!("{name}.{key}"), PropertyValue::text(value)));
                }
                Ok((_, None)) => {}
                Err(Unreadable) => self.skipped += 1,
            }
        }
        let set = Rc::new(read);
        self.alike.insert(key, Rc::clone(&set));
        set
    }

    /// A property's name and value (`None` when it was left blank).
    fn property(&mut self, id: u32) -> Result<(String, Option<String>), Unreadable> {
        let p = self.file.record(id).ok_or(Unreadable)?;
        let name = p.get_string(0).ok_or(Unreadable)?.to_owned();
        let value = match p.ifc_type.as_str() {
            "IFCPROPERTYSINGLEVALUE" | "IFCPROPERTYLISTVALUE" => {
                self.text(p.get(2), p.get_ref(3))?
            }
            "IFCPROPERTYENUMERATEDVALUE" => self.text(p.get(2), None)?,
            "IFCPROPERTYBOUNDEDVALUE" => {
                let unit = p.get_ref(4);
                let range = match (self.text(p.get(3), unit)?, self.text(p.get(2), unit)?) {
                    (Some(low), Some(high)) => Some(format!("{low} to {high}")),
                    (Some(low), None) => Some(format!("at least {low}")),
                    (None, Some(high)) => Some(format!("at most {high}")),
                    (None, None) => None,
                };
                match (range, self.text(p.get(5), unit)?) {
                    (Some(range), Some(set)) => Some(format!("{range}, set to {set}")),
                    (range, set) => range.or(set),
                }
            }
            _ => return Err(Unreadable),
        };
        Ok((name, value))
    }

    /// `value` as a person reads it (`None` when blank).
    /// `unit` is the property's own unit, which replaces the project's.
    fn text(
        &mut self,
        value: Option<&AttributeValue>,
        unit: Option<u32>,
    ) -> Result<Option<String>, Unreadable> {
        let Some(value) = value.filter(|v| !v.is_null()) else {
            return Ok(None);
        };
        if let Some(items) = value.as_list() {
            let mut texts = Vec::new();
            for item in items {
                texts.extend(self.text(Some(item), unit)?);
            }
            return Ok((!texts.is_empty()).then(|| texts.join(", ")));
        }
        if let Some(text) = value.as_string() {
            let text = text.trim();
            return Ok((!text.is_empty()).then(|| text.to_owned()));
        }
        if let Some(answer) = value.as_logical() {
            let answer = match answer {
                Logical::True => "Yes",
                Logical::False => "No",
                Logical::Unknown => "Unknown",
            };
            return Ok(Some(answer.into()));
        }
        if let Some(token) = value.as_enum() {
            return Ok(Some(token.to_owned()));
        }
        let number = value
            .as_float()
            .filter(|n| n.is_finite())
            .ok_or(Unreadable)?;
        let symbol = match unit {
            // A unit that can't be read would leave a number that means something else.
            Some(unit) => Some(
                resolve_unit_by_ref(&mut self.decoder, unit)
                    .ok_or(Unreadable)?
                    .1
                    .symbol,
            ),
            None => value
                .as_typed()
                .and_then(|(measure, _)| self.units.unit_for_measure(measure))
                .map(|unit| unit.symbol),
        };
        Ok(Some(match symbol {
            Some(symbol) if !symbol.is_empty() => format!("{number} {symbol}"),
            _ => number.to_string(),
        }))
    }

    fn material(&mut self, id: u32) -> Option<String> {
        if let Some(name) = self.materials.get(&id) {
            return name.clone();
        }
        let mut names = Vec::new();
        let complete = self.material_names(id, &mut names);
        if !complete || names.is_empty() {
            self.skipped += 1;
        }
        let name = (!names.is_empty()).then(|| names.join(", "));
        self.materials.insert(id, name.clone());
        name
    }

    /// Add the distinct material names in the definition `id`. False if part of it can't be read.
    fn material_names(&mut self, id: u32, names: &mut Vec<String>) -> bool {
        let Some(m) = self.file.record(id) else {
            return false;
        };
        // Each class leads only to the ones below it, so a corrupt file can't make a cycle.
        let (part, below): (usize, &[&str]) = match m.ifc_type.as_str() {
            "IFCMATERIAL" => {
                let Some(name) = m.get_string(0).filter(|n| !n.trim().is_empty()) else {
                    return false;
                };
                if !names.iter().any(|n| n == name) {
                    names.push(name.to_owned());
                }
                return true;
            }
            "IFCMATERIALLAYERSETUSAGE" => (0, &["IFCMATERIALLAYERSET"]),
            "IFCMATERIALPROFILESETUSAGE" => (0, &["IFCMATERIALPROFILESET"]),
            "IFCMATERIALLAYERSET" => (0, &["IFCMATERIALLAYER", "IFCMATERIALLAYERWITHOFFSETS"]),
            "IFCMATERIALPROFILESET" => {
                (2, &["IFCMATERIALPROFILE", "IFCMATERIALPROFILEWITHOFFSETS"])
            }
            "IFCMATERIALCONSTITUENTSET" => (2, &["IFCMATERIALCONSTITUENT"]),
            "IFCMATERIALLIST" | "IFCMATERIALLAYER" | "IFCMATERIALLAYERWITHOFFSETS" => {
                (0, &["IFCMATERIAL"])
            }
            "IFCMATERIALPROFILE" | "IFCMATERIALPROFILEWITHOFFSETS" | "IFCMATERIALCONSTITUENT" => {
                (2, &["IFCMATERIAL"])
            }
            _ => return false,
        };
        let mut complete = true;
        // An air gap is a layer with no material.
        for id in m.get_refs(part).unwrap_or_default() {
            let expected = self
                .file
                .record(id)
                .is_some_and(|next| below.contains(&next.ifc_type.as_str()));
            complete &= expected && self.material_names(id, names);
        }
        complete
    }
}
