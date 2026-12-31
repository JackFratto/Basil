# Plans

A plan turns a goal into steps an agent or a person can carry out and check. Write one for any
change bigger than a small fix, before the code, in `active/`, from [TEMPLATE.md](TEMPLATE.md).

1. **Draft:** the goal as checks you can observe (name invariant IDs where they apply), the
   research behind it, then numbered steps, each with the files it touches and its test. Name
   the [roadmap](../roadmap.md) epic it serves ([how we work](../how-we-work.md)).
2. **Approved:** a person reads the plan and approves it before implementation starts. Changing
   the spec (an invariant, a fixture's expected values) always needs this.
3. **Done:** when the work has merged, set the status and move the file to `done/`. A plan that
   is dropped moves there too, with a line saying why.

Agents work from the plan and update it as they learn: a step that changes, an open question
that gets an answer. `cargo xtask docs-check` checks that every plan has a status line.

## Active

- [Open a real building](active/open-a-real-building.md): open and import IFC files with real
  geometry, and keep your work when the design changes (approved)
- [Mesh geometry](active/mesh-geometry.md): real shapes as well as boxes, so an architect's own
  building can open, draw and be edited (draft)
- [Café coordination](active/cafe-coordination.md) follows a counter move through
  plumbing, electrical and installation changes, directly and by AI agent (draft).
- [Terrain and survey data](active/terrain-and-survey.md): put the building's site into the 4D
  scene, starting with a topographic sample site (first slice approved; implemented, awaiting
  review)
- [Axonometric views](active/axonometric-views.md): parallel projections for drawing the
  building in its context (approved; implemented, awaiting review)
- [Agent command surface](active/agent-command-surface.md): an agent works on the project you have
  open, over MCP (approved)
- [Phase drawings](active/phase-drawings.md): a set of sheets made from the model and its dates, as
  PDF, DXF and quantities, in the viewer and for agents (approved; implemented, awaiting review)
- [Dynamic panels](active/dynamic-panels.md): windows as slots that can show any panel, swapped
  from the header's icon, with sticky collapse and expand buttons (approved; implemented,
  awaiting review)
- [Box select, hull highlights and ⌥ dimensions](active/box-select-and-dimensions.md): drag to
  select, the camera on the right button, solid dimensions in DotGothic16 while ⌥ is held
  (approved; implemented, awaiting review)
- [Fast group moves](active/fast-group-moves.md): dragging many elements costs only the move
  itself, proven with a benchmark (approved; implemented, awaiting review)
- [Draw tool](active/draw-tool.md): shape floors, roofs and structure in three clicks on a
  snapping grid, Esc to cancel (implemented at the user's request; plan awaiting approval)
- [Themes](active/themes.md): Light (pure white, the default), Dark and Paper, chosen in
  Settings or following the system, for the drawing and the panels (draft; implemented)
- [Drawn terrain and the card model](active/draw-terrain.md): draw ground in curves and colors,
  the site drawn as stacked sheets of card instead of contours, narrow lines in the Draw tool
  (draft; implemented, changes REN-019)
- [Voxel terrain](active/voxel-terrain.md): the ground as 0.5 m voxels, drawn as card, shaped
  with the lasso and the Paint, Raise, Lower and Smooth brushes (approved; implemented, superseded
  in part by smooth terrain)
- [Smooth terrain and site design tools](active/smooth-terrain.md): a smooth surface, drawn as a
  card model with a hard step at every level (the default) or shaded, soft brushes, Flatten,
  grading pads, slope and cut/fill, each gain measured (approved; implemented, awaiting review)

## Done

- [Phase a building](done/phase-a-building.md): sequence a building storey by storey with one link
  per pair of groups, on a timeline that stays readable, by hand or through an agent (#30)
- [Design with your agent](done/design-with-your-agent.md): ask in words, flip through ghost
  options in the building and keep one (#25)
- [IFC metadata](done/ifc-metadata.md): element types, properties and materials from an IFC file
- [Café with mixed editing](done/mixed-editing.md) replays the demo by hand, through an agent
  and with both (LAYOUT-15).
- [Café persistence and personal agent review](done/cafe-agent.md) covers LAYOUT-10 through LAYOUT-14.

- [Editable service routes](done/service-routes.md) covers editing a path, setting the
  scene tolerance and checking for broken connections (LAYOUT-05 through LAYOUT-07).
