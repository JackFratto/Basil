//! The scene: entities placed in world space (f64), each with a [`Lifespan`] for 4D, organized
//! in nested [`Group`]s and sequenced by install logic ([`Predecessor`]s).
//!
//! Geometry is a *descriptor* ([`Geometry`]); renderers decide how to tessellate it. New
//! geometry kinds (IFC solids, point clouds) become new variants.

use crate::coords::{Vec3, is_finite_vec};
use crate::geom::{Aabb, Ray};
use crate::mesh::{Mesh, MeshData, MeshHit};
use crate::shapes::{ShapeMismatch, SharedShape, put_shapes, take_shapes};
use crate::time::{Lifespan, Timestamp};
use glam::{DMat3, DQuat};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use ts_rs::TS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(transparent)]
pub struct EntityId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(transparent)]
pub struct GroupId(pub u32);

/// A named collection of entities and other groups ("Level 2", "Level 2 › Services"). Groups
/// nest through `parent` and form a forest: no group is its own ancestor (GRP-001).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct Group {
    pub id: GroupId,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub parent: Option<GroupId>,
    /// How high a storey is in its building, in meters, if the model it came from says. Sequencing
    /// orders storeys by it. It isn't where the group's elements are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub elevation: Option<f64>,
    /// Install logic: the groups this one installs after.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<GroupLink>>", optional)]
    pub predecessors: Vec<GroupLink>,
    /// What to say about it on its phase drawing, such as what stays open meanwhile.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    #[ts(as = "Option<String>", optional)]
    pub note: String,
}

/// What a drawing's title block says about the project. All of it is optional.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
pub struct ProjectInfo {
    pub name: String,
    pub address: String,
    pub client: String,
    /// The practice the drawings are from.
    pub architect: String,
    /// The practice's own number for the project.
    pub number: String,
    /// What the drawings are for (`"For planning"`).
    pub status: String,
    pub revision: String,
}

/// Install logic between groups: everything in the group carrying this, at any depth, installs
/// at least `lag` seconds after the last of everything in group `id` (SCH-001). What has no
/// install date is already there, and stays so.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct GroupLink {
    pub id: GroupId,
    /// Seconds, ≥ 0.
    #[serde(default)]
    #[ts(type = "number")]
    pub lag: i64,
}

/// Install logic: the entity carrying this installs after entity `id`, at least `lag` seconds
/// later. An entity can have many predecessors; the engine keeps dates consistent with them
/// (SCH-001).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct Predecessor {
    pub id: EntityId,
    /// Seconds, ≥ 0.
    #[serde(default)]
    #[ts(type = "number")]
    pub lag: i64,
}

/// A change to an entity's details. Absent fields are left as they are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct EntityPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub color: Option<[f32; 3]>,
    /// New install/removal dates. Predecessors still apply: a start earlier than they allow is
    /// pushed later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub lifespan: Option<Lifespan>,
    /// Properties to set; `null` removes one.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(as = "Option<BTreeMap<String, Option<PropertyValue>>>", optional)]
    pub properties: BTreeMap<String, Option<PropertyValue>>,
}

impl EntityPatch {
    pub fn is_empty(&self) -> bool {
        *self == EntityPatch::default()
    }

    pub fn is_valid(&self) -> bool {
        self.color.is_none_or(|c| c.iter().all(|x| x.is_finite()))
            && self.lifespan.is_none_or(|l| l.is_valid())
            && self
                .properties
                .values()
                .all(|v| v.as_ref().is_none_or(PropertyValue::is_valid))
    }

    /// Apply to `e`. Returns false if nothing changed.
    pub fn apply(&self, e: &mut Entity) -> bool {
        let before = e.clone();
        if let Some(name) = &self.name {
            e.name.clone_from(name);
        }
        if let Some(color) = self.color {
            e.color = color;
        }
        if let Some(lifespan) = self.lifespan {
            e.lifespan = lifespan;
        }
        for (key, value) in &self.properties {
            match value {
                Some(v) => {
                    e.properties.insert(key.clone(), v.clone());
                }
                None => {
                    e.properties.remove(key);
                }
            }
        }
        *e != before
    }
}

/// A typed property value. Entities carry open-ended property maps (like IFC property sets),
/// so cost, material, trade, supplier, etc. need no engine changes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PropertyValue {
    Text {
        value: String,
    },
    /// A quantity, optionally with a unit (`"m³"`, `"kg"`, ...).
    Number {
        value: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        unit: Option<String>,
    },
    /// An amount of money in an ISO 4217 currency (`"USD"`).
    Money {
        amount: f64,
        currency: String,
    },
}

impl PropertyValue {
    pub fn text(value: impl Into<String>) -> Self {
        PropertyValue::Text {
            value: value.into(),
        }
    }

    pub fn number(value: f64, unit: impl Into<String>) -> Self {
        PropertyValue::Number {
            value,
            unit: Some(unit.into()),
        }
    }

    pub fn money(amount: f64, currency: impl Into<String>) -> Self {
        PropertyValue::Money {
            amount,
            currency: currency.into(),
        }
    }

    pub fn is_valid(&self) -> bool {
        match self {
            PropertyValue::Text { .. } => true,
            PropertyValue::Number { value, .. } => value.is_finite(),
            PropertyValue::Money { amount, .. } => amount.is_finite(),
        }
    }
}

/// An entity's properties by key, used as the map it holds. Copies share one allocation until one of
/// them changes, as those of a mesh do: an imported element has dozens of properties, and each edit
/// copies every entity a few times, for undo among others.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(from = "BTreeMap<String, PropertyValue>")]
pub struct Properties(Arc<BTreeMap<String, PropertyValue>>);

impl From<BTreeMap<String, PropertyValue>> for Properties {
    fn from(properties: BTreeMap<String, PropertyValue>) -> Self {
        Properties(Arc::new(properties))
    }
}

