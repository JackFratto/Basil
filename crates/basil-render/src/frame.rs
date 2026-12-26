//! Turning engine state into backend-neutral, **camera-relative f32** frame data.
//!
//! This is the only place where world-space f64 becomes GPU f32. Each position is converted
//! *after* subtracting the eye in f64, so geometry near the camera keeps full precision even
//! at survey-scale coordinates (REN-003).

use crate::terrain::TerrainMesh;
use crate::theme::Palette;
use basil_core::sketch::{FlatTri, Mark, MarkShape};
use basil_core::{
    CameraModel, CameraObservation, Engine, Entity, EntityId, Geometry, Mesh, Pose, Viewport, props,
};
use bytemuck::{Pod, Zeroable};
use glam::{DMat4, DQuat, DVec2, DVec3, Mat3, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use ts_rs::TS;

/// How entities are drawn. Every mode is a drawing on paper: ink outlines (heavier on the
/// silhouette, slightly overshooting the corners), washes of color, and a blue drafting grid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ViewMode {
    /// Pencil line drawing: visible edges solid, hidden edges dashed; optionally a wash of color
    /// by a property ([`ColorBy`]).
    Wireframe,
    /// Ink outlines over washes of each entity's display color. Entities that don't exist at
    /// the current time are drawn as faint dashed "future work", so everything stays visible
    /// and hoverable.
    #[default]
    Inspect,
    /// A shaded drawing: material washes ([`Appearance`](basil_core::Appearance)) shaded by
    /// the sun, with cast shadows hatched in pencil.
    Render,
}

impl ViewMode {
    pub const ALL: [ViewMode; 3] = [ViewMode::Wireframe, ViewMode::Inspect, ViewMode::Render];

    /// The next mode in cycling order (wraps around).
    #[must_use]
    pub fn next(self) -> ViewMode {
        let i = Self::ALL.iter().position(|m| *m == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    #[must_use]
    pub fn prev(self) -> ViewMode {
        let i = Self::ALL.iter().position(|m| *m == self).unwrap_or(0);
        Self::ALL[(i + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    pub fn label(self) -> &'static str {
        match self {
            ViewMode::Wireframe => "Wireframe",
            ViewMode::Inspect => "Inspect",
            ViewMode::Render => "Render",
        }
    }
}

/// Color entities by the text value of one of their properties (for example `"system"`), in
/// every view mode. The key [`ColorBy::STATUS`] colors by install status at the current time
/// instead (see [`ColorBy::status`]), and [`ColorBy::PHASE`] by phase (see [`ColorBy::phases`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct ColorBy {
    /// Property key to read, [`ColorBy::STATUS`] or [`ColorBy::PHASE`].
    pub key: String,
    /// sRGB color per property value.
    pub colors: BTreeMap<String, [f32; 3]>,
    /// Color for entities without the property or with an unlisted value.
    pub fallback: [f32; 3],
}

impl ColorBy {
    /// Pseudo-key: color by install status at the frame's time, with the values
    /// [`ColorBy::INSTALLED`], [`ColorBy::NEW`], [`ColorBy::UPCOMING`] and [`ColorBy::REMOVED`].
    pub const STATUS: &'static str = "@status";
    /// In place.
    pub const INSTALLED: &'static str = "installed";
    /// Installed within the last [`ColorBy::NEW_DAYS`] days: the work front.
    pub const NEW: &'static str = "new";
    /// Not installed yet (ghosted in Inspect).
    pub const UPCOMING: &'static str = "upcoming";
    /// Removed again (temporary works; ghosted in Inspect).
    pub const REMOVED: &'static str = "removed";
    pub const NEW_DAYS: i64 = 7;
    /// Pseudo-key: color by phase. The values are the IDs of the groups in one.
    pub const PHASE: &'static str = "@phase";

    /// A color for each of a scene's phases ([`basil_core::Scene::phases`]), which every group in
    /// it shares. It depends only on the phase's ID, so renaming or reordering changes none.
    pub fn phases(scene: &basil_core::Scene) -> ColorBy {
        let phases = scene.phases().into_iter();
        ColorBy {
            key: ColorBy::PHASE.into(),
            colors: phases
                .map(|(group, phase)| (group.0.to_string(), ColorBy::phase_color(phase)))
                .collect(),
            fallback: [0.55, 0.55, 0.55],
        }
    }

    /// The color of the phase that is group `id`: hues a golden angle apart, so neighbors differ
    /// and none repeats.
    pub fn phase_color(id: basil_core::GroupId) -> [f32; 3] {
        let hue = (f64::from(id.0) * 137.508 + 75.0) % 360.0 / 60.0;
        let channel = |offset: f64| {
            let k = (hue + offset) % 6.0;
            let ramp = (k - 3.0).abs() - 1.0;
            (0.36 + 0.44 * ramp.clamp(0.0, 1.0)) as f32
        };
        [channel(0.0), channel(4.0), channel(2.0)]
    }

    /// The install-status palette: in place green, the last week's work amber, upcoming
    /// blue-grey, removed muted red. Recomputed every frame, so 4D playback sweeps through it.
    pub fn status() -> ColorBy {
        ColorBy {
            key: ColorBy::STATUS.into(),
            colors: [
                (ColorBy::INSTALLED, [0.42, 0.68, 0.42]),
                (ColorBy::NEW, [0.97, 0.66, 0.16]),
                (ColorBy::UPCOMING, [0.56, 0.64, 0.80]),
                (ColorBy::REMOVED, [0.82, 0.45, 0.42]),
            ]
            .into_iter()
            .map(|(k, c)| (k.to_string(), c))
            .collect(),
            fallback: [0.55, 0.55, 0.55],
        }
    }

    /// The install status of `e` at `t`, as a [`ColorBy::STATUS`] value.
    pub fn status_of(e: &Entity, t: basil_core::Timestamp) -> &'static str {
        let l = &e.lifespan;
        if l.start.is_some_and(|s| t < s) {
            ColorBy::UPCOMING
        } else if l.end.is_some_and(|end| t >= end) {
            ColorBy::REMOVED
        } else if l
            .start
            .is_some_and(|s| t.0 - s.0 < ColorBy::NEW_DAYS * 86_400)
        {
            ColorBy::NEW
        } else {
            ColorBy::INSTALLED
        }
    }

    /// The conventional building-systems palette for [`props::SYSTEM`], following common MEP
    /// drawing colors (cold water blue, hot water red, waste brown, ...).
    pub fn systems() -> ColorBy {
        ColorBy::from_systems(&basil_core::System::conventional())
    }

    /// Color by [`props::SYSTEM`] with a scene's own systems.
    pub fn from_systems(systems: &[basil_core::System]) -> ColorBy {
        ColorBy {
            key: props::SYSTEM.into(),
            colors: systems.iter().map(|s| (s.name.clone(), s.color)).collect(),
            fallback: [0.55, 0.55, 0.55],
        }
    }

    /// The color of `e` at time `t` (only status coloring depends on time).
    pub fn color_of(&self, e: &Entity, t: basil_core::Timestamp) -> [f32; 3] {
        if self.key == ColorBy::PHASE {
            let group = e.group.and_then(|g| self.colors.get(&g.0.to_string()));
            return group.copied().unwrap_or(self.fallback);
        }
        let value = if self.key == ColorBy::STATUS {
            Some(ColorBy::status_of(e, t))
        } else {
            e.text(&self.key)
        };
        value
            .and_then(|v| self.colors.get(v))
            .copied()
            .unwrap_or(self.fallback)
    }
}

/// Per-element instance data for boxes and meshes (matches the vertex layout in `shaders.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct BoxInstance {
    /// Center relative to the eye (meters).
    pub offset: [f32; 3],
    pub size: [f32; 3],
    /// sRGB color.
    pub color: [f32; 3],
    /// `[roughness, metallic]` for lit rendering.
    pub surface: [f32; 2],
    /// Orientation, unit quaternion `[x, y, z, w]`.
    pub rotation: [f32; 4],
    /// `[seed, emphasis, opacity, mesh]`: a stable per-entity random seed in 0..1 (for hand-drawn
    /// variation that doesn't swim as the camera moves); an emphasis the shaders can wash
    /// in (0: selection and hover are drawn in ink instead, see `Palette::highlight`); 1 for
    /// opaque, less for glass; and 1 for a mesh, whose vertices are in meters, not shares of `size`.
    pub extra: [f32; 4],
}

/// How a mesh's edges are drawn. The renderer finds the edges; a box's strokes are in
/// [`FrameData::edges`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct MeshPen {
    /// sRGB color and opacity.
    pub color: [f32; 4],
    /// Widths of outlines, and of edges inside them (logical px).
    pub silhouette: f32,
    pub crease: f32,
    /// How far strokes may run past a corner (logical px).
    pub overshoot: f32,
    /// Dash period (logical px). 0 = solid.
    pub dash: f32,
    /// Opacity kept on the smallest features.
    pub faint: f32,
    /// 1 to draw the edges on the far side too.
    pub far_edges: f32,
    pub unused: [f32; 2],
}

