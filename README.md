# Basil

A Virtual Design & Construction (VDC) engine: 3D + time (4D), written in Rust, running in the
browser as WebAssembly on WebGL2 (and natively on the desktop), and built as a platform for
other developers.

```
apps/viewer  (browser, Trunk) ─► crates/basil-web  (canvas, DOM input, rAF loop) ─┐
crates/basil-wasm (JS bindings) ─► crates/basil-web                               ├► crates/basil-session (selection, gizmo, undo, playback, actions)
apps/desktop (native, gpui)  ─────── window, native input, embedded viewport ─────┘        ├► crates/basil-render (Renderer trait + wgpu)
                                                                                           └► crates/basil-core   (pure Rust: camera, input, 4D scene, engine)
crates/basil-conformance ─► basil-core   (the migration contract: invariants + fixtures)
crates/basil-sample      ─  the demo 4D project (shared by both apps and tests)
apps/cli (native, `basil mcp`) ─► basil-session, basil-ifc  (functions for coding agents)
xtask (cargo xtask) ─ project automation
```

Hosts are thin: everything a person does with a model (select, edit, undo, play, switch views,
hover) lives in the platform-neutral `basil-session` and is unit-tested natively. The browser
and desktop apps only translate platform input into session input and draw session state.

**Everything is Rust.** The only JavaScript is the loader glue that wasm-bindgen generates
(browsers can only start WASM from JS); there is no Node, npm, or hand-written JS anywhere in
the build, the app, or the tests.

## Conventions

| | |
|---|---|
| World axes | Right-handed, **Z-up** (+X east, +Y north), the same as IFC/Revit/Navisworks |
| Units | Meters |
| Precision | `f64` everywhere in the core. GPUs only see camera-relative `f32` (no jitter at survey coordinates) |
| Time | `Timestamp` = seconds since the Unix epoch (UTC). Entities have a half-open `Lifespan [start, end)` |
| Screen | Logical (CSS) pixels, origin top-left, +y down |
| Depth | wgpu/WebGPU convention: clip depth in `[0, 1]` |

## Design principles

1. **Commands in, observations out.** Every state change is a serializable `Command`, and the
   engine is a deterministic reducer. That gives replay, undo, collaboration, logging, and
   language-neutral test fixtures.
2. **The contract is observables.** Tests and bindings inspect `CameraObservation`, never
   internal state, so implementations can be rewritten freely.
3. **Pure core.** `basil-core` has no GPU, web, or I/O dependencies. It runs natively, in WASM,
   in a worker, or headless in Node.
4. **Swappable layers.** Renderers implement `Renderer`, cameras implement `CameraModel`, and
   input bindings and keymaps are plain data (`InputBindings`, `Keymap`). App actions (undo,
   play, set view mode, ...) are serializable `Action`s, so buttons, keys, menus and plugins all
   go through the same path.
5. **Render on demand.** Commands that change nothing emit no events and request no redraw, so an
   idle viewer uses no GPU.
6. **Types flow from Rust.** For JavaScript consumers, `crates/basil-wasm/src/types.d.ts` is
   generated from the Rust types (ts-rs) and compiled into the npm package's `.d.ts`, so the JS
   API cannot drift from the engine.

## The migration contract

> A change is a valid migration **if and only if** it passes the conformance suite.

- **[`docs/invariants.md`](docs/invariants.md)** lists every rule (CAM-001 … REN-013) with its
  rationale. It is generated from `crates/basil-conformance/src/registry.rs`, and a test fails if
  the two drift apart.
- **Property tests**: `camera_conformance!(Model)` and `engine_conformance!(Model)` expand to one
  test per invariant and run deterministic, randomized command sequences against *any*
  `CameraModel`. Validating a new camera model takes one line:

  ```rust
  // tests/conformance.rs
  basil_conformance::camera_conformance!(my_crate::OrthoCamera::default());
  basil_conformance::engine_conformance!(my_crate::OrthoCamera::default());
  ```

- **Fixtures**: `conformance/fixtures/*.json` are language-neutral command/input sequences with
  expected observations. They are replayed natively in Rust **and** inside headless Chrome
  through the real WASM build and its JS API (wasm-bindgen-test), so the binding layer is held to
  the same behavior.
- **Render invariants**: `crates/basil-render/tests/render_invariants.rs` renders headlessly
  (Metal/Vulkan/DX12; Mesa lavapipe in CI) and checks pixels, including that a scene 5×10⁶ m from
  the origin renders identically to one at the origin.

For example, the turntable rule "orbiting can only move the camera in a horizontal plane" is
**CAM-001**: a yaw orbit preserves the eye's height exactly. It is checked by property tests,
by a fixture, and by a WebDriver test that drags the real canvas.

Two tiers:
- **Invariants** must always hold. Changing one is a spec change: edit the registry, regenerate
  the doc, and explain why.
- **Fixtures** are behavioral snapshots. If a change is intentional, re-record them with
  `cargo xtask bless` and review the diff.

The suite is deterministic by default (fixed seed). Use `BASIL_PROPTEST_RANDOM=1
PROPTEST_CASES=5000 cargo test -p basil-conformance` to explore new cases.

## Getting started

Prerequisites: Rust (stable, pinned by `rust-toolchain.toml`) and Google Chrome (for browser tests).

```sh
cargo xtask setup   # installs wasm-bindgen-cli (matching Cargo.lock) and trunk; fetches a matching
                    # chromedriver; installs the git pre-commit hook
cargo xtask dev     # http://localhost:5173 with live reload
```

