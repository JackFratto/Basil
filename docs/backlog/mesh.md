# MESH: Mesh geometry

An architect's model is meshes, and a site is a surface. Basil draws boxes only
(`Geometry::Box` in `crates/basil-core/src/scene.rs`), and box assumptions run through bounds,
picking, rendering, outlines, dimensions, snapping, the gizmo and blackprints. This is the long
pole for IFC (promise 1) and survey import (promise 3). The [café walkthrough](layout.md)
uses the existing boxes and can proceed independently.

The tasks after MESH-01 follow the [mesh geometry plan](../plans/active/mesh-geometry.md). Meshes
draw as themselves since MESH-04, with their bounds outlined until MESH-05.

```mermaid
graph TD
  MESH01["MESH-01 Plan mesh geometry"] --> MESH02["MESH-02 Mesh type, bounds"]
  MESH02 --> MESH03["MESH-03 Pick triangles"]
  MESH02 --> MESH04["MESH-04 Render meshes"]
  MESH04 --> MESH05["MESH-05 Paper outlines"]
  MESH05 --> MESH10["MESH-10 20k elements at 30 fps"]
  MESH02 --> MESH06["MESH-06 Dimensions"]
  MESH02 --> MESH07["MESH-07 Snap to bounds"]
  MESH02 --> MESH08["MESH-08 Box-only scaling"]
  MESH05 --> MESH09["MESH-09 Blackprints"]
  MESH02 --> IFC06["IFC-06 Tessellate IFC"]:::ext
  MESH04 --> IFC07["IFC-07 Open IFC in viewer"]:::ext
  MESH02 --> SITE06["SITE-06 Terrain plan"]:::ext
  classDef ext stroke-dasharray: 5 5
```

### MESH-01: Plan mesh geometry

- Labels: needs-plan, spec-change
- Size: S
- Depends on: none
- Why: promises 1 and 3 in the [roadmap](../roadmap.md). `Entity::set_pose` rewrites
  geometry to a box from `Pose::size` today, so what "size" means for a mesh has to be decided
  before any code.

**Outcome.** An approved plan, `docs/plans/active/mesh-geometry.md`, whose steps are
MESH-02 to MESH-10 as confirmed or changed.

**Acceptance criteria**
- [ ] It keeps ADR 0003: an f64 origin per entity, with vertex positions as f32 offsets from it
- [ ] It decides what `Pose::size` means for a mesh (for example the local bounds, read-only)
      and which tools work on meshes (move and rotate yes; one-face scaling probably not)
- [ ] It proposes the new invariants, each with its test: bounds contain every vertex; picking
      hits triangles, not bounds; a mesh at a 5×10^6 m offset renders like one at the origin
- [ ] It sets a frame-time budget for a 20,000-element model, and checks the project file
      decision (SAVE-01) can store meshes
- [ ] Must not: start implementation before a person approves

**Out of scope.** Booleans and openings, which the IFC library resolves.

**Pointers.** `crates/basil-core/src/scene.rs` (`Geometry`, `Pose`, `Entity::set_pose`,
`world_bounds`, `raycast`); `crates/basil-render/src/frame.rs` (`box_edges`);
`crates/basil-core/src/snap.rs`; `crates/basil-core/src/manipulator.rs`;
`crates/basil-session/src/annotate.rs`; `crates/basil-session/src/blueprint.rs`;
[plan template](../plans/TEMPLATE.md).

**Done when.** `cargo xtask docs-check` passes, and a person has set the plan to Approved.

### MESH-02: Add a mesh geometry type with bounds

- Labels: spec-change
- Size: S
- Depends on: MESH-01
- Why: every other mesh task builds on the type.

**Outcome.** An entity can hold an indexed triangle mesh, and its bounds and validity are
correct.

**Acceptance criteria**
- [ ] `Geometry` gains a mesh variant (positions and triangle indices), with `local_bounds` and
      validation (finite positions, indices in range)
- [ ] Setting a mesh entity's pose moves and rotates it without turning it into a box
- [ ] Mesh bounds are symmetric about the entity's origin, and `Pose::size` reports them
- [ ] New invariants hold under randomized poses: world bounds contain every vertex; moving and
      rotating keep the triangles exactly, and resizing is refused and changes nothing
