# 0013. Project files write each shape once

- Status: Accepted
- Date: 2026-12-24

## Context

A building repeats its windows, doors and columns, and a mesh is most of what an element takes to
write. Version 1 of the project file (ADR 0011) writes a mesh with every element that has it.
ADR 0012 left sharing until a real export passed 50 MB, or 1 s to save or open. Importing IFC
files makes repeated shapes normal, and the worker that reads them has to send its result to the
page, which is the same problem.

## Decision

Write version 2. It adds `shapes` beside `scene`: a list of meshes, each with the IDs of the
elements that have it. In `scene`, such an element is written as the box around its mesh.

- Reading puts each mesh back, and elements with the same one share it in memory. A list that
  names an element that isn't there, names one twice or doesn't match its size is refused, and
  the open project stays as it was.
- Version 1 files still open. A test keeps one, written by the last build that wrote them.
- An older build refuses a version 2 file, because it checks the version first.
- Shapes are equal when their triangles are the same numbers in the same order. Nothing is
  rounded or simplified.

The box in `scene` means the code that writes elements doesn't know about shapes, so a field added
to an element is saved without a change here.

The alternative was a reference inside each element's geometry. It reads more plainly, but needs
a second description of an element to keep in step with the first.

## Consequences

- Imported walls with a window opening each, natively on a Ryzen 7 9700X:

  | Walls | Lengths | File | Save | Open |
  |---|---|---|---|---|
  | 5,000 | 5 | 1.9 MB | 4 ms | 29 ms |
  | 20,000 | 5 | 7.5 MB | 23 ms | 0.3 s |
  | 20,000 | 4,000 | 18.6 MB | 75 ms | 0.3 s |

- This replaces part 4 of ADR 0012, that files stay version 1, and the version number in
  ADR 0011. The rest of both stands.
- Someone reading a file by hand has to look in `shapes` for an element's mesh.

It can be reversed with a new version that keeps readers for 1 and 2. Only
`basil_session::project` and `basil_core::shapes` know the format.
