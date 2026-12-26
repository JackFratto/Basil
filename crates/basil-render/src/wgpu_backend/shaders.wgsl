// Basil scene shaders: every view mode is a drawing on paper. Every position is
// camera-relative (the eye is at the origin), in meters, with a Z-up world orientation.
//
// - Paper: the theme's sheet (pure white, natural paper, or dark), with as much fine tooth,
//   fibers and soft tone variation as the theme gives it, fixed to the screen (the sheet doesn't
//   move; the drawing does).
// - Faces: washes of pigment multiplied into the paper (or, on a dark sheet, laid on a light
//   base), blotchy like marker or watercolor, with pigment pooling at the borders. Variation lives
//   in object space, so it doesn't swim.
// - Outlines: screen-space ink strokes (see `vs_line`) that vary in weight, drift slightly, and
//   overshoot the corners.
// - Shade and shadow (render mode): pencil hatching.

struct Globals {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    cam_forward: vec4<f32>,
    cam_right: vec4<f32>,
    cam_up: vec4<f32>,
    // xy: eye position modulo the major spacing; z: minor spacing; w: eye height above z = 0
    grid_a: vec4<f32>,
    // xy: world origin relative to the eye; z: fade distance; w: quad half-extent
    grid_b: vec4<f32>,
    // x: minor-line LOD fade
    grid_c: vec4<f32>,
    // xyz: pivot relative to the eye; w: half-size in world units
    marker: vec4<f32>,
    // x, y: target size in px; z: 1 if the shader must sRGB-encode its output; w: physical
    // pixels per logical pixel
    target_info: vec4<f32>,
    // xyz: unit direction toward the sun; w: 1 if the shadow map is valid
    sun: vec4<f32>,
    // x: ground/eye height (render mode); y: ground quad half-extent; z: 1 = wireframe washes
    // every face (color by property)
    scene: vec4<f32>,
    // rgb: paper color (sRGB); a: how much grain it shows (1 drawing paper, 0 flat)
    paper: vec4<f32>,
    // rgb: hull wash color (sRGB); a: opacity
    hull: vec4<f32>,
    // Lines hidden behind something: opacity, width, overshoot and dash period (logical px)
    hidden_pen: vec4<f32>,
    // xyz: terrain mesh origin relative to the eye; w: 1 if there is a terrain
    terrain_a: vec4<f32>,
    // x: level interval; y: the mesh origin's height modulo it (so sheet edges sit on
    // absolute elevations)
    terrain_b: vec4<f32>,
    // xy: the mesh's extent east and north
    terrain_c: vec4<f32>,
    // rgb: ink for hatching and the marker (sRGB)
    ink: vec4<f32>,
    // rgb: what face colors are laid on (sRGB); a: 1 to use it, 0 to multiply into the paper
    pigment_base: vec4<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;
// Mesh elements: where each one is and how it looks (`Element` in shapes.rs).
@group(0) @binding(1) var elements: texture_2d<f32>;
// Render mode only.
@group(1) @binding(0) var shadow_map: texture_depth_2d;
@group(1) @binding(1) var shadow_sampler: sampler_comparison;

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + vec3(0.055)) / 1.055, vec3(2.4));
    return select(hi, lo, c <= vec3(0.04045));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3(1.0 / 2.4)) - vec3(0.055);
    return select(hi, lo, c <= vec3(0.0031308));
}

fn emit(c: vec3<f32>, a: f32) -> vec4<f32> {
    if g.target_info.z > 0.5 {
        return vec4(linear_to_srgb(c), a);
    }
    return vec4(c, a);
}

/// Rotate `v` by unit quaternion `q` (xyz = vector part, w = scalar).
fn rotate(q: vec4<f32>, v: vec3<f32>) -> vec3<f32> {
    let t = 2.0 * cross(q.xyz, v);
    return v + q.w * t + cross(q.xyz, t);
}

fn quad_corner(vi: u32) -> vec2<f32> {
    var corners = array<vec2<f32>, 6>(
        vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0),
        vec2(-1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0),
    );
    return corners[vi];
}

// ------------------------------------------------------------------ noise

fn hash21(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3(p.x, p.y, p.x) * 0.1031);
    p3 = p3 + vec3(dot(p3, p3.yzx + vec3(33.33)));
    return fract((p3.x + p3.y) * p3.z);
}

fn hash31(p: vec3<f32>) -> f32 {
    var p3 = fract(p * 0.1031);
    p3 = p3 + vec3(dot(p3, p3.zyx + vec3(31.32)));
    return fract((p3.x + p3.y) * p3.z);
}

fn noise1(x: f32) -> f32 {
    let i = floor(x);
    let f = fract(x);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(hash21(vec2(i, 0.0)), hash21(vec2(i + 1.0, 0.0)), u);
}

