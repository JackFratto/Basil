# Draw tool

- Status: Draft (implemented at Jack's request on 2026-12-19; awaiting approval and review)
- Owner: Jack
- Epic: [LAYOUT](cafe-coordination.md). Rough out floors, roofs and structure on the site
  before an import. Draw sets dimensions and placement for a layout. Detailed modeling
  of individual components stays outside the [vision](../../vision.md).
- Links: [README: Draw](../../../README.md)

## Goal

Shaping a building's first floors, roofs and structure feels like a build mode in a game: pick
what to draw, then three clicks (a corner, the opposite corner, the height) make it, every point
snapping to a grid drawn around the pointer or to other elements, with the outline always showing
what the next click makes. Esc cancels at any step. Done when:

- `draw_shapes_an_element_in_three_clicks` (session): B starts the tool; the corner snaps to the
  grid shown; the footprint and height follow the pointer and read out; the third click adds one
  priced, typed element as one undo step, selects it, and the tool starts over.
- `esc_cancels_the_draw_at_any_step` (session): after 0, 1 or 2 clicks, Esc leaves the tool with
  nothing made, no undo step and the selection as it was.
- `lines_and_points_draw_standard_walls_and_columns` and
  `draw_corners_snap_to_elements_while_snapping` (session).
- `draw_shapes_a_roof_in_three_clicks_and_esc_cancels` (browser): the same through the viewer's
  Draw button, menu, step bar and readout.

No invariant or fixture changes.

## Research

- The Insert tool (`crates/basil-session/src/lib.rs`, `placing`) already had what a draw needs:
  a preview drawn in the flat overlay (`basil_core::sketch`), object snaps
  (`basil_core::snap::find`), the 0.1 m move grid, Alt for free placement, Esc to cancel, and
  priced elements from the catalog (`catalog::Asset::entity`).
- What it lacked: sizing. Catalog elements arrive at a typical size and are stretched afterwards
  with the scale gizmo, one face at a time.
- Options for what a drawn box becomes: classify it by shape (surprising), always a plain mass
  (loses system, material and cost), or draw a catalog asset to size. The last keeps every drawn
  element described and priced, and reuses the catalog; a Roof asset is added for roofing.
- A fixed 0.1 m grid is too dense to see or hit at site scale, and a coarse one can't draw a
  200 mm wall. So the grid adapts to the zoom (the finest of 0.1 to 10 m at least 14 px on
  screen), is fixed at the first click, and lines, points and zero heights take the asset's
  standard thickness, footprint and height. (Since the terrain plan: a line or point is as
  narrow as the element goes, its thinnest side, so a floor drawn as a line no longer becomes a
  6 m slab.)

## Steps

1. `crates/basil-session/src/draw.rs`: the tool's state machine, snapping, standard sizes and
   overlay (grid patch, footprint, box, height ruler). `Action::Draw` (B) and
   `Action::DrawAsset`; `Session::draw_state` as the observation. Insert and Draw share
   `add_element`. Test: the session tests above, and unit tests of `grid_step`, `footprint`
   and `extrude`.
2. A click with Alt held places or draws instead of orbiting. (Alt drew freely at first. Snapping
   is now off until it is turned on, and Ctrl or ⌘ switches it for a moment.) Test:
   `draw_corners_snap_to_elements_while_snapping`.
3. Viewer: the Draw button and menu (`apps/viewer/src/draw.rs`), the step bar, the readout
   (`gizmo_readout`), and test hooks. Test: the browser test above.
4. README: the controls table and a Draw paragraph.

## Risks and open questions

- Drawn elements are always upright and axis-aligned; a rotated footprint (the first edge setting
  the direction) would need a fourth input or a modifier. Open.
- Typing exact dimensions while drawing is not supported yet; the grid, snaps and the editor's
  size fields cover it for now.
- The grid fades out around the pointer only; a full work-plane grid might read better at a
  distance. Worth a look with users.
- The desktop app gets B and the overlay from the session, but no Draw button or step bar.
