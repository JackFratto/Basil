//! Turning engine state into backend-neutral, **camera-relative f32** frame data.
//!
//! This is the only place where world-space f64 becomes GPU f32. Each position is converted
//! *after* subtracting the eye in f64, so geometry near the camera keeps full precision even
//! at survey-scale coordinates (REN-003).

use crate::theme::Palette;
use basil_core::sketch::FlatTri;
use basil_core::{
    CameraModel, CameraObservation, Engine, Entity, EntityId, Geometry, Viewport, props,
};
use bytemuck::{Pod, Zeroable};
use glam::{DMat4, DQuat, DVec3, Mat3, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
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
/// instead (see [`ColorBy::status`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, TS)]
pub struct ColorBy {
    /// Property key to read, or [`ColorBy::STATUS`].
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

/// Per-box instance data (matches the vertex layout in `shaders.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct BoxInstance {
    /// Box center relative to the eye (meters).
    pub offset: [f32; 3],
    pub size: [f32; 3],
    /// sRGB color.
    pub color: [f32; 3],
    /// `[roughness, metallic]` for lit rendering.
    pub surface: [f32; 2],
    /// Orientation, unit quaternion `[x, y, z, w]`.
    pub rotation: [f32; 4],
    /// `[seed, emphasis, opacity, 0]`: a stable per-entity random seed in 0..1 (for hand-drawn
    /// variation that doesn't swim as the camera moves); an emphasis the shaders can wash
    /// in (0: selection and hover are drawn in ink instead, see `Palette::highlight`); and 1 for
    /// opaque, less for glass.
    pub extra: [f32; 4],
}

/// A vertex of the flat overlay ("sketch"): camera-relative position and sRGB + opacity.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct SketchVertex {
    pub pos: [f32; 3],
    pub color: [f32; 4],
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
/// Height between the terrain's levels (meters): the thickness of each sheet of card the
/// terrain is drawn as, like an architect's site model.
pub const LEVEL_INTERVAL: f64 = 0.5;
/// The board the site is cut from (sRGB). Drawn ground ([`basil_core::Landform`]) has its own.
pub const SITE_COLOR: [f32; 3] = [0.90, 0.89, 0.86];

/// A vertex of the terrain mesh, relative to [`TerrainMesh::origin`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct TerrainVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    /// sRGB.
    pub color: [f32; 3],
    /// On a sheet's top: the surface's own height here (relative to the origin), which rises
    /// toward the next sheet's edge, so the step above can shade the sheet it stands on. On a
    /// side: its own height.
    pub ground: f32,
}

/// The terrain as triangles for the GPU, built once each time it changes and shared between
/// frames: a model in card. Positions are relative to [`TerrainMesh::origin`] in f32 (ADR 0003),
/// so they stay exact at survey coordinates; the frame places the mesh relative to the eye.
///
/// Each level ([`LEVEL_INTERVAL`]) is a flat sheet covering everywhere the surface
/// ([`basil_core::Terrain::height_at`]) reaches it, with a vertical edge one sheet thick along
/// its outline, where the ground steps down to the sheet below. The site sits on a board one
/// sheet thick. Each landform is a stack of sheets cut to its outline, from the site up to its
/// top, in its own color.
#[derive(Clone, Debug, PartialEq)]
pub struct TerrainMesh {
    /// The world position of the vertices' zero: the grid's south-west corner, at the bottom of
    /// the board (a whole number of levels).
    pub origin: DVec3,
    /// Extent east and north from the origin (meters).
    pub size: [f32; 2],
    pub vertices: Vec<TerrainVertex>,
    pub indices: Vec<u32>,
}

/// A plan point with the surface's height there.
#[derive(Clone, Copy)]
struct Node {
    x: f64,
    y: f64,
    h: f64,
}

struct MeshBuilder {
    origin: DVec3,
    vertices: Vec<TerrainVertex>,
    indices: Vec<u32>,
}

impl MeshBuilder {
    fn vertex(&mut self, x: f64, y: f64, z: f64, normal: DVec3, color: [f32; 3], ground: f64) {
        let o = self.origin;
        self.vertices.push(TerrainVertex {
            pos: [(x - o.x) as f32, (y - o.y) as f32, (z - o.z) as f32],
            normal: f32x3(normal),
            color,
            ground: (ground - o.z) as f32,
        });
    }

