//! Products as Basil elements: each one's shape in its own axes, its place, color, group and
//! properties.

use crate::color::{Color, Colors};
use crate::{IfcError, SpatialKind, SpatialStructure};
use crate::{product_properties, scan, spatial_structure};
use basil_core::{
    Appearance, Entity, EntityId, Geometry, Group, GroupId, ImportIssue, ImportedModel, Lifespan,
    Mesh, PropertyValue, Timestamp, Vec3, props,
};
use glam::{DMat3, DMat4, DQuat};
use ifc_lite_core::{
    DecodedEntity, EntityDecoder, build_entity_index, declared_schema_bounded,
    is_subtype_of_for_schema,
};
use ifc_lite_geometry::{GeometryRouter, SubMesh, void_index_from_content};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

/// Vertices are rounded to this many per meter (0.01 mm). It takes out the rounding that comes
/// with a part's place in the building, so that repeats of a shape come out the same.
const PER_METER: f64 = 1e5;
/// The color of a part whose file gives it none.
const NO_COLOR: [f32; 3] = [0.8, 0.8, 0.8];
/// Something as clear as air would be invisible, and couldn't be found to click.
const LEAST_OPACITY: f32 = 0.1;

/// Classes that aren't parts of a building, with every class below them in the schema.
const NOT_PARTS: &[&str] = &[
    "IfcSpatialElement",
    "IfcSpatialStructureElement",
    "IfcFeatureElementSubtraction",
    "IfcVirtualElement",
    "IfcPositioningElement",
    "IfcGrid",
    "IfcAnnotation",
    "IfcPort",
    "IfcStructuralActivity",
    "IfcStructuralItem",
];

/// Reads a file's building parts as elements, all installed at `installed`, with no links between
/// them. Its sites, buildings and storeys become groups. The same bytes always give the same
/// result.
///
/// # Errors
///
/// When the file can't be read as IFC, or two products share a `GlobalId`. A part whose shape
/// can't be read is in the report instead.
pub fn import(bytes: &[u8], installed: Timestamp) -> Result<ImportedModel, IfcError> {
    let tree = spatial_structure(bytes)?;
    let mut properties = product_properties(bytes)?;
    let schema = declared_schema_bounded(bytes).ok_or(IfcError::NotIfc)?;
    let mut products = Vec::new();
    scan(bytes, None, |id, product, _| {
        products.push((id, product));
        Ok(())
    })?;

    let mut model = ImportedModel {
        groups: groups(&tree),
        ..ImportedModel::default()
    };
    model.report.products = products.len();
    model.report.skipped_properties = properties.skipped;
    let mut shapes = Shapes::new(bytes);
    let openings = void_index_from_content(bytes, &mut shapes.decoder);
    for (step_id, product) in products {
        if !is_part(&schema, &product.class) {
            model.report.not_parts += 1;
            continue;
        }
        let name = match &product.name {
            Some(name) if !name.trim().is_empty() => name.clone(),
            _ => product.element_type().to_owned(),
        };
        let issue = |reason: String| ImportIssue {
            global_id: product.global_id.clone(),
            name: name.clone(),
            reason,
        };
        let part = shapes.read(step_id, openings.contains_key(&step_id), |router, e, d| {
            router.process_element_with_submeshes_and_voids(e, d, &openings)
        });
        let part = match part {
            Ok(Some(part)) => part,
            Ok(None) => {
                model.report.without_shape += 1;
                continue;
            }
            Err(reason) => {
                model.report.failed.push(issue(reason));
                continue;
            }
        };
        if let Some(reason) = part.missing {
            model.report.incomplete.push(issue(reason));
        }

        let id = EntityId(model.entities.len() as u32 + 1);
        if product.starts_hidden() {
            model.hidden.push(id);
        }
        let group = tree.membership.get(&product.global_id).copied();
        let mut own = properties
            .products
            .remove(&product.global_id)
            .unwrap_or_default();
        if let Some(storey) = group.and_then(|g| storey(&tree, g)) {
            own.insert(props::STOREY.into(), PropertyValue::text(storey));
        }
        let mut entity = Entity::boxed(id.0, name, part.origin, part.mesh.size(), NO_COLOR);
        entity.geometry = Geometry::Mesh(part.mesh);
        entity.rotation = part.rotation;
        entity.lifespan = Lifespan::from(installed);
        entity.properties = own;
        entity.group = group.map(group_id);
        if let Some(Color { rgb, opacity }) = part.color {
            entity.color = rgb;
            if opacity < 1.0 {
                entity.appearance = Some(Appearance::glass(rgb, opacity.max(LEAST_OPACITY)));
            }
        }
        model.entities.push(entity);
    }
    Ok(model)
}

/// Whether a product of this class is something a builder installs, or a room.
fn is_part(schema: &str, class: &str) -> bool {
    class == "IFCSPACE"
        || !NOT_PARTS
            .iter()
            .any(|other| is_subtype_of_for_schema(schema, class, other))
}