Open the [café sample](http://localhost:5173/?sample=cafe) with the dev server
running. Append `?sample=cafe` to a deployed viewer URL for the same scene.
The café opens on the last installation day. Click the sink to see its system.
The root URL and unknown sample names open the original three-storey project.

### Save and open a project

**File** in the toolbar has the project commands. **Save** downloads the project
as a `.json` file with its parts, dates, links, routes and site. **Open…** loads
one, and **New from sample** starts a fresh copy of the three-storey building or
the café. If you have unsaved changes or undo history, Basil says what you would
lose and asks before replacing the project. A file it can't read leaves your
project as it was. The view, the selection and an agent connection aren't saved.

### Open or import an architect's model

**Open…** also takes an IFC file (IFC2X3, IFC4 or IFC4X3), which Revit, ArchiCAD and
most other tools can export. The building becomes a project of its own: walls, doors, stairs
and the rest as elements, grouped by site, building and storey, with their materials and
properties. **Save** then writes a Basil project, not an IFC file.

In a renovation, elements the architect marked as existing have no install date, and those marked
to be demolished come out on the first day. Basil reads the standard's `Status` (as in
`Pset_WallCommon`), ArchiCAD's `Renovation Status`, and Revit's `Phase Created` and
`Phase Demolished`, which Revit writes when you export its property sets. A Revit phase counts as
existing when its name starts with "Existing"; what a file has under another name comes in as new.
Revit leaves out what is demolished in the phase you export.

**Import…** adds an IFC file to the project you have open, in a group named after the file.
One undo takes it out again.

- You can keep working while a file is read, or press **Cancel**. The file never leaves
  your computer.
- When it is done, Basil says how many elements there are. It counts the parts the file gives
  no shape for, and **What's missing** lists those it couldn't read.
- Rooms start hidden. The eye next to one in **Entities** shows it.
- Opened elements all start today, and imported ones on the first day of your schedule, until
  you give them dates.
- A building sits where its file puts it around the origin. Map coordinates in the file
  aren't used yet.

### Try the café counter move

1. Press **C** for system colors. Hover over the counter and hold **Alt** to see
   its dimensions (2.80 m × 800 mm × 900 mm).
2. Drag a tight box from left to right around the counter, sink and outlet.
   Check the selection says **3 elements**. Press **Shift+Right** once, then
   **Esc**. The sink and outlet are now one metre from the ends of the brown
   waste run and yellow cable tray. Undo and redo to compare.
3. Reload the café for a separate installation check. Press **3** to show
   installed parts only. Select **Service counter** in Entities and remove
   both **After** links with **×**. In Sequence, drag the counter five days
   earlier to March 4. Scrub to March 4 to see the counter in place before
   either service run arrives.
4. In **+ Installs after…**, choose **Waste run**, then **Cable tray** under
   **Fixed services**. Watch the counter date move to March 7, then March 9.
   Scrub from March 8 to 9 to see both runs in place before the counter.
   Undo twice to return the counter to March 4.

### Sketch a service path

Select **Waste run** in Entities and choose **Sketch path**. Click the fixed
drain in the scene, click to add bends at the drain's height, choose **Pick end**
and click the sink. Existing contacts snap to their original points. Repeat for
**Cable tray** from the electrical panel to the power outlet. To adjust a turn,
choose **Move bend 1** and click its new position. **Esc** cancels a draft.
Each finished sketch or bend move takes one undo step.

### Reconnect a service

After the one-metre counter move, red rings mark the two disconnected ends.
Choose **Waste run** in the warning list to preview the last segment to the
sink in blue. **Cancel** leaves the gap open. **Reconnect** moves just this end
and keeps the cable tray warning visible. Undo restores the gap. If an intended
component was deleted, restore it before reconnecting.

### Design with your agent

Connect a [personal adapter](docs/personal-agent.md) under **Agent**. This
requires compatible software running locally. You can also leave it off and
use the same manual tools.

Select the parts you want to change, say what you'd like ("open up the entrance, keep the
sink near the drain") and keep working while it thinks. Up to three options come back,
drawn in blue over the building. Flip through them with **[** and **]**: each says what it
changes, breaks, costs and delays, as counted by Basil. **K** keeps the one you see, as one
undo step. **Esc** discards them all. Then ask again: "like that, but leave room for a queue".
With nothing selected, any part except pipes and trays may change. The agent sees parts of
any date, but changes only those standing on the day you're viewing. Basil doesn't check for
clashes yet, so look for overlaps before you keep one.

### Review a suggestion from your agent

Select a pipe or tray and choose **Ask for path** for
new bends between the same ends. Select the counter and choose **Ask for order**
for the services to install before it. After a break, open **Review suggestion** under
the relevant warning. Compare the blue path with the existing run, optionally
move a bend and accept once. **Back** leaves the original suggestion available.
**Decline** keeps the warning and the current path. If no usable suggestion
arrives, **Ask again** requests another for that break. Undo restores the previous
route. Disconnect before handing the viewer to another person.

### Make phase drawings