/// Boxes and meshes, in drawing order. It reads as a slice of its instances.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Solids {
    /// One per element. A mesh's `offset` and `size` are its bounds'.
    pub instances: Vec<BoxInstance>,
    /// The instances' shapes: each run takes the next `count` of them.
    pub runs: Vec<ShapeRun>,
    /// How each instance is outlined, if it is a mesh. Empty for no outlines.
    pub pens: Vec<MeshPen>,
}

/// Consecutive instances of one shape, drawn together.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeRun {
    /// `None` for boxes.
    pub mesh: Option<Mesh>,
    pub count: u32,
}

impl std::ops::Deref for Solids {
    type Target = [BoxInstance];
    fn deref(&self) -> &[BoxInstance] {
        &self.instances
    }
}

/// An element to draw: the number of its shape, its instance and its outline.
type Item = (usize, BoxInstance, MeshPen);

/// The different shapes in a frame, numbered in the order they come up.
#[derive(Default)]
struct Shapes<'a> {
    shapes: Vec<Option<&'a Mesh>>,
    numbers: HashMap<Option<usize>, usize>,
}

impl<'a> Shapes<'a> {
    fn number(&mut self, geometry: &'a Geometry) -> usize {
        let mesh = match geometry {
            Geometry::Mesh(mesh) => Some(mesh),
            Geometry::Box { .. } => None,
        };
        let next = self.shapes.len();
        let number = *self.numbers.entry(mesh.map(Mesh::data_id)).or_insert(next);
        if number == next {
            self.shapes.push(mesh);
        }
        number
    }

    /// Solids in the given order, each with its shape's number.
    fn solids(&self, items: Vec<Item>) -> Solids {
        let mut runs: Vec<ShapeRun> = Vec::new();
        let mut last = None;
        for (number, ..) in &items {
            match runs.last_mut() {
                Some(run) if last == Some(*number) => run.count += 1,
                _ => runs.push(ShapeRun {
                    mesh: self.shapes[*number].cloned(),
                    count: 1,
                }),
            }
            last = Some(*number);
        }
        Solids {
            instances: items.iter().map(|(_, instance, _)| *instance).collect(),
            pens: items.into_iter().map(|(.., pen)| pen).collect(),
            runs,
        }
    }

    /// Solids with every element of a shape in one run.
    fn grouped(&self, mut items: Vec<Item>) -> Solids {
        items.sort_by_key(|(number, ..)| *number);
        self.solids(items)
    }
}

/// A vertex of the flat overlay ("sketch"): camera-relative position and sRGB + opacity.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct SketchVertex {
    pub pos: [f32; 3],
    pub color: [f32; 4],
}

/// A [`Mark`] of a tool handle (matches `MarkIn` in `shaders.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct MarkInstance {
    /// Camera-relative ends of a line or arrow; a disc's or square's center, twice.
    pub a: [f32; 3],
    pub b: [f32; 3],
    /// sRGB color and opacity.
    pub color: [f32; 4],
    /// Which shape (0 line, 1 arrow, 2 disc, 3 square), then its lengths in logical pixels: the
    /// width of its stroke (0: filled in), then half its head's width or its size from center to
    /// side, and its head's length.
    pub shape: [f32; 4],
    /// Where a line comes from and goes on to (its own ends: nowhere).
    pub before: [f32; 3],
    pub after: [f32; 3],
}

impl MarkInstance {
    fn new(mark: &Mark, eye: DVec3) -> Self {
        let (kind, a, b, width, half, length) = match mark.shape {
            MarkShape::Line { a, b, width, .. } => (0.0, a, b, width, 0.0, 0.0),
            MarkShape::Arrow {
                a,
                b,
                width,
                head_length,
                head_width,
            } => (1.0, a, b, width, head_width * 0.5, head_length),
            MarkShape::Disc { c, radius, ring } => (2.0, c, c, ring.unwrap_or(0.0), radius, 0.0),
            MarkShape::Square { c, half, ring } => (3.0, c, c, ring.unwrap_or(0.0), half, 0.0),
        };
        let (before, after) = match mark.shape {
            MarkShape::Line { before, after, .. } => (before.unwrap_or(a), after.unwrap_or(b)),
            _ => (a, b),
        };
        MarkInstance {
            a: f32x3(a - eye),
            b: f32x3(b - eye),
            color: mark.color,
            shape: [kind, width as f32, half as f32, length as f32],
            before: f32x3(before - eye),
            after: f32x3(after - eye),
        }
    }
}

/// A screen-space ink stroke between two camera-relative points (matches `shaders.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct LineInstance {
    pub a: [f32; 3],
    pub b: [f32; 3],
    /// sRGB color and opacity.
    pub color: [f32; 4],
    /// `[width, overshoot, dash period, seed]`, lengths in logical pixels. Dash 0 = solid.
    /// A negative seed draws a precise drafting line (no hand-drawn wobble), for annotations.
    pub style: [f32; 4],
}