fn group_id(index: usize) -> GroupId {
    GroupId(index as u32 + 1)
}

fn groups(tree: &SpatialStructure) -> Vec<Group> {
    tree.groups
        .iter()
        .enumerate()
        .map(|(i, group)| Group {
            id: group_id(i),
            name: group.name.clone(),
            parent: group.parent.map(group_id),
        })
        .collect()
}

/// The name of the storey a group is, or is in.
fn storey(tree: &SpatialStructure, mut group: usize) -> Option<&str> {
    while tree.groups[group].kind != SpatialKind::Storey {
        group = tree.groups[group].parent?;
    }
    Some(&tree.groups[group].name)
}

/// The shape of a part, and where it is.
struct Part {
    mesh: Mesh,
    origin: Vec3,
    rotation: DQuat,
    color: Option<Color>,
    /// What the shape should have and doesn't.
    missing: Option<String>,
}

struct Shapes<'a> {
    decoder: EntityDecoder<'a>,
    router: GeometryRouter,
    colors: Colors,
    /// The shapes so far, by a hash of their triangles.
    known: HashMap<u64, Vec<Mesh>>,
    /// Shapes several parts share (`IfcRepresentationMap`) that lost a piece. The library only
    /// counts the loss for the first part.
    broken: HashSet<u32>,
}

type Pieces = ifc_lite_geometry::Result<ifc_lite_geometry::SubMeshCollection>;