- [ ] A mesh survives save, open and undo
- [ ] `types.d.ts` is regenerated, and the change is additive
- [ ] Must not: change box behavior; every existing test passes unchanged

**Out of scope.** Rendering (MESH-04) and picking (MESH-03).

**Pointers.** `crates/basil-core/src/scene.rs`; `crates/basil-conformance/src/strategies.rs`;
`crates/basil-conformance/src/registry.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass, and a person approves
the new invariant.

### MESH-03: Pick meshes by their triangles

- Labels: spec-change
- Size: S
- Depends on: MESH-02
- Why: an L-shaped wall's bounding box covers empty space. Picking by bounds would select it
  through a doorway.

**Outcome.** Clicking or hovering selects a mesh only where a triangle is.

**Acceptance criteria**
- [ ] Raycasts test triangles after a bounds check, for meshes only
- [ ] A new invariant: a ray through the empty part of a mesh's bounds misses it, and a ray
      through a triangle hits it at the right distance
- [ ] Double-click pivots land on the mesh surface
- [ ] Must not: change box picking (the existing picking and CAM tests pass unchanged)

**Out of scope.** Acceleration structures, unless MESH-10 shows they're needed.

**Pointers.** `Scene::raycast` and `Entity` ray tests in `crates/basil-core/src/scene.rs`;
`crates/basil-core/src/geom.rs`; `Engine::pick` in `crates/basil-core/src/engine.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass.

### MESH-04: Render meshes in every view mode

- Labels: spec-change
- Size: M
- Depends on: MESH-02
- Why: promise 1. The architect has to see their building.

**Outcome.** Mesh entities draw in Wireframe, Inspect and Render, with colorings, hiding and
shadows behaving as they do for boxes.

**Acceptance criteria**
- [ ] `FrameData` carries mesh triangles camera-relative in f32 (ADR 0003)
- [ ] REN-016 (hidden leaves no trace) and REN-018 (colorings in every mode) hold for meshes,
      with render tests
- [ ] A new render invariant: a mesh at a 5×10^6 m offset renders identically to one at the
      origin, as REN-003 checks for boxes
- [ ] Meshes cast and receive shadows in Render mode
- [ ] Must not: change any box rendering test's expected pixels

**Out of scope.** Outlines (MESH-05) and performance (MESH-10).

**Pointers.** `crates/basil-render/src/frame.rs`; `crates/basil-render/src/wgpu_backend/mod.rs`;
`crates/basil-render/tests/render_invariants.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass, and the pull request
shows a rendered mesh in each mode.

### MESH-05: Draw mesh outlines in the paper style

- Labels: agent-ready
- Size: M
- Depends on: MESH-04
- Why: Basil's look is "a drawing on paper" ([README](../../README.md)), and outlines are what
  make it read as one.

**Outcome.** Meshes get ink outlines on silhouettes and creases, with hidden edges dashed in
Wireframe, like boxes.

**Acceptance criteria**
- [ ] Feature edges (crease angle above a threshold) and silhouette edges are outlined; flat
      triangulation edges are not
- [ ] The hand-drawn variation is seeded per element in object space, so nothing shimmers as
      the camera moves (the existing outline test, adapted to a mesh)
- [ ] Hidden edges are dashed and lighter in Wireframe
- [ ] Must not: change box outlines

**Out of scope.** Section cuts.

**Pointers.** `box_edges` and the outline classification in `crates/basil-render/src/frame.rs`;
`crates/basil-core/src/sketch.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass, and the pull request
shows Wireframe and Inspect screenshots of a mesh.

### MESH-06: Show mesh dimensions with Alt

- Labels: agent-ready
- Size: S
- Depends on: MESH-02
- Why: DIM-003 makes dimensions available on request while reviewing fit.

**Outcome.** Holding Alt over a mesh shows width, depth and height from its oriented bounds.

**Acceptance criteria**
- [ ] Dimensions use the mesh's local bounds along its own axes
- [ ] DIM-001 to DIM-003 hold for meshes, with session tests
- [ ] Must not show measurements on hover alone or change box dimensions

