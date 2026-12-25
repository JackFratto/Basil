//! The colors a file gives its surfaces and materials.

use ifc_lite_core::{DecodedEntity, EntityDecoder, EntityScanner};
use ifc_lite_geometry::SubMesh;
use std::collections::{BTreeMap, HashMap, HashSet};

/// An sRGB color, and how much of it blocks what is behind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub rgb: [f32; 3],
    pub opacity: f32,
}

/// Colors by STEP ID.
#[derive(Default)]
pub struct Colors {
    /// Of each item in a shape that has its own style.
    items: BTreeMap<u32, Color>,
    /// Of each product, or type of product, from its material.
    products: BTreeMap<u32, Color>,
}

impl Colors {
    pub fn new(bytes: &[u8], decoder: &mut EntityDecoder<'_>) -> Colors {
        let mut colors = Colors::default();
        let mut materials = BTreeMap::new();
        let mut uses = Vec::new();
        let mut types = Vec::new();
        let mut scanner = EntityScanner::new(bytes);
        while let Some((_, keyword, start, end)) = scanner.next_entity() {
            let keyword = keyword.to_ascii_uppercase();
            if !matches!(
                keyword.as_str(),
                "IFCSTYLEDITEM"
                    | "IFCMATERIALDEFINITIONREPRESENTATION"
                    | "IFCRELASSOCIATESMATERIAL"
                    | "IFCRELDEFINESBYTYPE"
            ) {
                continue;
            }
            // A style that can't be read costs a color, not the part.
            let Ok(entity) = decoder.decode_at_uncached(start, end) else {
                continue;
            };
            match keyword.as_str() {
                "IFCSTYLEDITEM" => {
                    // Without an item, it is the style of a material.
                    if let Some(item) = entity.get_ref(0)
                        && let Some(color) = style_color(&entity, 1, decoder)
                    {
                        colors.items.insert(item, color);
                    }
                }
                "IFCMATERIALDEFINITIONREPRESENTATION" => {
                    if let Some(material) = entity.get_ref(3)
                        && let Some(color) = material_color(&entity, decoder)
                    {
                        materials.insert(material, color);
                    }
                }
                "IFCRELASSOCIATESMATERIAL" => {
                    if let (Some(products), Some(material)) =
                        (entity.get_refs(4), entity.get_ref(5))
                    {
                        uses.push((products, material));
                    }
                }
                _ => {
                    if let (Some(products), Some(kind)) = (entity.get_refs(4), entity.get_ref(5)) {
                        types.push((products, kind));
                    }
                }
            }
        }
        // Exporters often associate the same material with one product at a time.
        let mut found = HashMap::new();
        for (products, material) in uses {
            let color = *found
                .entry(material)
                .or_insert_with(|| first_color(material, &materials, decoder));
            if let Some(color) = color {
                colors.products.extend(products.iter().map(|p| (*p, color)));
            }
        }
        for (products, kind) in types {
            if let Some(color) = colors.products.get(&kind).copied() {
                for product in products {
                    colors.products.entry(product).or_insert(color);
                }
            }
        }
        colors
    }

    /// The color with the most surface in a product's pieces, or its material's if they have none.
    pub fn largest(&self, product: u32, pieces: &[SubMesh]) -> Option<Color> {
        let mut areas: Vec<(Option<Color>, f64)> = Vec::new();
        for piece in pieces {
            let color = self.items.get(&piece.geometry_id).copied();
            let area = area(piece);
            match areas.iter_mut().find(|(c, _)| *c == color) {
                Some((_, total)) => *total += area,
                None => areas.push((color, area)),
            }
        }
        let largest = areas.into_iter().max_by(|a, b| a.1.total_cmp(&b.1));
        largest
            .and_then(|(color, _)| color)
            .or_else(|| self.products.get(&product).copied())
    }
}

fn area(piece: &SubMesh) -> f64 {
    let corner = |i: u32| {
        let at = i as usize * 3;
        let p = piece.mesh.positions.get(at..at + 3);
        p.map_or(glam::DVec3::ZERO, |p| {
            glam::DVec3::new(p[0].into(), p[1].into(), p[2].into())
        })
    };
    let (triangles, _) = piece.mesh.indices.as_chunks::<3>();
    triangles
        .iter()
        .map(|t| t.map(corner))
        .map(|[a, b, c]| (b - a).cross(c - a).length() * 0.5)
        .sum()
}