**Drawings** in the toolbar turns the project and its dates into a set of sheets: a cover with the
program, a storyboard with every phase in 3D, and a sheet for each phase with its plans to scale.
Nothing has to be drawn. Try it on **File › New from sample › Clinic renovation in phases**, or open
[`?sample=clinic`](http://localhost:5173/?sample=clinic).

- **What is what** follows from the dates. An element with no start date is existing. One that goes
  in and stays is new. One that comes out is removed, or temporary if it also went in. Each has its
  own line and hatch as well as a color, so a black and white print still reads.
- **A sheet for each** phase, month or week. Months and weeks suit phases that overlap.
- **Removal** can have sheets of its own, as demolition plans usually do. A phase that takes out and
  puts in then has two: P-102A for what comes out and P-102B for the new work.
- **Notes** on a phase are written on its sheet. An element's **Note**, in **Properties**, becomes a
  numbered keynote on the plan. Both are part of the project, with undo, and so is the title block.
- **Before you send them** lists what to look at: phases that overlap, new work that goes in before
  what stands in its place comes out, temporary work that never does, work with no price.
- **Paper** is A3, A2, A1, 11 × 17 or 24 × 36 in. The US sizes are in feet and inches.
- **Download PDF** has the whole set. **DXF** has one sheet's plans at the model's coordinates in
  meters, a layer for each type and status, to lay under your own drawing. **Quantities** is a
  table of what goes in and comes out in each phase.

The drawings show what the model has. They don't check a building code or an escape route.

### Let your agent work on a building

Claude Code, Codex and other agents that speak [MCP](https://modelcontextprotocol.io) can read the
project you have open, and work on the models in a folder. Build Basil's functions once and add
them:

```sh
cargo build --release -p basil-cli
claude mcp add basil -- /path/to/Basil/target/release/basil mcp /path/to/models
```

**The open project.** With the viewer running (`cargo xtask dev`), open **Agent**, enter port 4778
and press **Connect**. Select something and ask: "What is this, and when does it go in?" or
"Which pipes lost their connection?" The agent can outline the project and find elements by name,
type, group or what you selected, with their place, size, dates and properties. It can read all of
the project until you press **Disconnect**, and what it reads goes to the model it uses.

Then ask for a change: "Move the counter a metre east" or "Sequence the storeys two days apart".
The agent can move, turn, resize, add, remove and reschedule elements, and put groups in order. You see what it
proposes in the view, with what it would break, cost and delay, and press **Keep** or **Discard**.
Nothing changes until you keep it, and then it is one undo step, named as the agent's. Tick **Let
it edit without asking** and its changes go straight in. It can then undo its own last change too,
but never yours. That permission ends when you disconnect or open another project. A second agent needs a port of its own: add `--port 4779` after `mcp`. If the viewer isn't
at `http://localhost:5173`, say where it is with `--origin`.

**A file.** Ask: "Sequence house.ifc storey by storey from March 1, two days apart". The agent can
read an IFC file or a saved project, try a sequence, and save it as a new project beside the
original. It can't change a file that exists or reach outside the folder. Open the new project
with **File** to check it.

It can make the phase drawings too: "Draw the phases of plan.json on 11 × 17 as a PDF". It gets back
what is on each sheet and what to check, so it can answer "what goes in during phase 2, and what does
it cost?" without a file.

**Names in a model are someone else's text**, and could hold instructions meant for your agent.
Basil tells it to treat them as data, but its own permissions are what protect your computer. Don't
let it run commands unasked while it reads a model you don't trust.

### Check the café connections in Rust

Use `basil_session::project::save(&session)` and
`basil_session::project::load(&bytes)` for versioned scene snapshots. They
preserve attachment intent and the tolerance. Opening a snapshot starts
a fresh session and recomputes outstanding warnings. `Session::open` puts it
in a running session, as the viewer's **File** menu does.

Each run owns an optional `Route`. Pass `Command::SetRoute` the run ID and
the complete path in local metres. Each end names its intended component
and a point in that component's frame. Editing bends preserves the run's
system and installation links.

`engine.scene().broken_connections()` reports gaps in metres for the full
design, ordered by run ID and then start before end. A missing component
has no measurable gap. The scene defaults to exact contact within numerical
precision. For example, `Command::SetConnectionTolerance { metres: 0.001 }`
allows gaps up to and including 1 mm in this scene. This is a model review
setting. It cannot establish installation or code compliance.

Run `cargo test -p basil-sample cafe_broken_connections` to replay the
one-metre move, repair the waste connection alone, then restore both runs.

### Viewer controls

| Input | Action |
|---|---|
| Left-drag | Select with a box: left to right (solid) catches what lies wholly inside it, right to left (dashed) everything it touches. Shift adds to the selection |
| Right-drag | Look around: the camera turns in place, the horizon stays level, and what you grab stays under the pointer (like dragging a photo of the scene) |
| O / Shift+O | Axonometric view (parallel projection, no vanishing points) or back to perspective, keeping your place · jump to an isometric view |
| Alt + left- or right-drag | Orbit around the point you press on: it stays under the pointer while the model turns about it (turntable: no roll, pitch clamped). Pressing the sky keeps the pivot if it's on screen |
| Middle-drag, Shift+right-drag | Pan (content follows the cursor) |
| Wheel / pinch | Zoom toward the point under the cursor |
| Double-click | Set the pivot to the point under the cursor (ground out toward the horizon, past the model, is never a pivot) |
| W A S D | Walk: forward/back, strafe (height never changes) |
| Q / E | Turn left / right in place (the eye stays put) |
| R / F | Move up / down |
| Shift | Move faster (turning speed is unchanged) |
| Home | Frame everything that exists at the current time ("zoom extents") |
| Z (when nothing is being dragged) | The display wheel under the pointer: Wireframe / Inspect / Render on top, Element / Systems / Phase / Install status colors below. Click a choice (or anywhere toward it), or hold Z, point and let go; Z again or Esc closes it |
| Space | Play / pause the 4D schedule |
| V / Shift+V | Next / previous view mode (or use the display switcher, top right) |
| Shift+1 / 2 / 3 | Wireframe / Inspect / Render |
| 1 / 2 / 3 / 4 | The tools, top left: **Select** / Move / Rotate / Scale. Picking one puts away Insert, Draw or a brush |
| C | Color by building system, or back to element colors (any mode) |
| Hover | Mark the element under the pointer (a touch more ink, and its row in the panel) |
| Hold ⌥ (Alt) over an element | Show its dimensions |
| Click | Select the element under the pointer (click empty space to clear); Shift+click adds or removes one. Works with any tool; with Select it shows the element's details card |
| G | Cycle Select → Move → Rotate → Scale (skipping what the selection can't use) |
| Drag a handle | Move along an arrow, or in the view plane with the ring in the center; rotate on a ring; scale by dragging a face's handle (every face has one): that face moves, the opposite face stays put, and only that dimension changes |
| M | Turn snapping on or off (or click the magnet beside Draw). It starts off: elements go exactly where you put them. On, moves (and stretched faces) click onto other elements' corners, edge midpoints and face centers, else go in 0.1 m steps; rotations step by 15°, sizes by 0.1 m |
| Hold Ctrl or ⌘ (while dragging, inserting or drawing) | Snap just for now, or with snapping on, move freely |
| X / Y / Z, Shift+X / Y / Z (while moving) | Lock the move to that axis, or with Shift to the plane across it: **Shift+Z** keeps the height. The same key again unlocks it. Works from any handle, once the element has begun to move |
| ← → ↑ ↓ / Page Up, Page Down | Nudge the selection 0.1 m (Shift: 1 m) across the view / up and down |
| I | Insert another of the last element chosen from the Insert catalog (a 1 m block at first); click to place it (Esc cancels) |
| B | Draw another of the last element chosen from the Draw menu (a floor slab at first): click a corner, the opposite corner, then the height (Esc cancels at any step) |
| Delete / Backspace | Delete the selected elements (in the sequence: the selected link) |
| ⌘D / Ctrl+D | Duplicate the selected element beside itself (again for a row); the copy is selected |
| Ctrl/⌘+Z, Ctrl/⌘+Shift+Z | Undo / redo an edit (one whole drag, or one run of nudges, per step) |
| [ / ] | With options from your agent: show the previous / next one. With a terrain brush on: make it smaller / larger (with Shift: gentler / stronger) |
| K | Keep the option shown |
| Esc | Close the menu of panels, else cancel Insert, Draw or a terrain brush, else discard your agent's options, else clear the selection |
| L | Collapse / open the slot showing the Sequence |
| ⌘/Ctrl + wheel over the sequence | Zoom its time axis |
| ⌘G / Ctrl+G | New group, inside the selected one (opens the Entities slot to name it) |
| H / Shift+H | Hide the selection (element or group) / show everything |

**The viewport is a drawing** in every mode: a sheet with no drafting grid by default (the site's
terrain is the ground, see the [terrain plan](docs/plans/active/terrain-and-survey.md); hosts can
still turn the grid on with `FrameOptions::show_grid` or `Action::ToggleGrid`), ink outlines
that are heavier on the silhouette, vary slightly in weight and overshoot the corners, and
washes of color like marker or watercolor. All hand-drawn variation is seeded per element and
lives in object space, so nothing shimmers as the camera moves.

**Themes.** The sheet, the ink and the panels follow one theme: **Light**, pure white (the
default); **Dark**, light ink on a dark sheet with colors laid on a light base so they still
read; or **Paper**, natural drawing paper with its tooth and tone. **File → Settings…**
picks one, or **System** to follow the computer's light or dark setting as it changes, and the
choice is remembered in the browser. A theme is a `basil_render::Theme`,
whose `Palette` (paper, grain, ink, wireframe, selection and annotation colors) is the only
source of color for a frame; set it with `Session::set_theme` or
`{ type: "setTheme", theme: "dark" }`. Hosts style their own UI from `Theme::id`: the viewer
sets it as `data-theme` on the page, and `style.css` takes every color from that theme's
variables.

**The site comes first** (contextualism, [vision](docs/vision.md)). The project stands on its
terrain, which is drawn as an architect's **card model**, a flat sheet for every level so that
each change of level is a clear step, or **smooth**, in shaded relief lit from the north-west as
maps are (REN-019): **File → Settings… → Ground**, with a sheet every 0.25, 0.5 (at first), 1 or
2 m, remembered in the browser (`Session::set_ground_style`, or
`{ type: "setGroundStyle", style: { type: "card", step: 500 } }`). Both are cut from one surface,
so every edge of a sheet is a contour line of the ground. Each step's edge is in shade, its rim is
inked and it casts a soft shadow on the sheet below, so levels read from any angle: from uphill,
and from straight above.

The survey's height field (`Terrain`, set with `Command::SetTerrain`; TER-001 to TER-003) becomes
columns 0.5 m square at the first edit, their heights kept to the millimetre
(`basil_core::Voxels`: runs of solid ground per column, each in one material, so overhangs are
possible), with a 4 m base under them to dig into. Columns beside something drawn also keep their
distance to its outline, so a cut is one upright face along the curve drawn, and paint ends on it,
not on the columns' square sides. The ground keeps its slope right up to an outline, so contours
run on across it. Every terrain tool edits those columns
(`Command::EditVoxels`, one undo step per edit), and an edit rebuilds only the chunks of the mesh
it reaches. Clicking, zooming, orbiting and inserting land on the surface as drawn, and in Render
mode the buildings' shadows fall on it as hatching. The sample site is neutral on purpose: a
gentle rise to the north-east, a soft swale to the south and a level pad under the building.
**Local/UTM** moves it with the project.

**Axonometric views** draw the building in its context the way architects present it: a
parallel projection, with no vanishing points, so parallel lines stay parallel and lengths along
any one direction compare directly (PRJ-002). Press **O** (or the box button in the display
switcher) to switch: the pivot keeps its place and scale on screen, in both directions. **Shift+O**
turns to an isometric view about the pivot; scripts can also ask for the 30/60 and 45/45 views
(`Action::Axonometric { preset }`). In an axonometric view the left drag orbits (turning in place
would only slide the drawing), and zoom, pan, framing, picking, the gizmo and dimensions work as
in perspective: every camera invariant is checked in both projections
(`CameraCommand::SetProjection`).

**Display: how it's drawn, and how it's colored**, chosen independently from the switcher at the
top right of the viewport or the **Z** wheel under the pointer.

How it's drawn (Shift+1 / 2 / 3, or V to cycle):

- **Wireframe**: a pencil line drawing; edges hidden behind other elements are dashed and
  lighter.
- **Inspect**: ink outlines over washes of each element's display color, shaded like a marker
  drawing. Elements not installed at the current date are faint dashed "future work", so
  everything is visible.
- **Render**: a shaded drawing; material washes from each entity's optional `appearance`, lit by
  the sun, with shade and cast shadows hatched in pencil.

How it's colored, in any of those modes (REN-018):

- **Element**: each mode's own (graphite lines, each element's color, its material).
- **Systems** (C): by building system (structural, cold water, hot water, sanitary waste, HVAC,
  electrical, architectural, temporary works, and any you add), with an editable legend.
- **Phase**: a color for each storey, or other group in the sequence, with a legend. A phase is
  the outermost group linked to another or, with no such links, one at the first level that has
  two or more (`ColorBy::phases`).
- **Install status**: in place green, installed this week amber, upcoming blue-grey, removed
  muted red, at the timeline's current date, so 4D playback sweeps the work front across the
  model (`ColorBy::status`).

**Click** an element (in any mode) to select it. With the **Select** tool (**1**, the one you start
with) that pins its details card (name, group, system, cost, placement order, 4D status) beside
it; it stays with the element as the view moves and follows the timeline, and goes when you
deselect (Esc, or click empty space) or take up another tool. The other tools select too, but show
their handles instead of the card. **Drag a box** to
select several: left to right catches what lies wholly inside it, right to left everything it
touches, as in CAD tools (SEL-001); Shift adds to the selection, and Shift+click adds or removes
one element (SEL-002). Each selected element is marked by one solid black outline around its
convex hull, so it keeps its own colors (REN-006). With several selected, Move, Delete, Hide and
Zoom to act on them all (one undo step), and the panel shows how many and what they cost;
Rotate and Scale work on one element at a time. **Hold ⌥ (Alt) over an element** to see its
**dimensions**: width, depth and height as solid dimension strings (extension lines, a
dimension line with arrowheads, labels in DotGothic16) on the sides facing you; they follow the
element live if you hold it while dragging the gizmo (DIM-001 to DIM-003). Selection, dimension
geometry and where the card goes come from `basil-session` (`Session::selected`, `marquee`,
`dimensions`, `dimension_labels`, `details_extent`), so every host shows the same.

**Groups.** The entity panel shows the project as a tree of nested groups (Level 2 › Structure,
Level 2 › Services, ...) instead of naming conventions, each with its total cost, ordered by
installation. Collapse groups, create them (**⌘G / Ctrl+G**, inside the selected one),
rename or nest them in the editor, and drag elements or groups onto a group to move them.
Deleting a group keeps what it held, one level up. Groups are scene data (`Group`, `GroupId`;
`upsertGroups`, `removeGroups`, `setGroup` commands), so every host and plugin sees the same tree.

**Element types.** Each row leads with a duotone icon for the element's type (column, beam, slab,
wall, roof, door, window, duct, pipe, crane, ...): a line drawing over its body filled at
20%, both in the type's color, in the spirit of Phosphor's duotone set. Colors group by
discipline: structure in blues, finishes in warm tones, services in teals, greens and golds,
temporary works in orange. The type is the `type` property (`props::TYPE`, matched
case-insensitively against `props::types`); change it from the editor's **Type** menu. Catalog
assets and the sample project set it; anything without a known type shows a plain box. The glyphs
(`Kind::glyph`) and colors live in `basil_session::Kind`, so every host draws the same ones.

**Clicking a group** draws a box around everything it captures (nested groups included) as a
translucent blue wash with hand-drawn edges (far edges dashed), and shows its **blackprint** in
the Blackprint panel (the left slot at first, which opens if it was collapsed): plan, front and side elevations at a standard scale, numbered tags, a
component schedule (material, size, cost), overall dimensions and a title block, as crisp SVG in
white on black. Hover a component on the sheet to highlight it in 3D; click to select it.
Clicking a lane title in the sequence selects its group too. Group boxes
(`Session::group_box`) and sheets (`basil_session::blueprint`) are platform-neutral and covered
by GRP-002 and BLU-001.

**Panels float over the 3D view**, after Omarchy's Hyprland look: the view fills the window, and
three slots (left, right, and along the bottom between them) are frosted windows above it with
even 10 px gaps and rounded corners; the window under the pointer shows a blue border (focus
follows the mouse). **Any slot shows any panel**, as areas do in Blender: a slot's header is just
its panel's icon and name, and clicking the icon lists the panels (Entities, Sequence,
Blackprint); choosing one shows it there, and a panel shown in another slot swaps places with
this one. **Every slot resizes** from its inner edge (and the bar between the entity list and the
editor); double-click a grip to reset it. **Drag a slot's edge all the way in to collapse it**:
while you hold it there it shows collapsed, dragging back opens it again, and letting go there
collapses it, leaving a small expand button on that edge (L does the same for the slot showing
the Sequence). The layout, the sizes and what each slot shows are remembered per browser.
Undo and redo are in the top bar, and Space plays the schedule, whichever panels are shown. What
floats in the view (tools, display switcher, legend, details card, readouts) stays
in the part the windows leave uncovered, and framing (Frame all, Home, Zoom to) fits the model
there too: the host tells the engine what the windows cover (`Command::SetInsets`), and
`FrameAll` / `FrameBounds` frame into the rest.