impl Deref for Properties {
    type Target = BTreeMap<String, PropertyValue>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for Properties {
    fn deref_mut(&mut self) -> &mut Self::Target {
        Arc::make_mut(&mut self.0)
    }
}

impl PartialEq for Properties {
    fn eq(&self, other: &Self) -> bool {
        // Shared, they are equal without a look at each value: a valid one is never NaN.
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

impl Serialize for Properties {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

/// How an entity looks when rendered with lighting: a physically based surface description.
/// Optional; renderers fall back to the entity's display color.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct Appearance {
    /// sRGB base color, 0..1.
    pub color: [f32; 3],
    /// 0 = mirror-smooth, 1 = fully rough.
    pub roughness: f32,
    /// 0 = dielectric (concrete, paint, plastic), 1 = bare metal.
    pub metallic: f32,
    /// 1 = opaque; less is see-through, like glass (drawn translucent in every view mode, and
    /// casting no shadow).
    #[serde(default = "opaque", skip_serializing_if = "is_opaque")]
    #[ts(as = "Option<f32>", optional)]
    pub opacity: f32,
}

fn opaque() -> f32 {
    1.0
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
fn is_opaque(v: &f32) -> bool {
    *v >= 1.0
}

impl Appearance {
    pub const fn new(color: [f32; 3], roughness: f32, metallic: f32) -> Self {
        Appearance {
            color,
            roughness,
            metallic,
            opacity: 1.0,
        }
    }

    /// A see-through material (glazing): `opacity` in 0..1.
    pub const fn glass(color: [f32; 3], opacity: f32) -> Self {
        Appearance {
            color,
            roughness: 0.05,
            metallic: 0.0,
            opacity,
        }
    }

    pub fn is_translucent(&self) -> bool {
        self.opacity < 1.0
    }

    pub fn is_valid(&self) -> bool {
        self.color.iter().all(|c| c.is_finite())
            && (0.0..=1.0).contains(&self.roughness)
            && (0.0..=1.0).contains(&self.metallic)
            && (0.0..=1.0).contains(&self.opacity)
    }
}

/// Property keys with conventional meaning. Hosts may use any other keys.
pub mod props {
    /// [`PropertyValue::Text`]: material or specification.
    pub const MATERIAL: &str = "material";
    /// [`PropertyValue::Money`]: installed cost.
    pub const COST: &str = "cost";
    /// [`PropertyValue::Number`]: quantity with unit (volume, mass, ...).
    pub const QUANTITY: &str = "quantity";
    /// [`PropertyValue::Text`]: building system the entity belongs to; see [`systems`].
    pub const SYSTEM: &str = "system";
    /// [`PropertyValue::Text`]: what kind of element it is; see [`types`].
    pub const TYPE: &str = "type";
    /// [`PropertyValue::Text`]: the element's IFC `GlobalId`, which finds it again in a later
    /// export of the same model.
    pub const GLOBAL_ID: &str = "GlobalId";
    /// [`PropertyValue::Text`]: the name of the storey the element is on, for a phase plan.
    pub const STOREY: &str = "storey";
    /// [`PropertyValue::Text`]: what to say about the element on phase drawings, as a keynote.
    pub const NOTE: &str = "note";

    /// Conventional values for [`TYPE`] (matched case-insensitively).
    pub mod types {
        pub const FOOTING: &str = "Footing";
        pub const COLUMN: &str = "Column";
        pub const BEAM: &str = "Beam";
        pub const BRACE: &str = "Brace";
        pub const SLAB: &str = "Slab";
        pub const WALL: &str = "Wall";
        pub const STAIR: &str = "Stair";
        pub const DOOR: &str = "Door";
        pub const WINDOW: &str = "Window";
        pub const PARTITION: &str = "Partition";
        pub const CLADDING: &str = "Cladding";
        pub const CURTAIN_WALL: &str = "Curtain wall";
        pub const ROOF: &str = "Roof";
        pub const RAILING: &str = "Railing";
        pub const COVERING: &str = "Covering";
        pub const FURNITURE: &str = "Furniture";
        pub const SPACE: &str = "Space";
        pub const DUCT: &str = "Duct";
        pub const PIPE: &str = "Pipe";
        pub const CABLE_TRAY: &str = "Cable tray";
        pub const BUSBAR: &str = "Busbar";
        pub const PANEL: &str = "Electrical panel";
        pub const EQUIPMENT: &str = "Equipment";
        pub const CRANE: &str = "Crane";
        pub const SCAFFOLD: &str = "Scaffold";
        pub const SHORING: &str = "Shoring";
        pub const HOARDING: &str = "Hoarding";
    }

    /// Conventional values for [`SYSTEM`].
    pub mod systems {
        pub const STRUCTURAL: &str = "Structural";
        pub const COLD_WATER: &str = "Domestic cold water";
        pub const HOT_WATER: &str = "Domestic hot water";
        pub const WASTE: &str = "Sanitary waste";
        pub const HVAC: &str = "HVAC";
        pub const ELECTRICAL: &str = "Electrical";
        pub const ARCHITECTURAL: &str = "Architectural";
        pub const TEMPORARY: &str = "Temporary works";
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Geometry {
    /// Axis-aligned box centered on the entity origin.
    Box {
        #[ts(type = "[number, number, number]")]
        size: Vec3,
    },
    /// Triangles around the entity origin. It moves and turns, but doesn't resize.
    Mesh(#[ts(as = "MeshData")] Mesh),
}

/// Reads what the derived `Serialize` writes. A derived `Deserialize` would copy every vertex into
/// a buffer while it looks for the `type`, which makes a large model slow to open.
impl<'de> Deserialize<'de> for Geometry {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        enum Kind {
            Box,
            Mesh,
        }
        #[derive(Deserialize)]
        struct Fields {
            r#type: Kind,
            size: Option<Vec3>,
            positions: Option<Vec<[f32; 3]>>,
            triangles: Option<Vec<[u32; 3]>>,
        }
        let fields = Fields::deserialize(deserializer)?;
        match fields.r#type {
            Kind::Box => Ok(Geometry::Box {
                size: fields.size.ok_or_else(|| D::Error::missing_field("size"))?,
            }),
            Kind::Mesh => Mesh::new(
                fields
                    .positions
                    .ok_or_else(|| D::Error::missing_field("positions"))?,
                fields
                    .triangles
                    .ok_or_else(|| D::Error::missing_field("triangles"))?,
            )
            .map(Geometry::Mesh)
            .map_err(D::Error::custom),
        }
    }
}

impl Geometry {
    /// Dimensions of the bounds, which are centered on the entity origin.
    pub fn size(&self) -> Vec3 {
        match self {
            Geometry::Box { size } => *size,
            Geometry::Mesh(mesh) => mesh.size(),
        }
    }

    /// Bounds relative to the entity origin.
    pub fn local_bounds(&self) -> Aabb {
        Aabb::from_center_size(Vec3::ZERO, self.size())
    }

    pub fn is_valid(&self) -> bool {
        match self {
            Geometry::Box { size } => is_finite_vec(*size) && size.cmpge(Vec3::ZERO).all(),
            // Checked when it was made.
            Geometry::Mesh(_) => true,
        }
    }
}

/// Intended contact, in metres relative to the component's origin and axes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct Attachment {
    pub entity: EntityId,
    #[ts(type = "[number, number, number]")]
    pub at: Vec3,
}

/// The physical end stays with the run even if the component moves or is deleted.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct RouteEnd {
    #[ts(type = "[number, number, number]")]
    pub point: Vec3,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub attach: Option<Attachment>,
}

/// An ordered path in the run's local axes, in metres. Its ID and system belong to the run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct Route {
    pub start: RouteEnd,
    #[ts(type = "[number, number, number][]")]
    pub bends: Vec<Vec3>,
    pub end: RouteEnd,
}

impl Route {
    pub(crate) fn is_valid(&self, run: EntityId) -> bool {
        self.bends.iter().all(|p| p.is_finite())
            && [self.start, self.end].iter().all(|end| {
                end.point.is_finite()
                    && end
                        .attach
                        .is_none_or(|a| a.entity != run && a.at.is_finite())
            })
    }

