# Mesh geometry

- Status: Draft. Nick asked on 2026-12-21 to widen this pull request (#23) and proceed, so it
  also holds the code for steps 1, 2 and 5. The decisions and the first three invariants are
  approved when a person approves it
- Owner: Claude, directed by Nick
- Epic: MESH (promises 1 and 3)
- Links: [MESH tasks](../../backlog/mesh.md),
  [ADR 0003](../../decisions/0003-f64-core-camera-relative-f32.md),
  [ADR 0011](../../decisions/0011-project-json.md),
  [ADR 0012](../../decisions/0012-meshes-in-entities.md) (decisions 1 to 4)

## Goal

An entity can be a triangle mesh as well as a box, so an architect's walls, stairs and roofs
look like themselves. It draws in every view mode, is picked where its surface is, moves,
rotates, snaps, saves and undoes like a box, and is exact at survey coordinates. Existing box
tests pass unchanged. A 20,000-element mesh model orbits in Chrome with a 95th percentile frame
time of at most 33.34 ms.

## Research

**Boxes are centered on their origin, and the tools rely on it.** `Pose` is an origin, a
rotation and a size. Snapping (`snap_points`), the gizmo (`stretch`), dimensions, drag-select,
placing on a face (`face_normal`) and blackprints all compute a face as
`origin ± rotation * size / 2`. `Entity::set_pose` rewrites the geometry to a box.

**Outlines are rebuilt on the CPU every frame.** `box_edges` projects and classifies 12 edges
per element. Measured on 2026-12-21 with 20,000 boxes in one native release build on a Windows
desktop, `FrameData::from_engine` alone took:

| Mode | Median | 95th percentile |
|---|---|---|
| Wireframe | 47.5 ms | 49.5 ms |
| Inspect | 18.1 ms | 19.3 ms |
| Render | 17.9 ms | 18.3 ms |

That excludes drawing, and Chrome was not measured. Wireframe misses the budget with boxes
alone, so meshes, with more edges each, need another way.

**JSON is large but fast.** 20,000 synthetic meshes of 100 vertices and 150 triangles came to
99 MB, written in 136 ms and read in 198 ms natively. That matches ADR 0011's estimate. With a
quarter as many unique meshes it was 25 MB. With the type as built, on the same desktop, 20,000
such meshes are 106 MB, written in 211 ms and read in 225 ms. Chrome is not measured.

**The browser draws with WebGL2**, which has no base instance, so many different meshes can't
simply share one instanced draw. Terrain already shows the pattern to follow: an
`Arc<TerrainMesh>` built once, uploaded once and shared between frames.

## Decisions to approve

1. **A mesh is centered on its entity's origin, like a box.** Import measures the mesh's bounds
   along the product's own axes and puts the origin at their center. Vertices are f32 offsets
   from it (ADR 0003). Bounds are symmetric about the origin by definition (the largest
   `|x|`, `|y|`, `|z|`), so they contain every vertex even if a file isn't centered.
   - *Why:* the box tools listed above keep working from the bounds, with no second offset to
     carry through each one.
   - *Instead of:* the origin at the IFC placement, as IFC-06 was first worded. That keeps the
     authored point but needs an offset in every tool.
   - *To reverse:* add an optional offset later. Files without it still read the same.
2. **`Pose::size` is the mesh's bounds, and read-only.** Move and rotate work. `SetPose` or
   `SetPoses` with another size, and `ScaleEntities` with a factor other than 1, are refused
   and change nothing. The Scale tool and the panel's size fields are off for meshes.
3. **Triangles live in the entity behind an `Arc`.** `Geometry::Mesh` holds an immutable
   `Arc<Mesh>` of positions and triangle indices, so undo and copies share it. Comparing two
   entities checks the pointer before the contents. `Geometry` stops being `Copy`. A route
   needs a box, so a mesh with a route is invalid.
   - *Instead of:* a table of meshes that entities name by ID. It saves space for repeated
     windows and furniture, but adds a command, missing references and cleanup.
4. **Files stay JSON, version 1.** Older builds refuse the unknown geometry type rather than
   misread it. IFC-06 measures a real export: above 50 MB, or 1 s to save or open in Chrome,
   write version 2 with repeated meshes stored once. Version 1 still opens.
5. **Outlines are prepared once and chosen on the GPU.** When a mesh is built, keep its boundary
   edges, creases (faces meeting at 30° or more) and possible silhouettes (gentler curved
   edges), and drop edges inside flat faces. Each keeps its two face normals, and the vertex
   shader decides what shows. No per-edge CPU work each frame.
6. **Drag-select and the selection outline use bounds at first.** Clicking and hovering use
   triangles. Since MESH-05 the selection outline is the convex hull of the mesh's own points,
   which is what REN-006 says for every element. A mesh partly behind the viewer keeps its bounds.

**Budget at 20,000 elements,** in Chrome at 1920 × 1080: 33.34 ms for the whole frame, of which
at most 8 ms is building `FrameData`. MESH-10 records the hardware. A model that mixes in many
boxes may need box outlines moved to the same path.

## New invariants

Each is a spec change, approved in the pull request that adds it. The first three are MSH-001,
MSH-002 and MSH-003.

| Invariant | Test | Task |
|---|---|---|
| A mesh's world bounds contain every vertex, at any pose | Property test, meshes up to 10^7 m out | MESH-02 |
| Moving or rotating a mesh keeps its triangles exactly, and resizing it is refused and changes nothing | Property test over the pose commands | MESH-02 |
| A ray hits a mesh only where a triangle is, at the right distance | Property test against a direct triangle test, and an L-shaped wall with a ray through its empty corner | MESH-03 |
| A mesh at a 5×10^6 m offset renders like one at the origin, in every mode | Render test, as REN-003 does for boxes | MESH-04 |

## Steps

The [backlog](../../backlog/mesh.md) has the criteria. Steps 1, 2 and 5 are built together in #23.
Until step 3, a mesh draws as its bounds. Each later step is one pull request.

1. **MESH-02, the type.** `scene.rs`, `engine.rs`, conformance strategies, `types.d.ts`, and an
   ADR for decisions 1 to 4. Test: the first two invariants, and a save, open and undo round trip.
2. **MESH-03, picking.** `scene.rs`, `geom.rs`. Bounds first, then triangles, hit from either
   side. Placing on a mesh uses the triangle's normal. Test: the third invariant.
3. **MESH-04, drawing.** `frame.rs`, `wgpu_backend`. Upload each `Arc<Mesh>` once, and draw
   repeats of it as instances. Test: the fourth invariant, REN-016 and REN-018 with meshes.
4. **MESH-05, outlines.** Decision 5. Test: a flat wall shows no diagonals and a cylinder shows
   its silhouette.
5. **MESH-06, MESH-07 and MESH-08, tools.** Mostly tests, since decision 1 lets the tools work
   from bounds.
6. **MESH-09, blackprints,** from the edges MESH-05 prepares, so it now follows that task.
7. **MESH-10, the budget,** measured as above.

IFC-06 can start after step 1 (with IFC-03 and IFC-05), and IFC-07 after step 3. Steps 1 and 2
stay out of the viewer's panels. Steps 3 and 4 change `basil-render`, so agree the timing with
whoever is changing the viewer.

## Risks and open questions

- **20,000 separate WebGL2 draws are too slow:** 52 ms in Inspect and 102 ms in Render
  ([measured](open-a-real-building.md#research)). MESH-10 merges meshes into large buffers, with each
  element's pose looked up by index.
- **Open or inside-out meshes.** Picking and drawing treat triangles as two-sided, and an edge
  with one face counts as a boundary.
- **ifc-lite may return vertices already placed in the world.** IFC-06 has to keep the product's
  rotation, or dimensions would follow the world's axes instead of the wall's.
- **For Nick or Jack:** approve decisions 1 to 6. Decision 1 is the costliest to change later.