**Show and hide** with the eye on any element or group row (a group hides or shows everything
in it), **H** for the selection, **Shift+H** to show everything. Hidden elements aren't drawn,
hovered, picked or framed, and are dimmed in the panel and timeline; the model itself doesn't
change and undo history is kept (`setHidden` / `showAll` commands; VIS-001, REN-016).

**Editing details.** Selecting an element (in the panel or by clicking it) outlines it, makes
it the orbit pivot, attaches the edit gizmo, and opens an editor: name, group, install and removal
dates, what it installs after, and every property (material, system, quantity with unit, cost,
or anything else; add and remove properties too). Edits are `updateEntity` commands with an
`EntityPatch`.

**Install logic and the sequence editor** (the Sequence panel; **L** collapses its slot, and the bottom slot collapses by itself in a window too short for it). Each element lists the
elements it installs after (`predecessors`: many to one, each with a lag, default one day). The
panel is a node editor: every element is a node, left to right by install date (a
time-scaled logic diagram), in lanes by group, with links from each predecessor's out-port ● to
its successor. It's drawn as a grid of day cells (weekends shaded, week and month lines,
today's column in red pencil), with flush rows in each lane, so work installed back to back sits
cell against cell with no gap. Each node starts on its install day's cell, filled in its
building system's color (hatched until it's installed), with the system legend underneath
(`sequence::Layout::days`, `Node::color`, `Layout::systems`). Each node has one connection
dot ● at its right end; links run from it to the next element's left edge, in graphite gray,
or in the system's color when both elements belong to the same system (`Link::color`). Drag
from ● onto an element to link them; drag an element sideways to reschedule it, a whole day at
a time; click a link and press Delete to remove it. **Logic drives the dates**, as in P6 or MS
Project: an element is pushed later if a predecessor requires it, and moving one later ripples
downstream (never earlier). Loops are refused. The engine enforces this for every command (SCH
invariants), so imports, scripts and plugins can't break it either.