/// A world-space line drawn on top of everything (dimension lines, extension lines, ticks).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnnotationLine {
    pub a: DVec3,
    pub b: DVec3,
    /// sRGB.
    pub color: [f32; 3],
    /// Logical pixels.
    pub width: f32,
}

/// A convex hull drawn over the scene (the extent of a selected group): a translucent wash with
/// hand-drawn outline edges, dashed where they are on the far side.
#[derive(Clone, Debug, PartialEq)]
pub struct HullOverlay {
    pub hull: basil_core::Hull,
    /// sRGB.
    pub color: [f32; 3],
}

/// sRGB color of a selected group's hull.
pub const GROUP_COLOR: [f32; 3] = [0.10, 0.36, 0.72];

/// A world-space box drawn on top of everything (for example gizmo handles).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayBox {
    pub center: DVec3,
    pub size: DVec3,
    pub rotation: DQuat,
    /// sRGB.
    pub color: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridParams {
    /// Eye xy modulo the major spacing, so lines land on true world multiples.
    pub eye_mod: [f32; 2],
    /// Minor line spacing (meters); major lines are 10× this.
    pub minor: f32,
    /// Eye height above the ground plane z = 0.
    pub eye_height: f32,
    /// World origin relative to the eye (xy), for the X/Y axis lines.
    pub origin_rel: [f32; 2],
    /// Distance at which the grid has fully faded out.
    pub fade_distance: f32,
    /// Half-size of the grid quad.
    pub extent: f32,
    /// 0..1: fades minor lines out as the camera nears the next spacing level.
    pub lod_fade: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkerParams {
    /// Pivot relative to the eye.
    pub offset: [f32; 3],
    /// Half-size in world units at the pivot's depth (constant on screen).
    pub size: f32,
}

/// Sun and shadow map setup for [`ViewMode::Render`], in camera-relative space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowParams {
    /// Camera-relative position → shadow map clip space.
    pub light_view_proj: Mat4,
    /// Unit direction *toward* the sun.
    pub sun: Vec3,
}

