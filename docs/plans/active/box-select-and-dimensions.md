# Box select, hull highlights and ⌥ dimensions

- Status: Approved by Jack on 2026-12-13; implemented, awaiting review
- Owner: Jack
- Links: [dynamic panels](dynamic-panels.md), [vision](../../vision.md)

## Goal

Left-drag in the view draws a selection box, as in CAD tools, and the camera moves to the right
button. A selected element is marked by one solid outline around its convex hull. Dimensions
appear only while ⌥ (Alt) is held over an element, drawn as solid lines with labels in
DotGothic16. Done when browser tests show: a left-to-right drag selects exactly the elements
inside the box and a right-to-left drag also those it touches; Shift adds to the selection;
right-drag turns the view and Alt+left-drag orbits; each selected element shows its hull outline;
holding ⌥ over an element shows its dimensions and releasing ⌥ hides them (a click shows none);
and the dimension labels render in DotGothic16. New invariants SEL-001 and SEL-002 pass, and the
reworded INP-002, INP-003, REN-006, DIM-001 and DIM-003 pass.

## Research

What exists:

- **Input** (`crates/basil-core/src/input.rs`): bindings are data. `orbit_button: Primary` turns
  the view in place (INP-003), Alt + it orbits about the point pressed (INP-002), and
  `pan_buttons: [Middle, Secondary]` and Shift + the rotate button pan. One conformance fixture,
  `input-drag-look`, replays a left-button look drag: its input becomes the right button, and
  its recorded expectations stay as they are (the look itself doesn't change).
- **Selection** (`crates/basil-session/src/lib.rs`): one element (`selection: Option<EntityId>`).
  A primary click with no drag picks it (`Session::input`); about 40 call sites across the
  session, the web viewer and the desktop app read it. The gizmo, the details editor and card,
  the dimensions and Delete all act on that one element.
- **Highlight** (`crates/basil-render/src/frame.rs`): `FrameOptions::highlight: Option<EntityId>`
  draws the selected element's edges in heavier black ink (REN-006). The edge builder already
  classifies silhouette edges, which for a box are exactly its convex hull on screen.
- **Dimensions** (`crates/basil-session/src/annotate.rs`): exact lines already (no wobble), but
  drawn in a drafting style: hairline extension lines, a dimension line running past its ends
  and slash ticks, labeled in a handwriting font (`--hand`, Architects Daughter). They follow the
  selection (DIM-001, DIM-003). The desktop app draws the same labels with gpui.

Choices made with Jack: right-drag turns the view, Alt + left-drag orbits, middle-drag pans; the
highlight is the hull outline only (no fill), one per selected element; dimensions only with ⌥.

Other choices, proposed:

- **Window and crossing**, as in AutoCAD and Revit: dragging left to right selects what lies
  wholly inside the box (a solid box); right to left, everything it touches (a dashed box).
- **Shift adds**: Shift + drag adds what the box catches; Shift + click toggles one element. A
  plain click replaces the selection; a click on nothing clears it.
- **One selected element stays special.** `Session::selection()` keeps meaning "the one selected
  element" (none when several are), and a new `Session::selected()` lists them all. The editor,
  the details card and the rotate and scale tools keep working on one element; with several
  selected, the panel shows how many and their total cost, and Move, Delete and Hide act on all
  of them. Rotating and scaling many at once is a later step.

## Steps

1. **Camera on the right button.** Default bindings: the rotate button is Secondary (turn in
   place), Alt + Primary or Alt + Secondary orbits, Middle and Shift + Secondary pan, and a plain
   Primary drag moves no camera. The viewer suppresses the context menu on the canvas. Spec
   changes: INP-002 and INP-003 name the new buttons. Files: `input.rs`, the conformance input
   strategies, `apps/viewer/src/app.rs`, `apps/desktop/src/app.rs` (hint text). Test: INP-001 to
   INP-003; browser tests for right-drag turning, Alt-drag orbiting, middle-drag panning.
2. **Many selected.** `Session` holds an ordered set; `Action::Select { ids, mode }` (replace,
   add, toggle) and `ClearSelection`; Delete, Hide and the Move gizmo act on every selected
   element in one undo step. The panel marks every selected row (Shift-click toggles a row), the
   Sequence every selected node, the Blackprint every selected component. Files: `basil-session`
   (`lib.rs`, `action.rs`), `panel.rs`, `sequence.rs`, `blueprint.rs`, `basil-wasm` types. Test:
   session unit tests (select, toggle, move many, delete many, undo); the existing browser tests.
3. **Box select.** A primary drag that isn't on a gizmo handle draws a box; on release it selects
   by window or crossing (Shift adds). Shown elements only: hidden ones and those outside the
   current time are skipped, ghosts count in Inspect mode as they do for clicks. The session
   exposes the box for hosts to draw (`Session::marquee()`); the viewer draws it as a DOM
   rectangle, the desktop app as a quad. New invariants: SEL-001 (window selects exactly what is
   inside on screen, crossing what the box touches) and SEL-002 (Shift adds, a click replaces,
   a click on nothing clears). Files: `basil-session`, `app.rs`, `style.css`, desktop. Test:
   property tests for SEL-001 and SEL-002 over random scenes and cameras; a browser test that
   drags both ways over the sample building.
4. **Hull outlines.** `FrameOptions::highlight` becomes a list; each highlighted element's
   silhouette is drawn as one solid line on top of everything (the annotation pass), and its own
   edges keep their normal ink. Spec change: REN-006 reads "highlighting draws each element's
   convex-hull outline and changes nothing else". Files: `frame.rs`, `wgpu_backend`. Test:
   REN-006 in both projections; a browser test that a selected column's outline is drawn.
5. **⌥ dimensions.** The session tracks Alt from pointer events and from the hosts' key events;
   the dimensioned element is the one under the pointer while Alt is held and no button is down
   (or the one an Alt-drag of the gizmo is moving). Selection alone shows none. Spec changes:
   DIM-001 and DIM-003 say "while ⌥ is held over it" instead of "selected". Files:
   `basil-session`, `app.rs` (forward Alt down and up, and clear it on blur), desktop. Test: DIM
   suite; a browser test that hovering with ⌥ shows the labels, releasing hides them and a
   click shows none.
6. **Solid dimensions in DotGothic16.** One weight (1.5 px), the dimension line ending at its
   extension lines with square end bars instead of slash ticks, no overshoot. Labels in
   DotGothic16 (SIL Open Font License), shipped with the viewer from
   `apps/viewer/assets/fonts/` (no font CDN, so it works offline and in CI) and embedded in the
   desktop app. Files: `annotate.rs`, `style.css`, `index.html`, `apps/desktop`. Test: DIM-002;
   a browser test that the labels' computed font is DotGothic16; gallery images.
7. **Docs.** README controls and selection sections, desktop hints, screenshots in the PR.

## What changed while building it

- Dimension lines end in arrowheads, not square end bars: the extension lines pass through the
  dimension line's ends, so a bar there would lie on them unseen.
- The font ships with `basil-session` (`assets/fonts/`, exported as `MEASUREMENT_FONT`), so the
  viewer (copied by Trunk) and the desktop app (loaded into gpui) use one file. It is a subset
  of DotGothic16 with printable ASCII and `−°×±`, 18 KB. Labels and the gizmo readout use it at
  16 px, its design size.
- A press clears the hover; it comes back when the buttons are up, so ⌥ right after a click
  shows that element's dimensions without moving the mouse.
- A box can start anywhere but on the gizmo: pressing the selection's gizmo still moves it.
- DIM-002's test had become vacuous when dimensions moved to the selection (it hovered and
  checked an empty list); it now measures with ⌥ and asserts there are dimensions.
- The survey-scale browser test's orbit had become a plain drag (now a selection box); it orbits
  with Alt again and checks the camera moved.

## Risks and open questions

- Trackpads have no middle button: they pan with Shift + right-drag (two-finger click and drag)
  and orbit with Alt + drag. Worth a look at the trackpad experience after this lands.
- Right-drag in browsers opens the context menu unless suppressed on the canvas; the browser
  tests cover it.
- About 40 single-selection call sites: keeping `selection()` as "the one selected element"
  limits the churn, but every one is checked.
- Rotating and scaling several elements at once (about the selection's center) is left for a
  later step; their tools are disabled while several are selected.