**Sequencing a building.** Select a group that holds others, such as an imported building, and
press **Sequence**: its groups install one after another, lowest first, a day apart unless you
type another number. That is one link per pair of neighboring groups, whatever they hold
([ADR 0015](docs/decisions/0015-link-groups.md)), and one undo takes it back. Elements with no
install date are already there, and stay so or come out with the work around them. A group's
**After** list shows its links, with a lag you can edit. In the sequence editor a linked group
has a bar, from its first install to its last: drag its ● onto another bar to link them, and
click its arrow to close it or show what is in it. Projects of more than 200 elements open
closed. **Group by**, above the list, regroups the model by type, system or storey and moves no
date.

**The edit gizmo** (Move **2**, Rotate **3**, Scale **4**; G cycles) follows one visual language. Hue is
identity: X red, Y green, Z blue, always; a hovered or held handle gets heavier, never another
color. Handles are thin, flat lines in full color with nothing around them, drawn by their own
shader from their exact shapes (`basil_core::sketch::Mark`), so they stay smooth at any size. A
handle turning to point at you fades out (and stops being grabbable) instead of popping. The
far half of each rotate ring thins to a hairline, so you can see which side faces you, and
scale grips on faces turned away are small and hollow. While you drag, only the handle you hold
stays, with a dashed ghost of where the element started, a guide along the constraint, and a
readout beside the pointer (`X +1.20 m`, `Z +30°`, `W +450 mm`; `Session::gizmo_readout`). Move
has an arrow per axis and a ring in the center for moving in the view plane. Planes have no
handles: once a move is under way, Shift+X, Y or Z locks it to the plane across that axis, and
X, Y or Z alone to the axis (`Action::LockMove`), whichever handle it started from. Rotate has
a ring per axis; dragging one shows the swept wedge, with a mark every 15°. Scale puts a grip just
outside the middle of each face: hover one and that face lights up. Tests and scripts can find
any handle with `Manipulator::grab_point` / `drag_point`.