    /// A flat polygon at height `z` (a fan, so convex), each corner's surface height its `h`.
    fn top(&mut self, poly: &[Node], z: f64, color: [f32; 3]) {
        if poly.len() < 3 {
            return;
        }
        let first = self.vertices.len() as u32;
        for p in poly {
            self.vertex(p.x, p.y, z, DVec3::Z, color, p.h);
        }
        for k in 1..poly.len() as u32 - 1 {
            self.indices.extend([first, first + k, first + k + 1]);
        }
    }

    /// A vertical face from `a` to `b` (plan), between heights `z0` and `z1`, facing `out`.
    fn side(&mut self, a: [f64; 2], b: [f64; 2], z0: f64, z1: f64, out: DVec3, color: [f32; 3]) {
        if z1 <= z0 || (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9 {
            return;
        }
        let first = self.vertices.len() as u32;
        for (p, z) in [(a, z0), (b, z0), (b, z1), (a, z1)] {
            self.vertex(p[0], p[1], z, out, color, z);
        }
        self.indices
            .extend([first, first + 1, first + 2, first, first + 2, first + 3]);
    }
}

/// `h` down to its level (a multiple of [`LEVEL_INTERVAL`]).
fn level_of(h: f64) -> f64 {
    (h / LEVEL_INTERVAL).floor() * LEVEL_INTERVAL
}

/// The part of triangle `tri` where the surface is at `level` or above (convex, in order).
fn clip_above(tri: &[Node; 3], level: f64) -> Vec<Node> {
    let mut out = Vec::with_capacity(4);
    for i in 0..3 {
        let (a, b) = (tri[i], tri[(i + 1) % 3]);
        if a.h >= level {
            out.push(a);
        }
        if (a.h >= level) != (b.h >= level) {
            let t = (level - a.h) / (b.h - a.h);
            out.push(Node {
                x: a.x + (b.x - a.x) * t,
                y: a.y + (b.y - a.y) * t,
                h: level,
            });
        }
    }
    out
}

impl TerrainMesh {
    pub fn build(t: &basil_core::Terrain) -> TerrainMesh {
        let lowest = t.heights.iter().copied().fold(f64::INFINITY, f64::min);
        let ground_level = level_of(lowest);
        let board = ground_level - LEVEL_INTERVAL;
        let [x0, y0, x1, y1] = t.extent();
        let mut m = MeshBuilder {
            origin: DVec3::new(t.origin[0], t.origin[1], board),
            vertices: Vec::new(),
            indices: Vec::new(),
        };
        let node = |c: u32, r: u32| {
            let p = t.node(c, r);
            Node {
                x: p.x,
                y: p.y,
                h: p.z,
            }
        };
        // Each cell's two triangles (as the surface splits them): a sheet's top for every level
        // they reach, and an edge wherever the surface steps down past a level inside them.
        for r in 0..t.rows - 1 {
            for c in 0..t.columns - 1 {
                let (n00, n10) = (node(c, r), node(c + 1, r));
                let (n01, n11) = (node(c, r + 1), node(c + 1, r + 1));
                for tri in [[n00, n10, n11], [n00, n11, n01]] {
                    let lo = tri.iter().map(|n| n.h).fold(f64::INFINITY, f64::min);
                    let hi = tri.iter().map(|n| n.h).fold(f64::NEG_INFINITY, f64::max);
                    // Downhill, across the triangle: where its edges face.
                    let e1 = DVec3::new(
                        tri[1].x - tri[0].x,
                        tri[1].y - tri[0].y,
                        tri[1].h - tri[0].h,
                    );
                    let e2 = DVec3::new(
                        tri[2].x - tri[0].x,
                        tri[2].y - tri[0].y,
                        tri[2].h - tri[0].h,
                    );
                    let n = e1.cross(e2);
                    let downhill = DVec3::new(n.x, n.y, 0.0).normalize_or_zero()
                        * if n.z < 0.0 { -1.0 } else { 1.0 };
                    let mut level = level_of(lo);
                    while level <= hi + 1e-9 {
                        let above = clip_above(&tri, level);
                        m.top(&above, level, SITE_COLOR);
                        if lo < level && downhill != DVec3::ZERO {
                            // The step: the crossings of this level on the triangle's edges.
                            let cross: Vec<[f64; 2]> = (0..3)
                                .filter_map(|i| {
                                    let (a, b) = (tri[i], tri[(i + 1) % 3]);
                                    ((a.h >= level) != (b.h >= level)).then(|| {
                                        let s = (level - a.h) / (b.h - a.h);
                                        [a.x + (b.x - a.x) * s, a.y + (b.y - a.y) * s]
                                    })
                                })
                                .collect();
                            if let [a, b] = cross[..] {
                                m.side(a, b, level - LEVEL_INTERVAL, level, downhill, SITE_COLOR);
                            }
                        }
                        level += LEVEL_INTERVAL;
                    }
                }
            }
        }
        // Around the site: the edge of every sheet that reaches it, down to the board.
        let (cols, rows) = (t.columns - 1, t.rows - 1);
        let edges = (0..cols)
            .map(|c| ((c, 0), (c + 1, 0), -DVec3::Y))
            .chain((0..cols).map(|c| ((c, rows), (c + 1, rows), DVec3::Y)))
            .chain((0..rows).map(|r| ((0, r), (0, r + 1), -DVec3::X)))
            .chain((0..rows).map(|r| ((cols, r), (cols, r + 1), DVec3::X)));
        for ((ca, ra), (cb, rb), out) in edges {
            let (a, b) = (node(ca, ra), node(cb, rb));
            let mut level = ground_level;
            while level <= a.h.max(b.h) + 1e-9 {
                // The stretch of this edge at or above the level.
                let at = |s: f64| [a.x + (b.x - a.x) * s, a.y + (b.y - a.y) * s];
                let cut = (level - a.h) / (b.h - a.h);
                let (from, to) = match (a.h >= level, b.h >= level) {
                    (true, true) => (0.0, 1.0),
                    (true, false) => (0.0, cut),
                    (false, true) => (cut, 1.0),
                    (false, false) => (0.0, 0.0),
                };
                m.side(
                    at(from),
                    at(to),
                    level - LEVEL_INTERVAL,
                    level,
                    out,
                    SITE_COLOR,
                );
                level += LEVEL_INTERVAL;
            }
        }
        // Drawn ground: a stack of sheets cut to each outline, from the site under it up.
        for l in &t.landforms {
            let mut poly = l.outline();
            if basil_core::outline::signed_area2(&poly) < 0.0 {
                poly.reverse();
            }
            let tris = basil_core::outline::triangulate(&poly);
            let under = poly
                .iter()
                .filter_map(|p| t.height_at(p[0], p[1]))
                .fold(f64::INFINITY, f64::min);
            let from = if under.is_finite() {
                level_of(under).min(l.top)
            } else {
                l.top - LEVEL_INTERVAL
            };
            let first = m.vertices.len() as u32;
            for p in &poly {
                m.vertex(p[0], p[1], l.top, DVec3::Z, l.color, l.top);
            }
            for tri in tris {
                m.indices.extend(tri.map(|i| first + i as u32));
            }
            for i in 0..poly.len() {
                let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                // Counter-clockwise: outward is to the right of each edge.
                let out = DVec3::new(b[1] - a[1], a[0] - b[0], 0.0).normalize_or_zero();
                m.side(a, b, from, l.top, out, l.color);
            }
        }
        TerrainMesh {
            origin: m.origin,
            size: [(x1 - x0) as f32, (y1 - y0) as f32],
            vertices: m.vertices,
            indices: m.indices,
        }
    }
}

/// The terrain in one frame.
#[derive(Clone, Debug, PartialEq)]
pub struct TerrainDraw {
    pub mesh: Arc<TerrainMesh>,
    /// The mesh origin relative to the eye.
    pub offset: [f32; 3],
    /// `[interval, phase, 0, 0]` (meters): the level interval, and the mesh origin's height
    /// modulo it, so sheet edges land on absolute elevations.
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
    /// Entities that exist now: solid boxes, or wireframe boxes in [`ViewMode::Wireframe`].
    pub boxes: Vec<BoxInstance>,
    /// Entities that exist now and are see-through ([`Appearance::opacity`] below 1), farthest
    /// first: drawn translucent after everything opaque, hiding nothing behind them.
    ///
    /// [`Appearance::opacity`]: basil_core::Appearance::opacity
    pub glass: Vec<BoxInstance>,
    /// [`ViewMode::Inspect`] only: entities that don't exist now, drawn translucent.
    pub ghosts: Vec<BoxInstance>,
    /// Drawn last, always on top (tool handles).
    pub overlay: Vec<BoxInstance>,
    /// Ink outlines of `boxes`, depth-tested (hidden lines removed).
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
    /// Flat triangles drawn last, unlit and on top of everything (tool handles, snap markers,
    /// placement previews): layer by layer, farthest triangle first within each layer.
    pub sketch: Vec<SketchVertex>,
    /// [`ViewMode::Wireframe`] only: fill faces translucently in the box color.
    pub wire_fill: bool,
    pub grid: Option<GridParams>,
    /// The site's ground, drawn topographically (see [`TerrainMesh`]).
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

fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The outline of `e`'s convex hull on screen: its silhouette edges (one face toward the viewer,
/// one away), world-space. In a perspective view a face is toward the viewer when the eye is in
/// front of it (none is, with the eye inside); in a parallel view, when it faces the view
/// direction.
pub fn hull_outline(e: &Entity, obs: &CameraObservation) -> Vec<(DVec3, DVec3)> {
    let Geometry::Box { size } = e.geometry;
    let h = size * 0.5;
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
    let mut out = Vec::new();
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
    out
}

/// The 12 edges of `e` as ink strokes, camera-relative.
///
/// Pen weight follows the size of the feature drawn, as in a hand drawing: an edge whose
/// neighbouring parallel edge is only a few pixels away on screen (a pipe, a slab edge, a column
/// far off) gets a finer, lighter stroke without overshoot, so close lines never merge into a
/// dark band.
fn box_edges(
    e: &Entity,
    obs: &CameraObservation,
    vp: &Viewport,
    pen: Pen,
    out: &mut Vec<LineInstance>,
) {
    let eye = obs.eye;
    let Geometry::Box { size } = e.geometry;
    let h = size * 0.5;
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

            let r = hash01(e.id.0, index);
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
                    pen.overshoot * (0.35 + 0.65 * hash01(index, e.id.0)) * fine,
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
        let instance = |e: &Entity| {
            let Geometry::Box { size } = e.geometry;
            let surface = match mode {
                ViewMode::Render => e
                    .appearance
                    .map_or(DEFAULT_SURFACE, |a| [a.roughness, a.metallic]),
                _ => DEFAULT_SURFACE,
            };
            let color = base_color(e);
            BoxInstance {
                offset: f32x3(e.origin - eye),
                size: f32x3(size),
                color,
                surface,
                rotation: f32q(e.rotation),
                extra: [hash01(e.id.0, 0x5eed), emphasis(e), opacity(e), 0.0],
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
        let mut glass = Vec::new();
        let mut boxes = Vec::new();
        let mut ghosts = Vec::new();
        let mut edges = Vec::new();
        let mut hidden_edges = Vec::new();
        let mut ghost_edges = Vec::new();
        for e in engine.scene().entities() {
            if engine.is_hidden(e.id) {
                continue;
            }
            if e.lifespan.contains(t) {
                let see_through = opacity(e) < 1.0;
                if see_through {
                    glass.push(instance(e));
                } else {
                    boxes.push(instance(e));
                }
                let mut pen = pen_for(e);
                // Glass shows its far edges too.
                pen.back_edges |= see_through;
                box_edges(e, &obs, &viewport, pen, &mut edges);
                if mode == ViewMode::Wireframe {
                    let hidden = Pen {
                        alpha: 0.38,
                        silhouette: 1.0,
                        crease: 1.0,
                        overshoot: 0.0,
                        dash: 7.0,
                        ..pen
                    };
                    box_edges(e, &obs, &viewport, hidden, &mut hidden_edges);
                }
            } else if mode == ViewMode::Inspect {
                ghosts.push(instance(e));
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
                box_edges(e, &obs, &viewport, pen, &mut ghost_edges);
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
        glass.sort_by(|a, b| depth(b).total_cmp(&depth(a)));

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
        for id in &options.highlight {
            let Some(e) = engine.scene().get(*id) else {
                continue;
            };
            if engine.is_hidden(e.id) || !(e.lifespan.contains(t) || mode == ViewMode::Inspect) {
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
            wire_fill: mode == ViewMode::Wireframe && options.color_by.is_some(),
            grid,
            terrain: options.terrain.as_ref().map(|mesh| TerrainDraw {
                offset: f32x3(mesh.origin - eye),
                levels: [
                    LEVEL_INTERVAL as f32,
                    // Sheet edges land on absolute elevations at any coordinates: the mesh's
                    // heights are relative to its origin, whose own height is reduced modulo
                    // the interval here, in f64.
                    mesh.origin.z.rem_euclid(LEVEL_INTERVAL) as f32,
                    0.0,
                    0.0,
                ],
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
