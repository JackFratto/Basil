# Dynamic panels

- Status: Approved by Jack on 2026-12-13; implemented, awaiting review
- Owner: Jack
- Links: [vision](../../vision.md)

## Goal

The viewer's floating windows become slots that can show any panel, as areas do in Blender. Each
window's header is the panel's icon and name and nothing else; clicking the icon lists the panels
and swaps what the window shows. Dragging a window's edge all the way in collapses it, but only
when the mouse is released: until then it snaps collapsed while you hold it there and reopens if
you drag back. A collapsed window leaves a minimal expand button on its edge that opens it again.
Done when browser tests show: a header holds only an icon and a title; choosing Entities from the
sequence window's icon swaps the two windows' panels; a drag past the edge previews the collapse,
a drag back cancels it, and a release commits it; the expand button reopens the window at its
old size; and play, the date, undo and redo still work with every panel swapped away.

## Research

What exists (`apps/viewer`):

- Three fixed windows, each its own panel: the entity panel `#sidebar` (right; the tree, with
  the details editor below it), the sequence drawer `#sequence` (bottom) and the blackprint
  `#blueprint` (left, open only while a group's sheet is shown). `panel.rs`, `sequence.rs` and
  `blueprint.rs` own their contents; `index.html` and `style.css` place them.
- Headers carry controls: the sequence has play, the date, zoom − and +, and collapse; the entity
  window has undo, redo and collapse; the blackprint has close.
- `ui::splitter` resizes a window from its grip and remembers the size per browser. With a
  collapse callback it collapses as soon as the drag goes below the minimum, mid-drag: today only
  the sequence uses it. The entity window collapses with its ▴ button; the blackprint closes.
- `app::free_area` and `sync_insets` tell the engine what the windows cover, by window id.
- 33 places in `tests/browser.rs` use the window ids, the header buttons or the blackprint.

Constraints: the three panels' contents keep their state and listeners when they move, so a
panel moves between windows as a DOM subtree (`appendChild` moves it) rather than being rebuilt.
Each panel exists once.

Options for choosing a panel that another window already shows:

1. **Swap** (recommended): the two windows exchange panels. Nothing is ever shown twice or lost.
2. Allow duplicates: every panel would need to support several live copies (the tree, the
   sequence editor's drag state). Much larger, and rarely useful.

Where the header controls go:

- **Play, the date, undo and redo** act on the whole model, not on one panel, so they move to the
  top toolbar beside Insert and Frame all. They then work whichever panels are shown.
- **Zoom** in the sequence: ⌘/Ctrl + wheel already zooms its time axis; the − and + buttons go.
- **Collapse and close** buttons go: the edge drag, the expand button and L (the sequence's
  window) replace them.

## Steps

1. **Windows as slots.** Three slots, `#dock-right`, `#dock-bottom` and `#dock-left`, each a
   window with a header (an icon button and a title) and a body. The panels become `#entities`,
   `#install-sequence` and `#blackprint` blocks placed in a slot's body. Which panel each slot
   shows is remembered per browser, like sizes (defaults: Entities right, Install Sequence
   bottom, Blackprint left and collapsed). `free_area`, the size variables and the grips key on
   slots. Files: `index.html`, `style.css`, new `dock.rs`, `app.rs`, `ui.rs`. Test: the browser
   tests pass on the new ids; a header holds exactly an icon and a title.
2. **Swap from the icon.** Clicking a header's icon opens a small menu of the panels (icon and
   name; the current one marked). Choosing one shows it in that slot; if another slot shows it,
   the two swap. Panels redraw for their new size. Esc or a click outside closes the menu.
   Files: `dock.rs`, `sequence.rs` (redraw on move), `style.css`. Test: browser test that
   swapping the bottom slot to Entities puts Install Sequence on the right, both still work
   (select a row, drag the ruler), and the choice survives a reload.
3. **Sticky collapse.** Dragging a slot's grip below its minimum shows the slot collapsed while
   the button is held; dragging back above the minimum reopens it at the dragged size; releasing
   while collapsed commits, keeping the size from before the drag to reopen at. Every slot
   collapses this way. Files: `ui.rs` (`splitter`), `dock.rs`. Test: browser test that drags past
   the edge (collapsed shown, not committed), back (open again), and past again with a release
   (committed).
4. **Expand buttons.** A collapsed slot leaves a minimal button on its window edge (bottom
   center for the bottom slot, the side's middle for the others) that reopens it at its size,
   with its panel. L still toggles the slot showing Install Sequence. Files: `dock.rs`,
   `style.css`, `app.rs`. Test: browser test that the button reopens the slot at its old size,
   and that the free area and framing follow.
5. **Controls to the toolbar.** Play (Space), the date, undo and redo move to the top toolbar;
   zoom stays on ⌘/Ctrl + wheel. Opening a group's sheet shows Blackprint in the left slot and
   expands it. Files: `index.html`, `app.rs`, `panel.rs`, `blueprint.rs`. Test: browser tests
   that play, undo and redo work from the toolbar with the sequence and entities swapped or
   collapsed, and the existing playback and undo tests.
6. **Docs.** README (windows, controls table), screenshots in the PR.

## What changed while building it

- The splitter follows a drag on the window, not only on its grip. A browser may drop the
  grip's pointer capture while the button is still down (ChromeDriver does between action
  calls), and the drag back out of a held collapse must still arrive.
- A slot dragged shut reopens at its size from before that drag, even if the same drag resized
  it first.
- The panels are named Entities, Sequence and Blackprint (Jack), and the menu lists just their
  icons and names. Blackprint's icon is a Fibonacci box: a golden rectangle split twice, into
  a 13-square, an 8-square and the 8 × 5 rest (no spiral; Jack).
- Undo and redo join the tools in the top bar. Play and the date went there at first, then
  came out (Jack): Space plays the schedule, and the Sequence's ruler shows the date.
- The panels live in `apps/viewer/src/dock.rs`; the layout is kept in the DOM (which slot holds
  which panel, which are collapsed), so there is no second copy of it to fall out of step.

## Risks and open questions

- Each panel was laid out for one shape (the sequence wide, the entity tree tall). In another
  slot it will be cramped until it adapts; it scrolls meanwhile. Worth a follow-up per panel.
- The details editor stays inside Entities for now. A separate Details panel is the natural next
  kind once swapping works. Decide with Jack.
- What the expand button opens: proposed, the slot's last panel; its icon then swaps it. The
  alternative, a chooser straight away, costs a click every time.
- Narrow windows (≤ 720 px) keep their stacked layout; slots there collapse to their expand
  buttons the same way.