/// The records that `entity`'s attribute lists.
fn each(entity: &DecodedEntity, at: usize, decoder: &mut EntityDecoder<'_>) -> Vec<DecodedEntity> {
    let ids = entity.get_refs(at).unwrap_or_default();
    ids.into_iter()
        .filter_map(|id| decoder.decode_by_id(id).ok())
        .collect()
}

/// The color of the first surface style in the list at `at`.
fn style_color(
    entity: &DecodedEntity,
    at: usize,
    decoder: &mut EntityDecoder<'_>,
) -> Option<Color> {
    for style in each(entity, at, decoder) {
        // IFC2X3 wraps styles in an IfcPresentationStyleAssignment.
        let color = match style.ifc_type.as_str() {
            "IFCPRESENTATIONSTYLEASSIGNMENT" => {
                let inner = each(&style, 0, decoder);
                inner.iter().find_map(|s| surface_color(s, decoder))
            }
            _ => surface_color(&style, decoder),
        };
        if color.is_some() {
            return color;
        }
    }
    None
}

/// The color of an `IfcSurfaceStyle`.
fn surface_color(style: &DecodedEntity, decoder: &mut EntityDecoder<'_>) -> Option<Color> {
    if style.ifc_type.as_str() != "IFCSURFACESTYLE" {
        return None;
    }
    for shading in each(style, 2, decoder) {
        if !matches!(
            shading.ifc_type.as_str(),
            "IFCSURFACESTYLESHADING" | "IFCSURFACESTYLERENDERING"
        ) {
            continue;
        }
        let Some(rgb) = shading
            .get_ref(0)
            .and_then(|id| decoder.decode_by_id(id).ok())
        else {
            continue;
        };
        // After the color's name.
        let channel = |i| rgb.get_float(i).map(|c| c.clamp(0.0, 1.0) as f32);
        if let (Some(r), Some(g), Some(b)) = (channel(1), channel(2), channel(3)) {
            let transparency = shading.get_float(1).unwrap_or(0.0).clamp(0.0, 1.0);
            return Some(Color {
                rgb: [r, g, b],
                opacity: 1.0 - transparency as f32,
            });
        }
    }
    None
}

/// The color of an `IfcMaterialDefinitionRepresentation`.
fn material_color(entity: &DecodedEntity, decoder: &mut EntityDecoder<'_>) -> Option<Color> {
    for representation in each(entity, 2, decoder) {
        for item in each(&representation, 3, decoder) {
            if let Some(color) = style_color(&item, 1, decoder) {
                return Some(color);
            }
        }
    }
    None
}

/// The color of a material, or of the first one with a color in a set of layers, profiles or
/// constituents.
fn first_color(
    material: u32,
    materials: &BTreeMap<u32, Color>,
    decoder: &mut EntityDecoder<'_>,
) -> Option<Color> {
    let mut pending = vec![material];
    // Each record once, as a broken file can name the same ones over and over.
    let mut seen = HashSet::new();
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        if let Some(color) = materials.get(&id) {
            return Some(*color);
        }
        let Ok(entity) = decoder.decode_by_id(id) else {
            continue;
        };
        let list = match entity.ifc_type.as_str() {
            "IFCMATERIALLAYERSETUSAGE"
            | "IFCMATERIALPROFILESETUSAGE"
            | "IFCMATERIALLAYER"
            | "IFCMATERIALLAYERWITHOFFSETS"
            | "IFCMATERIALLIST"
            | "IFCMATERIALLAYERSET" => 0,
            "IFCMATERIALPROFILESET"
            | "IFCMATERIALCONSTITUENTSET"
            | "IFCMATERIALPROFILE"
            | "IFCMATERIALPROFILEWITHOFFSETS"
            | "IFCMATERIALCONSTITUENT" => 2,
            _ => continue,
        };
        let next = entity
            .get_refs(list)
            .or_else(|| entity.get_ref(list).map(|one| vec![one]))
            .unwrap_or_default();
        pending.extend(next.into_iter().rev());
    }
    None
}
