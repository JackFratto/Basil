# Drawn terrain and the card model

- Status: Draft (implemented at Jack's request on 2026-12-19; awaiting approval and review;
  changes REN-019)
- Owner: Jack
- Epic: SITE (put it on its site). Drawn ground and a site that reads as a physical model are
  how the building is put on its land before survey data exists.
- Links: [Draw tool](draw-tool.md), [terrain and survey](terrain-and-survey.md),
  [README: the site, Terrain](../../../README.md)
- Superseded in part by [voxel terrain](voxel-terrain.md): drawn ground became voxels instead of
  `Landform` shapes (which never merged), and the lasso fills or cuts voxels. The narrow lines,
  the lasso's interaction and the card look stand.

## Goal

Three changes requested together:

1. A floor, roof or mass drawn as a line (or a point) is as narrow as the element goes, its
   thinnest standard side, instead of its full standard footprint (a 6 m slab).
2. Terrain can be drawn: a curved outline (smooth through its points, sharp where asked), a
   level (flush, raised or cut), and a color. Each place has one ground: the last drawn there.
3. The site reads as a site model in card: each level a sheet, each level change an obvious step,
   and the contour lines gone.

Done when:

- `lines_and_points_are_as_narrow_as_the_element_goes` (unit) and the session Draw tests pass.
- `draw_terrain_in_a_curved_outline_then_its_level` and
  `enter_closes_an_outline_and_esc_cancels_terrain_at_any_step` (session): points, corners,
  Backspace, closing on the first point or with Enter, levels in whole sheets, one undo step, a
  site made when there was none, Esc at any step.
- `landforms_are_ground` and `landforms_move_validate_and_serialize_with_the_terrain` (core):
  drawn ground is picked and built on; a terrain without landforms serializes as before.
- REN-019, reworded (a spec change): the terrain is drawn as a model in card, a sheet at every
  level, steps shaded and casting a shadow on the sheet below, flat tops with no lines across
  them, the same at survey coordinates. `landforms_stand_on_the_site_in_their_own_color`
  (render).
- `the_site_is_a_card_model` and `draw_terrain_in_a_curve_and_raise_it` (browser).

## Research

- The Draw tool widened a line to the asset's thinner plan side: 200 mm for a wall, but 6 m for
  a slab or roof, which reads as the drawing exploding.
- The terrain was a height field drawn with hillshade and contour lines (REN-019). Level changes
  were thin lines, easy to miss, and not how architects build site models.
- Drawn ground could be entities (schedulable, selectable) or terrain data. Entities are boxes
  only, and a new geometry kind reaches every part of the engine. Terrain data (`Landform`s on
  `Terrain`) rides on `Command::SetTerrain`: validated, serialized, moved with the site, undone
  as one step. The height field and its invariants (TER-001 to TER-003) are unchanged; new
  queries (`ground_at`, `raycast_ground`) include the landforms.
- The card model is built from the same triangles as the surface: for every level a triangle
  reaches, the part of it at or above that level is a flat sheet, and the level's crossing is a
  vertical step one sheet tall. No saddle cases, and it matches `height_at` exactly.

## Steps

1. Draw tool: `min_width` for lines and points (`crates/basil-session/src/draw/mod.rs`).
2. Core: `basil_core::outline` (closed curves, containment, area, triangles) and `Landform` on
   `Terrain` (`crates/basil-core/src/terrain.rs`).
3. Render: `TerrainMesh::build` (`crates/basil-render/src/terrain.rs`) as one surface: the plan
   cut into convex pieces along the grid and every outline, each piece the ground of its owner,
   a face only where owners meet at different heights; the terrain shader without contours
   (shaded steps, creases, shadows); REN-019 reworded with its test.
4. Session: `DrawKind::Terrain`, `draw/terrain.rs`, `Action::DrawTerrain` and
   `Action::CloseOutline` (Enter), Backspace removing a point; terrain in undo; Insert and Draw
   landing on drawn ground.
5. Viewer: terrain colors in the Draw menu, the step bar, hooks and browser tests; README.

## Risks and open questions

- Elements stand on the surveyed height, which can be up to one sheet (0.5 m) above the card on
  a slope. Snapping them to the sheet would change the Insert tool's promise that nothing sinks
  into the ground; left as is.
- Drawn ground can't yet be selected, recolored, reshaped or deleted after the fact, except by
  undo. Making landforms selectable is the next step.
- One ground per place (added after review, when overlaps z-fought): the last landform drawn
  over a place owns it, raised or cut to its level, and the mesh is that one surface. Checked by
  `one_ground_in_every_place` (render) and `landforms_are_ground` (core).
- Orbit and zoom still aim at the surface under drawn ground (TER-002 is about the surface).
- The crease at every sheet fades out on steep or distant edges, where they would crowd closer
  than a few pixels.