**Moving and snapping.** Elements go exactly where the pointer puts them, until you turn
**snapping** on: the magnet beside Draw, **M**, or `{ type: "toggleSnapping" }` from scripts. Holding
Ctrl or ⌘ switches it for as long as the key is down, also in the middle of a drag. It covers moves,
rotations, scaling, Insert and Draw alike. While it is on, a moving element's **snap points**
(corners, edge midpoints, face centers) click onto another element's that is within 6 px on screen
and close to it in the model too, not merely in line with it from where you look: exactly for a free
move, flush along the axis or plane otherwise. A thin red box marks the point it caught
and a label names it (corner, midpoint or face center), and a guide line runs along
each axis the move is held to. With nothing in reach, the move steps by 0.1 m. The arrow keys
nudge the selection 0.1 m (1 m with Shift) along the horizontal axes closest to the view, Page Up /
Page Down vertically, whether snapping is on or not (SNP invariants).

**Insert** (the button next to the tools) opens a catalog of ready-made construction elements:
concrete and steel columns, steel beams, a diagonal steel strut, concrete walls, slab panels, pad
footings and stair flights; doorways, double doorways, windows and stud partitions; supply duct,
air handlers, water and waste pipe, cable tray and electrical panels; scaffold bays, shoring props
and site hoarding (plus a plain 1 m block). Each comes with a typical size, building system,
material, render material and unit rate, so its quantity (each, m, m² or m³) and cost follow from
its size (`basil_session::catalog`, or `{ type: "insertAsset", asset: "doorway" }` from
scripts). The chosen element follows the pointer, resting on whatever surface is under it (any
face of an element, or the ground; a leaning strut rests on its lowest corner), and with snapping
on it slides onto snap points and the 0.1 m grid as it goes; I places another of the same. Click to place it; it's
numbered after its kind ("Doorway 2"), installs on the current date, joins the selected group (or
the group of what it was placed on), and is selected with the move tool, so its size (W × D × H,
which keeps it resting where it is), system, material, dates and group are right there in the
editor.

