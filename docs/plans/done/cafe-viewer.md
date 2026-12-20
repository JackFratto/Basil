# Open the café and replay the installation decision

- Status: Done in [#16](https://github.com/JackFratto/Basil/pull/16), scope approved by Nick
- Owner: Codex with Nick
- Epic: [LAYOUT](../../backlog/layout.md)
- Links: [Café sample](cafe-sample.md), [coordination study](../active/cafe-coordination.md)

## Goal

Open the finished café with `?sample=cafe`. Select the sink, see the system and
scrub back. Move the counter assembly one metre and see both gaps. Try an early
installation and restore the links to see why the counter must follow both runs.

## Research

The sample already includes dates, links and groups. The viewer loads its project
in `apps/viewer/src/app.rs`. Reuse its existing framing, tools and timeline.
Keep routing and automatic warnings separate.

## Steps

1. LAYOUT-03. Select the sample at startup in `apps/viewer/src/app.rs`. Check
   framing, selection, scrubbing and fallback in `apps/viewer/tests/browser.rs`.
   Document the URL in `README.md`.
2. LAYOUT-04. Add a WebDriver replay and README walkthrough. Check the move,
   dimensions (DIM-003), fixed ends, undo, redo and dates before and after
   restoring each link (SCH-001). Capture screenshots from the real controls.

Run lint and native tests on every commit, plus browser tests for both changes.

## Risks and open questions

Keep default startup unchanged. Use projected positions and named controls so
tests do not depend on fixed window coordinates. Leave panel layout, tool
behavior and appearance alone.