fn noise2(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2(1.0, 0.0));
    let c = hash21(i + vec2(0.0, 1.0));
    let d = hash21(i + vec2(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let n000 = hash31(i);
    let n100 = hash31(i + vec3(1.0, 0.0, 0.0));
    let n010 = hash31(i + vec3(0.0, 1.0, 0.0));
    let n110 = hash31(i + vec3(1.0, 1.0, 0.0));
    let n001 = hash31(i + vec3(0.0, 0.0, 1.0));
    let n101 = hash31(i + vec3(1.0, 0.0, 1.0));
    let n011 = hash31(i + vec3(0.0, 1.0, 1.0));
    let n111 = hash31(i + vec3(1.0, 1.0, 1.0));
    let x00 = mix(n000, n100, u.x);
    let x10 = mix(n010, n110, u.x);
    let x01 = mix(n001, n101, u.x);
    let x11 = mix(n011, n111, u.x);
    return mix(mix(x00, x10, u.y), mix(x01, x11, u.y), u.z);
}

// ------------------------------------------------------------------ paper, wash, hatching

/// Brightness variation of the sheet at a framebuffer position (about ±6%).
fn paper_grain(frag: vec2<f32>) -> f32 {
    let p = frag / g.target_info.w; // logical pixels
    let tooth = noise2(p * 0.9) - 0.5;
    let fiber = noise2(vec2(p.x * 0.09 + p.y * 0.03, p.y * 0.6)) - 0.5;
    let cloud = noise2(p * 0.008) * 0.6 + noise2(p * 0.021) * 0.4 - 0.5;
    return 1.0 + (tooth * 0.05 + fiber * 0.03 + cloud * 0.05) * g.paper.a;
}

fn paper(frag: vec2<f32>) -> vec3<f32> {
    return srgb_to_linear(g.paper.rgb) * paper_grain(frag);
}

/// A wash of `pigment` (sRGB) over the paper: blotchy, pooling toward the face borders.
fn wash(frag: vec2<f32>, local: vec3<f32>, size: vec3<f32>, lnormal: vec3<f32>, pigment: vec3<f32>, strength: f32, seed: f32) -> vec3<f32> {
    let wp = (local + vec3(0.5)) * size; // meters from the box's min corner
    let blot = noise3(wp * 0.45 + vec3(seed * 91.0)) * 0.6 + noise3(wp * 1.7 + vec3(seed * 37.0)) * 0.4;
    // Distance (physical px) to the borders of this face: only the two in-face axes count.
    let dist = min(wp, size - wp);
    let per_px = max(fwidth(wp), vec3(1e-6));
    let dpx = dist / per_px + abs(lnormal) * 1e6;
    let border = min(min(dpx.x, dpx.y), dpx.z);
    let pool = 1.0 - smoothstep(0.0, 7.0 * g.target_info.w, border);
    let s = clamp(strength * (0.78 + 0.44 * blot) + pool * 0.12, 0.0, 1.0);
    let sheet = paper(frag);
    let base = mix(sheet, srgb_to_linear(g.pigment_base.rgb), g.pigment_base.a);
    return mix(sheet, base * srgb_to_linear(pigment), s);
}

/// Marker-style shading by face orientation: tops light, sides in two darker tones.
fn marker_tone(n: vec3<f32>) -> f32 {
    let l = normalize(vec3(0.35, 0.55, 0.76));
    return mix(0.74, 1.0, smoothstep(-0.6, 0.8, dot(n, l)));
}

/// Wash strength by emphasis (0 normal, 1 hovered, 2 selected).
fn emphasis_strength(e: f32, normal: f32) -> f32 {
    return select(select(normal, normal + 0.12, e > 0.5), 0.86, e > 1.5);
}

/// Pencil hatching coverage (0..1) for a darkness in 0..1: diagonal strokes that thicken, then
/// cross-hatch, as it gets darker.
fn hatch(frag: vec2<f32>, darkness: f32) -> f32 {
    let p = frag / g.target_info.w;
    let spacing = 4.5;
    let drift = (noise2(p * 0.05) - 0.5) * 1.5;
    let u = (p.x + p.y) * 0.70710678 + drift;
    let d1 = abs(fract(u / spacing) - 0.5) * spacing;
    let w1 = 0.35 + darkness * 1.1;
    var ink = 1.0 - smoothstep(w1 - 0.5, w1 + 0.5, d1);
    let v = (p.x - p.y) * 0.70710678 - drift;
    let d2 = abs(fract(v / spacing) - 0.5) * spacing;
    let w2 = max(darkness - 0.55, 0.0) * 2.0;
    let cross_ink = (1.0 - smoothstep(w2 - 0.5, w2 + 0.5, d2)) * step(0.001, w2);
    ink = max(ink, cross_ink);
    let pressure = 0.7 + 0.3 * noise2(p * 0.11 + vec2(7.0, 3.0));
    return ink * pressure * smoothstep(0.02, 0.2, darkness);
}

// ------------------------------------------------------------------ boxes and meshes (instanced)

struct BoxIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) offset: vec3<f32>,
    @location(3) size: vec3<f32>,
    @location(4) color: vec3<f32>,
    @location(5) surface: vec2<f32>,
    @location(6) rotation: vec4<f32>,
    // x: per-entity seed; y: emphasis (0 normal, 1 hovered, 2 selected); z: opacity; w: 1 for
    // a mesh, whose vertices are in meters (a box's are shares of its size)
    @location(7) extra: vec4<f32>,
};

struct BoxOut {
    // Wireframe mode draws faces twice, for their depth and then for their fill, which shows only
    // where both depths are equal. Without `@invariant` a GPU may work them out a little
    // differently in each pipeline (Metal does, for a mesh that many elements share), and the
    // fill has holes.
    @builtin(position) @invariant clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) local: vec3<f32>,
    @location(3) size: vec3<f32>,
    @location(4) rel: vec3<f32>,
    @location(5) surface: vec2<f32>,
    // Face normal in the box's own frame.
    @location(6) lnormal: vec3<f32>,
    @location(7) @interpolate(flat) extra: vec4<f32>,
};

/// The vertex in meters from the element's center, along its own axes.
fn own_position(in: BoxIn) -> vec3<f32> {
    return select(in.pos * in.size, in.pos, in.extra.w > 0.5);
}

/// The surface's normal on the side the viewer sees: a mesh may be seen from behind.
fn facing_normal(in: BoxOut, front: bool) -> vec3<f32> {
    return normalize(select(-in.normal, in.normal, front));
}

@vertex
fn vs_box(in: BoxIn) -> BoxOut {
    return place(in);
}

fn place(in: BoxIn) -> BoxOut {
    var out: BoxOut;
    let own = own_position(in);
    let rel = in.offset + rotate(in.rotation, own);
    out.clip = g.view_proj * vec4(rel, 1.0);
    out.normal = rotate(in.rotation, in.normal);
    out.lnormal = in.normal;
    out.color = in.color;
    // (A flat mesh has no size along one of its axes.)
    out.local = select(in.pos, own / max(in.size, vec3(1e-9)), in.extra.w > 0.5);
    out.size = in.size;
    out.rel = rel;
    out.surface = in.surface;
    out.extra = in.extra;
    return out;
}

// Meshes merged into one buffer: each vertex names its element, which the table describes.
struct MergedIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) element: u32,
};

const OPAQUE: f32 = 1.0;
const GHOST: f32 = 2.0;

/// The texel after `skip` others of an element in the table.
fn element_texel(element: u32, skip: i32) -> vec4<f32> {
    let row = i32(element / 256u);
    return textureLoad(elements, vec2(i32(element % 256u) * 8 + skip, row), 0);
}

/// Whether an element is drawn in this frame as `kind`.
fn is_drawn(element: u32, kind: f32) -> bool {
    return abs(element_texel(element, 4).w - kind) < 0.5;
}

