# Editable service routes

- Status: Done in [#17](https://github.com/JackFratto/Basil/pull/17). Nick approved the plan with a project-specific tolerance.
- Owner: Nick with Codex, continuing the plan drafted with Claude
- Epic: [LAYOUT](../../backlog/layout.md), tasks LAYOUT-05 to LAYOUT-07
- Links: [Café coordination](../active/cafe-coordination.md), [café sample](cafe-sample.md),
  [ADR 0002](../../decisions/0002-commands-in-observations-out.md),
  [ADR 0003](../../decisions/0003-f64-core-camera-relative-f32.md),
  [ADR 0010](../../decisions/0010-keep-routes-on-runs.md)

## Goal

Each café run gets a route: the line its pipe or cable follows, from one end through ordered
bends to the other. Each end names the component it is meant to meet, and the point on that
component. In native tests, one serialized command moves a bend of the waste route. Both ends,
the other route, and every pose, date and link stay where they were. After the one-metre counter
move, a read-only report lists exactly two ends: the sink end of the waste run and the outlet
end of the cable tray, each with a 1 m gap. Reconnecting the waste end leaves only the
electrical report, and restoring the original path and poses leaves none. The same holds at `SURVEY_OFFSET`.
Every existing invariant holds. Fixtures, renderer, viewer and interaction tools stay unchanged.

## Research

Entities carry identity, a system (`props::SYSTEM`), dates, install links (`predecessors`) and
a group. Geometry is a box only, and box assumptions run through bounds, picking, rendering,
outlines, dimensions, snapping, the gizmo and blackprints ([MESH](../../backlog/mesh.md)).
Session undo diffs entities by value (`Change::between` in `crates/basil-session/src/lib.rs`).
The café's waste run (5) and cable tray (6) are straight boxes. Their ends meet the drain and
panel, and the sink and outlet, at the contacts documented on `cafe_project`.

In Revit and IFC, a pipe or cable tray is an element with a path. Connectors (IFC ports) at its
ends pair with a fixture's connectors. That pairing is separate from scheduling.

| Option | For | Against |
|---|---|---|
| **A route on the run entity (chosen)** | Identity, system, dates, install links, groups, removal, save and undo already exist for entities. Install links stay in `predecessors` and physical connections live in the route, so the two stay separate | The run's box stays the drawn stand-in until LAYOUT-08 draws routes |
| A separate list of routes in the scene | Entities don't change | Routes would have no dates or links, though the [vision](../../vision.md) has an electrician change when a route goes in. The café would describe each run twice. Undo would need session changes |
| A new geometry kind | One model for every shape | Touches every box assumption listed above, which is MESH-sized |

## Design

### The route

An entity may have a `route`. A route has a `start` end, ordered `bends` and an `end` end.
Each end has a `point` and an optional `attach`: the component `entity` it is meant to meet,
and the point `at` on that component.

- **Frames.** Route points are in the run's own frame, like its box: world = origin + rotation
  × point. Moving or turning the run carries its route. Editing a route never changes the
  run's pose. `at` is in the component's frame, so the intended point follows the component.
- **Identity.** A route is known by its run's `EntityId`. Its ends are the start and the end.
  Its system is the run's `system` property, and route edits don't change properties.
- **Connection.** An end's gap is the world distance from its point to its attachment's
  point. Require exact contact by default (0 m), allowing for floating-point roundoff.
  Each scene can set its own inclusive limit in metres. This follows the precedent of
  [Plant 3D project offsets](https://help.autodesk.com/cloudhelp/2022/ENU/Plant3D-UserGuide/files/GUID-E1E0CDEF-6717-4974-9DD6-C514B4C70B0B.htm).
  The setting checks model alignment only. It does not certify construction tolerances.
- **Intent only.** Only `attach` makes a connection. A component that happens to touch an end
  doesn't.

### Commands and observations

- `Command::SetRoute { id, route }` sets a run's route exactly, or clears it with `None`. It
  reports `EntitiesChanged` for the run, and no date or link moves. Setting the same route
  reports nothing (ENG-001).
- `UpsertEntities` accepts routes too, with the same checks.
- `SetConnectionTolerance { metres }` accepts finite non-negative values. It changes
  the scene setting without moving geometry. Omit zero in serialized scenes and
  default older scenes to zero. A new scene starts at zero.
- Rejected edits change nothing (SCH-002): an unknown run, a non-finite point, an end attached
  to its own run, or a new attachment to an entity that doesn't exist.
- `Scene::broken_connections()` lists each broken end with its run, side (start or end),
  component and gap. A missing component has no gap. The list is ordered by run ID, start
  before end. It reads the scene and changes nothing.

### Cases

| Case | Result |
|---|---|
| Default limit, gap 0 or 0.001 mm | Connected at 0, broken at 0.001 mm |
| Example project limit 1 mm, gap 0.999 mm or exactly 1 mm | Connected |
| Same limit, gap 1.001 mm or 1 m | Broken, with the gap |
| Same layout at `SURVEY_OFFSET` | The same reports, gaps within 10⁻⁸ m |
| Component and end moved together, or the whole assembly | Connected |
| An unrelated part touching the end | Ignored: the gap is still measured to the intended component |
| End with no `attach` | Never reported |
| The attached component is removed | The route keeps the attachment and reports it missing. Restoring the same ID (undo, or upserting it) clears the report. Edits to that route may keep the reference |
| The run is removed | Its route goes with it |

### Undo, save and proposals

- **Undo.** `Session::edit` diffs entities by value, so a `SetRoute` is one undoable step.
  Deleting the outlet and then its tray revealed a special case. Undo must restore the
  tray with the outlet still missing. For these snapshots history uses `RestoreEntities`
  with the exact list of missing target IDs. Regular upserts still reject new missing
  targets. Tests in `crates/basil-session/tests/routes.rs` cover both paths.
- **Save.** `route` is optional and omitted when absent. A project without routes serializes
  exactly as before, so fixtures don't change. SAVE-02 saves routes with their entities, and
  LAYOUT-10 checks the round trip.
- **Proposals** (LAYOUT-13 and LAYOUT-14). A proposal keeps the route, the run's pose
  and system, scene tolerance and both component poses it was made from. A change to any of these,
  removal of a referenced entity or resolution of the break invalidates the proposal.

### Rendering and picking (LAYOUT-08, not in this plan)

Draw each segment as a thin box from the existing box primitive, turned along the segment, in
the run's system color. Take its cross-section from the run's box. A run with a route draws its
segments instead of its box, and picking a segment selects the run. The run's bounds become the
union of its segments. That is the one box assumption LAYOUT-08 has to change. LAYOUT-09 marks
each broken end.

### API, invariants and fixtures

- `types.d.ts` gains `Route`, `RouteEnd`, `Attachment`, an optional `Entity.route` and
  `SetRoute`, `RestoreEntities`, plus the tolerance command and change event.
- The new CON-001 invariant requires reporting a broken end exactly when its intended
  component is missing or the gap exceeds the scene limit after accounting for roundoff.
  The report changes nothing, lists ends by run and then start before end, and is the same at
  survey coordinates.
- No fixture changes and no new dependencies.

## Steps

1. **LAYOUT-05.** This plan. A person approves it, including the new CON invariant.
2. **LAYOUT-06.** Add `Route`, `RouteEnd`, `Attachment`, `Entity.route` and `SetRoute` in
   `crates/basil-core/src/scene.rs` and `crates/basil-core/src/engine.rs`. Give the café's waste
   run and cable tray routes in `crates/basil-sample/src/lib.rs`, each with one bend at its
   midpoint. Regenerate `types.d.ts` with the TypeScript test in bless mode. Move one bend at both
   offsets and compare complete entities. Check rejections leave the scene unchanged. Remove the
   sink, restore it, and check the attachment survives. Undo a `SetRoute` through a session.
3. **LAYOUT-07.** Add the scene tolerance and `Scene::broken_connections` in
   `crates/basil-core/src/scene.rs`. Register CON-001 with a property test in
   `crates/basil-conformance`. Tests in `crates/basil-sample/src/lib.rs`: no breaks at the
   start, two ordered breaks after the move, every row of the cases table, reconnecting the
   waste end, and restoring.

Run `cargo xtask lint` and `cargo xtask test --native` on every commit. Run
`cargo xtask test --browser` for binding changes. Keep session changes to history
and reserving referenced IDs. Test both without the viewer.
Leave `apps/viewer`, `crates/basil-web` and `crates/basil-render` alone.

## Risks and open questions

- Until LAYOUT-08, the viewer draws the run's straight box even after a bend moves. No viewer
  control edits routes before then.
- Restoring an ID means restoring that component. Reserve IDs still referenced by
  routes when inserting or duplicating parts so a new part cannot inherit a deleted outlet.
- Tools and agents give `SetRoute` points in the run's frame. AGENT tasks can add a
  world-coordinate helper if agents need one.
- Reversal: no file format stores routes until SAVE-01 is decided. Until then, removing the
  field, the command and the report is a small change. Moving routes to their own list later
  would mean migrating saved files.
