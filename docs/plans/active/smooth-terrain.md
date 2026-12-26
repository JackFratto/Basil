# Smooth terrain and site design tools

- Status: Approved by Jack on 2026-12-24 (look and tools chosen with them the same day);
  implemented, awaiting review. [Changed the same day](#level-changes-as-in-a-paper-model): the
  card model is the default, and what is drawn on the ground is cut cleanly
- Owner: Jack
- Epic: SITE (put it on its site). Shaping the ground is the first design move on a site, and
  it has to feel like sculpting, not stacking blocks.
- Links: [voxel terrain](voxel-terrain.md), [drawn terrain and the card model](draw-terrain.md),
  [terrain and survey](terrain-and-survey.md)

## Goal

The ground is a smooth surface, with "Card model" as a display style whose steps are cut cleanly
from that surface (the default since the change [below](#level-changes-as-in-a-paper-model)). Brushes sculpt by centimetres with a soft edge. Flatten,
grading pads with sloped sides, a live slope readout and cut/fill volumes join the tools. "Better"
is measured, not asserted: one test file runs the same measurements on today's terrain (the
baseline, recorded below in step 1) and on the new one, and the PR shows both with before/after
screenshots of the same views. Done when these hold on the sample site (and on a cone, where an
exact answer is known):

| # | Measure | Before | Target | Now | Factor |
|---|---|---|---|---|---|
| M1 | Height error at every column against the survey | up to 500 mm, 244 mm on average (heights round down to whole 0.5 m voxels) | ≤ 0.5 mm | 0.500 mm, 0.242 mm on average | 1000× |
| M2 | Hard creases, smooth style: mesh edges whose two faces differ by more than 30° | 38,849 edges, 10.1 km of them | 0 | 0 | all gone |
| M3 | Card style: how far a level's outline strays in plan from the exact contour (cone) | up to 264 mm, 99 mm on average | ≤ 5 mm | up to 3.7 mm, 0.7 mm on average | 71× |
| M4 | Largest height jump between neighboring columns from one Raise dab at default strength | 500 mm, a vertical wall | ≤ 25 mm | 18 mm | 28× |
| M5 | Speed: one dab's mesh rebuild (native, optimized), and frames drawn during a 1 s stroke in Chrome | 0.88 ms; 60 frames, no gap over 17 ms (whole site: 44 ms) | no slower, and ≥ 50 frames | 0.46 ms smooth, 0.63 ms card; 60 frames, no gap over 17 ms (whole site: 28 ms, 37 ms) | 1.9×, 1.4×; frames the same |

M1 is the 1000× claim, and the only one: the others are what they are. M2 to M4 remove each source of choppiness: steps across the ground,
jagged step edges, and brushes that add whole blocks. M5 makes sure smooth doesn't mean slow.

## Research

- **Why it looks choppy today.** Each column of `basil_core::Voxels`
  (`crates/basil-core/src/voxels.rs`) is runs of whole 0.5 m voxels, so the ground can only be
  at multiples of 0.5 m. The renderer (`crates/basil-render/src/terrain.rs`) draws every layer as
  a sheet, with an outline found by blurring 0/1 occupancy over five cells. On a gentle slope
  that gives long terraces whose edges trace the 0.5 m grid in plan, which is the ragged lines
  in `target/e2e/site.png`. The brushes (`crates/basil-session/src/brush.rs`) add or take one
  whole voxel per column inside a hard ring, so a dab is a 0.5 m cylinder.
- **The fix in the data.** Keep the 0.5 m plan grid, the columns of runs (overhangs stay
  representable) and the materials, but measure run bottoms and heights in **millimetres** instead
  of whole voxels. In practice that is a layered height field. It is a small change to
  `Run` and the column operations, and the format has no users yet, because voxels haven't
  merged to `main`. Rejected: a signed-distance field with marching cubes (smooth in full 3D,
  but dense 3D storage is about 14 M samples for the sample site, and no tool needs smooth caves
  yet); a finer voxel size (0.1 m means 25× the columns and still steps).
- **One surface definition** shared by drawing and picking: a vertex at every column centre at
  its top, and each square of four centres split into two triangles along the diagonal whose
  ends are closer in height. At the grid's edge the surface runs flat to the border and a skirt
  goes down to the base. Where a column has several runs, each run's top joins the neighbouring
  run it overlaps, and ends in a wall where none does. Smooth normals come from neighbouring
  heights, so the shading has no creases. `Terrain::ground_at` and `raycast_ground` use the same
  triangles, so TER-002 (picks land on the drawn surface) keeps holding.
- **Card model from the smooth surface.** For every triangle and every level it reaches, the
  part at or above that level becomes a flat sheet at the level, and the crossing becomes a
  vertical step. This is how the card model was built before voxels (`9c2f7fb`). The outlines
  are the surface's own contours, straight within each triangle, so the grid can't show in them
  (M3). The step height is a setting: 0.25, 0.5, 1 or 2 m.
- **Tools, as chosen.**
  - Soft brushes: Raise and Lower move the ground by a strength in millimetres times a cosine
    falloff to the ring's edge. Smooth relaxes heights toward their neighbours, weighted the
    same way. Paint recolors, and colors blend across one cell where materials meet.
  - Flatten: pulls the ground toward the height under the first click.
  - Grading pads: the lasso's flat top, with sides at a chosen slope (1:1 to 1:4, or vertical)
    that cut or fill to meet the ground, so the surface stays within a cone of that slope from
    the outline.
  - Slope readout: the slope under the pointer, as a percent from the surface's gradient.
  - Cut and fill: the volume each edit removes and adds, summed over the columns it changed.

## Steps

1. **Measure first.** Add `crates/basil-session/tests/terrain_quality.rs` (the session crate's
   tests see the renderer, the brushes and the sample site) with M1 to M4 written against
   observations only (heights, the mesh's triangles, outlines), plus the M5 timing, and M5's
   frames in `the_drawing_keeps_up_with_a_brush` (browser), run on today's terrain. Record the numbers in this plan's table. Test: it runs and prints the
   baseline; its assertions are switched to the targets in the steps that reach them.
2. **Core: millimetre columns and the smooth surface.** In `voxels.rs`, `Run` is in mm (still
   `[bottom, height, material]` in JSON); voxelizing rounds to the nearest mm. Add the surface
   triangles, `surface_at` interpolated on them, the raycast against them, and column operations
   that raise, lower or set a top by any amount. Tests: M1; round trip; picks on the smooth
   surface, at survey coordinates too; overhangs still picked; the existing core tests.
3. **Drawing: smooth by default, card as a style.** `TerrainMesh` builds either style per
   32 × 32 chunk from the same triangles. The vertex keeps a normal and a color, and the shader
   gets a smooth-ground path with no lines, while the card path keeps its shaded steps.
   `GroundStyle { Smooth, Card { interval } }` lives in the frame options and on the session.
   REN-019 is reworded (a spec change, below). Tests: M2, M3, the reworded REN-019, an edit
   rebuilding only its chunks, M5's native timing.
4. **Session tools.** Soft Raise, Lower and Smooth with a strength (`Shift+[` / `Shift+]`);
   Paint; Flatten; grading pads on the lasso (slope chosen in its step bar); the slope readout;
   `Session::earthwork()` with the last edit's cut and fill, shown in the readout. Every stroke
   or pad stays one undo step. Tests: M4; a pad's cut and fill against its exact volume (within
   1%); Flatten reaching its level; a pad's sides never steeper than chosen; undo and redo.
5. **Viewer.** File → Settings (renamed from "Theme…") gains Ground: Smooth / Card model and the
   step height. The terrain tools become Pad, Paint, Raise, Lower, Smooth and Flatten. The brush
   bar shows strength, slope, and cut and fill. Tests: browser tests for each tool, the style
   switch and M5's frame count. Screenshots: before and after of `site.png`, `brush.png` and a
   graded pad.
6. **Docs.** README (the site paragraph, the terrain tools, the keys), a "superseded in part" note
   on the voxel plan, and `types.d.ts` regenerated.

## Found on the way

What the measurements didn't catch, the screenshots did:

- Half of every step of the card model was missing (a wrong height at one corner), which showed
  as white flecks along its edges. `a_bank_or_a_cut_has_no_holes` casts rays at a bank from outside
  now.
- Paint blended over a cell gave curves a sawtooth edge, the follow-up foreseen below. Triangles
  are split along the line where two materials balance, so a painted disc's edge stays within
  0.18 m of its circle (0.08 m rms) on 0.5 m columns, with no blur; and a steep bank shows the
  material of the ground above it.
- Where ground eases off to level, whole millimetres make plateaus whose edges follow the grid,
  and so did a sheet cut there. The card model evens heights out within the half millimetre their
  rounding leaves open.

## Level changes as in a paper model

Jack, on seeing the above: "the terrain smoothness looks good, but we want to mock how level
changes are obvious in paper models. To do so make vertical level changes non-smooth." Outlines
stay smooth curves; every change of level is now a hard, visible step.

- **The card model is the default**, with 0.5 m sheets. Smooth is still in File → Settings….
- **Outlines are kept.** Columns within 0.75 m of an outline keep their distance to it
  (`Voxels::edges`, one for the ground's shape and one for paint). Squares it passes through are
  split along it, for drawing and picking alike. This is the "store wall outlines" step foreseen
  under Sharp features below.
- **Cuts are upright.** A pad with vertical sides, or a card stroke, ends in one vertical face on its
  outline with every sheet flush in it. It was a half-meter ramp with a jagged foot.
- **Steps are marked from every side:** shaded edges, a shadow at the foot as before, and now an
  inked rim, which shows from uphill and from above, where the edge itself is out of sight.
- **Brushes work in sheets on card.** Raise, Lower and Flatten lay, take away or cut level whole
  sheets. Before, a stroke of Raise on card showed nothing until its 50 mm dabs added up to 0.5 m.

| Measure | Before | Now | Checked by |
|---|---|---|---|
| Width of a "vertical" side in plan | 500 mm | 0 | `a_cut_is_level_on_both_sides_right_up_to_its_outline` |
| How far a round pad's edge strays from its outline | under 90 mm | under 15 mm | `a_pads_edge_follows_its_outline_not_the_grid` |
| M1 to M4 | as above | the same | `terrain_quality.rs` |
| M5, one dab's mesh | 0.46 ms smooth, 0.63 ms card | 0.46 ms smooth, 0.83 ms card | `terrain_quality.rs` |

**Drawing it without a GPU.** The first CI run of the pull request timed out: its machines draw in
software, where a frame took 2.8 times as long as on main. Two triangles for every 0.5 m square were
most of that. Level ground is now drawn in large pieces that meet corner to corner, and chunks out of
view are skipped, with no change to the picture
(`level_ground_is_few_triangles_that_meet_corner_to_corner`, `only_ground_out_of_view_is_skipped`).

| Turning the camera, in software | Main | At first | Now |
|---|---|---|---|
| A frame, card model | 75 ms | 216 ms | 114 ms |
| A frame, smooth | none | 206 ms | 175 ms |
| Triangles, card model | | 536,000 | 182,000 |

To measure like that, set `BASIL_CHROME_ARGS=--use-angle=swiftshader` for `cargo xtask test --browser`.
Smooth ground still draws every square: it is the slower style without a GPU.

`cargo test -p basil-session --test terrain_gallery` draws pads, a basin, strokes and paint in both
styles into `target/gallery/`.

Known limits: a sharp corner is cut short by up to a column's width; where two outlines meet within
a column, one of them gives way there; and in a square where a material ends on an outline, what is
drawn and what is picked differ by up to 4 cm. Where the survey itself lies within a millimetre of
a sheet's level, as beside the sample building, a contour can still waver a little.

## Using the tools on the card model

Jack: "We also need to fix the terrain tool." Trying each tool on the sample site found these:

- **They worked beside the pointer, not under it.** A card sheet is drawn up to 0.5 m under the ground
  it stands for, and the tools aimed at the ground. They aim at the sheet now, and a stroke keeps to
  the sheets as they were when it began, so it goes straight and doesn't climb its own work.
- **The ring and the guide lines were heavy, and tore at every step.** The ring is one thin line that
  stays whole, and so are the outline, the level and the line where a pad's sides end, without the
  white border. Routes are drawn the same way.
- **An edit broke the site's contours.** Beside an outline, the ground was taken as level up to it, so a
  sheet's edge jogged up to 0.4 m where a stroke crossed it. It now carries on at its own slope from
  both sides. A pad's sides end on an outline on any ground, not only on level ground.
- **Specks and gaps on nearly level ground,** where the heights' rounding to millimetres put ground on the
  wrong sheet for part of an edge. Rises that may be only rounding no longer count.
- **The toolbar lit the wrong button:** Select with a brush on, and Insert while drawing.

| # | Measure | Before | Target | Now |
|---|---|---|---|---|
| M6 | How far a sheet's edge strays from the exact contour beside a stroke, on slopes of 3% and 8% | up to 0.39 m, 0.16 m on average | ≤ 0.10 m, 0.02 m on average | 0.02 m, 0.011 m on average |
| M6 | The same around a pad | up to 0.31 m, 0.11 m on average | ≤ 0.15 m, 0.02 m on average | 0.02 m, 0.015 m on average |
| M7 | On nearly level ground: the widest gap in a stroke's edge | not comparable: the stroke lay beside where it was drawn | ≤ 2 mm | 0 |
| M7 | Corners around three pads shaded as at a step where there is none | 0, 7 and 23 | no more than the site has without the pad: 0, 4 and 4 | 0, 4 and 0 |

Known limit: where a stroke's outline crosses a contour within a millimetre or two of level, the
two can meet with a kink of a few centimetres.

## Risks and open questions

- **Spec changes.**
  - REN-019 (reworded; approved by Jack on 2026-12-24) becomes: "The terrain is drawn as its
    surface, smooth and without creases, or as a card model cut from that surface at a chosen
    interval, at the same elevations at survey-scale coordinates."
  - REN-019 changes again with the paper-model steps (approved by Jack on 2026-12-24): the card
    model comes first, its steps have an inked rim, smooth ground may crease along outlines drawn
    on it, and ground cut along an outline is one upright face in either style.
  - TER-002's wording holds unchanged.
  - Proposed, not added: VOX invariants on millimetre precision (M1) and edits that are
    all-or-nothing.
- **Sharp features.** A vertical wall spanned one cell in plan (0.5 m) and read as a steep bank.
  Its outline is stored now, so it is upright
  ([above](#level-changes-as-in-a-paper-model)).
- **Paint edges** are crisp (see above), but a column is still in one material, so detail finer
  than 0.5 m can't be painted.
- **Overhangs** are stored and drawn, but joining runs across columns is simplified, and still
  no tool makes overhangs.
- **Size.** Millimetre heights don't change the run count, so files stay about 3 MB of JSON for
  the sample site (the SAVE risk noted in the voxel plan).