/// The vertex as if its element were an instance.
fn unmerge(in: MergedIn) -> BoxIn {
    let a = element_texel(in.element, 0);
    let b = element_texel(in.element, 1);
    let c = element_texel(in.element, 2);
    let d = element_texel(in.element, 3);
    let e = element_texel(in.element, 4);
    var out: BoxIn;
    out.pos = in.pos;
    out.normal = in.normal;
    out.offset = a.xyz;
    out.size = vec3(a.w, b.xy);
    out.color = vec3(b.zw, c.x);
    out.surface = c.yz;
    out.rotation = vec4(c.w, d.xyz);
    out.extra = vec4(d.w, e.xyz);
    return out;
}

fn place_merged(in: MergedIn, kind: f32) -> BoxOut {
    if !is_drawn(in.element, kind) {
        // All of a triangle's corners at one point: nothing is drawn.
        var none: BoxOut;
        none.clip = vec4(0.0, 0.0, -1.0, 1.0);
        return none;
    }
    return place(unmerge(in));
}

@vertex
fn vs_merged(in: MergedIn) -> BoxOut {
    return place_merged(in, OPAQUE);
}

@vertex
fn vs_merged_ghost(in: MergedIn) -> BoxOut {
    return place_merged(in, GHOST);
}

// Inspect mode: a wash of each entity's display color, shaded like a marker drawing.
@fragment
fn fs_box(in: BoxOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let n = facing_normal(in, front);
    let strength = emphasis_strength(in.extra.y, 0.5);
    let c = wash(in.clip.xy, in.local, in.size, in.lnormal, in.color, strength, in.extra.x);
    return emit(c * marker_tone(n), 1.0);
}

// Inspect mode: entities that don't exist at the current time, as the faintest wash.
@fragment
fn fs_ghost(in: BoxOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let a = select(0.09, 0.3, in.extra.y > 0.5);
    return emit(srgb_to_linear(in.color) * marker_tone(n), a);
}

// Wireframe mode: a translucent wash colored by component on the nearest faces (with a
// coloring; plain wireframe is lines only).
@fragment
fn fs_fill(in: BoxOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let n = facing_normal(in, front);
    let p = (in.local + vec3(0.5)) * in.size;
    let blot = noise3(p * 0.45 + vec3(in.extra.x * 91.0));
    let base = select(0.0, 0.42, g.scene.z > 0.5);
    let a = select(base, 0.55, in.extra.y > 0.5) * (0.8 + 0.4 * blot);
    if a < 0.01 {
        discard;
    }
    return emit(srgb_to_linear(in.color) * marker_tone(n), a);
}

// Glass (any mode): a thin tint, a touch of sky in it, and more reflection at grazing angles,
// so a pane reads as glass without hiding what's behind it.
@fragment
fn fs_glass(in: BoxOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let to_eye = normalize(-in.rel);
    let fresnel = pow(1.0 - abs(dot(n, to_eye)), 3.0);
    let opacity = clamp(in.extra.z, 0.0, 1.0);
    let sky = vec3(0.93, 0.96, 1.0);
    let c = mix(srgb_to_linear(in.color), sky, 0.1 + 0.45 * fresnel);
    let lit = select(0.0, 0.14, in.extra.y > 0.5);
    let a = clamp(opacity + (1.0 - opacity) * 0.45 * fresnel + lit, 0.0, 0.85);
    return emit(c, a);
}

// Wireframe mode: depth only, so hidden lines can be told from visible ones.
@fragment
fn fs_depth(in: BoxOut) -> @location(0) vec4<f32> {
    return vec4(0.0);
}

// ------------------------------------------------------------------ render mode (shaded drawing)

/// Fraction of sunlight reaching `rel` (1 = lit), 3×3 PCF.
fn sun_visibility(rel: vec3<f32>, n: vec3<f32>) -> f32 {
    // Normal offset reduces acne on surfaces facing away from the light.
    let p = g.light_view_proj * vec4(rel + n * 0.04, 1.0);
    let ndc = p.xyz / p.w;
    let uv = vec2(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let depth = ndc.z - 0.0015;
    var lit = 0.0;
    lit += textureSampleCompare(shadow_map, shadow_sampler, uv, depth, vec2(-1, -1));
    lit += textureSampleCompare(shadow_map, shadow_sampler, uv, depth, vec2(0, -1));
    lit += textureSampleCompare(shadow_map, shadow_sampler, uv, depth, vec2(1, -1));
    lit += textureSampleCompare(shadow_map, shadow_sampler, uv, depth, vec2(-1, 0));
    lit += textureSampleCompare(shadow_map, shadow_sampler, uv, depth, vec2(0, 0));
    lit += textureSampleCompare(shadow_map, shadow_sampler, uv, depth, vec2(1, 0));
    lit += textureSampleCompare(shadow_map, shadow_sampler, uv, depth, vec2(-1, 1));
    lit += textureSampleCompare(shadow_map, shadow_sampler, uv, depth, vec2(0, 1));
    lit += textureSampleCompare(shadow_map, shadow_sampler, uv, depth, vec2(1, 1));
    let outside = any(uv < vec2(0.0)) || any(uv > vec2(1.0)) || ndc.z > 1.0 || g.sun.w < 0.5;
    return select(lit / 9.0, 1.0, outside);
}

// Render mode: material washes shaded by the sun, with shade and cast shadow hatched.
@fragment
fn fs_box_lit(in: BoxOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let n = facing_normal(in, front);
    let visibility = sun_visibility(in.rel, n);
    let light = max(dot(n, g.sun.xyz), 0.0) * visibility;
    let strength = emphasis_strength(in.extra.y, 0.62);
    var c = wash(in.clip.xy, in.local, in.size, in.lnormal, in.color, strength, in.extra.x);
    let sky = 0.5 + 0.5 * n.z;
    c = c * clamp(0.58 + 0.42 * smoothstep(0.0, 0.85, light) + 0.06 * sky, 0.0, 1.0);
    let dark = (1.0 - smoothstep(0.05, 0.5, light)) * 0.85;
    c = mix(c, srgb_to_linear(g.ink.rgb), hatch(in.clip.xy, dark) * 0.45);
    return emit(c, 1.0);
}

// Shadow map pass: depth only, from the sun.
@vertex
fn vs_shadow(in: BoxIn) -> @builtin(position) vec4<f32> {
    return from_sun(in);
}

@vertex
fn vs_merged_shadow(in: MergedIn) -> @builtin(position) vec4<f32> {
    if !is_drawn(in.element, OPAQUE) {
        return vec4(0.0, 0.0, -1.0, 1.0);
    }
    return from_sun(unmerge(in));
}

fn from_sun(in: BoxIn) -> vec4<f32> {
    return g.light_view_proj * vec4(in.offset + rotate(in.rotation, own_position(in)), 1.0);
}

// Overlay (tool handles): flat colors with a hint of shape, always on top.
@fragment
fn fs_overlay(in: BoxOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let c = srgb_to_linear(in.color) * (0.7 + 0.3 * abs(dot(n, g.cam_forward.xyz)));
    return emit(c, 1.0);
}

// Paper: a full-screen triangle behind everything.
struct PaperOut {
    @builtin(position) clip: vec4<f32>,
};

@vertex
fn vs_paper(@builtin(vertex_index) vi: u32) -> PaperOut {
    var pts = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    var out: PaperOut;
    out.clip = vec4(pts[vi], 0.0, 1.0);
    return out;
}

@fragment
fn fs_paper(in: PaperOut) -> @location(0) vec4<f32> {
    return emit(paper(in.clip.xy), 1.0);
}

// Ground (render mode): the paper itself, receiving hatched shadows that fade with distance.
struct GroundOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,
};

