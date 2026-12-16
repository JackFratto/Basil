# IFC-14: Measure GlobalId overlap between exports

- Status: Done in [#9](https://github.com/JackFratto/Basil/pull/9), approved by Nick
- Owner: Codex with Nick
- Epic: [IFC](../../backlog/ifc.md#ifc-14-measure-globalid-overlap-between-exports), [promise 6](../../roadmap.md#what-10-promises)
- Links: [IFC reader decision](../../decisions/0009-read-ifc-with-ifc-lite.md), [revision risk](../../research/2026-12-architects-draft-to-construction.md#opportunities)

## Goal

Compare two local IFC exports before relying on their IDs to preserve a sequence.
Print product totals and four counts of distinct GlobalIds. The public IFC4 house
compared with itself must give 20 products on each side, 20 one-to-one matches and
zero old-only, new-only or ambiguous IDs. Keep names, paths and IDs out of the output.

## Research

[`products`](../../../crates/basil-ifc/src/lib.rs) reads bytes in file order. Names and
row numbers can change between exports. Match exact, case-sensitive GlobalIds across
the two product lists and retain the classification for IFC-10. Count a repeated ID
on either side once as ambiguous, even when absent from the other file. A match
says nothing about changes to shape, properties or dates.

## Steps

1. Add the comparison to `crates/basil-ifc/src/lib.rs`. Test reordered and renamed
   products, case differences, additions, removals, duplicates on either or both sides,
   empty lists and reader errors. In `crates/basil-ifc/tests/samples.rs` verify the house
   in native Rust and Chrome.
2. Add `crates/basil-ifc/examples/overlap.rs` for local files. Document it in
   `crates/basil-ifc/tests/data/README.md`. Check counts on the public samples and
   nonzero exits without sensitive details for missing files and invalid input.
   Record the pull request in the [backlog](../../backlog/README.md).

Run `cargo xtask lint` and `cargo xtask test --native` for every commit. Run
`cargo xtask test --browser` for each IFC change. Compare changed paths with
[the viewer overhaul](https://github.com/JackFratto/Basil/pull/4) before handoff.

## Risks and open questions

- An exporter can regenerate IDs. Report low overlap directly without guessing
  replacements or modifying a project. Keep geometry, merging and viewer work out of scope.
- Public samples test the calculation. Estimating real revision stability needs two
  permitted exports of the same project from [USR-02](../../backlog/users.md).
