//! Products as Basil elements: each one's shape in its own axes, its place, color, group and
//! properties.

use crate::color::{Color, Colors};
use crate::faces::face_out;
use crate::file::File;
use crate::properties::properties_of;
use crate::{IfcError, SpatialKind, SpatialStructure, structure_of};
use basil_core::{
    Appearance, Entity, EntityId, Geometry, Group, GroupId, ImportIssue, ImportedModel, Lifespan,
    Mesh, PropertyValue, Timestamp, Vec3, props,
};
use glam::{DMat3, DMat4, DQuat};
use ifc_lite_core::{DecodedEntity, EntityDecoder, is_subtype_of_for_schema};
use ifc_lite_geometry::placement::{chain, resolve_chain_relative};
use ifc_lite_geometry::{BoolFailureReason, GeometryRouter, SubMesh, void_index_from_content};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

/// Vertices are rounded to this many per meter (0.01 mm). It takes out the rounding that comes
/// with a part's place in the building, so that repeats of a shape come out the same.
const PER_METER: f64 = 1e5;
/// The color of a part whose file gives it none.
const NO_COLOR: [f32; 3] = [0.8, 0.8, 0.8];
/// Something as clear as air would be invisible, and couldn't be found to click.
const LEAST_OPACITY: f32 = 0.1;
/// How every file ends.
const LAST_LINE: &[u8] = b"END-ISO-10303-21";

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

/// What a renovation does with an element, where its file says so.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    New,
    Existing,
    Demolish,
    Temporary,
}

impl Status {
    /// From the property the standard has for it (`Status` in `Pset_WallCommon` and the like), or
    /// else the one an `ArchiCAD` export has, or else Revit's phases.
    fn of(properties: &BTreeMap<String, PropertyValue>) -> Self {
        let named = |found: fn(&str, &str) -> bool| {
            properties.iter().find_map(|(key, value)| {
                let (set, name) = key.split_once('.')?;
                match value {
                    PropertyValue::Text { value } if found(set, name) => Self::parse(value),
                    _ => None,
                }
            })
        };
        named(|set, name| name == "Status" && set.starts_with("Pset_") && set.ends_with("Common"))
            .or_else(|| named(|_, name| name == "Renovation Status"))
            .unwrap_or_else(|| Self::of_phases(properties))
    }

    /// From the phases a Revit export has an element go in and come out in. A project names its
    /// own, so one counts as what is there already when its first word is Revit's: "Existing".
    fn of_phases(properties: &BTreeMap<String, PropertyValue>) -> Self {
        let phase = |key: &str| match properties.get(key) {
            Some(PropertyValue::Text { value }) => {
                Some(value.trim().to_lowercase()).filter(|v| !v.is_empty() && v != "none")
            }
            _ => None,
        };
        let created = phase("Phasing.Phase Created");
        let existing = created
            .as_ref()
            .map(|name| name.split_whitespace().next() == Some("existing"));
        match (existing, phase("Phasing.Phase Demolished").is_some()) {
            (Some(true), false) => Status::Existing,
            (Some(true) | None, true) => Status::Demolish,
            (Some(false), true) => Status::Temporary,
            (Some(false) | None, false) => Status::New,
        }
    }

    fn parse(value: &str) -> Option<Self> {
        let value = value.trim().to_lowercase();
        Some(match value.as_str() {
            "new" => Status::New,
            "existing" => Status::Existing,
            "temporary" => Status::Temporary,
            "demolish" | "demolished" | "to be demolished" => Status::Demolish,
            _ => return None,
        })
    }

    /// Its dates, when the work is on `day`.
    fn lifespan(self, day: Timestamp) -> Lifespan {
        match self {
            Status::New | Status::Temporary => Lifespan::from(day),
            Status::Existing => Lifespan::default(),
            Status::Demolish => Lifespan {
                start: None,
                end: Some(day),
            },
        }
    }
}