@vertex
fn vs_ground(@builtin(vertex_index) vi: u32) -> GroundOut {
    var out: GroundOut;
    let rel = vec3(quad_corner(vi) * g.scene.y, -g.scene.x);
    out.clip = g.view_proj * vec4(rel, 1.0);
    out.rel = rel;
    return out;
}

@fragment
fn fs_ground(in: GroundOut) -> @location(0) vec4<f32> {
    let visibility = sun_visibility(in.rel, vec3(0.0, 0.0, 1.0));
    let fade = 1.0 - smoothstep(0.08, 0.5, length(in.rel.xy) / g.scene.y);
    let dark = (1.0 - visibility) * fade;
    var c = paper(in.clip.xy) * (1.0 - 0.2 * dark);
    c = mix(c, srgb_to_linear(g.ink.rgb), hatch(in.clip.xy, dark * 0.75) * 0.42);
    return emit(c, 1.0);
}

// ------------------------------------------------------------------ terrain

// The site's ground, in one of two styles. Smooth: its surface in shaded relief, lit from the
// north-west as maps are. Card: an architect's site model, a sheet of card for every level, each
// cut where the ground drops below it. Tops are flat, and each step shows its cut edge in shade
// with a crease where every sheet meets the next. In both, wherever the ground steps the rim of
// the step is inked and the ground at its foot is in its shadow, so a change of level reads from
// any angle: from uphill, where its face is out of sight, and straight down too.
struct TerrainOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,
    @location(1) normal: vec3<f32>,
    // Card: height above a multiple of the level interval (meters).
    @location(2) height: f32,
    @location(3) color: vec3<f32>,
    // How far it is from the foot of a step up, and from the rim of a step down (meters in plan).
    @location(4) near: vec2<f32>,
};

@vertex
fn vs_terrain(
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) near: vec2<f32>,
) -> TerrainOut {
    var out: TerrainOut;
    let rel = pos + g.terrain_a.xyz;
    out.clip = g.view_proj * vec4(rel, 1.0);
    out.rel = rel;
    out.normal = normal;
    out.height = pos.z + g.terrain_b.y;
    out.color = color;
    out.near = near;
    return out;
}

/// Coverage (0..1) of lines every `interval` of `height`, `width` logical px wide, fading out
/// where they would crowd closer than a few pixels apart rather than turn to moiré.
fn lines_every(height: f32, interval: f32, width: f32) -> f32 {
    let f = height / interval;
    let per_px = max(fwidth(f), 1e-6) / g.target_info.w; // intervals per logical pixel
    let px = abs(fract(f + 0.5) - 0.5) / per_px; // distance to the nearest line, logical px
    let line = 1.0 - smoothstep(width * 0.5 - 0.5, width * 0.5 + 0.5, px);
    let crowd = 1.0 - smoothstep(0.15, 0.3, per_px);
    return line * crowd;
}

/// Smooth ground: shaded relief. Slopes are drawn steeper than they are, so a gentle site still
/// shows its shape; level ground keeps the material's own color.
fn smooth_ground(n: vec3<f32>, color: vec3<f32>) -> vec3<f32> {
    let light = normalize(vec3(-0.5, 0.5, 0.75));
    let relief = normalize(vec3(n.xy * 2.5, max(n.z, 1e-3)));
    let lit = dot(relief, light) / light.z;
    // Toward the light a little brighter, away from it darker, easing off as it gets steep.
    let shade = select(1.0 - 0.52 * (1.0 - exp(-1.5 * (1.0 - lit))), 1.0 + 0.16 * (lit - 1.0), lit > 1.0);
    return color * shade;
}

/// A top's color beside steps: in shadow at the foot of one, inked along the rim of one.
fn beside_steps(near: vec2<f32>, color: vec3<f32>) -> vec3<f32> {
    // How far each is in logical px, by how much it changes in one. Where it doesn't: nowhere near.
    let change = fwidth(near) / g.target_info.w;
    let px = select(near / max(change, vec2(1e-6)), vec2(1e3), change < vec2(1e-6));
    let near_foot = 1.0 - clamp(px.x / 8.0, 0.0, 1.0);
    let shadow = 0.36 * near_foot * near_foot;
    let rim = 0.5 * (1.0 - smoothstep(0.6, 1.6, px.y));
    return color * (1.0 - shadow) * (1.0 - rim);
}

/// The model's card: lit tops, and shaded cut edges with a crease at every sheet. Or smooth
/// ground, whose cut edges are shaded the same way.
fn terrain_drawing(in: TerrainOut) -> vec3<f32> {
    let n = normalize(in.normal);
    let card = srgb_to_linear(in.color);
    let interval = g.terrain_b.x;
    // Lit from the north-west, as maps are: edges facing away from it darker.
    let light = normalize(vec3(-0.5, 0.5, 0.75));
    let lit = clamp(dot(n, light), 0.0, 1.0);
    let edge = card * mix(0.5, 0.8, lit);
    // (Both ways are worked out everywhere, as derivatives must be.)
    let creased = edge * (1.0 - 0.45 * lines_every(in.height, max(interval, 1e-3), 1.5));
    let top = beside_steps(in.near, select(card, smooth_ground(n, card), interval <= 0.0));
    // Cut edges (and an overhang's underside) don't face up at all; the surface always does.
    return select(top, select(creased, edge, interval <= 0.0), n.z < 1e-4);
}

@fragment
fn fs_terrain(in: TerrainOut) -> @location(0) vec4<f32> {
    return emit(terrain_drawing(in), 1.0);
}

