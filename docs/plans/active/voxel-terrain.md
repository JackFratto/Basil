# Voxel terrain

- Status: Approved by Jack on 2026-12-19, with Raise/Lower and Smooth brushes added to the first
  version
- Owner: Jack
- Epic: SITE (put it on its site). Editable ground is how a building is put on its land.
- Links: [drawn terrain and the card model](draw-terrain.md), [terrain and survey](terrain-and-survey.md)
- Superseded in part by [smooth terrain](smooth-terrain.md): the ground is still columns of solid
  runs 0.5 m square, but heights are in millimetres instead of whole voxels, it is drawn as
  a card model cut from a smooth surface, or as that surface, and the tools below became a graded
  pad and new brushes. What is written here is the first version.

## Goal

The terrain is a 3D grid of 0.5 m voxels that every terrain tool edits, drawn as today's card
model with smooth outlines. Ground drawn with the lasso becomes voxels like the rest, so a later
edit can cut into it, add to it or recolor part of it: no more separate shapes with sharp edges
that can't be reworked. Done when:

- **Core:** `Voxels` round-trips through serialization; a voxelized height field matches it
  within half a voxel at every column; a 3D raycast lands on the first solid voxel's face, at
  survey coordinates too. Overhangs and caves are representable (more than one solid run per
  column) and picked correctly. (Built: the voxelized surface is at or below the height field,
  within one voxel, matching the card model's levels; the base goes 4 m below the lowest ground
  so there is room to dig.)
- **Edits:** `Command::EditVoxels` replaces whole columns, is refused when invalid, reports
  once; one lasso or one paint stroke is one undo step that restores exactly the columns it
  changed.
- **Drawing:** the card model from voxels. Every place has one top per solid layer, nothing is
  drawn twice in one place, overhangs show their undersides; a test edit rebuilds only the
  chunks it touched.
- **Tools:** Draw → Terrain fills or cuts the voxels inside the outline to its level in the
  chosen material; brushes under the pointer while dragging: Paint recolors the top voxels,
  Raise and Lower add or take a layer, Smooth evens out steps toward the ground around them.
  Session and browser tests for each.

## Research

- Today the site is a height field (survey heights on a 2 m grid) drawn as stacked card sheets,
  with `Landform`s (lasso shapes) laid on top. Landforms are vector shapes: they can be undone
  but not reworked, and every shape adds hard outline edges.
- Choices made with Jack (2026-12-19): full 3D voxels (overhangs, tunnels), the smooth card look
  kept, 0.5 m cubes, and a paint brush for the first version.
- Size: the sample site is 240 × 240 m, so 480 × 480 = 230,400 columns. Dense 3D storage (about
  60 layers of relief) would be 14 M voxels; storing each column as runs of solid voxels
  (bottom, height, material) needs one run per column for plain ground and stays fully 3D.
- Smooth outlines from blocky data: each layer's occupancy is smoothed slightly at the voxel
  centers (0.6 for the voxel itself plus 0.1 for each of its four neighbors) and cut at 0.5.
  A solid voxel stays solid and an empty one empty, so nothing vanishes, but staircases become
  straight and corners round. Within each grid triangle every layer's field is linear, so
  "solid here, empty above" is the intersection of two half-planes: convex, exact, and no face
  drawn twice (the property the last terrain review asked for).
- Rebuilding the whole mesh on every brush step would be too slow in the browser. The mesh is
  split into chunks of 32 × 32 columns, and an edit rebuilds only the chunks it touches.

## Design

- `basil_core::Voxels`: origin, a 0.5 m cube, columns × rows; per column its solid runs, bottom
  up `(layer, height, material)`; a material palette (id → name and color, with grass, earth,
  sand, water, paving and card to start). Lives on `Terrain` next to the survey height field.
- The height field stays the survey (TER-001 to TER-003 keep holding for it). Setting a terrain
  voxelizes it, and from then on everything drawn and picked is the voxels.
- `Command::EditVoxels { columns }` replaces whole columns; an `Event` reports the edited
  region. The session records the replaced columns as the undo step.
- Picking: a 3D grid walk (Amanatides–Woo) to the first solid voxel, used by the engine's pick
  and by every tool.
- `Landform` (not yet merged) is removed; the lasso writes voxels instead.

## Steps

1. **Core voxels.** `crates/basil-core/src/voxels.rs`: storage, voxelizing a height field,
   queries (solid, top, material), raycast, validity; `EditVoxels` in the engine. Tests: the
   core checks above. VOX invariants are proposed in the pull request, not added to the
   registry yet (adding them is a spec change for a person to approve).
2. **Drawing.** `crates/basil-render/src/terrain.rs` rebuilt on voxels in chunks; the GPU keeps
   one buffer per chunk; REN-019 reworded to say the card model comes from the voxels. Tests:
   render tests above, and a timing check for a full build and a one-chunk rebuild.
3. **Tools.** The lasso fills or cuts voxels; a Paint brush (round, its radius on `[` and `]`)
   recolors while dragging; undo per stroke. Tests: session tests.
4. **Viewer.** Terrain colors and tools (Lasso, Paint, Raise, Lower, Smooth) in the Draw menu,
   the brush ring and bar; browser tests; README.

Built on 2026-12-19, all four steps, with the brush machinery shared by every terrain edit
(`VoxelChange` in `crates/basil-session/src/brush.rs`). The renderer is optimized in debug
builds too (`[profile.dev.package.basil-render]`): the sample site's mesh is about 60 ms
optimized against 0.7 s without.

## Risks and open questions

- **Size.** One run per column is about 3 MB as JSON for the sample site; a compact binary form
  may be needed before projects are saved (SAVE).
- **Speed in the browser.** A full mesh build is about 230,000 columns, and picking walks
  voxels instead of triangles. Chunking and a stroke throttle are the fallback if a paint
  stroke lags.
- **Tools.** Approved with Raise/Lower and Smooth ("hammer out") brushes next to Paint, on the
  same brush machinery, as well as the lasso.
- **3D shaping.** Overhangs and tunnels are stored, drawn and picked, but no tool makes one yet
  (the lasso works on whole columns). A carve tool with a floor and a ceiling would.
- **Spec.** New VOX invariants, and REN-019 and TER-002 (picking now lands on voxels) to
  reword: a person approves these.