    /// A deleted component can remain attached on the same side, but a new target must exist.
    pub(crate) fn references_valid(
        &self,
        previous: Option<&Self>,
        exists: impl Fn(EntityId) -> bool,
    ) -> bool {
        let valid = |end: RouteEnd, old: Option<RouteEnd>| {
            end.attach.is_none_or(|a| {
                exists(a.entity)
                    || old
                        .and_then(|e| e.attach)
                        .is_some_and(|b| b.entity == a.entity)
            })
        };
        valid(self.start, previous.map(|r| r.start)) && valid(self.end, previous.map(|r| r.end))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct Entity {
    pub id: EntityId,
    #[serde(default)]
    pub name: String,
    /// World-space placement (f64; may be survey-scale).
    #[ts(type = "[number, number, number]")]
    pub origin: Vec3,
    pub geometry: Geometry,
    /// sRGB color, 0..1.
    pub color: [f32; 3],
    #[serde(default)]
    pub lifespan: Lifespan,
    /// Open-ended typed properties; see [`props`] for conventional keys.
    #[serde(default)]
    #[ts(as = "BTreeMap<String, PropertyValue>")]
    pub properties: Properties,
    /// Render material. Optional: without one, lit rendering uses `color`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub appearance: Option<Appearance>,
    /// Orientation about `origin` as a unit quaternion `[x, y, z, w]` (identity when omitted).
    #[serde(default = "identity", skip_serializing_if = "is_identity")]
    #[ts(as = "Option<[f64; 4]>", optional)]
    pub rotation: DQuat,
    /// The group this entity belongs to. A group that doesn't exist reads as ungrouped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub group: Option<GroupId>,
    /// Install logic: the entities this one installs after.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<Predecessor>>", optional)]
    pub predecessors: Vec<Predecessor>,
    // Box the optional path so ordinary entities pay only for a pointer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub route: Option<Box<Route>>,
}

fn identity() -> DQuat {
    DQuat::IDENTITY
}

fn is_identity(q: &DQuat) -> bool {
    *q == DQuat::IDENTITY
}

/// Where an entity is and how big it is: the part of an entity that edit tools change.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct Pose {
    #[ts(type = "[number, number, number]")]
    pub origin: Vec3,
    /// Unit quaternion `[x, y, z, w]`.
    #[ts(type = "[number, number, number, number]")]
    pub rotation: DQuat,
    /// Dimensions along the entity's local axes (meters): a box's size, or a mesh's bounds,
    /// which edits can't change.
    #[ts(type = "[number, number, number]")]
    pub size: Vec3,
}

impl Pose {
    pub fn world_corners(self) -> [Vec3; 8] {
        Geometry::Box { size: self.size }
            .local_bounds()
            .corners()
            .map(|c| self.origin + self.rotation * c)
    }

    fn world_bounds(self) -> Aabb {
        let half = self.size * 0.5;
        let r = DMat3::from_quat(self.rotation);
        let ext = Vec3::new(
            r.row(0).abs().dot(half),
            r.row(1).abs().dot(half),
            r.row(2).abs().dot(half),
        );
        Aabb::new(self.origin - ext, self.origin + ext)
    }

    fn intersect_ray(self, ray: &Ray) -> Option<f64> {
        let inv = self.rotation.inverse();
        let local = Ray {
            origin: inv * (ray.origin - self.origin),
            dir: inv * ray.dir,
        };
        Geometry::Box { size: self.size }
            .local_bounds()
            .intersect_ray(&local)
    }

    pub fn is_valid(&self) -> bool {
        is_finite_vec(self.origin)
            && is_finite_vec(self.size)
            && self.size.cmpge(Vec3::ZERO).all()
            && self.rotation.is_finite()
            && (self.rotation.length() - 1.0).abs() < 1e-6
    }
}

impl Entity {
    /// A box entity with defaults: always exists, no properties, no material, no rotation.
    pub fn boxed(
        id: u32,
        name: impl Into<String>,
        origin: Vec3,
        size: Vec3,
        color: [f32; 3],
    ) -> Entity {
        Entity {
            id: EntityId(id),
            name: name.into(),
            origin,
            geometry: Geometry::Box { size },
            color,
            lifespan: Lifespan::ALWAYS,
            properties: Properties::default(),
            appearance: None,
            rotation: DQuat::IDENTITY,
            group: None,
            predecessors: Vec::new(),
            route: None,
        }
    }

    /// Dimensions along the local axes, of the box or of the mesh's bounds.
    pub fn size(&self) -> Vec3 {
        self.geometry.size()
    }

    /// Whether edits can change its size. A mesh keeps the shape it was made with.
    pub fn is_resizable(&self) -> bool {
        matches!(self.geometry, Geometry::Box { .. })
    }

    pub fn pose(&self) -> Pose {
        Pose {
            origin: self.origin,
            rotation: self.rotation,
            size: self.size(),
        }
    }

    /// Place the entity, and size it if it is resizable.
    pub fn set_pose(&mut self, pose: Pose) {
        self.origin = pose.origin;
        self.rotation = pose.rotation;
        if let Geometry::Box { size } = &mut self.geometry {
            *size = pose.size;
        }
    }

    /// Corners of the oriented box, or of a mesh's oriented bounds, in world space.
    pub fn world_corners(&self) -> [Vec3; 8] {
        self.pose().world_corners()
    }