// Render mode: in sunlight, receiving the buildings' shadows as hatching.
@fragment
fn fs_terrain_lit(in: TerrainOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let sun = max(dot(n, g.sun.xyz), 0.0);
    let visibility = sun_visibility(in.rel, n);
    let dark = 1.0 - visibility;
    var c = terrain_drawing(in) * mix(0.86, 1.0, sun) * (1.0 - 0.2 * dark);
    c = mix(c, srgb_to_linear(g.ink.rgb), hatch(in.clip.xy, dark * 0.75) * 0.42);
    return emit(c, 1.0);
}

// ------------------------------------------------------------------ hull overlay

struct HullOut {
    @builtin(position) clip: vec4<f32>,
};

@vertex
fn vs_hull(@location(0) pos: vec3<f32>) -> HullOut {
    var out: HullOut;
    out.clip = g.view_proj * vec4(pos, 1.0);
    return out;
}

// A translucent wash, slightly blotchy like a marker swept over the drawing.
@fragment
fn fs_hull(in: HullOut) -> @location(0) vec4<f32> {
    let p = in.clip.xy / g.target_info.w;
    let blot = 0.8 + 0.4 * noise2(p * 0.02);
    return emit(srgb_to_linear(g.hull.rgb), g.hull.a * blot);
}

// ------------------------------------------------------------------ sketch (flat overlay)

struct SketchOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_sketch(@location(0) pos: vec3<f32>, @location(1) color: vec4<f32>) -> SketchOut {
    var out: SketchOut;
    out.clip = g.view_proj * vec4(pos, 1.0);
    // Never clipped by the far plane (guides can run long); the near plane still clips.
    out.clip.z = min(out.clip.z, out.clip.w * 0.999);
    out.color = color;
    return out;
}

@fragment
fn fs_sketch(in: SketchOut) -> @location(0) vec4<f32> {
    return emit(srgb_to_linear(in.color.rgb), in.color.a);
}

// ------------------------------------------------------------------ marks (tool handles)
//
// Each mark is one screen-space quad. The fragment shader works out how far a pixel is from the
// mark's exact outline, so edges are smooth at any size without an outline around them, and an
// arrow is one shape with no seam between its shaft and its head.

struct MarkIn {
    // Ends of a line or arrow; the center of a disc or square, twice.
    @location(0) a: vec3<f32>,
    @location(1) b: vec3<f32>,
    @location(2) color: vec4<f32>,
    // Which shape, width of its stroke (0: filled in), half width of its head or size from center
    // to side, length of its head (logical px)
    @location(3) shape: vec4<f32>,
    // Where a line comes from and goes on to (its own ends: nowhere)
    @location(4) before: vec3<f32>,
    @location(5) after: vec3<f32>,
};

struct MarkOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(flat) color: vec4<f32>,
    // `MarkIn::shape` in physical px
    @location(1) @interpolate(flat) shape: vec4<f32>,
    // xy: start or center (framebuffer px); zw: unit direction
    @location(2) @interpolate(flat) seg: vec4<f32>,
    // xy: end (framebuffer px)
    @location(3) @interpolate(flat) end: vec2<f32>,
    // Directions across which a line is cut at its start (xy) and its end (zw)
    @location(4) @interpolate(flat) cuts: vec4<f32>,
};

const MARK_LINE: f32 = 0.0;
const MARK_ARROW: f32 = 1.0;
const MARK_DISC: f32 = 2.0;
const MARK_SQUARE: f32 = 3.0;

/// Which way a line runs where two of its strokes meet: halfway between them. Both strokes work
/// it out from the same points, so each pixel there belongs to exactly one.
fn mark_joint(dir: vec2<f32>, p: vec3<f32>, joint: vec2<f32>, side: f32) -> vec2<f32> {
    let c = g.view_proj * vec4(p, 1.0);
    let delta = (to_framebuffer(c) - joint) * side;
    let len = length(delta);
    if c.z < 0.0 || len < 1e-4 {
        return dir;
    }
    let both = dir + delta / len;
    return select(dir, both, dot(both, both) > 1e-4);
}

@vertex
fn vs_mark(@builtin(vertex_index) vi: u32, in: MarkIn) -> MarkOut {
    var out: MarkOut;
    let ca = g.view_proj * vec4(in.a, 1.0);
    let cb = g.view_proj * vec4(in.b, 1.0);
    if ca.z < 0.0 || cb.z < 0.0 {
        out.clip = vec4(0.0, 0.0, -1.0, 1.0);
        return out;
    }
    var fa = to_framebuffer(ca);
    let fb = to_framebuffer(cb);
    let delta = fb - fa;
    let len = length(delta);
    let dir = select(vec2(1.0, 0.0), delta / max(len, 1e-6), len > 1e-4);
    var size = in.shape.yzw * g.target_info.w;
    if in.shape.x == MARK_SQUARE && size.x > 0.0 {
        // A box drawn as a line: its edges on whole pixels, or a thin one blurs over two.
        size = vec3(max(round(size.x), 1.0), 0.5 * round(2.0 * size.y), size.z);
        fa = round(fa - size.y) + size.y;
    }
    if in.shape.x == MARK_ARROW {
        // Seen nearly end-on there isn't room for the whole head.
        size = vec3(size.x, size.yz * min(1.0, len / (1.5 * size.z)));
    }
    // Room for the shape and its smooth edge.
    let reach = max(0.5 * size.x, size.y) + 1.0;
    let q = quad_corner(vi);
    let along = select(-reach, len + reach, q.x > 0.0);
    let p = fa + dir * along + vec2(-dir.y, dir.x) * q.y * reach;
    let screen = g.target_info.xy;
    out.clip = vec4(p.x / screen.x * 2.0 - 1.0, 1.0 - p.y / screen.y * 2.0, 0.0, 1.0);
    out.color = in.color;
    out.shape = vec4(in.shape.x, size);
    out.seg = vec4(fa, dir);
    out.end = fb;
    out.cuts = vec4(mark_joint(dir, in.before, fa, -1.0), mark_joint(dir, in.after, fb, 1.0));
    return out;
}

fn distance_to_segment(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let ab = b - a;
    return length(p - a - ab * clamp(dot(p - a, ab) / max(dot(ab, ab), 1e-6), 0.0, 1.0));
}

