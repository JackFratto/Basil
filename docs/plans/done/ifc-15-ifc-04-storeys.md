# IFC-15 and IFC-04: Read a building by storey

- Status: Done in [#10](https://github.com/JackFratto/Basil/pull/10), IFC-15 followed by IFC-04
- Owner: Codex with Nick
- Epic: [IFC](../../backlog/ifc.md), [roadmap promises 1 and 4](../../roadmap.md#what-10-promises)
- Links: [IFC-15](../../backlog/ifc.md#ifc-15-add-a-two-storey-ifc4-test-model), [IFC-04](../../backlog/ifc.md#ifc-04-build-groups-from-the-spatial-structure), [ADR 0009](../../decisions/0009-read-ifc-with-ifc-lite.md)

## Goal

Read a two-storey IFC4 model and identify which wall goes on which floor before
building meshes. The upper storey occurs first in the export. The resulting tree
shows the ground floor first, then the upper floor at 3 m. Both native and Chrome
tests must agree on membership by GlobalId. The hierarchy must satisfy GRP-001.

## Research

The [IFC reader](../../../crates/basil-ifc/src/lib.rs) lists products in file order.
The [public samples](../../../crates/basil-ifc/tests/data/README.md) each have a single
storey. Use explicit IFC relationships for membership and storey elevations for
ordering. Keep import metadata outside the core group type. Leave the viewer and
geometry untouched.

## Steps

1. IFC-15. Add an original millimetre model with two extruded walls to
   `crates/basil-ifc/tests/data/`. Document the placements, expected bounds and
   property. Check all six product names, classes and IDs in
   `crates/basil-ifc/tests/samples.rs`.
2. IFC-04. Expose the site, building and storey hierarchy from `crates/basil-ifc/src/`.
   Test the exact tree and membership using IFC-15. Check ties, missing elevations,
   unplaced products, empty branches and invalid parent chains. Update the
   [backlog](../../backlog/README.md) and show the tree in the pull request.

Run `cargo xtask lint` and `cargo xtask test --native` for each commit and
`cargo xtask test --browser` for each IFC change.

## Risks and open questions

Neither file order nor names uniquely identify a storey. Keep IDs distinct and
report ambiguous hierarchies instead of choosing a parent by accident. Geometry
bounds are reference values for IFC-06. Space and zone grouping remain out of scope.