    /// Physical boxes for rendering, selection and bounds. All segments share one run ID.
    /// The catalog and café use different length axes. Keep the tray flat through turns
    /// by applying pitch before yaw in the run's frame.
    pub fn solids(&self) -> impl Iterator<Item = Pose> + '_ {
        let plain = self.route.is_none().then(|| self.pose());
        let segments = self.route.iter().flat_map(move |route| {
            let mut dimensions = self.size().to_array();
            dimensions.sort_by(f64::total_cmp);
            let [height, width, _] = dimensions;
            let from = std::iter::once(&route.start.point).chain(&route.bends);
            let to = route.bends.iter().chain(std::iter::once(&route.end.point));
            from.zip(to).filter_map(move |(&a, &b)| {
                let d = b - a;
                let length = d.length();
                if length <= 1e-10 || !length.is_finite() {
                    return None;
                }
                let yaw = d.y.atan2(d.x);
                let pitch = d.z.atan2(d.x.hypot(d.y));
                Some(Pose {
                    origin: self.origin + self.rotation * (a + d * 0.5),
                    rotation: self.rotation
                        * DQuat::from_rotation_z(yaw)
                        * DQuat::from_rotation_y(-pitch),
                    size: Vec3::new(length, width, height),
                })
            })
        });
        plain.into_iter().chain(segments)
    }
    pub fn property(&self, key: &str) -> Option<&PropertyValue> {
        self.properties.get(key)
    }

    /// Bounds of all visible segments. A collapsed path has just a point.
    pub fn world_bounds(&self) -> Aabb {
        self.solids()
            .map(Pose::world_bounds)
            .reduce(|a, b| a.union(&b))
            .unwrap_or_else(|| {
                let p = self.origin
                    + self.rotation
                        * self
                            .route
                            .as_ref()
                            .expect("only a path can be empty")
                            .start
                            .point;
                Aabb::new(p, p)
            })
    }

    /// Where `ray` meets the entity's triangles, if it is a mesh.
    fn mesh_hit(&self, ray: &Ray) -> Option<MeshHit> {
        let Geometry::Mesh(mesh) = &self.geometry else {
            return None;
        };
        // Most rays miss most elements: the bounds rule them out cheaply. The margin keeps
        // rounding from ruling out a triangle that lies in a face of the bounds.
        let pose = self.pose();
        let near = Pose {
            size: pose.size + Vec3::splat(2e-6),
            ..pose
        };
        near.intersect_ray(ray)?;
        let inv = self.rotation.inverse();
        let hit = mesh.intersect_ray(&Ray {
            origin: inv * (ray.origin - self.origin),
            dir: inv * ray.dir,
        })?;
        Some(MeshHit {
            normal: self.rotation * hit.normal,
            ..hit
        })
    }

    /// The unit normal of the mesh's surface where `ray` hits it, on the side the ray came from.
    /// `None` for a miss, or a box.
    pub fn mesh_normal(&self, ray: &Ray) -> Option<Vec3> {
        self.mesh_hit(ray).map(|hit| hit.normal)
    }

    /// Distance along `ray` to the oriented box or the mesh's nearest triangle, if hit.
    pub fn intersect_ray(&self, ray: &Ray) -> Option<f64> {
        if matches!(self.geometry, Geometry::Mesh(_)) {
            return self.mesh_hit(ray).map(|hit| hit.distance);
        }
        self.solids()
            .filter_map(|p| p.intersect_ray(ray))
            .min_by(f64::total_cmp)
    }

    pub fn is_valid(&self) -> bool {
        is_finite_vec(self.origin)
            && self.geometry.is_valid()
            && self.color.iter().all(|c| c.is_finite())
            && self.properties.values().all(PropertyValue::is_valid)
            && self.appearance.is_none_or(|a| a.is_valid())
            && self.rotation.is_finite()
            && (self.rotation.length() - 1.0).abs() < 1e-6
            && self.lifespan.is_valid()
            && self.predecessors_valid()
            // A route draws its segments from a box's section.
            && self
                .route
                .as_ref()
                .is_none_or(|r| self.is_resizable() && r.is_valid(self.id))
    }

    /// Lags are non-negative, and no entity is listed twice or as its own predecessor.
    fn predecessors_valid(&self) -> bool {
        let mut seen = BTreeSet::new();
        self.predecessors
            .iter()
            .all(|p| p.lag >= 0 && p.id != self.id && seen.insert(p.id))
    }

    /// The link to `from`, if this entity installs after it.
    pub fn predecessor(&self, from: EntityId) -> Option<&Predecessor> {
        self.predecessors.iter().find(|p| p.id == from)
    }

    /// Text value of a property, if present and textual.
    pub fn text(&self, key: &str) -> Option<&str> {
        match self.properties.get(key)? {
            PropertyValue::Text { value } => Some(value),
            _ => None,
        }
    }
}

/// A building system (structure, HVAC, cold water, ...). Entities name theirs in the
/// [`props::SYSTEM`] property; the system gives it a color in system views.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct System {
    pub name: String,
    /// sRGB, 0..1.
    pub color: [f32; 3],
}

impl System {
    pub fn new(name: impl Into<String>, color: [f32; 3]) -> Self {
        System {
            name: name.into(),
            color,
        }
    }

    /// A name with no leading or trailing space, and a color within 0..1.
    pub fn is_valid(&self) -> bool {
        !self.name.trim().is_empty()
            && self.name.trim() == self.name
            && self.color.iter().all(|c| (0.0..=1.0).contains(c))
    }

    /// The conventional systems, colored like common MEP drawings (cold water blue, hot water
    /// red, waste brown, ...). Every new scene starts with these.
    pub fn conventional() -> Vec<System> {
        use props::systems::{
            ARCHITECTURAL, COLD_WATER, ELECTRICAL, HOT_WATER, HVAC, STRUCTURAL, TEMPORARY, WASTE,
        };
        [
            (STRUCTURAL, [0.62, 0.66, 0.72]),
            (COLD_WATER, [0.20, 0.55, 1.00]),
            (HOT_WATER, [0.95, 0.27, 0.22]),
            (WASTE, [0.62, 0.45, 0.22]),
            (HVAC, [0.15, 0.80, 0.70]),
            (ELECTRICAL, [0.98, 0.82, 0.18]),
            (ARCHITECTURAL, [0.62, 0.48, 0.95]),
            (TEMPORARY, [0.98, 0.56, 0.12]),
        ]
        .into_iter()
        .map(|(name, color)| System::new(name, color))
        .collect()
    }
}

/// Whether `systems` are each valid and named uniquely, ignoring case (SYS-001).
pub fn systems_are_valid(systems: &[System]) -> bool {
    let mut seen = HashSet::new();
    systems
        .iter()
        .all(|s| s.is_valid() && seen.insert(s.name.to_lowercase()))
}

/// Stable identity of one of a run's two contacts, independent of bend count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RouteSide {
    Start,
    End,
}

/// A missing intended component has no measurable gap.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BrokenConnection {
    pub run: EntityId,
    pub side: RouteSide,
    pub component: EntityId,
    /// World distance in metres, or None if the component is missing.
    pub gap: Option<f64>,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