impl<'a> Shapes<'a> {
    fn new(bytes: &'a [u8]) -> Shapes<'a> {
        let index = Arc::new(build_entity_index(bytes));
        let mut decoder = EntityDecoder::with_arc_index(bytes, index);
        // Each shape comes near its own origin, so parts far from the file's keep their detail.
        let scale = decoder.length_unit_scale();
        let mut router = GeometryRouter::with_scale_and_local_frame(scale, true);
        router.enable_content_dedup_shared(GeometryRouter::new_dedup_cache());
        Shapes {
            colors: Colors::new(bytes, &mut decoder),
            decoder,
            router,
            known: HashMap::new(),
            broken: HashSet::new(),
        }
    }

    /// The shape of a product, `None` if the file gives none, or why it can't be read. `cut` reads
    /// it with its openings taken out.
    fn read(
        &mut self,
        step_id: u32,
        has_openings: bool,
        cut: impl Fn(&GeometryRouter, &DecodedEntity, &mut EntityDecoder<'a>) -> Pieces,
    ) -> Result<Option<Part>, String> {
        let because = |e: ifc_lite_geometry::Error| e.to_string();
        let (router, decoder) = (&self.router, &mut self.decoder);
        let entity = decoder.decode_by_id(step_id).map_err(|e| e.to_string())?;
        if entity.get_ref(6).is_none() {
            return Ok(None);
        }
        // An earlier part that failed may have left its problems here.
        router.take_csg_failures();
        router.take_unsupported_items();
        let mut missing = None;
        let mut pieces = Vec::new();
        if has_openings {
            pieces = cut(router, &entity, decoder).map_err(because)?.sub_meshes;
            if pieces.is_empty() {
                missing = Some("its openings couldn't be cut".to_owned());
            }
        }
        if pieces.is_empty() {
            pieces = router
                .process_element_with_submeshes(&entity, decoder)
                .map_err(because)?
                .sub_meshes;
        }
        // What went wrong while the rest of the shape came through.
        let lost = router.take_unsupported_items();
        let shared = shared_shapes(&entity, decoder);
        if lost.keys().any(|class| class.contains("Opening")) {
            missing = Some("an opening couldn't be read, so it isn't cut".to_owned());
        } else if !lost.is_empty() || shared.iter().any(|map| self.broken.contains(map)) {
            missing = Some("a piece of its shape couldn't be read".to_owned());
            self.broken.extend(shared);
        }
        let failures = router.take_csg_failures();
        if let Some(failure) = failures.values().flatten().next() {
            missing = Some(failure.to_string());
        }
        let placement = router
            .resolve_scaled_placement(&entity, decoder)
            .map_err(because)?;
        let (rotation, position) = own_axes(&placement).ok_or("its placement isn't valid")?;
        let color = self.colors.largest(step_id, &pieces);
        let Some((mesh, center)) = shape(&pieces, rotation, position) else {
            let reason = if missing.is_some() {
                "its shape couldn't be read"
            } else {
                "its shape has no surface"
            };
            return Err(reason.into());
        };
        Ok(Some(Part {
            mesh: self.share(mesh),
            origin: position + rotation * center,
            rotation,
            color,
            missing,
        }))
    }

    /// `mesh`, or the same shape from an earlier part.
    fn share(&mut self, mesh: Mesh) -> Mesh {
        let mut hasher = DefaultHasher::new();
        for p in mesh.positions() {
            p.map(f32::to_bits).hash(&mut hasher);
        }
        mesh.triangles().hash(&mut hasher);
        let alike = self.known.entry(hasher.finish()).or_default();
        if let Some(known) = alike.iter().find(|known| **known == mesh) {
            return known.clone();
        }
        alike.push(mesh.clone());
        mesh
    }
}

/// The `IfcRepresentationMap`s that a product's shape is made of.
fn shared_shapes(product: &DecodedEntity, decoder: &mut EntityDecoder<'_>) -> Vec<u32> {
    let mut listed = |ids: Vec<u32>, at: usize| -> Vec<u32> {
        ids.into_iter()
            .filter_map(|id| decoder.decode_by_id(id).ok()?.get_refs(at))
            .flatten()
            .collect()
    };
    let shape = product.get_ref(6).into_iter().collect();
    let representations = listed(shape, 2);
    let items = listed(representations, 3);
    items
        .into_iter()
        .filter_map(|id| decoder.decode_by_id(id).ok())
        .filter(|item| item.ifc_type.as_str() == "IFCMAPPEDITEM")
        .filter_map(|item| item.get_ref(0))
        .collect()
}

/// The rotation and position of a placement (columns of a 4 × 4 matrix, in meters).
fn own_axes(placement: &[f64; 16]) -> Option<(DQuat, Vec3)> {
    let placement = DMat4::from_cols_array(placement);
    let axes = DMat3::from_mat4(placement);
    let axes = DMat3::from_cols(
        axes.x_axis.try_normalize()?,
        axes.y_axis.try_normalize()?,
        axes.z_axis.try_normalize()?,
    );
    let position = placement.w_axis.truncate();
    let valid = position.is_finite() && (axes.determinant() - 1.0).abs() < 1e-6;
    valid.then(|| (DQuat::from_mat3(&axes).normalize(), position))
}

/// The pieces of a part as one mesh in the part's own axes, centered on its bounds, and that
/// center. `None` if nothing in it has an area.
fn shape(pieces: &[SubMesh], rotation: DQuat, position: Vec3) -> Option<(Mesh, Vec3)> {
    let into_own = rotation.inverse();
    let mut numbers: HashMap<[i64; 3], u32> = HashMap::new();
    let mut points: Vec<[i64; 3]> = Vec::new();
    let mut triangles = Vec::new();
    for piece in pieces {
        let start = Vec3::from_array(piece.mesh.origin) - position;
        let (corners, _) = piece.mesh.positions.as_chunks::<3>();
        let corners: Vec<[i64; 3]> = corners
            .iter()
            .map(|p| into_own * (start + Vec3::from_array(p.map(f64::from))))
            .map(|own| (own * PER_METER).round().to_array().map(|c| c as i64))
            .collect();
        for t in piece.mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = t.map(|i| corners.get(i as usize).copied());
            let triangle = [a?, b?, c?];
            let [a, b, c] = triangle;
            if a != b && b != c && c != a {
                // Only corners in use, as the others would count towards the bounds.
                triangles.push(triangle.map(|point| {
                    *numbers.entry(point).or_insert_with(|| {
                        points.push(point);
                        points.len() as u32 - 1
                    })
                }));
            }
        }
    }
    let min = points.iter().copied().reduce(|a, b| pair(a, b, i64::min))?;
    let max = points.iter().copied().reduce(|a, b| pair(a, b, i64::max))?;
    // Whole numbers until the end, so that the same shape gives the same bits wherever it is.
    let twice_center = pair(min, max, |a, b| a.saturating_add(b));
    let meters = |c: i64| c as f64 * 0.5 / PER_METER;
    let positions = points
        .iter()
        .map(|p| {
            pair(*p, twice_center, |p, c| {
                (p.saturating_mul(2)).saturating_sub(c)
            })
        })
        .map(|p| p.map(|c| meters(c) as f32))
        .collect();
    let mesh = Mesh::new(positions, triangles).ok()?;
    Some((mesh, Vec3::from_array(twice_center.map(meters))))
}

fn pair(a: [i64; 3], b: [i64; 3], f: impl Fn(i64, i64) -> i64) -> [i64; 3] {
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn parts_and_rooms_are_shown_and_the_rest_is_not() {
        for (schema, class, part) in [
            ("IFC4", "IFCWALL", true),
            ("IFC4", "IFCBUILDINGELEMENTPROXY", true),
            ("IFC4", "IFCSPACE", true),
            ("IFC2X3", "IFCFURNISHINGELEMENT", true),
            ("IFC4X3", "IFCEARTHWORKSFILL", true),
            ("IFC4", "IFCSITE", false),
            ("IFC2X3", "IFCBUILDINGSTOREY", false),
            ("IFC4", "IFCSPATIALZONE", false),
            ("IFC2X3", "IFCOPENINGELEMENT", false),
            ("IFC4", "IFCOPENINGELEMENT", false),
            ("IFC4", "IFCGRID", false),
            ("IFC4X3", "IFCGRID", false),
            ("IFC4", "IFCANNOTATION", false),
            ("IFC4", "IFCDISTRIBUTIONPORT", false),
        ] {
            assert_eq!(is_part(schema, class), part, "{schema} {class}");
        }
    }
}