/// Signed distance from `q` (along an arrow of length `len`, and across it on either side) to the
/// arrow: negative inside.
fn arrow_distance(q: vec2<f32>, len: f32, half_w: f32, head: vec2<f32>) -> f32 {
    let tip = vec2(len, 0.0);
    let base = vec2(len - head.y, 0.0);
    let shoulder = vec2(base.x, head.x);
    let edge = min(distance_to_segment(q, tip, shoulder), distance_to_segment(q, shoulder, base));
    let side = normalize(tip - shoulder);
    let inside = q.x > base.x && dot(q - tip, vec2(-side.y, side.x)) < 0.0;
    let shaft = distance_to_segment(q, vec2(0.0), base) - half_w;
    return min(shaft, select(edge, -edge, inside));
}

@fragment
fn fs_mark(in: MarkOut) -> @location(0) vec4<f32> {
    let rel = in.clip.xy - in.seg.xy;
    let dir = in.seg.zw;
    let q = vec2(dot(rel, dir), abs(dot(rel, vec2(-dir.y, dir.x))));
    let half_w = 0.5 * in.shape.y;
    let kind = in.shape.x;
    var d: f32;
    if kind == MARK_LINE {
        if dot(rel, in.cuts.xy) < 0.0 || dot(in.clip.xy - in.end, in.cuts.zw) >= 0.0 {
            discard;
        }
        d = q.y - half_w;
    } else if kind == MARK_ARROW {
        d = arrow_distance(q, distance(in.seg.xy, in.end), half_w, in.shape.zw);
    } else {
        // A disc, or a square upright on the screen: all of it, or a rim inside its edge.
        d = select(max(abs(rel.x), abs(rel.y)), length(rel), kind == MARK_DISC) - in.shape.z;
        if half_w > 0.0 {
            d = abs(d + half_w) - half_w;
        }
    }
    let a = in.color.a * clamp(0.5 - d, 0.0, 1.0);
    if a < 0.004 {
        discard;
    }
    return emit(srgb_to_linear(in.color.rgb), a);
}

// ------------------------------------------------------------------ ink strokes (instanced)
//
// Each stroke is a screen-space quad around the projected segment, extended past both ends by
// the overshoot. The fragment shader measures each pixel's distance along and across the
// stroke, so weight, drift, dashes and tapered overshoots are all computed per pixel.

struct LineIn {
    @location(0) a: vec3<f32>,
    @location(1) b: vec3<f32>,
    @location(2) color: vec4<f32>,
    // width, overshoot, dash period (logical px), seed (< 0: precise drafting line)
    @location(3) style: vec4<f32>,
};

struct LineOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(flat) color: vec4<f32>,
    // xy: segment start (framebuffer px); zw: unit direction
    @location(1) @interpolate(flat) seg: vec4<f32>,
    // half width, length, dash period (physical px), seed
    @location(2) @interpolate(flat) params: vec4<f32>,
    // How far it runs past its start and its end (-1: another stroke carries on there), and the
    // length of the whole line it is part of.
    @location(3) @interpolate(flat) over: vec3<f32>,
};

fn to_framebuffer(c: vec4<f32>) -> vec2<f32> {
    let size = g.target_info.xy;
    return vec2((c.x / c.w * 0.5 + 0.5) * size.x, (0.5 - c.y / c.w * 0.5) * size.y);
}

