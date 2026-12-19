# Fast group moves

- Status: Approved by Jack on 2026-12-13; implemented, awaiting review
- Owner: Jack
- Links: [box select](box-select-and-dimensions.md)

## Goal

Dragging a group of selected elements costs what the move itself costs and nothing more: per
pointer move, writing their poses; per frame, drawing them. Done when a benchmark shows, for one
element and for all 73 in the sample: the time to handle a pointer move during a drag, at most a
small constant above the floor (the poses written, measured on their own) and independent of how
many rows the Entities panel and the Sequence have; zero changes to those panels' DOM while
dragging; and the benchmark fails CI if either regresses.

## Research

Measured (headless Chrome, the debug build `cargo xtask dev` serves; median of 40 moves):

| Pointer move | Before |
|---|---|
| Nothing changes (the floor of delivering an event) | under 0.1 ms (below the timer's resolution) |
| Dragging 1 element | 10.1 ms |
| Dragging all 73 | 220 ms (4 frames a second) |

The session itself handles the 73-element move in 0.35 ms (debug; 0.06 ms release), so over 99 %
of the time is elsewhere:

1. **One command per element.** The gizmo writes each element's pose with its own `SetPose`, so
   one pointer move is up to 73 commands, each reported as its own `EntitiesChanged` event.
2. **Every event rebuilds the panels.** The viewer answers each `EntitiesChanged` by rebuilding
   the Entities tree, re-rendering the Sequence and the Blackprint, and updating the legend: 32
   events on an average move, so 32 full rebuilds. Neither the tree nor the Sequence shows
   positions, so all of it is wasted while moving.
3. **Snap targets per move.** Every pointer move recomputes the snap points of every other
   element, though they can't change during the drag.

The floor: a pointer move during a drag must write N poses and request a frame; the frame then
draws every element, which it does whether anything moved or not. 1,000,000× faster (0.2 µs for
73 elements) is below the cost of the browser delivering one pointer event, so the goal is the
floor, proven by measurement.

## Steps

1. **A benchmark first.** A native one (`basil-session`, release: per-move cost for 1, 10 and 73
   selected, against the floor of writing that many poses into the scene), and a browser one
   (handler time per move from a batch of moves, so the timer's 0.1 ms resolution doesn't hide
   it, and a count of DOM changes in the Entities and Sequence panels during the drag). Record
   the before numbers here. Files: `crates/basil-session/tests/perf.rs`,
   `apps/viewer/tests/browser.rs`.
2. **One command per move.** `Command::SetPoses { poses }` writes many poses atomically in one
   pass over the scene (all valid and known, or nothing changes); the gizmo and the arrow-key
   nudges use it. Test: an ENT property test (atomic, exact poses, others untouched, one event).
3. **Moves say they are moves.** Edits that only change poses (`SetPose`, `SetPoses`,
   `MoveEntities`, `RotateEntities`, `ScaleEntities`) report `Event::EntitiesMoved { ids }`;
   every other edit still reports `EntitiesChanged`. Spec change: the ENT tests that expect
   `EntitiesChanged` for pose edits, and a new invariant ENT-00x: "an edit that only moves,
   turns or resizes elements reports `EntitiesMoved`, never `EntitiesChanged`".
4. **Hosts do the least.** The viewer skips the Entities tree, the Sequence and the legend on
   `EntitiesMoved`; the Blackprint (geometry) and the details editor's size fields refresh at most
   once per frame. Other model events also coalesce to one rebuild per frame. The desktop app
   follows. The session caches the drag's snap targets when the drag starts.
5. **Prove it.** Run the benchmark again; record before and after here and in the PR; set its
   budgets (per-move time within a small multiple of the floor, zero panel DOM changes while
   dragging) so CI fails on a regression.

## Results

Per pointer move during a gizmo drag; the browser's numbers from `group_moves_cost_the_floor`
(`apps/viewer/tests/browser.rs`, 200 moves timed together, headless Chrome), the native ones
from `crates/basil-session/tests/perf.rs` (400 moves):

| | Before | After (debug) | After (release) |
|---|---|---|---|
| Browser, floor: a pointer move that changes nothing | — | 0.030 ms | 0.019 ms |
| Browser, dragging 1 element | 10.1 ms | 0.20 ms | 0.032 ms |
| Browser, dragging all 73 | 220 ms | 0.13 ms | 0.023 ms |
| Entities and Sequence DOM changes during the drag | 32 rebuilds a move | 0 | 0 |
| Native session, 73 selected | 0.354 ms | 0.074 ms | 8.5 µs |
| Native floor: writing 73 poses (`SetPoses` alone) | — | 0.045 ms | 3.7 µs |

So on a release build, dragging all 73 elements costs 4 µs more than a pointer move over empty
paper: about 10,000× less than before, and the rest is the floor (the browser delivering the
event, the 73 poses written, the gizmo's ray). What a move adds natively is a constant ~5 µs
(the pointer ray and the snap search), the same for 1, 10 or 73 elements. The frame drawn
after is unchanged: it draws every element whether or not anything moved.

## What changed while building it

- Snapping got an index (`basil_core::snap::SnapIndex`): the drag's targets are projected
  once and bucketed into a screen grid of snap-radius cells, so each move looks only at the
  cells around its own few points instead of projecting and measuring thousands. Tested to
  choose exactly what the full search chooses (ties included), and rebuilt if the camera moves
  mid-drag. Without it, dragging one element (72 others to snap to) cost 0.6 ms a move.
- The benchmark counts DOM changes from the press to the frame after the last move: the
  press and release themselves change the hovered row, which is not moving.
- Undo and redo of a moved selection, and arrow-key nudges, are one `SetPoses` too.

## Risks and open questions

- Hosts or plugins that watched `EntitiesChanged` to follow moves must also handle
  `EntitiesMoved`. In this repo that is the session, the viewer and the desktop app; the
  TypeScript `Event` type gains the variant.
- Timing in CI varies: the budgets compare against the floor measured in the same run, not
  absolute milliseconds, and the DOM-change count is exact.
