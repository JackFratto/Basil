# Terrain and survey data

- Status: Approved (first slice, by Jack on 2026-12-11; implemented, every check passes,
  awaiting review). Later slices are drafts.
- Owner: Jack
- Links: [vision](../../vision.md), [ADR 0003](../../decisions/0003-f64-core-camera-relative-f32.md)

## Goal

Put the building's site into the 4D scene: the existing ground, survey control and site
features, in real-world coordinates, so the model, the schedule and the land agree. A building
placed from survey data lands where the surveyor says it does, and the ground can change over
time like any other element (cut and fill).

## Research

What already exists:

- The core is f64, and survey scale is pinned: CAM-017 checks the camera up to 10^7 m from the
  origin, and REN-003 checks rendering at a 5×10^6 m offset.
- The viewer's **Local/UTM** toggle moves the whole project to UTM-scale coordinates.
- Geometry is boxes only (`Geometry::Box` in `crates/basil-core/src/scene.rs`). Terrain needs a
  surface type, such as a triangulated mesh.

Inputs to choose from (not decided):

| Source | Typical format | Notes |
|---|---|---|
| Topographic survey | LandXML surfaces (TIN) | Exported by civil and survey tools |
| Elevation rasters | GeoTIFF DEM | Large: needs tiling or decimation in the browser |
| Laser scans | LAS/LAZ, E57 point clouds | Very large: likely a separate rendering path |
| Building placement | IFC georeferencing (`IfcMapConversion`, `IfcProjectedCRS`) | Ties the model to the site's coordinate system |

## First slice: a topographic site

Contextualism is a core principle ([vision](../../vision.md)): you read the land before the
building on it. So the first slice puts a terrain surface in the scene and draws it the way a
site plan does, with contour lines, before any survey format is chosen. Importers (LandXML,
GeoTIFF, ...) come later and produce the same surface.

Done when:

- The sample project sits on a neutral, gently rolling site: contours every 0.5 m, an index
  contour every 2.5 m, paper-toned ground with no color of its own, and a flat pad where the
  building stands.
- The ground grid is gone (done: off by default, no toggle in the viewer; `show_grid` remains
  for hosts).
- Clicking, double-clicking, zooming and orbiting pick the terrain surface, not the plane
  z = 0, and inserted elements rest on it.
- New invariants (a terrain family, plus a render invariant) pass in the conformance suite,
  and the viewer's browser tests show the contours.

### Steps

1. **A terrain surface in the core.** A height field: origin (its south-west corner, f64),
   cell size, columns and rows, and one f64 height per node, with bilinear `height_at(x, y)`
   and a ray intersection. `Scene` holds at most one; `Command::SetTerrain { terrain }` sets or
   clears it, validated (finite heights, sizes that match). Files:
   `crates/basil-core/src/terrain.rs` (new), `scene.rs`, `engine.rs`. Test: proposed invariants
   that `height_at` is exact at every node and continuous between them; that a ray's hit
   lies on the surface (within 1e-9 of `height_at`); and that a terrain round-trips through
   serialization, including at survey-scale offsets.
2. **Pick the ground you see.** Picking, pivots and the "rest on the ground" placement use the
   terrain before the plane z = 0. Files: `engine.rs` (`Ctx::pick`, `scene_bounds`),
   `basil-session` placement. Test: engine and session unit tests that a click on a slope
   returns the surface point, and that an inserted element rests on the slope; INP-002 still
   holds with terrain under the press.
3. **Draw it topographically.** A terrain pipeline in `basil-render`: the surface as a mesh in
   camera-relative f32 (ADR 0003), drawn first with depth, in a paper tone with a faint
   hillshade, and contour lines computed per pixel from the absolute elevation (passed as an
   offset modulo the interval, so they stay crisp at survey coordinates). Every view mode shows
   it; Render mode receives shadows on it. Files: `frame.rs`, `wgpu_backend/mod.rs`,
   `shaders.wgsl`. Test: a proposed render invariant that contour pixels lie at the elevations
   asked for, and REN-003 extended to a scene with terrain (same image at a 5×10^6 m offset).
4. **A neutral sample site.** `basil_sample::reference_terrain()`: about 240 m square at 2 m
   cells, rising a few meters toward the north-east with a soft swale to the south, never
   steeper than 1:8, and a flat pad at z = 0 around the building's footprint blending smoothly
   into the slope. The viewer and the desktop app load it with the project. Files:
   `crates/basil-sample/src/lib.rs`, `apps/viewer/src/app.rs`, `apps/desktop/src/app.rs`.
   Test: a sample test that the pad is flat under every element and the slope bound holds; a
   browser test that the contours are drawn and the gallery shows the site. (The browser
   test, `the_site_is_drawn_with_contours`, finds where the ground on screen crosses each
   contour elevation and checks the ink there, index lines heavier.)

Later slices: survey import (the table above), the georeferenced placement of the building,
and terrain in 4D (existing and proposed grade, cut and fill).

## Risks and open questions

- Which input do our first users actually have? That decides what comes first.
- Which coordinate reference systems, and where does reprojection happen? Parsing and I/O can't
  go in `basil-core` (rule 2 in AGENTS.md), so likely a new crate.
- How does terrain take part in 4D: existing and proposed grade as two lifespans, or a surface
  that changes over time?
- How large a surface must the browser handle, and what level of detail does that need? The
  first slice's sample (about 120 × 120 nodes) is small; real surveys will need tiling.
- A height field can't hold overhangs or vertical walls (retaining walls, cliffs). That's
  acceptable for a first slice; a TIN from survey data may replace or sit beside it.
- Which new invariants pin it down, for example a bound on the round-trip error of a survey
  point?