/// The corners of a stroke, in order around it: along it (0 at its start) and across it.
fn stroke_corner(i: u32) -> vec2<f32> {
    var corners = array<vec2<f32>, 4>(
        vec2(0.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(0.0, 1.0),
    );
    return corners[i];
}

/// The same for the six corners of a stroke's two triangles.
fn stroke_vertex(vi: u32) -> vec2<f32> {
    var order = array<u32, 6>(0u, 1u, 2u, 0u, 2u, 3u);
    return stroke_corner(order[vi]);
}

@vertex
fn vs_line(@builtin(vertex_index) vi: u32, in: LineIn) -> LineOut {
    return stroke(stroke_vertex(vi), in, vec2(1.0), 1.0);
}

/// A corner of a stroke. `ends` is 1 where it may run past its start and its end, and 0 where
/// the line goes on as another stroke. `line` is how many times longer that whole line is.
fn stroke(corner: vec2<f32>, in: LineIn, ends: vec2<f32>, line: f32) -> LineOut {
    var out: LineOut;
    // Pull depth-tested strokes slightly toward the eye so they win over the faces they lie on.
    let pull = select(0.9985, 1.0, in.style.w < 0.0);
    var ca = g.view_proj * vec4(in.a * pull, 1.0);
    var cb = g.view_proj * vec4(in.b * pull, 1.0);
    // Clip to the near plane (clip z >= 0).
    if ca.z < 0.0 && cb.z < 0.0 {
        out.clip = vec4(0.0, 0.0, -1.0, 1.0);
        return out;
    }
    if ca.z < 0.0 {
        ca = mix(ca, cb, ca.z / (ca.z - cb.z));
    }
    if cb.z < 0.0 {
        cb = mix(cb, ca, cb.z / (cb.z - ca.z));
    }
    let ratio = g.target_info.w;
    let fa = to_framebuffer(ca);
    let fb = to_framebuffer(cb);
    let delta = fb - fa;
    let len = length(delta);
    let dir = select(vec2(1.0, 0.0), delta / max(len, 1e-6), len > 1e-4);
    let nrm = vec2(-dir.y, dir.x);
    // Short strokes stay delicate: overshoot is at most a third of the stroke, and the pen is
    // never much wider than a fifth of its length. (Drafted annotation lines are exact.)
    let hand = in.style.w >= 0.0;
    let whole = len * line;
    let half_w = select(
        0.5 * in.style.x * ratio,
        min(0.5 * in.style.x * ratio, max(0.3 * ratio, 0.1 * whole)),
        hand,
    );
    let over = select(in.style.y * ratio, min(in.style.y * ratio, 0.3 * whole), hand) * ends;
    // Room for anti-aliasing and drift.
    let reach = half_w + 1.5 * ratio + 1.0;
    let at_b = corner.x > 0.5;
    let end = select(ca, cb, at_b);
    let p = select(fa, fb, at_b) + dir * select(-over.x - 1.0, over.y + 1.0, at_b) + nrm * corner.y * reach;
    let size = g.target_info.xy;
    let ndc = vec2(p.x / size.x * 2.0 - 1.0, 1.0 - p.y / size.y * 2.0);
    out.clip = vec4(ndc * end.w, end.z, end.w);
    out.color = in.color;
    out.seg = vec4(fa, dir);
    out.params = vec4(half_w, len, in.style.z * ratio, in.style.w);
    out.over = vec3(select(vec2(-1.0), over, ends > vec2(0.5)), whole);
    return out;
}

@fragment
fn fs_line(in: LineOut) -> @location(0) vec4<f32> {
    let ratio = g.target_info.w;
    let rel = in.clip.xy - in.seg.xy;
    let dir = in.seg.zw;
    let along = dot(rel, dir);
    let across = dot(rel, vec2(-dir.y, dir.x));
    let len = in.params.y;
    let seed = in.params.w;
    let drafted = seed < 0.0;
    var half_w = in.params.x;
    var drift = 0.0;
    if !drafted {
        // A hand never holds the pen perfectly still: slow drift and pressure changes.
        let s = along / ratio;
        // Where another stroke carries on, both meet on the exact line.
        let joint = min(
            select(len, along, in.over.x < 0.0),
            select(len, len - along, in.over.y < 0.0),
        );
        let loose = select(1.0, smoothstep(0.0, 12.0 * ratio, joint), min(in.over.x, in.over.y) < 0.0);
        drift = (noise1(s * 0.018 + seed * 57.0) - 0.5) * 1.4 * ratio * loose;
        half_w = half_w * (1.0 + (0.5 * noise1(s * 0.03 + seed * 23.0) - 0.25) * loose);
    }
    let d = abs(across - drift);
    var a = 1.0 - smoothstep(half_w - 0.6, half_w + 0.6, d);
    // Past the corner, the stroke tapers off as the pen lifts.
    let tail = max(-along, along - len);
    if tail > 0.0 {
        let over = select(in.over.y, in.over.x, along < 0.0);
        a = a * (1.0 - smoothstep(0.0, max(over, 0.5), tail));
    }
    let dash = in.params.z;
    if dash > 0.0 {
        let phase = fract(along / dash);
        a = a * smoothstep(0.0, 0.06, phase) * (1.0 - smoothstep(0.56, 0.62, phase));
    }
    if !drafted {
        // Tiny strokes are lighter, so small details don't blot.
        a = a * mix(0.45, 1.0, smoothstep(1.5 * ratio, 12.0 * ratio, in.over.z));
        // Dry ink: a little tooth from the paper shows through.
        a = a * (0.82 + 0.18 * hash21(floor(in.clip.xy / ratio)));
    }
    a = a * in.color.a;
    if a < 0.004 {
        discard;
    }
    return emit(srgb_to_linear(in.color.rgb), a);
}

// ------------------------------------------------------------------ mesh outlines
//
// A shape's edges are found once (edges.rs). Which of them show, and how heavily, follows from
// where the viewer is, as `box_edges` in frame.rs works out for a box.

struct EdgeIn {
    @location(0) a: vec3<f32>,
    @location(1) b: vec3<f32>,
    // Square to the edge, from it to the far side of the face on each side (zero: no face)
    @location(2) across_a: vec3<f32>,
    @location(3) across_b: vec3<f32>,
    // kind, seed, free ends (1: a, 2: b), length of the whole line (times this edge's)
    @location(4) info: vec4<f32>,
};

struct MergedEdgeIn {
    @location(0) a: vec3<f32>,
    @location(1) b: vec3<f32>,
    @location(2) across_a: vec3<f32>,
    @location(3) across_b: vec3<f32>,
    @location(4) info: vec4<f32>,
    @location(5) element: u32,
};

// `EdgeKind` in edges.rs.
const CURVE: f32 = 0.0;
const CREASE: f32 = 1.0;
const BORDER: f32 = 3.0;

fn no_stroke() -> LineOut {
    var none: LineOut;
    none.clip = vec4(0.0, 0.0, -1.0, 1.0);
    return none;
}

/// The direction from `rel` toward the viewer: the eye, or in a parallel view, the way it looks.
fn toward_viewer(rel: vec3<f32>) -> vec3<f32> {
    let m = g.view_proj;
    let parallel = abs(m[0].w) + abs(m[1].w) + abs(m[2].w) < 1e-6;
    return select(-rel, -g.cam_forward.xyz, parallel);
}

/// The distance on screen between two points (logical px), or a long way if one is behind the
/// viewer.
fn px_between(p: vec3<f32>, q: vec3<f32>) -> f32 {
    let a = g.view_proj * vec4(p, 1.0);
    let b = g.view_proj * vec4(q, 1.0);
    if a.w <= 0.0 || b.w <= 0.0 {
        return 1e6;
    }
    return distance(to_framebuffer(a), to_framebuffer(b)) / g.target_info.w;
}

fn edge_stroke(corner: vec2<f32>, in: EdgeIn, element: u32, hidden: bool) -> LineOut {
    let at = element_texel(element, 0).xyz;
    let turn = element_texel(element, 2);
    let turn_and_seed = element_texel(element, 3);
    let q = vec4(turn.w, turn_and_seed.xyz);
    let color = element_texel(element, 5);
    // silhouette width, crease width, overshoot, dash period
    let pen = element_texel(element, 6);
    // opacity kept on small features; 1 = far edges too
    let more = element_texel(element, 7);
    if color.a <= 0.0 {
        return no_stroke();
    }

    let a = at + rotate(q, in.a);
    let b = at + rotate(q, in.b);
    let across_a = rotate(q, in.across_a);
    let across_b = rotate(q, in.across_b);
    let middle = (a + b) * 0.5;
    let view = toward_viewer(middle);
    let front_a = dot(cross(b - a, across_a), view) > 0.0;
    let front_b = dot(cross(across_b, b - a), view) > 0.0;
    let kind = in.info.x;
    let border = kind == BORDER;
    let silhouette = border || front_a != front_b;
    let turned_away = kind == CREASE && !front_a && more.y < 0.5;
    if !silhouette && (kind == CURVE || turned_away) {
        return no_stroke();
    }

    // Pen weight follows the size of the feature: the distance on screen across the faces that
    // are seen (or across both, if neither is).
    let any_front = front_a || front_b;
    var feature = 1e6;
    if front_a || !any_front || border {
        feature = min(feature, px_between(middle, middle + across_a));
    }
    if (front_b || !any_front) && !border {
        feature = min(feature, px_between(middle, middle + across_b));
    }
    let fine = smoothstep(2.5, 18.0, feature);

    let r = hash21(vec2(turn_and_seed.w * 977.0, in.info.y * 613.0));
    let r2 = hash21(vec2(in.info.y * 409.0, turn_and_seed.w * 811.0));
    var alpha = color.a;
    var width = select(pen.y, pen.x, silhouette);
    var overshoot = pen.z;
    var dash = pen.w;
    if hidden {
        alpha = g.hidden_pen.x;
        width = g.hidden_pen.y;
        overshoot = g.hidden_pen.z;
        dash = g.hidden_pen.w;
    }
    var line: LineIn;
    line.a = a;
    line.b = b;
    line.color = vec4(color.rgb, alpha * mix(more.x, 1.0, fine));
    line.style = vec4(
        width * (0.85 + 0.3 * r) * (0.38 + 0.62 * fine),
        overshoot * (0.35 + 0.65 * r2) * fine,
        dash,
        r,
    );
    // Nothing overshoots where a curved surface turns away: there is no corner there.
    let free_b = step(1.5, in.info.z);
    let free = vec2(in.info.z - 2.0 * free_b, free_b);
    return stroke(corner, line, select(free, vec2(0.0), kind == CURVE), in.info.w);
}

@vertex
fn vs_mesh_edge(@builtin(vertex_index) vi: u32, @builtin(instance_index) element: u32, in: EdgeIn) -> LineOut {
    return edge_stroke(stroke_corner(vi % 4u), in, element, false);
}

@vertex
fn vs_mesh_hidden_edge(@builtin(vertex_index) vi: u32, @builtin(instance_index) element: u32, in: EdgeIn) -> LineOut {
    return edge_stroke(stroke_corner(vi % 4u), in, element, true);
}

fn merged_edge_stroke(vi: u32, in: MergedEdgeIn, kind: f32, hidden: bool) -> LineOut {
    if !is_drawn(in.element, kind) {
        return no_stroke();
    }
    var edge: EdgeIn;
    edge.a = in.a;
    edge.b = in.b;
    edge.across_a = in.across_a;
    edge.across_b = in.across_b;
    edge.info = in.info;
    return edge_stroke(stroke_vertex(vi), edge, in.element, hidden);
}

@vertex
fn vs_merged_edge(@builtin(vertex_index) vi: u32, in: MergedEdgeIn) -> LineOut {
    return merged_edge_stroke(vi, in, OPAQUE, false);
}

@vertex
fn vs_merged_ghost_edge(@builtin(vertex_index) vi: u32, in: MergedEdgeIn) -> LineOut {
    return merged_edge_stroke(vi, in, GHOST, false);
}

@vertex
fn vs_merged_hidden_edge(@builtin(vertex_index) vi: u32, in: MergedEdgeIn) -> LineOut {
    return merged_edge_stroke(vi, in, OPAQUE, true);
}

// ------------------------------------------------------------------ drafting grid (z = 0)

struct GridOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) rel: vec3<f32>,
};