/// Everything a backend needs to draw a frame. No f64, no world coordinates.
/// The terrain in one frame.
#[derive(Clone, Debug, PartialEq)]
pub struct TerrainDraw {
    pub mesh: Arc<TerrainMesh>,
    /// The mesh origin relative to the eye.
    pub offset: [f32; 3],
    /// `[interval, phase, 0, 0]` (meters): the height of a sheet of card, and the mesh
    /// origin's height modulo it, so sheet edges land on absolute elevations. All zero for smooth
    /// ground, which has no levels.
    pub levels: [f32; 4],
    /// The mesh's extent east and north (meters), to fade its edges into the paper.
    pub size: [f32; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub struct FrameData {
    pub mode: ViewMode,
    /// `proj × view_rotation`: camera-relative positions → clip space.
    pub view_proj: Mat4,
    pub inv_view_proj: Mat4,
    pub forward: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    /// Entities that exist now, solid or (in [`ViewMode::Wireframe`]) as lines.
    pub boxes: Solids,
    /// Entities that exist now and are see-through ([`Appearance::opacity`] below 1), farthest
    /// first: drawn translucent after everything opaque, hiding nothing behind them.
    ///
    /// [`Appearance::opacity`]: basil_core::Appearance::opacity
    pub glass: Solids,
    /// [`ViewMode::Inspect`] only: entities that don't exist now, drawn translucent.
    pub ghosts: Solids,
    /// Drawn last, always on top (tool handles).
    pub overlay: Vec<BoxInstance>,
    /// Ink outlines of the boxes in `boxes`, depth-tested (hidden lines removed).
    pub edges: Vec<LineInstance>,
    /// [`ViewMode::Wireframe`] only: the same outlines, dashed, drawn where they are hidden.
    pub hidden_edges: Vec<LineInstance>,
    /// [`ViewMode::Inspect`] only: dashed outlines of `ghosts`.
    pub ghost_edges: Vec<LineInstance>,
    /// Always on top (dimensions).
    pub annotations: Vec<LineInstance>,
    /// Triangles of the hull overlay (three camera-relative vertices each), drawn translucent
    /// on top of the scene.
    pub hull: Vec<[f32; 3]>,
    /// sRGB color and opacity of the hull wash.
    pub hull_color: [f32; 4],
    /// The hull's outline edges, on top.
    pub hull_edges: Vec<LineInstance>,
    /// Flat triangles, unlit and on top of everything but `marks` (guides, placement
    /// previews): layer by layer, farthest triangle first within each layer.
    pub sketch: Vec<SketchVertex>,
    /// Tool handles and the snap box, drawn last, in order.
    pub marks: Vec<MarkInstance>,
    /// [`ViewMode::Wireframe`] only: fill faces translucently in the box color.
    pub wire_fill: bool,
    pub grid: Option<GridParams>,
    /// The site's ground, smooth or as a card model (see [`TerrainMesh`]).
    pub terrain: Option<TerrainDraw>,
    pub marker: Option<MarkerParams>,
    /// [`ViewMode::Render`] only.
    pub shadow: Option<ShadowParams>,
    /// Eye height above the ground plane (render-mode ground).
    pub eye_height: f32,
    /// The colors to draw in (the theme's, see [`Theme`](crate::Theme)).
    pub palette: Palette,
    /// Viewport size in logical pixels (the renderer derives the pixel ratio from it, so line
    /// widths are in logical pixels on any display).
    pub viewport: [f32; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub struct FrameOptions {
    pub mode: ViewMode,
    /// The drafting grid on the ground plane, with its X and Y axis lines. Off by default: the
    /// view is a drawing on paper, and the site's terrain is its ground (see
    /// `docs/plans/active/terrain-and-survey.md`).
    pub show_grid: bool,
    /// The colors to draw in: a [`Theme`](crate::Theme)'s, perhaps with its paper changed.
    pub palette: Palette,
    /// Pivot marker radius in logical pixels.
    pub marker_px: f64,
    /// Entities marked as selected: each one's convex-hull outline is drawn on top.
    pub highlight: Vec<EntityId>,
    /// Entity tinted as under the pointer (hover).
    pub hover: Option<EntityId>,
    /// Wireframe face coloring. `None` draws plain wireframe.
    pub color_by: Option<ColorBy>,
    /// Boxes drawn on top of the scene (gizmos).
    pub overlay: Vec<OverlayBox>,
    /// Lines drawn on top of the scene (dimensions).
    pub annotations: Vec<AnnotationLine>,
    /// A hull drawn over the scene (the selected group's extent).
    pub hull: Option<HullOverlay>,
    /// Flat overlay layers, drawn in order on top of everything (see [`basil_core::sketch`]).
    pub sketch: Vec<Vec<FlatTri>>,
    /// Tool handles, drawn in order over the flat overlay.
    pub marks: Vec<Mark>,
    /// The terrain's mesh, built once per change ([`TerrainMesh::build`]) and shared between
    /// frames; `None` draws no terrain.
    pub terrain: Option<Arc<TerrainMesh>>,
}

/// Width of a selected element's hull outline (logical pixels), drawn crisply in the palette's
/// [`highlight`](Palette::highlight) (the element's own fill is untouched).
pub const HIGHLIGHT_PX: f32 = 2.0;
/// Surface used in lit rendering when an entity has no appearance.
pub const DEFAULT_SURFACE: [f32; 2] = [0.8, 0.0];
/// Direction toward the sun (from the south-west, about 50° up). Normalized before use.
pub const SUN_DIRECTION: Vec3 = Vec3::new(-0.40, -0.48, 0.78);

impl Default for FrameOptions {
    fn default() -> Self {
        FrameOptions {
            mode: ViewMode::Inspect,
            show_grid: false,
            palette: Palette::default(),
            marker_px: 9.0,
            highlight: Vec::new(),
            hover: None,
            color_by: None,
            overlay: Vec::new(),
            annotations: Vec::new(),
            hull: None,
            sketch: Vec::new(),
            marks: Vec::new(),
            terrain: None,
        }
    }
}

fn f32x3(v: DVec3) -> [f32; 3] {
    [v.x as f32, v.y as f32, v.z as f32]
}

fn f32q(q: DQuat) -> [f32; 4] {
    q.as_quat().to_array()
}

/// A stable pseudo-random number in 0..1 from integers (hand-drawn variation per entity/edge).
fn hash01(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(0x9E37_79B9) ^ b.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7FEB_352D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846C_A68B);
    h ^= h >> 16;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// How a box edge relates to the viewer, from the two faces that meet there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EdgeKind {
    /// One face toward the viewer, one away: the outline.
    Silhouette,
    /// Both faces toward the viewer.
    Crease,
    /// Both faces away: hidden by the box itself.
    Back,
}

/// Pen settings for one set of outlines.
#[derive(Clone, Copy)]
struct Pen {
    color: [f32; 3],
    alpha: f32,
    /// Silhouette and crease widths (logical px).
    silhouette: f32,
    crease: f32,
    /// Maximum corner overshoot (logical px).
    overshoot: f32,
    dash: f32,
    back_edges: bool,
    /// Opacity kept on the smallest features (ink fades more than colored pencil, which must
    /// still read as its system color).
    faint: f32,
}

impl Pen {
    /// This pen for a mesh.
    fn mesh(self) -> MeshPen {
        let [r, g, b] = self.color;
        MeshPen {
            color: [r, g, b, self.alpha],
            silhouette: self.silhouette,
            crease: self.crease,
            overshoot: self.overshoot,
            dash: self.dash,
            faint: self.faint,
            far_edges: f32::from(u8::from(self.back_edges)),
            unused: [0.0; 2],
        }
    }

    /// This pen for lines hidden behind something ([`ViewMode::Wireframe`]).
    fn hidden(self) -> Pen {
        let [alpha, width, overshoot, dash] = HIDDEN_PEN;
        Pen {
            alpha,
            silhouette: width,
            crease: width,
            overshoot,
            dash,
            ..self
        }
    }
}

/// Opacity, width, overshoot and dash period of lines hidden behind something.
pub(crate) const HIDDEN_PEN: [f32; 4] = [0.38, 1.0, 0.0, 7.0];

fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The outline of `e`'s convex hull on screen: its silhouette edges (one face toward the viewer,
/// one away), world-space. In a perspective view a face is toward the viewer when the eye is in
/// front of it (none is, with the eye inside); in a parallel view, when it faces the view
/// direction. A mesh that is partly behind the viewer has the outline of its bounds.
pub fn hull_outline(e: &Entity, obs: &CameraObservation) -> Vec<(DVec3, DVec3)> {
    if let Geometry::Mesh(mesh) = &e.geometry
        && let Some(outline) = mesh_outline(mesh, e.pose(), obs)
    {
        return outline;
    }
    let mut out = Vec::new();
    for pose in e.solids() {
        box_outline(pose, obs, &mut out);
    }
    out
}

/// The outline of a mesh's convex hull on screen, if all of it is in front of the viewer.
fn mesh_outline(mesh: &Mesh, pose: Pose, obs: &CameraObservation) -> Option<Vec<(DVec3, DVec3)>> {
    // Each point with its place on screen (at any scale).
    let mut points = mesh
        .positions()
        .iter()
        .map(|p| {
            let world = pose.origin + pose.rotation * DVec3::from(p.map(f64::from));
            let from_eye = world - obs.eye;
            let depth = if obs.is_parallel() {
                1.0
            } else {
                from_eye.dot(obs.forward)
            };
            let across = DVec2::new(from_eye.dot(obs.right), from_eye.dot(obs.up));
            (depth > 1e-6).then(|| (across / depth, world))
        })
        .collect::<Option<Vec<_>>>()?;
    points.sort_by(|(a, _), (b, _)| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    // From left to right along the bottom, then back along the top, turning only left
    // (Andrew's monotone chain).
    let chain = |points: &mut dyn Iterator<Item = (DVec2, DVec3)>| {
        let mut chain: Vec<(DVec2, DVec3)> = Vec::new();
        for (p, world) in points {
            while let [.., (a, _), (b, _)] = chain[..]
                && (b - a).perp_dot(p - b) <= 0.0
            {
                chain.pop();
            }
            chain.push((p, world));
        }
        // Its last point is the first one of the way back.
        chain.pop();
        chain
    };
    let mut hull = chain(&mut points.iter().copied());
    hull.extend(chain(&mut points.iter().rev().copied()));
    let next = hull.iter().cycle().skip(1);
    Some(hull.iter().zip(next).map(|(a, b)| (a.1, b.1)).collect())
}

fn box_outline(e: Pose, obs: &CameraObservation, out: &mut Vec<(DVec3, DVec3)>) {
    let h = e.size * 0.5;
    let inv = e.rotation.inverse();
    let (local_eye, local_forward) = (inv * (obs.eye - e.origin), inv * obs.forward);
    let parallel = obs.is_parallel();
    let front = |axis: usize, sign: f64| {
        if parallel {
            sign * local_forward[axis] < 0.0
        } else {
            sign * local_eye[axis] > h[axis]
        }
    };
    let world = |p: DVec3| e.origin + e.rotation * p;
    for axis in 0..3 {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        for (su, sv) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            if front(u, su) == front(v, sv) {
                continue;
            }
            let mut p = DVec3::ZERO;
            p[u] = su * h[u];
            p[v] = sv * h[v];
            let (mut a, mut b) = (p, p);
            a[axis] = -h[axis];
            b[axis] = h[axis];
            out.push((world(a), world(b)));
        }
    }
}

/// The 12 edges of `e` as ink strokes, camera-relative.
///
/// Pen weight follows the size of the feature drawn, as in a hand drawing: an edge whose
/// neighbouring parallel edge is only a few pixels away on screen (a pipe, a slab edge, a column
/// far off) gets a finer, lighter stroke without overshoot, so close lines never merge into a
/// dark band.
fn box_edges(
    id: EntityId,
    e: Pose,
    obs: &CameraObservation,
    vp: &Viewport,
    pen: Pen,
    out: &mut Vec<LineInstance>,
) {
    let eye = obs.eye;
    let h = e.size * 0.5;
    let inv = e.rotation.inverse();
    let local_eye = inv * (eye - e.origin);
    // A face (axis, sign) faces the viewer when the eye is outside its plane.
    let front = |axis: usize, sign: f64| sign * local_eye[axis] > h[axis];
    let world = |p: DVec3| e.origin + e.rotation * p;
    let corner = |p: DVec3| f32x3(world(p) - eye);
    let screen = |p: DVec3| obs.project_to_screen(world(p), vp);
    let mut index = 0u32;
    for axis in 0..3 {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        for (su, sv) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            index += 1;
            let kind = match (front(u, su), front(v, sv)) {
                (true, true) => EdgeKind::Crease,
                (false, false) => EdgeKind::Back,
                _ => EdgeKind::Silhouette,
            };
            if kind == EdgeKind::Back && !pen.back_edges {
                continue;
            }
            let mut p = DVec3::ZERO;
            p[u] = su * h[u];
            p[v] = sv * h[v];
            let (mut a, mut b) = (p, p);
            a[axis] = -h[axis];
            b[axis] = h[axis];
            // Distance on screen to the parallel edge across each visible face beside this one
            // (across both faces if neither is visible).
            let mid = p;
            let across = |axis_across: usize| {
                let mut q = mid;
                q[axis_across] = -q[axis_across];
                match (screen(mid), screen(q)) {
                    (Some(a), Some(b)) => (a.0 - b.0).hypot(a.1 - b.1),
                    _ => f64::INFINITY,
                }
            };
            let faces = [(u, front(u, su), v), (v, front(v, sv), u)];
            let any_front = faces.iter().any(|f| f.1);
            let feature = faces
                .iter()
                .filter(|f| f.1 || !any_front)
                .map(|f| across(f.2))
                .fold(f64::INFINITY, f64::min);
            let fine = smoothstep(2.5, 18.0, feature) as f32;

            let r = hash01(id.0, index);
            let width = match kind {
                EdgeKind::Silhouette => pen.silhouette,
                _ => pen.crease,
            } * (0.85 + 0.3 * r)
                * (0.38 + 0.62 * fine);
            out.push(LineInstance {
                a: corner(a),
                b: corner(b),
                color: [
                    pen.color[0],
                    pen.color[1],
                    pen.color[2],
                    pen.alpha * (pen.faint + (1.0 - pen.faint) * fine),
                ],
                style: [
                    width,
                    pen.overshoot * (0.35 + 0.65 * hash01(index, id.0)) * fine,
                    pen.dash,
                    r,
                ],
            });
        }
    }
}

fn darken(c: [f32; 3], f: f32) -> [f32; 3] {
    c.map(|x| x * f)
}

impl FrameData {
    pub fn from_engine<M: CameraModel>(engine: &Engine<M>, options: &FrameOptions) -> FrameData {
        let obs = engine.observe();
        let viewport = engine.viewport();
        let eye = obs.eye;
        let mode = options.mode;

        // View rotation only: translation is removed because positions are already eye-relative.
        let mut view_rot = obs.view;
        view_rot.w_axis = glam::DVec4::W;
        let view_proj: DMat4 = obs.proj * view_rot;

        // Selection and hover are drawn in ink (see `pen_for`), never in the fill: what you
        // select keeps its colors, so you can still read them.
        let emphasis = |_: &Entity| 0.0;
        let opacity = |e: &Entity| e.appearance.map_or(1.0, |a| a.opacity.clamp(0.0, 1.0));
        // Coloring (by system, by status, ...) applies in every mode; without one, each mode
        // has its own: plain graphite, each element's color, or its material.
        let now = engine.time();
        let base_color = |e: &Entity| match (&options.color_by, mode) {
            (Some(c), _) => c.color_of(e, now),
            (None, ViewMode::Wireframe) => options.palette.wire,
            (None, ViewMode::Inspect) => e.color,
            (None, ViewMode::Render) => e.appearance.map_or(e.color, |a| a.color),
        };
        let instance = |e: &Entity, pose: Pose| {
            let surface = match mode {
                ViewMode::Render => e
                    .appearance
                    .map_or(DEFAULT_SURFACE, |a| [a.roughness, a.metallic]),
                _ => DEFAULT_SURFACE,
            };
            let color = base_color(e);
            BoxInstance {
                offset: f32x3(pose.origin - eye),
                size: f32x3(pose.size),
                color,
                surface,
                rotation: f32q(pose.rotation),
                extra: [
                    hash01(e.id.0, 0x5eed),
                    emphasis(e),
                    opacity(e),
                    f32::from(u8::from(matches!(e.geometry, Geometry::Mesh(_)))),
                ],
            }
        };
        // Outline pens per mode; the hovered element gets a touch more ink than the rest. (The
        // selection keeps its pen: its hull outline is drawn on top, below.)
        let pen_for = |e: &Entity| {
            let hovered = options.hover == Some(e.id);
            let mut pen = match mode {
                ViewMode::Inspect => Pen {
                    color: options.palette.ink,
                    alpha: 0.92,
                    silhouette: 2.1,
                    crease: 1.2,
                    overshoot: 9.0,
                    dash: 0.0,
                    back_edges: false,
                    faint: 0.5,
                },
                ViewMode::Render => Pen {
                    color: options.palette.ink,
                    alpha: 0.78,
                    silhouette: 1.7,
                    crease: 0.9,
                    overshoot: 7.0,
                    dash: 0.0,
                    back_edges: false,
                    faint: 0.5,
                },
                ViewMode::Wireframe => Pen {
                    color: match &options.color_by {
                        Some(c) => darken(c.color_of(e, now), 0.72),
                        None => options.palette.wire,
                    },
                    alpha: 0.9,
                    silhouette: 1.7,
                    crease: 1.1,
                    overshoot: 7.0,
                    dash: 0.0,
                    back_edges: true,
                    faint: if options.color_by.is_some() {
                        0.9
                    } else {
                        0.55
                    },
                },
            };
            if hovered {
                pen.color = options.palette.ink;
                pen.alpha = 1.0;
                pen.silhouette *= 1.25;
            }
            pen
        };

        let t = engine.time();
        let mut shapes = Shapes::default();
        let mut glass = Vec::new();
        let mut boxes = Vec::new();
        let mut ghosts = Vec::new();
        let mut edges = Vec::new();
        let mut hidden_edges = Vec::new();
        let mut ghost_edges = Vec::new();
        for (e, pose) in engine
            .scene()
            .entities()
            .iter()
            .filter(|e| !engine.is_hidden(e.id))
            .flat_map(|e| e.solids().map(move |pose| (e, pose)))
        {
            let shape = shapes.number(&e.geometry);
            let is_mesh = matches!(e.geometry, Geometry::Mesh(_));
            if e.lifespan.contains(t) {
                let see_through = opacity(e) < 1.0;
                let mut pen = pen_for(e);
                // Glass shows its far edges too.
                pen.back_edges |= see_through;
                let item = (shape, instance(e, pose), pen.mesh());
                if see_through {
                    glass.push(item);
                } else {
                    boxes.push(item);
                }
                if is_mesh {
                    continue;
                }
                box_edges(e.id, pose, &obs, &viewport, pen, &mut edges);
                if mode == ViewMode::Wireframe {
                    box_edges(e.id, pose, &obs, &viewport, pen.hidden(), &mut hidden_edges);
                }
            } else if mode == ViewMode::Inspect {
                let pen = Pen {
                    color: [0.42, 0.42, 0.46],
                    alpha: 0.6,
                    silhouette: 1.1,
                    crease: 0.9,
                    overshoot: 4.0,
                    dash: 6.0,
                    back_edges: false,
                    faint: 0.5,
                };
                ghosts.push((shape, instance(e, pose), pen.mesh()));
                if !is_mesh {
                    box_edges(e.id, pose, &obs, &viewport, pen, &mut ghost_edges);
                }
            }
        }

        let grid = (options.show_grid && mode != ViewMode::Render).then(|| {
            let height = eye.z.abs().max(1.0);
            // 1 m minor lines from 10 m to 100 m height, 10 m lines from 100 m to 1 km, ...
            let level = (height * 0.1).log10();
            let minor = 10f64.powf(level.floor()).clamp(0.1, 1.0e6);
            let major = minor * 10.0;
            GridParams {
                eye_mod: [
                    eye.x.rem_euclid(major) as f32,
                    eye.y.rem_euclid(major) as f32,
                ],
                minor: minor as f32,
                eye_height: eye.z as f32,
                origin_rel: [(-eye.x) as f32, (-eye.y) as f32],
                fade_distance: (height.max(minor * 10.0) * 60.0) as f32,
                extent: (obs.far * 0.5) as f32,
                lod_fade: level.rem_euclid(1.0) as f32,
            }
        });

        let marker = engine.pivot_marker_visible().then(|| {
            let rel = obs.pivot - eye;
            let in_front = obs.is_parallel() || rel.dot(obs.forward) > 0.0;
            in_front.then(|| MarkerParams {
                offset: f32x3(rel),
                size: (obs.pixel_size(obs.pivot, &viewport) * options.marker_px) as f32,
            })
        });

        // Glass: farthest first, so panes blend in order.
        let depth = |b: &BoxInstance| Vec3::from(b.offset).dot(obs.forward.as_vec3());
        glass.sort_by(|(_, a, _), (_, b, _)| depth(b).total_cmp(&depth(a)));
        let glass = shapes.solids(glass);
        let (boxes, ghosts) = (shapes.grouped(boxes), shapes.grouped(ghosts));

        let shadow = if mode == ViewMode::Render {
            shadow_params(&boxes)
        } else {
            None
        };
        let overlay = options
            .overlay
            .iter()
            .map(|o| BoxInstance {
                offset: f32x3(o.center - eye),
                size: f32x3(o.size),
                color: o.color,
                surface: DEFAULT_SURFACE,
                rotation: f32q(o.rotation),
                extra: [0.0, 0.0, 1.0, 0.0],
            })
            .collect();
        // On top of everything: each selected element's hull outline (shown elements only:
        // ghosts count in Inspect mode), then the annotations over it.
        let precise = |a: DVec3, b: DVec3, color: [f32; 3], width: f32| LineInstance {
            a: f32x3(a - eye),
            b: f32x3(b - eye),
            color: [color[0], color[1], color[2], 1.0],
            style: [width, 0.0, 0.0, -1.0],
        };
        let mut annotations = Vec::new();
        // One pass over the scene, since looking up each one can take a search of it all.
        let selected: HashSet<EntityId> = options.highlight.iter().copied().collect();
        for e in engine.scene().entities() {
            if !selected.contains(&e.id)
                || engine.is_hidden(e.id)
                || !(e.lifespan.contains(t) || mode == ViewMode::Inspect)
            {
                continue;
            }
            for (a, b) in hull_outline(e, &obs) {
                annotations.push(precise(a, b, options.palette.highlight, HIGHLIGHT_PX));
            }
        }
        annotations.extend(
            options
                .annotations
                .iter()
                .map(|l| precise(l.a, l.b, l.color, l.width)),
        );

        let (hull, hull_color, hull_edges) = match &options.hull {
            Some(h) => hull_strokes(h, eye),
            None => (Vec::new(), [0.0; 4], Vec::new()),
        };

        let mut sketch = Vec::new();
        for layer in &options.sketch {
            let depth = |t: &FlatTri| (t.centroid() - eye).dot(obs.forward);
            let mut order: Vec<(f64, &FlatTri)> = layer.iter().map(|t| (depth(t), t)).collect();
            order.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (_, t) in order {
                for v in t.vertices {
                    sketch.push(SketchVertex {
                        pos: f32x3(v - eye),
                        color: t.color,
                    });
                }
            }
        }

        FrameData {
            mode,
            view_proj: view_proj.as_mat4(),
            inv_view_proj: view_proj.inverse().as_mat4(),
            forward: obs.forward.as_vec3(),
            right: obs.right.as_vec3(),
            up: obs.up.as_vec3(),
            boxes,
            glass,
            ghosts,
            overlay,
            edges,
            hidden_edges,
            ghost_edges,
            annotations,
            hull,
            hull_color,
            hull_edges,
            sketch,
            marks: options
                .marks
                .iter()
                .map(|m| MarkInstance::new(m, eye))
                .collect(),
            wire_fill: mode == ViewMode::Wireframe && options.color_by.is_some(),
            grid,
            terrain: options.terrain.as_ref().map(|mesh| TerrainDraw {
                offset: f32x3(mesh.origin - eye),
                // Sheet edges land on absolute elevations at any coordinates: the mesh's
                // heights are relative to its origin, whose own height is reduced modulo the
                // interval here, in f64.
                levels: mesh.style.interval().map_or([0.0; 4], |interval| {
                    let phase = mesh.origin.z.rem_euclid(interval);
                    [interval as f32, phase as f32, 0.0, 0.0]
                }),
                size: mesh.size,
                mesh: Arc::clone(mesh),
            }),
            marker: marker.flatten(),
            shadow,
            eye_height: eye.z as f32,
            palette: options.palette,
            viewport: [viewport.width as f32, viewport.height as f32],
        }
    }
}

/// Triangles, wash color and outline strokes of a hull overlay. Only creases are drawn (edges
/// between triangles of the same flat face are skipped); edges with both faces turned away from
/// the viewer are dashed and fainter.
fn hull_strokes(h: &HullOverlay, eye: DVec3) -> (Vec<[f32; 3]>, [f32; 4], Vec<LineInstance>) {
    let hull = &h.hull;
    let rel = |i: usize| f32x3(hull.vertices[i] - eye);
    let tris = hull.faces.iter().flat_map(|f| f.map(rel)).collect();
    let facing = |f: usize| {
        let c = hull.faces[f]
            .iter()
            .map(|&i| hull.vertices[i])
            .sum::<DVec3>()
            / 3.0;
        hull.normal(f).dot(c - eye) < 0.0
    };
    let mut edges = Vec::new();
    for (n, ((a, b), [f, g])) in hull.edges().into_iter().enumerate() {
        if hull.normal(f).dot(hull.normal(g)) > 0.9999 {
            continue;
        }
        let front = facing(f) || facing(g);
        let [r, gc, bc] = h.color;
        edges.push(LineInstance {
            a: rel(a),
            b: rel(b),
            color: [r, gc, bc, if front { 0.85 } else { 0.4 }],
            style: [
                if front { 1.6 } else { 1.0 },
                if front { 5.0 } else { 0.0 },
                if front { 0.0 } else { 6.0 },
                hash01(n as u32, 0x0411),
            ],
        });
    }
    let [r, g, b] = h.color;
    (tris, [r, g, b, 0.13], edges)
}

/// Fit an orthographic sun shadow map around the boxes' bounding sphere. Everything is
/// camera-relative, so shadows are as stable far from the origin as near it.
fn shadow_params(boxes: &[BoxInstance]) -> Option<ShadowParams> {
    let first = boxes.first()?;
    // World half-extents of a rotated box: |R| · (size / 2).
    let half = |b: &BoxInstance| {
        let r = Mat3::from_quat(Quat::from_array(b.rotation));
        let h = Vec3::from(b.size) * 0.5;
        Vec3::new(
            r.row(0).abs().dot(h),
            r.row(1).abs().dot(h),
            r.row(2).abs().dot(h),
        )
    };
    let mut min = Vec3::from(first.offset) - half(first);
    let mut max = Vec3::from(first.offset) + half(first);
    for b in boxes {
        min = min.min(Vec3::from(b.offset) - half(b));
        max = max.max(Vec3::from(b.offset) + half(b));
    }
    let center = (min + max) * 0.5;
    let radius = ((max - min).length() * 0.5).max(1.0);
    let sun = SUN_DIRECTION.normalize();
    let up = if sun.z.abs() > 0.99 { Vec3::Y } else { Vec3::Z };
    let view = glam::camera::rh::view::look_to_mat4(center + sun * (2.0 * radius), -sun, up);
    // Deep enough for shadows that fall well beyond the bounds.
    let proj = glam::camera::rh::proj::directx::orthographic(
        -radius,
        radius,
        -radius,
        radius,
        0.0,
        8.0 * radius,
    );
    Some(ShadowParams {
        light_view_proj: proj * view,
        sun,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine_with(entities: Vec<Entity>, eye: DVec3) -> Engine {
        use basil_core::{CameraCommand, Command};
        let mut e = Engine::new();
        for c in [
            Command::SetViewport {
                width: 400.0,
                height: 300.0,
            },
            Command::Camera {
                command: CameraCommand::LookAt {
                    eye,
                    target: DVec3::ZERO,
                },
            },
            Command::UpsertEntities { entities },
        ] {
            e.dispatch(&c).unwrap();
        }
        e
    }

    #[test]
    fn a_selected_mesh_is_outlined_by_its_own_hull() {
        use basil_core::{CameraCommand, Command, Mesh};
        // A thin wedge, so its bounds are far from it on one side.
        let wedge = Mesh::new(
            vec![
                [-2.0, -0.5, -1.0],
                [2.0, -0.5, -1.0],
                [-2.0, -0.5, 1.0],
                [-2.0, 0.5, -1.0],
                [2.0, 0.5, -1.0],
                [-2.0, 0.5, 1.0],
            ],
            vec![
                [0, 1, 2],
                [3, 5, 4],
                [0, 3, 4],
                [0, 4, 1],
                [0, 2, 5],
                [0, 5, 3],
                [1, 4, 5],
                [1, 5, 2],
            ],
        )
        .unwrap();
        let mut entity = Entity::boxed(1, "w", DVec3::ZERO, wedge.size(), [1.0; 3]);
        entity.geometry = Geometry::Mesh(wedge.clone());
        entity.rotation = DQuat::from_rotation_z(0.4);
        let corners: Vec<DVec3> = wedge
            .positions()
            .iter()
            .map(|p| entity.rotation * DVec3::from(p.map(f64::from)))
            .collect();
        for parallel in [false, true] {
            let mut e = engine_with(vec![entity.clone()], DVec3::new(5.0, -6.0, 4.0));
            let command = CameraCommand::SetProjection { parallel };
            e.dispatch(&Command::Camera { command }).unwrap();
            let (obs, vp) = (e.observe(), e.viewport());
            let outline = hull_outline(&entity, &obs);
            assert!(outline.len() >= 4, "parallel {parallel}: {outline:?}");
            let screen = |p: DVec3| {
                let (x, y) = obs.project_to_screen(p, &vp).unwrap();
                glam::DVec2::new(x, y)
            };
            for (i, (a, b)) in outline.iter().enumerate() {
                assert!(
                    corners.iter().any(|c| c.distance(*a) < 1e-6),
                    "parallel {parallel}: the outline leaves the mesh at {a}"
                );
                let next = outline[(i + 1) % outline.len()].0;
                assert_eq!(*b, next, "parallel {parallel}: the outline is one loop");
                // Every corner is on the same side of each line, or on it.
                let (a, b) = (screen(*a), screen(*b));
                let sides = corners.iter().map(|c| (b - a).perp_dot(screen(*c) - a));
                let (low, high) = sides.fold((0.0, 0.0), |(low, high): (f64, f64), s| {
                    (low.min(s), high.max(s))
                });
                assert!(
                    low > -1e-6 || high < 1e-6,
                    "parallel {parallel}: a corner is outside the outline"
                );
            }
        }
    }

    #[test]
    fn a_selected_mesh_around_the_viewer_keeps_the_outline_of_its_bounds() {
        // Some of it is behind the viewer, where it has no place on screen.
        let sheet = basil_core::Mesh::new(
            vec![[-5.0, -5.0, 0.0], [5.0, -5.0, 0.0], [0.0, 5.0, 0.0]],
            vec![[0, 1, 2]],
        )
        .unwrap();
        let mut entity = Entity::boxed(1, "s", DVec3::ZERO, sheet.size(), [1.0; 3]);
        entity.geometry = Geometry::Mesh(sheet);
        let e = engine_with(vec![entity.clone()], DVec3::new(1.0, 0.0, 0.5));
        let mut bounds = entity.clone();
        bounds.geometry = Geometry::Box {
            size: entity.size(),
        };
        let obs = e.observe();
        assert_eq!(hull_outline(&entity, &obs), hull_outline(&bounds, &obs));
    }

    #[test]
    fn outlines_classify_edges_by_the_viewer() {
        // A unit cube seen from a corner: 3 faces visible, so 6 silhouette edges, 3 creases,
        // and 3 edges hidden by the cube itself.
        let cube = Entity::boxed(1, "c", DVec3::ZERO, DVec3::ONE, [1.0; 3]);
        let e = engine_with(vec![cube], DVec3::new(5.0, -6.0, 4.0));
        let inspect = FrameData::from_engine(&e, &FrameOptions::default());
        assert_eq!(
            inspect.edges.len(),
            9,
            "back edges are left out in inspect mode"
        );
        let widths: Vec<f32> = inspect.edges.iter().map(|l| l.style[0]).collect();
        let heavy = widths.iter().filter(|w| **w > 1.6).count();
        assert_eq!(heavy, 6, "silhouette edges are drawn heavier: {widths:?}");
        let wire = FrameData::from_engine(
            &e,
            &FrameOptions {
                mode: ViewMode::Wireframe,
                ..FrameOptions::default()
            },
        );
        assert_eq!(wire.edges.len(), 12);
        assert_eq!(wire.hidden_edges.len(), 12);
        assert!(
            wire.hidden_edges.iter().all(|l| l.style[2] > 0.0),
            "hidden lines are dashed"
        );
    }

    #[test]
    fn close_strokes_get_a_finer_pen() {
        // A 10 m plate, 5 cm thick, seen from 40 m: its thickness is a couple of pixels on
        // screen. Edges along that thin face are drawn fine, light and without overshoot; the
        // edges across the broad top keep the full pen.
        let plate = Entity::boxed(1, "p", DVec3::ZERO, DVec3::new(10.0, 10.0, 0.05), [1.0; 3]);
        let e = engine_with(vec![plate], DVec3::new(25.0, -25.0, 20.0));
        let f = FrameData::from_engine(&e, &FrameOptions::default());
        let (fine, full): (Vec<&LineInstance>, Vec<&LineInstance>) =
            f.edges.iter().partition(|l| {
                // Thin-face edges run horizontally and come in pairs 5 cm apart.
                let (a, b) = (glam::Vec3::from(l.a), glam::Vec3::from(l.b));
                (a - b).z.abs() < 1e-3
                    && f.edges.iter().any(|m| {
                        let (c, d) = (glam::Vec3::from(m.a), glam::Vec3::from(m.b));
                        (a.z - c.z).abs() > 0.01
                            && ((a.x - c.x).abs()
                                + (a.y - c.y).abs()
                                + (b.x - d.x).abs()
                                + (b.y - d.y).abs())
                                < 1e-3
                    })
            });
        assert!(!fine.is_empty() && !full.is_empty());
        for l in &fine {
            assert!(
                l.style[0] < 1.0 && l.style[1] < 0.5,
                "thin-face stroke {:?}",
                l.style
            );
        }
        assert!(
            full.iter().any(|l| l.style[0] > 1.6),
            "the outline keeps its weight"
        );
    }

    #[test]
    fn hand_drawn_variation_is_stable() {
        // The same entity seen from the same place gets the same strokes, wherever it is.
        let at = |offset: DVec3| {
            let cube = Entity::boxed(7, "c", offset, DVec3::splat(2.0), [1.0; 3]);
            FrameData::from_engine(
                &engine_with(vec![cube], offset + DVec3::new(6.0, -8.0, 5.0)),
                &FrameOptions::default(),
            )
        };
        let (a, b) = (at(DVec3::ZERO), at(DVec3::new(5.0e6, -5.0e6, 10.0)));
        assert_eq!(a.edges.len(), b.edges.len());
        for (x, y) in a.edges.iter().zip(&b.edges) {
            assert_eq!(x.style, y.style);
            for i in 0..3 {
                assert!((x.a[i] - y.a[i]).abs() < 1e-3 && (x.b[i] - y.b[i]).abs() < 1e-3);
            }
        }
        assert_eq!(a.boxes[0].extra, b.boxes[0].extra);
    }

    #[test]
    fn elements_of_one_shape_are_drawn_together() {
        use basil_core::{Appearance, Geometry, Mesh};
        let shape = |height: f32| {
            let corners = vec![
                [-1.0, 0.0, -height],
                [1.0, 0.0, -height],
                [0.0, 0.0, height],
            ];
            Geometry::Mesh(Mesh::new(corners, vec![[0, 1, 2]]).unwrap())
        };
        let (gable, tall) = (shape(1.0), shape(2.0));
        let glass = Some(Appearance::glass([0.5; 3], 0.2));
        // North of the origin by `y`, away from the viewer.
        let at = |id: u32, y: f64, geometry: Option<&Geometry>, appearance| {
            let e = Entity::boxed(id, "e", DVec3::new(0.0, y, 0.0), DVec3::ONE, [1.0; 3]);
            Entity {
                geometry: geometry.unwrap_or(&e.geometry).clone(),
                appearance,
                ..e
            }
        };
        let e = engine_with(
            vec![
                at(1, 0.0, Some(&gable), None),
                at(2, 1.0, None, None),
                at(3, 2.0, Some(&tall), None),
                at(4, 3.0, Some(&gable), None),
                at(5, 4.0, Some(&gable), glass),
                at(6, 5.0, None, glass),
                at(7, 6.0, Some(&gable), glass),
                at(8, 7.0, Some(&gable), glass),
            ],
            DVec3::new(0.0, -20.0, 0.0),
        );
        let f = FrameData::from_engine(&e, &FrameOptions::default());
        let runs = |s: &Solids| -> Vec<(Option<f64>, u32)> {
            s.runs
                .iter()
                .map(|r| (r.mesh.as_ref().map(|m| m.size().z), r.count))
                .collect()
        };
        assert_eq!(
            runs(&f.boxes),
            [(Some(2.0), 2), (None, 1), (Some(4.0), 1)],
            "one run for each shape"
        );
        let north: Vec<f32> = f.boxes.iter().map(|b| b.offset[1] - 20.0).collect();
        assert_eq!(
            north,
            [0.0, 3.0, 1.0, 2.0],
            "each run holds its own elements"
        );
        // Glass is blended, so it stays in order, farthest first, whatever the shapes.
        let north: Vec<f32> = f.glass.iter().map(|b| b.offset[1] - 20.0).collect();
        assert_eq!(north, [7.0, 6.0, 5.0, 4.0]);
        assert_eq!(runs(&f.glass), [(Some(2.0), 2), (None, 1), (Some(2.0), 1)]);
    }

    #[test]
    fn modes_cycle_both_ways() {
        for m in ViewMode::ALL {
            assert_eq!(m.next().prev(), m);
        }
        assert_eq!(ViewMode::Render.next(), ViewMode::Wireframe);
    }

    #[test]
    fn shadow_frustum_contains_boxes() {
        let b = BoxInstance {
            offset: [5.0, -3.0, 2.0],
            size: [4.0, 4.0, 30.0],
            color: [1.0; 3],
            surface: DEFAULT_SURFACE,
            rotation: [0.0, 0.0, 0.0, 1.0],
            extra: [0.0, 0.0, 1.0, 0.0],
        };
        let s = shadow_params(&[b]).unwrap();
        for corner in [[3.0, -5.0, -13.0], [7.0, -1.0, 17.0], [3.0, -1.0, 17.0]] {
            let p = s.light_view_proj.project_point3(Vec3::from(corner));
            assert!(
                p.x.abs() <= 1.0 && p.y.abs() <= 1.0 && (0.0..=1.0).contains(&p.z),
                "{corner:?} -> {p:?}"
            );
        }
    }
}
