# Sketch and repair café services

- Status: Done in [PR #18](https://github.com/JackFratto/Basil/pull/18) after Nick approved the plan
- Owner: Nick with Codex
- Epic: [LAYOUT](../../backlog/layout.md)
- Links: [Service routes](service-routes.md), [café coordination](../active/cafe-coordination.md)

## Goal

A reviewer can select the waste run and cable tray, sketch bends between
components, adjust a bend, and undo or cancel. After a counter move they can
locate two 1 m gaps and reconnect one without disturbing the other or its dates.

## Research

The scene already stores local paths, intended contacts and CON-001 reports.
The renderer draws one box per entity. Use oriented boxes for the path, shared
by drawing, picking and framing. Keep the same run ID, material, system and
installation links. The session owns temporary tools, previews and history.
Use a separate viewer module and scoped styles for the controls. Leave the
dock, Draw, Insert and navigation workflows intact.

## Steps

1. LAYOUT-08. Add segment geometry, serializable session actions and a contextual
   route tool. Select the starting component, click to place bends on a horizontal
   plane and select the destination. Reuse existing contacts when available.
   Test both systems, ray picking away from the old box, fixed endpoints, undo,
   redo and Escape in native tests and Chrome.
2. LAYOUT-09. Show each broken end from the existing report. Locate and preview
   a selected contact, then reconnect it in one undoable edit. A missing target
   stays unresolved. Test two gaps, cancel, repair, undo and redo in Chrome,
   and compare unchanged installations and the other route.

Run lint and native tests per commit. Also run browser tests and capture Chrome
screenshots for both implementations.

## Risks and open questions

A draft must never overwrite a newer model edit. Discard the draft if the
underlying model changes. Show the existing path until a change is committed.
This work does not add automatic routing, AI proposals or engineering checks.

## Verification

The [browser tests](../../../apps/viewer/tests/browser/routes.rs) capture the
two sketches, a bend preview, the resulting edit, two warnings, a repair preview
and the remaining electrical warning under `target/e2e/routes-*.png`.
The [session tests](../../../crates/basil-session/tests/routes.rs) exercise
serialized actions, picking, history, survey coordinates, rotated contacts,
missing components and stale previews.