@vertex
fn vs_grid(@builtin(vertex_index) vi: u32) -> GridOut {
    var out: GridOut;
    let c = quad_corner(vi) * g.grid_b.w;
    let rel = vec3(c, -g.grid_a.w);
    out.clip = g.view_proj * vec4(rel, 1.0);
    out.rel = rel;
    return out;
}

fn line_strength(coord: vec2<f32>) -> f32 {
    let d = max(fwidth(coord), vec2(1e-6));
    let grid = abs(fract(coord - 0.5) - 0.5) / d;
    let line = 1.0 - min(min(grid.x, grid.y), 1.0);
    // Fade lines out once they are closer than a few pixels apart (prevents moiré).
    let density = max(d.x, d.y);
    return line * (1.0 - smoothstep(0.12, 0.35, density));
}

fn axis_strength(v: f32) -> f32 {
    let d = max(fwidth(v), 1e-6);
    return 1.0 - min(abs(v) / (d * 1.5), 1.0);
}

// Light blue lines like engineering paper; the world axes in red and green pencil.
@fragment
fn fs_grid(in: GridOut) -> @location(0) vec4<f32> {
    let p = in.rel.xy + g.grid_a.xy;
    let minor = g.grid_a.z;
    let l_minor = line_strength(p / minor) * (1.0 - g.grid_c.x);
    let l_major = line_strength(p / (minor * 10.0));
    let w = in.rel.xy - g.grid_b.xy; // position relative to the world origin
    let x_axis = axis_strength(w.y); // the X axis is the line y = 0
    let y_axis = axis_strength(w.x);

    let dist = length(in.rel.xy);
    let fade = 1.0 - smoothstep(g.grid_b.z * 0.08, g.grid_b.z * 0.6, dist);

    // Faint, like printed engineering paper: it guides the eye without competing with the ink.
    var color = vec3(0.30, 0.52, 0.78);
    var alpha = max(l_minor * 0.11, l_major * 0.26);
    if x_axis > 0.0 || y_axis > 0.0 {
        let axis_color = select(vec3(0.22, 0.56, 0.30), vec3(0.78, 0.25, 0.22), x_axis >= y_axis);
        let s = max(x_axis, y_axis);
        color = mix(color, axis_color, s);
        alpha = max(alpha, s * 0.5);
    }
    alpha = alpha * fade;
    if alpha < 0.003 {
        discard;
    }
    return emit(srgb_to_linear(color), alpha);
}

// ------------------------------------------------------------------ pivot marker (billboard)

struct MarkerOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_marker(@builtin(vertex_index) vi: u32) -> MarkerOut {
    var out: MarkerOut;
    let c = quad_corner(vi);
    let rel = g.marker.xyz + (g.cam_right.xyz * c.x + g.cam_up.xyz * c.y) * g.marker.w;
    out.clip = g.view_proj * vec4(rel, 1.0);
    out.uv = c;
    return out;
}

@fragment
fn fs_marker(in: MarkerOut) -> @location(0) vec4<f32> {
    let r = length(in.uv);
    let aa = max(fwidth(r), 1e-4);
    let dot_a = 1.0 - smoothstep(0.30 - aa, 0.30 + aa, r);
    let ring_a = 1.0 - smoothstep(0.09 - aa, 0.09 + aa, abs(r - 0.78));
    let halo_a = (1.0 - smoothstep(0.9 - aa, 0.98, r)) * 0.7;
    let a = max(max(dot_a, ring_a), halo_a);
    if a < 0.01 {
        discard;
    }
    // Paper halo, red center dot, ink ring.
    var c = srgb_to_linear(g.paper.rgb);
    if dot_a > halo_a {
        c = srgb_to_linear(vec3(0.82, 0.24, 0.18));
    }
    if ring_a > dot_a && ring_a > halo_a {
        c = srgb_to_linear(g.ink.rgb);
    }
    return emit(c, a);
}