fn read_tolerance<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    let metres = f64::deserialize(d)?;
    if metres.is_finite() && metres >= 0.0 {
        Ok(metres)
    } else {
        Err(serde::de::Error::custom(
            "expected a finite, non-negative connection tolerance",
        ))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    entities: Vec<Entity>,
    #[serde(
        default,
        skip_serializing_if = "is_default",
        deserialize_with = "read_tolerance"
    )]
    connection_tolerance: f64,
    #[serde(default)]
    groups: Vec<Group>,
    #[serde(default = "System::conventional")]
    systems: Vec<System>,
    /// The site's ground, if it has one (see [`crate::terrain`]).
    #[serde(default)]
    terrain: Option<crate::terrain::Terrain>,
    #[serde(default, skip_serializing_if = "is_default")]
    info: ProjectInfo,
}

impl Default for Scene {
    fn default() -> Self {
        Scene {
            entities: Vec::new(),
            connection_tolerance: 0.0,
            groups: Vec::new(),
            systems: System::conventional(),
            terrain: None,
            info: ProjectInfo::default(),
        }
    }
}

/// Whether `groups` form a forest: unique ids, parents that exist, and no group nested in
/// itself (GRP-001).
pub fn groups_form_forest(groups: &[Group]) -> bool {
    let parents: HashMap<GroupId, Option<GroupId>> =
        groups.iter().map(|g| (g.id, g.parent)).collect();
    if parents.len() != groups.len() {
        return false;
    }
    groups.iter().all(|g| {
        let mut at = g.parent;
        let mut steps = 0;
        while let Some(p) = at {
            if p == g.id || steps > groups.len() {
                return false;
            }
            match parents.get(&p) {
                Some(next) => at = *next,
                None => return false,
            }
            steps += 1;
        }
        true
    })
}

/// Whether every link between `groups` names another of them, once, with no negative lag. Loops are
/// for [`crate::schedule::topological_order`] to find.
pub fn group_links_are_valid(groups: &[Group]) -> bool {
    let ids: HashSet<GroupId> = groups.iter().map(|g| g.id).collect();
    groups.iter().all(|g| {
        let mut seen = HashSet::new();
        g.predecessors
            .iter()
            .all(|p| p.lag >= 0 && p.id != g.id && ids.contains(&p.id) && seen.insert(p.id))
    })
}

impl Scene {
    pub fn new() -> Self {
        Scene::default()
    }

    pub fn entities(&self) -> &[Entity] {
        &self.entities
    }