**Draw** (beside Insert, or **B**) shapes an element to size in three clicks, like a build mode:
pick a floor, roof, wall, column, beam or plain mass from its menu, then click a corner on
whatever is under the pointer (an element's top, the terrain or the ground), the opposite corner
of its footprint on that level, and finally its height, measured up the vertical through that
corner. With snapping on, a grid fades in around the pointer and every point snaps to it, or to
other elements' corners, edge midpoints and face centers; the cell grows as you zoom out so it stays a
comfortable size on screen (0.1 m to 10 m), and is fixed, lined up with the first corner, once
you click. The outline always shows what the next click makes, and a readout beside the pointer
gives the grid (while snapping), then the footprint ("6.00 m × 4.50 m"), then the height. A footprint drawn as a
line is as narrow as the element goes, its thinnest standard side, centered on the line (a wall's
200 mm, a floor's 250 mm), and one drawn as a point is that wide both ways (a 400 × 400 column);
a third click without lifting the height gives its standard height (a slab's thickness). The new
element is priced like an inserted one, selected, and one undo step; the tool stays on for the
next. **Esc** cancels at any step (`basil_session::draw`, or
`{ type: "drawAsset", asset: "wall" }` from scripts).

**Terrain tools** are in the same menu: pick a color (grass, earth, sand, water, paving, card, or
any), then a tool. Each works on the sheet or the ground drawn under the pointer.

- **Pad:** level ground, its sides graded to meet the site. Click points for an outline, a smooth
  curve through them (Shift+click for a sharp corner, Backspace to take a point back), then click
  the first point again or press **Enter** to close it. Its level starts flush with the ground
  where you began; move up to fill or down to cut, in whole sheets of card (on smooth
  ground freely, or by 0.1 m with snapping on), and click. The bar sets the slope of its **sides**, from 1:1 to 1:4 or
  vertical (cut straight up and down), and a line on the ground shows where they will end (`{ type: "drawTerrain" }`,
  `{ type: "padSides", sides: "oneToThree" }`; with no site yet it makes one).
- **Brushes:** drag over the ground. On the card model, **Raise** lays one more sheet over all a
  stroke passes, **Lower** takes one away and **Flatten** cuts it level with the sheet where the
  stroke started, each with a clean edge. On smooth ground they are soft, fading to nothing at the
  ring: Raise and Lower move it 50 mm a dab at first. **Smooth** evens out bumps and sharp edges,
  and **Paint** recolors the ground. `[` and `]` change a brush's size, and with Shift the strength
  of a soft one (`{ type: "brush", brush: "flatten" }`).

The bar says how steep the ground is under the brush, and what the last edit moved: its **cut**
and **fill** in cubic meters (`Session::earthwork`). Each pad or stroke is one undo step, and
whatever one tool makes the others can rework.

**Scaling stretches one face** (SCL-001): the Scale tool has a grip on each of the six faces,
along the element's own axes. Dragging one moves that face only; the opposite face stays exactly
where it was, so a beam stretched to meet a column doesn't pull away from the one it already
meets, and a column stretched upward keeps its base. With snapping on, the dragged face
clicks flush to other elements' snap points, else the size steps by 0.1 m. There is no uniform scaling.

**An element can be a triangle mesh** (`{ type: "mesh", positions, triangles }`, MSH-001 to
MSH-003) as well as a box. It is clicked where its triangles are, moves and turns without changing
them, and snaps and shows dimensions by its bounds. It can't be resized, so Scale is off for it.
Ink follows its creases, its open borders and the silhouette of its curves, but not the seams
between triangles of one flat face.

**Glass** is see-through: an appearance with `opacity` below 1 (the catalog's windows, for
example) is drawn as a light tint over everything opaque, with its far edges outlined, so the
elements and lines behind it stay visible; it casts no shadow (REN-017).

**Building systems** belong to the project (`upsertSystems` / `setSystems`; SYS-001). Every
project starts with the conventional eight (structural, cold water, hot water, sanitary waste,
HVAC, electrical, architectural, temporary works) in MEP drawing colors. Add one from an
element's System menu ("+ New system…": name and color, assigned to the element in the same
step) or by typing a name at the bottom of the systems legend (C), where each swatch also
recolors its system. Names are unique ignoring case; system coloring follows any change; all of
it is undoable. **Delete** removes the selected element and its install links
(`removeEntities`; SCH-005). Both are undoable.

**Undo** (⌘Z / ⌘⇧Z, or ↶ ↷ in the panel) covers every edit: gizmo drags, details, groups, links
and rescheduling (including dates that moved downstream). From code, `Session::edit(label,
commands)` (JS: `viewer.edit(label, commands)`) applies any commands as one undoable step.

**Editing** is a set of engine commands, so tools, scripts, plugins and collaborators all edit the
same way: `setPose` (exact position, rotation and size) and `setPoses` (many at once,
atomically: what the gizmo sends for a selection, once per pointer move), plus `moveEntities`,
`rotateEntities` and `scaleEntities` for relative edits. Edits that only move, turn or resize
report `entitiesMoved` rather than `entitiesChanged` (ENG-002), so a host showing no geometry
(the entity tree, the Sequence) skips them: dragging 73 elements costs about what moving the
pointer over empty paper costs (`docs/plans/active/fast-group-moves.md`). Entities carry a full 3D
rotation; picking, bounds, shadows and rendering all honor it. Edits are covered by the ENT
invariants (exact moves, rigid reversible rotations, size-only scaling, oriented picking).

**The install sequence is the 4D timeline.** It's in the bottom slot at first: **Space** plays
it, the date ruler is the scrubber (drag it, or focus it and use Home/End/arrows), and the
playhead running down through the lanes, so playback sweeps through the sequence while elements
appear in 3D. **Frame all** and **Local/UTM** (move the whole project to UTM-scale
coordinates to show that precision holds) are in the top-left toolbar.

## Commands

All automation is `cargo xtask <command>` (`xtask/src/main.rs`).

| Command | What it does |
|---|---|
| `cargo xtask test` | Every tier below |
| `cargo xtask test --native` | 1. Native: core unit tests, conformance suite, fixtures, render invariants (headless GPU), docs/types drift checks. Same as `cargo test --workspace --exclude basil-desktop` (the gpui app's tests run in CI's macOS job, or with `cargo test -p basil-desktop`) |
| `cargo xtask test --browser` | 2. wasm-bindgen tests in headless Chrome: fixture replay through the WASM JS API, the canvas viewer. 3. WebDriver tests (thirtyfour) driving the demo app with real mouse, wheel and keyboard input |
| `cargo xtask lint` | `docs-check`, fmt check and clippy (native and wasm32) with every warning denied: what CI and the pre-commit hook run (see [Checks](#checks)) |
| `cargo xtask docs-check` | Links in `AGENTS.md`, this README and `docs/` resolve, invariant IDs exist, every ADR is indexed and has a status, every plan has a status |
| `cargo xtask ci` | `lint`, then every test tier |
| `cargo xtask bless` | Re-record fixture expectations; regenerate `docs/invariants.md` and `types.d.ts` |
| `cargo xtask build` | Release demo build (`apps/viewer/dist`) and the npm package |
| `cargo xtask package` | Generate the typed npm package into `target/npm/basil` |
| `cargo xtask desktop` | Run the native desktop app (gpui, macOS). `BASIL_BENCH=300 cargo xtask desktop` orbits for 300 frames and prints frame costs |

**Disk use.** A full build is a few gigabytes, and it shouldn't keep growing. Three things keep
it in check:

- Dependencies build without debug info (`[profile.dev.package."*"]` in `Cargo.toml`). On macOS,
  debug info stays in each crate's object files ("unpacked"), and with it every build of a
  dependency left gigabytes of `.o` files in `target/debug/deps`.
- Commands that build remove `target/`'s build output when a different compiler made it
  (`target/.rustc-version`): cargo can't reuse it and would build everything again beside it.
- The browser tests give each test's Chrome a profile under `target/e2e/chrome` and remove it
  afterwards; profiles left by killed runs are swept at the next run, along with any browser
  still using them. The wasm-bindgen tests get one there too (`xtask` passes the runner a
  `webdriver.json` with it). Chrome's own temporary profiles, in the system temp folder, leaked
  50–100 MB per run or interrupted test.
- Test browsers run with `--disable-features=MacAppCodeSignClone`. On macOS Chrome otherwise
  starts from a "code sign clone" of its app bundle in the system temp folder: each test
  browser left one behind (they held 3.9 GB of an old Chrome version after an update), and a
  clone made while another was being made could be incomplete, so Chrome sometimes failed to
  start ("Library not loaded: ... Google Chrome Framework").

Building different parts of the workspace separately still builds some dependencies more than
once (different feature sets), so `cargo clean` now and then is fine: everything is rebuildable.

## Checks

`cargo xtask lint` is the gate. CI runs it, the git pre-commit hook runs it on commits that touch
Rust or Cargo files (and runs `docs-check` alone on commits that touch only Markdown), and a
change isn't done until it passes. [AGENTS.md](AGENTS.md) is the short version for agents.

- **One lint policy**, `[workspace.lints]` in `Cargo.toml`, with the reason for each choice next
  to it. Clippy's pedantic group is on. Outside tests there is no `unwrap`, `panic!`, `todo!`,
  `dbg!` or stray `print!`: use `?`, a default, or `expect("why this can't fail")`.
- **Exceptions are explicit**: `#[expect(clippy::<lint>, reason = "...")]` on the smallest item.
  Unlike `#[allow]`, an `#[expect]` fails once it no longer applies, so it can't outlive its
  reason.
- **Every warning fails**, rustc's, clippy's and cargo's own (`CARGO_BUILD_WARNINGS=deny`), and one
  run reports them all.
- **The hook** is `.githooks/pre-commit`, installed by `cargo xtask setup` (or `cargo xtask hooks`
  alone).
- **The docs are checked too**: `docs-check` fails on a broken link, an invariant ID that
  doesn't exist, or an architecture decision record missing from its index.
- **Coding agents** get the same gate before they hand work back. For Claude Code,
  `.claude/settings.json` formats after every edit and, when Claude finishes with uncommitted
  changes, runs the check they need and sends any findings back to fix
  (`cargo xtask agent-hook`). Turn hooks off for yourself with `"disableAllHooks": true` in
  `.claude/settings.local.json`.

## Layout

```
crates/basil-core            camera (CameraModel, TurntableCamera), input mapping, scene (groups, install logic) + 4D,
                             schedule (logic drives dates), engine reducer
crates/basil-conformance     invariant registry, generic property suites, fixture replay (embedded for wasm)
crates/basil-render          FrameData (f64 → camera-relative f32), Renderer trait, wgpu backend + WGSL
crates/basil-session         Session: selection, gizmo drags, editing with undo/redo, playback, hover, dimensions,
                             view state, Action + Keymap; `describe` (outline tree, status, costs, dates, inspector
                             text) and `sequence` (node editor layout) for every host UI
crates/basil-sample          the demo project: nested groups, install logic, schedule, costs, materials
crates/basil-web             WebViewer: a Session on a canvas + DOM input + resize + on-demand rAF loop (web-sys)
crates/basil-wasm            generated JS bindings (BasilEngine, Viewer) + types.d.ts + in-browser tests
apps/viewer                  browser demo in Rust (Trunk): entity panel, view controls, timeline, IFC worker + WebDriver tests
apps/cli                     `basil mcp`: read and change the open project; read, sequence and draw model files, for coding agents
apps/desktop                 native demo (gpui, macOS; spike): the same Session with the viewport embedded
xtask                        cargo xtask: setup, hooks, lint, docs-check, precommit, agent-hook, dev, desktop,
                             build, package, test, ci, bless
.githooks/pre-commit         runs `cargo xtask precommit` (installed by `cargo xtask setup`)
.claude/settings.json        Claude Code hooks: format on edit, check before finishing (`cargo xtask agent-hook`)
AGENTS.md                    the map for coding agents (CLAUDE.md imports it)
conformance/fixtures         language-neutral replay fixtures
docs/invariants.md           generated contract
docs/vision.md               who Basil is for and where it is going
docs/decisions/              architecture decision records
docs/plans/                  plans in progress (active/) and finished (done/)
docs/glossary.md             the domain's words
docs/tech-debt.md            known debt, worst first
```

## Using Basil

From Rust (in a wasm32 crate), use `basil-web` directly:

```rust
use basil_web::{ViewerOptions, WebViewer};
use basil_core::{CameraCommand, Event};

let viewer = WebViewer::create(canvas, ViewerOptions::default()).await?;
viewer.upsert_entities(entities)?;
viewer.frame_all()?;
viewer.camera(CameraCommand::Orbit { yaw: std::f64::consts::FRAC_PI_4, pitch: 0.0 })?;
viewer.on_event(|e| if let Event::CameraChanged { observation } = e { /* ... */ });
```

From JavaScript, use the package generated by `cargo xtask package` (fully typed `.d.ts`):

```js
import init, { Viewer, BasilEngine } from "@basil/engine";
await init();
const viewer = await Viewer.create(canvas);
viewer.dispatch({ type: "camera", command: { type: "orbit", yaw: Math.PI / 4, pitch: 0 } });
viewer.on((event) => console.log(event.type));
const engine = new BasilEngine(); // headless: same API, no GPU

viewer.select(12);                                   // highlight, gizmo, orbit pivot
viewer.perform({ type: "setTool", tool: "rotate" });
viewer.perform({ type: "undo" });
const action = viewer.keyAction("KeyV", {}, false);  // { type: "nextViewMode" }
```

### Desktop (spike)

`apps/desktop` runs the same session in a native [gpui](https://gpui.rs) window. Upstream gpui
has no API for embedding custom GPU rendering, so the viewport is rendered offscreen by
`basil-render` (wgpu → Metal), read back as BGRA (`PixelLayout::Bgra8`, guaranteed identical
to RGBA by REN-013), and painted by gpui as an image, only when something changed. On an M2 Pro
at 2560×1498 px that costs ≈3.3 ms (render + readback) + ≈2 ms (gpui upload) per redraw and
sustains 120 fps while orbiting. A zero-copy path (sharing an IOSurface-backed texture with
gpui's Metal renderer) would need a gpui patch.