/// Reads a file's building parts as elements, all installed at `installed`, with no links between
/// them. What the file calls existing has no date, and what it calls demolished comes out then.
/// Its sites, buildings and storeys become groups. The same bytes always give the same
/// result.
///
/// # Errors
///
/// When the file can't be read as IFC, is cut off or has nothing to show, or two products share a
/// `GlobalId`. A part whose shape can't be read is in the report instead.
pub fn import(bytes: &[u8], installed: Timestamp) -> Result<ImportedModel, IfcError> {
    import_with_progress(bytes, installed, |_, _| {})
}

/// [`import`], calling `progress` after each product with how many are done and how many there are.
///
/// # Errors
///
/// As [`import`].
pub fn import_with_progress(
    bytes: &[u8],
    installed: Timestamp,
    mut progress: impl FnMut(usize, usize),
) -> Result<ImportedModel, IfcError> {
    let file = File::open(bytes)?;
    // Half a building could pass for a whole one.
    let tail = &bytes[bytes.len().saturating_sub(1024)..];
    if !tail.windows(LAST_LINE.len()).any(|line| line == LAST_LINE) {
        return Err(IfcError::CutOff);
    }
    let tree = structure_of(&file)?;
    let mut properties = properties_of(&file)?;

    let mut model = ImportedModel {
        groups: groups(&tree),
        ..ImportedModel::default()
    };
    model.report.products = file.products.len();
    model.report.skipped_properties = properties.skipped;
    let mut shapes = Shapes::new(&file);
    let openings = void_index_from_content(bytes, &mut shapes.decoder);
    for (done, (step_id, product)) in file.products.iter().enumerate() {
        progress(done + 1, file.products.len());
        if !is_part(&file.schema, &product.class) {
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
        let openings = openings.get(step_id).map_or(&[][..], Vec::as_slice);
        let part = match shapes.part(*step_id, openings) {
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
        let status = Status::of(&own);
        if status == Status::Temporary {
            own.insert(
                props::SYSTEM.into(),
                PropertyValue::text(props::systems::TEMPORARY),
            );
        }
        let mut entity = Entity::boxed(id.0, name, part.origin, part.mesh.size(), NO_COLOR);
        entity.geometry = Geometry::Mesh(part.mesh);
        entity.rotation = part.rotation;
        entity.lifespan = status.lifespan(installed);
        entity.properties = own.into();
        entity.group = group.map(group_id);
        if let Some(Color { rgb, opacity }) = part.color {
            entity.color = rgb;
            if opacity < 1.0 {
                entity.appearance = Some(Appearance::glass(rgb, opacity.max(LEAST_OPACITY)));
            }
        }
        model.entities.push(entity);
    }
    if model.entities.is_empty() {
        return Err(IfcError::NothingToShow);
    }
    drop_empty(&mut model);
    Ok(model)
}

/// Drops the groups with no element in them or below them. The rest keep their IDs.
fn drop_empty(model: &mut ImportedModel) {
    let mut used: HashSet<GroupId> = model.entities.iter().filter_map(|e| e.group).collect();
    // Children come after their parents, so going backwards meets each child first.
    for group in model.groups.iter().rev() {
        if used.contains(&group.id) {
            used.extend(group.parent);
        }
    }
    model.groups.retain(|group| used.contains(&group.id));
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
            elevation: group.elevation_m,
            predecessors: vec![],
            note: String::new(),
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

/// A part's shape, where it is and its color.
struct Part {
    mesh: Mesh,
    origin: Vec3,
    rotation: DQuat,
    color: Option<Color>,
    /// What the shape should have and doesn't.
    missing: Option<String>,
}

/// A shape in a part's own axes, centered on its bounds.
#[derive(Clone)]
struct Shape {
    mesh: Mesh,
    center: Vec3,
    /// The color of its largest surface, if that has its own.
    color: Option<Color>,
    missing: Option<String>,
}

/// Placements, in the file's units, by STEP ID.
type Places = Vec<(u32, [f64; 16])>;

struct Shapes<'a> {
    /// Reads placements in the building.
    places: EntityDecoder<'a>,
    /// Reads shapes. Its placements are those that the part being read asks for.
    decoder: EntityDecoder<'a>,
    router: GeometryRouter,
    colors: Colors,
    /// The meshes so far.
    known: HashSet<Mesh>,
    /// The shapes read so far, by [`Shapes::recipe`]. Reading them is most of an import, and a
    /// building repeats its parts.
    read: HashMap<u64, Shape>,
    /// What each record says, by STEP ID ([`Shapes::content`]).
    contents: HashMap<u32, Option<u64>>,
    /// Shapes several parts share (`IfcRepresentationMap`) that lost a piece. The library only
    /// counts the loss for the first part.
    broken: HashSet<u32>,
}

impl<'a> Shapes<'a> {
    fn new(file: &File<'a>) -> Shapes<'a> {
        let mut decoder = file.decoder();
        // Each shape comes near its own origin, so parts far from the file's keep their detail.
        let scale = decoder.length_unit_scale();
        let mut router = GeometryRouter::with_scale_and_local_frame(scale, true);
        router.enable_content_dedup_shared(GeometryRouter::new_dedup_cache());
        Shapes {
            colors: Colors::new(file, &mut decoder),
            places: file.decoder(),
            decoder,
            router,
            known: HashSet::new(),
            read: HashMap::new(),
            contents: HashMap::new(),
            broken: HashSet::new(),
        }
    }

    /// A product as a part with its `openings` cut out, `None` if the file gives it no shape, or
    /// why it can't be read.
    fn part(&mut self, step_id: u32, openings: &[u32]) -> Result<Option<Part>, String> {
        let entity = self
            .decoder
            .decode_by_id(step_id)
            .map_err(|e| e.to_string())?;
        if !has_surfaces(&entity, &mut self.decoder) {
            return Ok(None);
        }
        let placement = self
            .router
            .resolve_scaled_placement(&entity, &mut self.places)
            .map_err(|e| e.to_string())?;
        let (rotation, position) = own_axes(&placement).ok_or("its placement isn't valid")?;

        let own = in_own_axes(&entity, openings, &mut self.places);
        let recipe = own
            .as_ref()
            .and_then(|own| self.recipe(&entity, openings, own));
        let known = recipe.and_then(|recipe| self.read.get(&recipe).cloned());
        let shape = match known {
            Some(shape) => shape,
            None => self.shape(&entity, openings, own, rotation, position)?,
        };
        if let Some(recipe) = recipe {
            self.read.entry(recipe).or_insert_with(|| shape.clone());
        }
        Ok(Some(Part {
            mesh: shape.mesh,
            origin: position + rotation * shape.center,
            rotation,
            color: shape.color.or_else(|| self.colors.of_material(step_id)),
            missing: shape.missing,
        }))
    }

    /// The shape of a part that is at `position`, turned by `rotation`. `own` is where the part and
    /// its openings are in its own axes. Without it, they are read as they are in the building.
    fn shape(
        &mut self,
        entity: &DecodedEntity,
        openings: &[u32],
        own: Option<Places>,
        rotation: DQuat,
        position: Vec3,
    ) -> Result<Shape, String> {
        let because = |e: ifc_lite_geometry::Error| e.to_string();
        let (router, decoder) = (&self.router, &mut self.decoder);
        let axes = match &own {
            Some(_) => (DQuat::IDENTITY, Vec3::ZERO),
            None => (rotation, position),
        };
        decoder.take_placement_transform_cache();
        for (id, place) in own.unwrap_or_default() {
            decoder.cache_placement_transform(id, place);
        }
        // An earlier part that failed may have left its problems here.
        router.take_csg_failures();
        router.take_unsupported_items();
        let mut missing = None;
        let mut pieces = Vec::new();
        if !openings.is_empty() {
            let openings = [(entity.id, openings.to_vec())].into_iter().collect();
            pieces = router
                .process_element_with_submeshes_and_voids(entity, decoder, &openings)
                .map_err(because)?
                .sub_meshes;
            if pieces.is_empty() {
                missing = Some("its openings couldn't be cut".to_owned());
            }
        }
        if pieces.is_empty() {
            pieces = router
                .process_element_with_submeshes(entity, decoder)
                .map_err(because)?
                .sub_meshes;
        }
        // What went wrong while the rest of the shape came through.
        let lost = router.take_unsupported_items();
        let shared = shared_shapes(entity, decoder);
        if lost.keys().any(|class| class.contains("Opening")) {
            missing = Some("an opening couldn't be read, so it isn't cut".to_owned());
        } else if !lost.is_empty() || shared.iter().any(|map| self.broken.contains(map)) {
            missing = Some("a piece of its shape couldn't be read".to_owned());
            self.broken.extend(shared);
        }
        let failures = router.take_csg_failures();
        if failures.values().flatten().any(|f| is_lost(&f.reason)) {
            missing = Some("a cut in its shape couldn't be made".to_owned());
        }
        let Some((mesh, center)) = mesh_of(&pieces, axes.0, axes.1) else {
            let reason = if missing.is_some() {
                "its shape couldn't be read"
            } else {
                "its shape has no surface"
            };
            return Err(reason.into());
        };
        Ok(Shape {
            mesh: self.share(mesh),
            center,
            color: self.colors.largest(&pieces),
            missing,
        })
    }

    /// `mesh`, or the same shape from an earlier part.
    fn share(&mut self, mesh: Mesh) -> Mesh {
        if let Some(known) = self.known.get(&mesh) {
            return known.clone();
        }
        self.known.insert(mesh.clone());
        mesh
    }

    /// A number for all that a part's shape is made of: parts with the same number have the same
    /// shape. `None` if it can't be told.
    fn recipe(&mut self, part: &DecodedEntity, openings: &[u32], own: &Places) -> Option<u64> {
        let mut hasher = DefaultHasher::new();
        for id in [part.id].iter().chain(openings) {
            let product = self.decoder.decode_by_id(*id).ok()?;
            product.ifc_type.as_str().hash(&mut hasher);
            self.content(product.get_ref(6)?, 0)?.hash(&mut hasher);
        }
        for (_, place) in own {
            place.map(rounded).hash(&mut hasher);
        }
        Some(hasher.finish())
    }

    /// A number for what a record says, with all that it refers to and the colors of those:
    /// exporters write the same shape again and again, under other STEP IDs. `None` if part of it
    /// is missing, leads back to itself or is nested too deep.
    fn content(&mut self, id: u32, depth: usize) -> Option<u64> {
        if let Some(content) = self.contents.get(&id) {
            return *content;
        }
        // For a record that leads back here.
        self.contents.insert(id, None);
        if depth > 50 {
            return None;
        }
        let record = self.decoder.get_raw_bytes(id)?;
        let mut hasher = DefaultHasher::new();
        if let Some(Color { rgb, opacity }) = self.colors.of_item(id) {
            (rgb.map(f32::to_bits), opacity.to_bits()).hash(&mut hasher);
        }
        // After its own number. A text with "#1" in it does no harm: it only counts for more.
        let mut parts = record.split(|b| *b == b'#').skip(1);
        let own = parts.next()?;
        let equals = own.iter().position(|b| *b == b'=')?;
        hash_text(&own[equals..], &mut hasher);
        for part in parts {
            let digits = part.iter().take_while(|b| b.is_ascii_digit()).count();
            let (number, rest) = part.split_at(digits);
            if let Ok(id) = std::str::from_utf8(number).ok()?.parse() {
                self.content(id, depth + 1)?.hash(&mut hasher);
            }
            hash_text(rest, &mut hasher);
        }
        let content = Some(hasher.finish());
        self.contents.insert(id, content);
        content
    }
}

/// A number as it counts in a [`Shapes::recipe`]. Real files give a length as 8820. in one place
/// and as 8820.00000014 in another.
fn rounded(number: f64) -> i64 {
    (number * 1e6).round() as i64
}

/// Hashes a piece of a record, with its numbers [`rounded`].
fn hash_text(text: &[u8], hasher: &mut DefaultHasher) {
    let ends_word = |b: &u8| matches!(b, b',' | b'(' | b')');
    for word in text.split(ends_word) {
        let number = std::str::from_utf8(word).ok().and_then(|w| w.parse().ok());
        match number {
            Some(number) => rounded(number).hash(hasher),
            None => word.hash(hasher),
        }
    }
    for end in text.iter().filter(|b| ends_word(b)) {
        end.hash(hasher);
    }
}

/// The placements to read a part with, for its shape to come in its own axes: the part's own is
/// where everything starts, and each opening's is relative to that. `None` if the file doesn't say
/// where one of them is.
///
/// Walls stand at any angle, and openings are only quick to cut out of one that is straight along
/// its axes. It also makes a wall that repeats come out the same each time.
fn in_own_axes(
    part: &DecodedEntity,
    openings: &[u32],
    decoder: &mut EntityDecoder<'_>,
) -> Option<Places> {
    const START: [f64; 16] = DMat4::IDENTITY.to_cols_array();
    let own = decoder.decode_by_id(part.get_ref(5)?).ok()?;
    let mut places = Vec::new();
    if !openings.is_empty() {
        // The library cuts in the axes of the site, if that is where the placements lead.
        places.push((chain(&own, decoder).ok()?.last()?.id, START));
    }
    places.push((own.id, START));
    for opening in openings {
        let place = decoder.decode_by_id(*opening).ok()?.get_ref(5)?;
        let place = decoder.decode_by_id(place).ok()?;
        let relative = resolve_chain_relative(&place, &own, decoder).ok()?;
        places.push((place.id, relative.as_slice().try_into().ok()?));
    }
    Some(places)
}

/// Whether a product has a shape besides lines and points, such as the centre line of a wall.
fn has_surfaces(product: &DecodedEntity, decoder: &mut EntityDecoder<'_>) -> bool {
    const LINES: &[&str] = &[
        "Curve",
        "Curve2D",
        "Curve3D",
        "GeometricCurveSet",
        "Annotation2D",
        "Point",
        "PointCloud",
    ];
    let Some(shape) = product.get_ref(6) else {
        return false;
    };
    // What can't be read, or doesn't say what it is, is for the library to report.
    let Some(representations) = decoder.decode_by_id(shape).ok().and_then(|s| s.get_refs(2)) else {
        return true;
    };
    representations.into_iter().any(|id| {
        let representation = decoder.decode_by_id(id).ok();
        let kind = representation.as_ref().and_then(|r| r.get_string(2));
        kind.is_none_or(|kind| !LINES.contains(&kind))
    })
}

/// Whether a cut that the library reports is missing from the shape. It also reports cuts that
/// miss the part, and ones that it made and has doubts about.
fn is_lost(cut: &BoolFailureReason) -> bool {
    match cut {
        BoolFailureReason::NoBoundsOverlap => false,
        BoolFailureReason::KernelError(why) => !why.starts_with("open topology: accepted"),
        _ => true,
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

/// The pieces of a part that is at `position`, turned by `rotation`, as one mesh in the part's own
/// axes, centered on its bounds, and that center. `None` if nothing in it has an area.
fn mesh_of(pieces: &[SubMesh], rotation: DQuat, position: Vec3) -> Option<(Mesh, Vec3)> {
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
    face_out(&points, &mut triangles);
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