    pub fn len(&self) -> usize {
        self.entities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    pub fn get(&self, id: EntityId) -> Option<&Entity> {
        self.entities.get(self.place(id)?)
    }

    /// Where an entity is in the list. New ones get higher IDs and go last, so nearly every one is
    /// where its ID says. Undoing a deletion puts one out of order, and that takes a look at all.
    fn place(&self, id: EntityId) -> Option<usize> {
        let ordered = self.entities.partition_point(|e| e.id < id);
        match self.entities.get(ordered) {
            Some(e) if e.id == id => Some(ordered),
            _ => self.entities.iter().position(|e| e.id == id),
        }
    }

    /// Allocate above both live entities and missing components still named by routes.
    pub fn next_entity_id(&self) -> Option<EntityId> {
        let mut last = 0;
        for entity in &self.entities {
            last = last.max(entity.id.0);
            if let Some(route) = &entity.route {
                for a in [route.start.attach, route.end.attach].into_iter().flatten() {
                    last = last.max(a.entity.0);
                }
            }
        }
        last.checked_add(1).map(EntityId)
    }

    /// Components absent when these particular runs were recorded, sorted and unique.
    pub fn missing_route_targets(&self, entities: &[Entity]) -> Vec<EntityId> {
        Self::missing_targets(entities, |id| self.get(id).is_some())
    }

    pub(crate) fn missing_targets(
        entities: &[Entity],
        exists: impl Fn(EntityId) -> bool,
    ) -> Vec<EntityId> {
        entities
            .iter()
            .filter_map(|e| e.route.as_ref())
            .flat_map(|r| [r.start.attach, r.end.attach])
            .flatten()
            .map(|a| a.entity)
            .filter(|id| !exists(*id))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    /// Every entity, to edit in one pass (ids must not change).
    pub(crate) fn entities_mut(&mut self) -> &mut [Entity] {
        &mut self.entities
    }

    pub fn get_mut(&mut self, id: EntityId) -> Option<&mut Entity> {
        let place = self.place(id)?;
        self.entities.get_mut(place)
    }

    /// Insert or replace an entity, matched by id.
    pub fn upsert(&mut self, entity: Entity) {
        match self.get_mut(entity.id) {
            Some(slot) => *slot = entity,
            None => self.entities.push(entity),
        }
    }

    /// Replace every entity (the engine validates and reschedules first).
    pub fn set_entities(&mut self, entities: Vec<Entity>) {
        self.entities = entities;
    }

    /// Takes the meshes out, to write each once, and leaves a box of the same size in place of each.
    pub fn take_shapes(&mut self) -> Vec<SharedShape> {
        take_shapes(&mut self.entities)
    }

    /// Undoes [`Scene::take_shapes`].
    ///
    /// # Errors
    ///
    /// When the shapes don't fit the entities.
    pub fn put_shapes(&mut self, shapes: &[SharedShape]) -> Result<(), ShapeMismatch> {
        put_shapes(&mut self.entities, shapes)
    }

    /// Remove every entity and group, and the terrain.
    pub fn clear(&mut self) {
        self.entities.clear();
        self.groups.clear();
        self.terrain = None;
    }

    /// Maximum connected gap in metres. Exact contact by default.
    pub fn connection_tolerance(&self) -> f64 {
        self.connection_tolerance
    }

    pub(crate) fn set_connection_tolerance(&mut self, metres: f64) {
        self.connection_tolerance = metres;
    }

    /// Check intended physical contacts across the whole design, independent of playback.
    /// Reports are ordered by run ID, start before end (CON-001).
    pub fn broken_connections(&self) -> Vec<BrokenConnection> {
        let mut broken = Vec::new();
        let mut index = None;
        for run in &self.entities {
            let Some(route) = &run.route else { continue };
            let parts = index.get_or_insert_with(|| {
                self.entities
                    .iter()
                    .map(|e| (e.id, e))
                    .collect::<HashMap<_, _>>()
            });
            for (side, end) in [(RouteSide::Start, route.start), (RouteSide::End, route.end)] {
                let Some(Attachment { entity, at }) = end.attach else {
                    continue;
                };
                let gap = if let Some(part) = parts.get(&entity) {
                    // Subtract origins first so local offsets retain their precision.
                    let delta = (run.origin - part.origin)
                        + (run.rotation * end.point - part.rotation * at);
                    let distance = delta.length();
                    // Allow a few units of floating-point roundoff at the placement scale.
                    // At 10^7 m this is under 10 nm, even with a zero project tolerance.
                    let scale = run
                        .origin
                        .abs()
                        .max(part.origin.abs())
                        .max(end.point.abs())
                        .max(at.abs())
                        .max_element()
                        .max(1.0);
                    if distance <= self.connection_tolerance + 4.0 * f64::EPSILON * scale {
                        continue;
                    }
                    Some(distance)
                } else {
                    None
                };
                broken.push(BrokenConnection {
                    run: run.id,
                    side,
                    component: entity,
                    gap,
                });
            }
        }
        broken.sort_by_key(|b| b.run);
        broken
    }

    // ------------------------------------------------------------------ systems

    pub fn systems(&self) -> &[System] {
        &self.systems
    }

    /// The system named `name` (ignoring case).
    pub fn system(&self, name: &str) -> Option<&System> {
        let name = name.trim().to_lowercase();
        self.systems.iter().find(|s| s.name.to_lowercase() == name)
    }

    /// Replace every system (the engine checks [`systems_are_valid`] first).
    pub fn set_systems(&mut self, systems: Vec<System>) {
        self.systems = systems;
    }

    /// What the project's drawings say about it.
    pub fn info(&self) -> &ProjectInfo {
        &self.info
    }

    pub(crate) fn set_info(&mut self, info: ProjectInfo) {
        self.info = info;
    }

    // ------------------------------------------------------------------ groups

    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    pub fn group(&self, id: GroupId) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    /// Replace every group (the engine checks [`groups_form_forest`] first).
    pub fn set_groups(&mut self, groups: Vec<Group>) {
        self.groups = groups;
    }

    /// The groups containing `id`, outermost first, ending with `id` itself. Empty for an
    /// unknown group.
    pub fn group_path(&self, id: GroupId) -> Vec<&Group> {
        let mut path = Vec::new();
        let mut at = self.group(id);
        while let Some(g) = at {
            if path.len() > self.groups.len() {
                break;
            }
            path.push(g);
            at = g.parent.and_then(|p| self.group(p));
        }
        path.reverse();
        path
    }

    /// `"Level 2 › Services"`, or `None` for an unknown group.
    pub fn group_label(&self, id: GroupId) -> Option<String> {
        let path = self.group_path(id);
        (!path.is_empty()).then(|| {
            path.iter()
                .map(|g| g.name.as_str())
                .collect::<Vec<_>>()
                .join(" › ")
        })
    }

    /// The entity's group, if it exists.
    pub fn group_of(&self, e: &Entity) -> Option<&Group> {
        e.group.and_then(|g| self.group(g))
    }

    /// Whether `group` is `ancestor` or nested (at any depth) inside it.
    pub fn is_within(&self, group: GroupId, ancestor: GroupId) -> bool {
        self.group_path(group).iter().any(|g| g.id == ancestor)
    }

    /// Entities whose group is `group` or nested inside it.
    pub fn members(&self, group: GroupId) -> impl Iterator<Item = &Entity> {
        self.entities
            .iter()
            .filter(move |e| e.group.is_some_and(|g| self.is_within(g, group)))
    }

    /// The groups that are the project's phases: the outermost ones with a link to or from
    /// another or, with no such links, those at the first level that has two or more (an imported
    /// building is one group in its site's). With each group in one, itself included.
    pub fn phases(&self) -> HashMap<GroupId, GroupId> {
        let mut linked: HashSet<GroupId> = HashSet::new();
        for g in &self.groups {
            for p in &g.predecessors {
                linked.extend([g.id, p.id]);
            }
        }
        if linked.is_empty() {
            let mut parent = None;
            // Groups form a forest, so each step goes down a level.
            loop {
                let level: Vec<GroupId> = self
                    .groups
                    .iter()
                    .filter(|g| g.parent == parent)
                    .map(|g| g.id)
                    .collect();
                match level[..] {
                    [] => break,
                    [only] => parent = Some(only),
                    _ => {
                        linked.extend(level);
                        break;
                    }
                }
            }
        }
        let phase = |g: &Group| {
            let path = self.group_path(g.id);
            path.iter().map(|g| g.id).find(|id| linked.contains(id))
        };
        let own = |g: &Group| Some((g.id, phase(g)?));
        self.groups.iter().filter_map(own).collect()
    }

    // ------------------------------------------------------------------ install logic

    /// Entities that install directly after `id`.
    pub fn successors(&self, id: EntityId) -> impl Iterator<Item = &Entity> {
        self.entities
            .iter()
            .filter(move |e| e.predecessor(id).is_some())
    }

    /// Entities that exist at `t`. A pure function of the scene and `t`.
    pub fn visible_at(&self, t: Timestamp) -> impl Iterator<Item = &Entity> {
        self.entities.iter().filter(move |e| e.lifespan.contains(t))
    }

    /// Bounds of every entity, regardless of time.
    pub fn bounds(&self) -> Option<Aabb> {
        Self::union_bounds(self.entities.iter())
    }

    /// Bounds of the entities that exist at `t`.
    pub fn bounds_at(&self, t: Timestamp) -> Option<Aabb> {
        Self::union_bounds(self.visible_at(t))
    }

    fn union_bounds<'a>(mut it: impl Iterator<Item = &'a Entity>) -> Option<Aabb> {
        let first = it.next()?.world_bounds();
        Some(it.fold(first, |acc, e| acc.union(&e.world_bounds())))
    }

    /// Installation order: every entity after its predecessors and its groups' (SCH-004), otherwise by
    /// lifespan start (no start = existing, first), ties broken by id. Index 0 is installed
    /// first.
    pub fn installation_order(&self) -> Vec<&Entity> {
        match crate::schedule::topological_order(&self.entities, &self.groups) {
            Some(order) => order.into_iter().map(|i| &self.entities[i]).collect(),
            None => {
                let mut v: Vec<&Entity> = self.entities.iter().collect();
                v.sort_by_key(|e| install_key(e));
                v
            }
        }
    }

    /// Nearest entity hit by `ray` among those that exist at `t`: `(id, distance)`.
    pub fn raycast(&self, ray: &Ray, t: Timestamp) -> Option<(EntityId, f64)> {
        Self::nearest_hit(self.visible_at(t), ray)
    }

    /// Nearest entity hit by `ray` among those `pick` accepts.
    /// The site's ground, if it has one.
    pub fn terrain(&self) -> Option<&crate::terrain::Terrain> {
        self.terrain.as_ref()
    }

    /// The site's ground, to edit in place (the engine checks every edit first).
    pub(crate) fn terrain_mut(&mut self) -> Option<&mut crate::terrain::Terrain> {
        self.terrain.as_mut()
    }

    /// Set or clear the site's ground (the engine checks [`crate::terrain::Terrain::is_valid`]
    /// first).
    pub fn set_terrain(&mut self, terrain: Option<crate::terrain::Terrain>) {
        self.terrain = terrain;
    }

    pub fn raycast_where(
        &self,
        ray: &Ray,
        pick: impl Fn(&Entity) -> bool,
    ) -> Option<(EntityId, f64)> {
        Self::nearest_hit(self.entities.iter().filter(|e| pick(e)), ray)
    }

    /// Nearest entity hit by `ray`, regardless of time (for example ghosted future work).
    pub fn raycast_any(&self, ray: &Ray) -> Option<(EntityId, f64)> {
        Self::nearest_hit(self.entities.iter(), ray)
    }

    fn nearest_hit<'a>(it: impl Iterator<Item = &'a Entity>, ray: &Ray) -> Option<(EntityId, f64)> {
        it.filter_map(|e| e.intersect_ray(ray).map(|d| (e.id, d)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }
}

pub(crate) fn install_key(e: &Entity) -> (Timestamp, EntityId) {
    (e.lifespan.start.unwrap_or(Timestamp::MIN), e.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(id: u32, origin: Vec3, lifespan: Lifespan) -> Entity {
        Entity {
            lifespan,
            ..Entity::boxed(id, "", origin, Vec3::splat(2.0), [0.5; 3])
        }
    }

    #[test]
    fn entities_are_found_by_id_in_any_order() {
        for ids in [[1, 2, 5, 8, 9], [5, 9, 1, 8, 2], [9, 8, 5, 2, 1]] {
            let mut scene = Scene::new();
            for id in ids {
                scene.upsert(boxed(id, Vec3::ZERO, Lifespan::ALWAYS));
            }
            assert_eq!(scene.len(), 5);
            for id in 0..11 {
                let found = scene.get(EntityId(id)).map(|e| e.id.0);
                assert_eq!(found, ids.contains(&id).then_some(id), "{ids:?}");
                let found = scene.get_mut(EntityId(id)).map(|e| e.id.0);
                assert_eq!(found, ids.contains(&id).then_some(id), "{ids:?}");
            }
        }
    }

    #[test]
    fn rotated_box_bounds_and_picking() {
        // A 10 × 1 × 1 beam rotated 90° about Z lies along Y.
        let mut e = Entity::boxed(1, "beam", Vec3::ZERO, Vec3::new(10.0, 1.0, 1.0), [1.0; 3]);
        e.rotation = DQuat::from_rotation_z(std::f64::consts::FRAC_PI_2);
        let b = e.world_bounds();
        assert!(
            (b.size() - Vec3::new(1.0, 10.0, 1.0)).length() < 1e-9,
            "{:?}",
            b.size()
        );
        // A ray along X at y = 3 hits the rotated beam; at x-offset 3 along Y-ray... misses.
        assert!(
            e.intersect_ray(&Ray::new(Vec3::new(-20.0, 3.0, 0.0), Vec3::X))
                .is_some()
        );
        assert!(
            e.intersect_ray(&Ray::new(Vec3::new(3.0, -20.0, 0.0), Vec3::Y))
                .is_none()
        );
        // 45°: the AABB grows, and a ray through an AABB corner misses the box itself.
        e.rotation = DQuat::from_rotation_z(std::f64::consts::FRAC_PI_4);
        let b = e.world_bounds();
        let corner = Vec3::new(b.max.x - 0.05, b.min.y + 0.05, 0.0);
        assert!(
            e.intersect_ray(&Ray::new(corner + Vec3::Z * 10.0, -Vec3::Z))
                .is_none()
        );
    }

    #[test]
    fn raycast_any_includes_inactive_entities() {
        let mut s = Scene::new();
        s.upsert(boxed(1, Vec3::X * 5.0, Lifespan::from(Timestamp(100))));
        let ray = Ray::new(Vec3::ZERO, Vec3::X);
        assert_eq!(s.raycast(&ray, Timestamp(0)), None);
        assert_eq!(s.raycast_any(&ray).map(|h| h.0), Some(EntityId(1)));
    }

    #[test]
    fn installation_order_follows_schedule() {
        let mut s = Scene::new();
        s.upsert(boxed(1, Vec3::ZERO, Lifespan::from(Timestamp(50))));
        s.upsert(boxed(2, Vec3::ZERO, Lifespan::ALWAYS));
        s.upsert(boxed(3, Vec3::ZERO, Lifespan::from(Timestamp(10))));
        s.upsert(boxed(4, Vec3::ZERO, Lifespan::from(Timestamp(10))));
        let ids: Vec<u32> = s.installation_order().iter().map(|e| e.id.0).collect();
        assert_eq!(ids, [2, 3, 4, 1]);
    }

    #[test]
    fn geometry_reads_its_fields_in_any_order_and_names_what_is_missing() {
        let read = |json: &str| serde_json::from_str::<Geometry>(json);
        let cube = Geometry::Box { size: Vec3::ONE };
        assert_eq!(read(r#"{"size":[1,1,1],"type":"box"}"#).unwrap(), cube);
        let mesh = read(
            r#"{"triangles":[[0,1,2]],"positions":[[0,0,0],[1,0,0],[0,0.1,0]],"type":"mesh"}"#,
        )
        .unwrap();
        let json = serde_json::to_string(&mesh).unwrap();
        assert!(json.starts_with(r#"{"type":"mesh","positions":"#), "{json}");
        assert_eq!(read(&json).unwrap(), mesh);
        for (json, reason) in [
            (r#"{"size":[1,1,1]}"#, "`type`"),
            (r#"{"type":"box"}"#, "`size`"),
            (r#"{"type":"mesh","triangles":[]}"#, "`positions`"),
            (r#"{"type":"mesh","positions":[]}"#, "`triangles`"),
            (
                r#"{"type":"mesh","positions":[],"triangles":[]}"#,
                "at least one",
            ),
            (r#"{"type":"cone"}"#, "cone"),
        ] {
            let error = read(json).unwrap_err().to_string();
            assert!(error.contains(reason), "{json}: {error}");
        }
    }

    #[test]
    fn copies_share_properties_until_one_changes() {
        let mut a = boxed(1, Vec3::ZERO, Lifespan::ALWAYS);
        a.properties.insert("a".into(), PropertyValue::text("1"));
        let mut b = a.clone();
        assert!(Arc::ptr_eq(&a.properties.0, &b.properties.0));
        assert!(b.property("a").is_some() && a == b);
        assert!(Arc::ptr_eq(&a.properties.0, &b.properties.0), "reading");
        b.properties.insert("a".into(), PropertyValue::text("2"));
        assert_eq!(a.text("a"), Some("1"));
        assert_eq!(b.text("a"), Some("2"));
        assert_ne!(a, b);
        b.properties.insert("a".into(), PropertyValue::text("1"));
        assert_eq!(a, b, "equal, though no longer shared");
    }

    #[test]
    fn properties_round_trip_and_validate() {
        let mut e = boxed(1, Vec3::ZERO, Lifespan::ALWAYS);
        e.properties
            .insert(props::COST.into(), PropertyValue::money(1600.0, "USD"));
        e.properties
            .insert(props::QUANTITY.into(), PropertyValue::number(358.0, "kg"));
        let json = serde_json::to_string(&e).unwrap();
        assert!(
            json.contains(r#""cost":{"type":"money","amount":1600.0,"currency":"USD"}"#),
            "{json}"
        );
        assert_eq!(serde_json::from_str::<Entity>(&json).unwrap(), e);
        e.properties
            .insert("bad".into(), PropertyValue::money(f64::NAN, "USD"));
        assert!(!e.is_valid());
    }

    #[test]
    fn visibility_follows_lifespan() {
        let mut s = Scene::new();
        s.upsert(boxed(
            1,
            Vec3::ZERO,
            Lifespan::between(Timestamp(0), Timestamp(10)),
        ));
        s.upsert(boxed(2, Vec3::X * 5.0, Lifespan::ALWAYS));
        assert_eq!(s.visible_at(Timestamp(5)).count(), 2);
        assert_eq!(s.visible_at(Timestamp(10)).count(), 1);
    }

    #[test]
    fn raycast_picks_nearest_visible() {
        let mut s = Scene::new();
        s.upsert(boxed(1, Vec3::X * 5.0, Lifespan::ALWAYS));
        s.upsert(boxed(2, Vec3::X * 10.0, Lifespan::ALWAYS));
        let ray = Ray::new(Vec3::ZERO, Vec3::X);
        assert_eq!(
            s.raycast(&ray, Timestamp(0)).map(|h| h.0),
            Some(EntityId(1))
        );
        s.upsert(boxed(1, Vec3::X * 5.0, Lifespan::from(Timestamp(100))));
        assert_eq!(
            s.raycast(&ray, Timestamp(0)).map(|h| h.0),
            Some(EntityId(2))
        );
    }

    #[test]
    fn installation_order_puts_predecessors_first() {
        let mut s = Scene::new();
        // 1 installs after 3: both are dated day 10, and 1 has the lower id, but logic wins.
        s.upsert(Entity {
            predecessors: vec![Predecessor {
                id: EntityId(3),
                lag: 0,
            }],
            ..boxed(1, Vec3::ZERO, Lifespan::from(Timestamp(10)))
        });
        s.upsert(boxed(2, Vec3::ZERO, Lifespan::from(Timestamp(5))));
        s.upsert(boxed(3, Vec3::ZERO, Lifespan::from(Timestamp(10))));
        let ids: Vec<u32> = s.installation_order().iter().map(|e| e.id.0).collect();
        assert_eq!(ids, [2, 3, 1]);
    }

    #[test]
    fn phases_are_linked_groups_or_the_first_level_with_several() {
        let g = |id, parent: Option<u32>, after: &[u32]| Group {
            id: GroupId(id),
            name: format!("g{id}"),
            parent: parent.map(GroupId),
            elevation: None,
            predecessors: after
                .iter()
                .map(|&id| GroupLink {
                    id: GroupId(id),
                    lag: 0,
                })
                .collect(),
            note: String::new(),
        };
        let phases = |groups: Vec<Group>| {
            let mut s = Scene::new();
            s.set_groups(groups);
            let mut of: Vec<_> = s.phases().into_iter().map(|(g, p)| (g.0, p.0)).collect();
            of.sort_unstable();
            of
        };
        let site = |after: &[u32]| {
            vec![
                g(1, None, &[]),
                g(2, Some(1), &[]),
                g(3, Some(2), &[]),
                g(4, Some(2), &[]),
                g(5, Some(3), &[]),
                g(6, Some(3), after),
            ]
        };
        assert_eq!(phases(site(&[])), [(3, 3), (4, 4), (5, 3), (6, 3)]);
        assert_eq!(phases(site(&[5])), [(5, 5), (6, 6)], "links decide");
        assert_eq!(phases(vec![g(1, None, &[])]), []);
    }

    #[test]
    fn groups_nest_and_label() {
        let mut s = Scene::new();
        let g = |id, name: &str, parent: Option<u32>| Group {
            id: GroupId(id),
            name: name.into(),
            parent: parent.map(GroupId),
            elevation: None,
            predecessors: vec![],
            note: String::new(),
        };
        let groups = vec![g(1, "Level 2", None), g(2, "Services", Some(1))];
        assert!(groups_form_forest(&groups));
        s.set_groups(groups);
        assert_eq!(s.group_label(GroupId(2)).unwrap(), "Level 2 › Services");
        assert!(s.is_within(GroupId(2), GroupId(1)));
        assert!(!s.is_within(GroupId(1), GroupId(2)));
        s.upsert(Entity {
            group: Some(GroupId(2)),
            ..boxed(1, Vec3::ZERO, Lifespan::ALWAYS)
        });
        assert_eq!(
            s.members(GroupId(1)).count(),
            1,
            "members include nested groups"
        );
        assert!(!groups_form_forest(&[
            g(1, "a", Some(2)),
            g(2, "b", Some(1))
        ]));
        assert!(!groups_form_forest(&[g(1, "a", Some(9))]));
        assert!(!groups_form_forest(&[g(1, "a", None), g(1, "b", None)]));
    }

    #[test]
    fn predecessor_lists_validate() {
        let link = |id, lag| Predecessor {
            id: EntityId(id),
            lag,
        };
        let with = |p: Vec<Predecessor>| Entity {
            predecessors: p,
            ..boxed(1, Vec3::ZERO, Lifespan::ALWAYS)
        };
        assert!(with(vec![link(2, 0), link(3, 86_400)]).is_valid());
        assert!(!with(vec![link(1, 0)]).is_valid(), "self link");
        assert!(!with(vec![link(2, 0), link(2, 5)]).is_valid(), "duplicate");
        assert!(!with(vec![link(2, -1)]).is_valid(), "negative lag");
    }

    #[test]
    fn upsert_replaces_by_id() {
        let mut s = Scene::new();
        s.upsert(boxed(1, Vec3::ZERO, Lifespan::ALWAYS));
        s.upsert(boxed(1, Vec3::ONE, Lifespan::ALWAYS));
        assert_eq!(s.len(), 1);
        assert_eq!(s.entities()[0].origin, Vec3::ONE);
    }
}
