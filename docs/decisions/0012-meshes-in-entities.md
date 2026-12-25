# 0012. Meshes live in their entities, centered on the origin

- Status: Accepted
- Date: 2026-12-21

## Context

An architect's model is triangle meshes, and Basil had only boxes. Snapping, dimensions, the
gizmo and box selection all find an element's faces at `origin ± rotation * size / 2`, and a
`Pose` carries a size that edits may change. The
[mesh geometry plan](../plans/active/mesh-geometry.md) has the research and the alternatives.

## Decision

1. A mesh is centered on its entity's origin. Vertices are f32 offsets from it (ADR 0003), and
   its bounds are symmetric about it, so tools for boxes work on a mesh's bounds.
2. `Pose::size` reports a mesh's bounds, and edits can't change it. A command that would
   resize a mesh is refused and changes nothing. Move and Rotate work; Scale isn't offered.
3. `Geometry::Mesh` holds its triangles behind an `Arc`. A mesh is checked when it is made and
   never changes, so copies and undo share it. A mesh can't carry a route.
4. Project files stay JSON version 1 (ADR 0011). Replaced by
   [ADR 0013](0013-write-each-shape-once.md).

## Consequences

- Import has to center each product's vertices, so an entity's origin is not the point the
  architect's software placed it by.
- An older build refuses a file with a mesh, because it doesn't know the geometry type.
- Repeated meshes, such as windows, are written once per element. IFC-06 measures a real
  export and moves to version 2 above 50 MB, or 1 s to save or open in Chrome.
- `Geometry` is no longer `Copy`, so Rust callers clone it.

Each part can be reversed. An optional offset can restore an authored origin, and files without
it still read the same. Resizing can be allowed later without a new format. Shared meshes would
be a new file version that keeps a reader for version 1. It gets costlier once people have
saved files with meshes.