**Out of scope.** Dimensions between two elements.

**Pointers.** `crates/basil-session/src/annotate.rs`; `Session::dimensions`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass.

### MESH-07: Snap to mesh bounds while moving

- Labels: agent-ready
- Size: S
- Depends on: MESH-02
- Why: moving an imported element (a stair, a furniture block) onto another must click into
  place like boxes do.

**Outcome.** Moving any element snaps to a mesh's bounding-box corners, edge midpoints and face
centers.

**Acceptance criteria**
- [ ] Snap points for a mesh come from its oriented bounds
- [ ] SNP-001 and SNP-002 hold with meshes in the scene
- [ ] Must not: change snapping between boxes

**Out of scope.** Snapping to mesh vertices.

**Pointers.** `snap_points` in `crates/basil-core/src/snap.rs`; `crates/basil-conformance/src/snap.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass.

### MESH-08: Keep one-face scaling to boxes

- Labels: agent-ready
- Size: S
- Depends on: MESH-02
- Why: stretching one face (SCL-001) is defined for boxes. An imported mesh can't be
  stretched without distorting it.

**Outcome.** With a mesh selected, Move and Rotate work, and the Scale tool isn't offered.

**Acceptance criteria**
- [ ] The gizmo cycle (G) skips Scale for meshes, and the Scale tool icon is disabled
- [ ] Move and Rotate on a mesh are exact and reversible: the edit property tests (`ent_001`
      to `ent_006` in `crates/basil-conformance/src/engine.rs`) pass with meshes in their
      strategies
- [ ] SCL-001 holds for boxes. If its wording has to change, stop and report: that is a
      `spec-change`
- [ ] Must not: change box editing

**Out of scope.** Scaling meshes uniformly.

**Pointers.** `crates/basil-core/src/manipulator.rs`; `Action::NextTool` and `Action::SetTool`
in `crates/basil-session/src/action.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass.

### MESH-09: Draw meshes on blackprints

- Labels: agent-ready
- Size: M
- Depends on: MESH-05
- Why: blackprints (plan and elevations of a group) are how Basil hands a group to the field.
  Imported groups must draw too.

**Outcome.** A group of meshes draws in plan and elevation on its blackprint, with tags and its
component schedule.

**Acceptance criteria**
- [ ] Plan and elevations project the edges MESH-05 prepares, at the sheet's standard scale
- [ ] BLU-001 and GRP-002 hold for groups containing meshes
- [ ] Hovering a mesh on the sheet highlights it in 3D, as for boxes
- [ ] Must not: change blackprints of box-only groups

**Out of scope.** Hidden-line removal on sheets.

**Pointers.** `crates/basil-session/src/blueprint.rs` (`sheet`); `apps/viewer/src/blueprint.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass, and the pull request
shows a blackprint of a mesh group.

### MESH-10: Hold 30 fps on a 20,000-element mesh model

- Labels: agent-ready
- Size: M
- Depends on: MESH-05
- Why: a mid-size building export has thousands of elements, and the budget comes from
  MESH-01.

**Outcome.** Orbiting a generated 20,000-element mesh model holds the plan's budget (30 fps
unless it says otherwise) in Chrome.

**Acceptance criteria**
- [ ] A deterministic generator builds 20,000 mesh elements. Record the triangle count,
      viewport, mode, Chrome version and hardware so another person can repeat the run
- [ ] Repeat the same 30-second orbit after warm-up three times. Report median and
      95th percentile frame times for each run before and after any optimization
- [ ] Meet MESH-01's budget on each run. For a 30 fps target use a 95th percentile
      frame time of at most 33.34 ms. Keep this task open on a miss
- [ ] Must not: lower visual quality, hide elements or count idle frames to pass

**Out of scope.** Level-of-detail streaming.

**Pointers.** `crates/basil-sample/src/lib.rs`; `crates/basil-render/src/wgpu_backend/mod.rs`;
`BASIL_BENCH` in `cargo xtask desktop`, for a native comparison.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass, with timings in the pull
request.
