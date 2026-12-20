# Café sample and counter move

- Status: Done in [#15](https://github.com/JackFratto/Basil/pull/15), approved by Nick
- Owner: Codex with Nick
- Epic: [LAYOUT](../../backlog/layout.md)
- Links: [Café coordination](../active/cafe-coordination.md)

## Goal

Load a second sample at local and survey coordinates. Moving the counter one metre
opens a one metre gap at both service ends. Restoring the poses closes both gaps.
Restoring the two install links moves an early counter date behind both services.

## Research

`crates/basil-sample/src/lib.rs` builds groups, boxes, dates and terrain. The core
already exposes poses, bounds, links and installation order. Use these observations
to check contact points without adding a route model or changing the viewer.

## Steps

1. LAYOUT-01. Add the café to `crates/basil-sample/src/lib.rs`. Verify stable IDs,
   groups, systems, level ground, service contacts and dates at both offsets
   (GRP-001, SYS-001, SCH-001). Keep the reference project unchanged.
2. LAYOUT-02. In the same crate, replay the move with one `SetPoses` command,
   compare the fixed parts and restore the original layout. Separately test
   unlinking, redating and restoring the schedule (SCH-001 to SCH-004).

Run `cargo xtask lint` and `cargo xtask test --native` for each commit. Render
the observed states offscreen for review.

## Risks and open questions

Use a small tolerance for survey-coordinate roundoff. The gaps measure documented
face contacts on these boxes only. Automatic warnings and viewer access have their
own tasks.
