# SHARE: Share a live link

Most people who look at a 4D sequence today see a video
([finding 7](../research/2026-12-architects-draft-to-construction.md#findings)). Basil already
runs in the browser and renders only when something changes. An architect sharing a design with
a client or contractor still needs four things: a view nobody can accidentally edit, a link to a
given project, viewpoints to present from, and input that works on a phone. This epic covers
promise 7 in the [roadmap](../roadmap.md).

```mermaid
graph TD
  SHARE01["SHARE-01 Read-only session"] --> SHARE02["SHARE-02 Hide edit controls"]
  SHARE02 --> SHARE03["SHARE-03 Open from a link"]
  SAVE02["SAVE-02 Save and load"]:::ext --> SHARE03
  SAVE02 --> SHARE04["SHARE-04 Saved views"]
  SHARE03 --> SHARE05["SHARE-05 Link to a view"]
  SHARE04 --> SHARE05
  SHARE06["SHARE-06 Touch gestures"] --> SHARE07["SHARE-07 Multi-pointer input"]
  SHARE08["SHARE-08 Phone layout"]
  SHARE09["SHARE-09 Hosting (person)"]
  SHARE03 --> USR03["USR-03 Pilot"]:::ext
  classDef ext stroke-dasharray: 5 5
```

### SHARE-01: Refuse edits in a read-only session

- Labels: agent-ready
- Size: S
- Depends on: none
- Why: a client or contractor opening a shared project must not be able to change it, and the
  rule belongs in the session so every host gets it.

**Outcome.** A read-only session refuses every editing action and command, and still allows
viewing, hovering and playback.

**Acceptance criteria**
- [ ] A session flag makes every editing `Action` and editing command a no-op that returns a
      reason the host can show
- [ ] Camera, playback, view-mode, coloring and blackprint actions still work
- [ ] A session test checks that each editing action leaves the scene unchanged, and ENG-001
      holds
- [ ] Must not: change behavior when the flag is off

**Out of scope.** The viewer (SHARE-02).

**Pointers.** `crates/basil-session/src/action.rs`; `Session::perform` and `Session::edit` in
`crates/basil-session/src/lib.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass.

### SHARE-02: Hide editing controls in read-only mode

- Labels: agent-ready
- Size: S
- Depends on: SHARE-01
- Why: controls that do nothing confuse people.

**Outcome.** In read-only mode, the viewer hides edit tools, Insert, Draw, the editor's inputs and
undo/redo.

**Acceptance criteria**
- [ ] The viewer reads the session's read-only flag and hides each editing control
- [ ] A WebDriver test checks that Move, Insert and Draw are absent, their shortcuts
      cannot edit the scene and playback still works
- [ ] Must not: change the editing layout when the flag is off

**Out of scope.** A read-only badge or branding.

**Pointers.** `apps/viewer/src/ui.rs`; `apps/viewer/src/panel.rs`; `apps/viewer/index.html`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass, and the pull request shows a screenshot.

### SHARE-03: Open a project from a link

- Labels: agent-ready
- Size: S
- Depends on: SAVE-02, SHARE-02
- Why: promise 7. A link replaces the video.

**Outcome.** Opening the viewer with `?project=` and a URL fetches that project file and shows
it read-only.

**Acceptance criteria**
- [ ] The `project` query parameter loads the file at that URL in read-only mode
- [ ] A failed fetch, or an invalid file, shows a plain error message, not a blank page
- [ ] A WebDriver test serves a project file locally and opens it through the parameter
- [ ] Must not: run anything from the fetched file; it is loaded as data only

**Out of scope.** Hosting the files (SHARE-09), and access control.

**Pointers.** `apps/viewer/src/app.rs` (`run`); `apps/viewer/tests/browser.rs`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass.

### SHARE-04: Save named views in the project

- Labels: agent-ready
- Size: S
- Depends on: SAVE-02
- Why: a video tells a story through chosen viewpoints. A link needs them too, or every
  viewer starts from the same overview (Inferred from opportunity 4).

**Outcome.** A project stores named views, each holding a camera, a date and a display mode, and
the session can save and restore them.

**Acceptance criteria**
- [ ] Session actions save the current view under a name, restore a view, and delete one
- [ ] Views are saved with the project, and the round-trip test covers them
- [ ] Restoring a view sets camera, date and display mode exactly (a session test compares the
      camera observation)
- [ ] Must not: put views in the undo history of model edits

**Out of scope.** The viewer list and links (SHARE-05); animated fly-throughs.

**Pointers.** `crates/basil-session/src/action.rs`; `CameraObservation` in `basil-core`; the
project format from SAVE-02.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass.

### SHARE-05: Link to a saved view

- Labels: agent-ready
- Size: S
- Depends on: SHARE-03, SHARE-04
- Why: an architect sending "look at the east entrance in March" should send exactly that.

**Outcome.** The viewer lists a project's saved views, and a link with `&view=` opens at one.

**Acceptance criteria**
- [ ] A Views list in the viewer restores a view on click, and lets an editor save the current
      one
- [ ] `?project=...&view=name` opens the project read-only at that view
- [ ] An unknown view name opens the default view and says so
- [ ] A WebDriver test opens a link with a view and checks the date shown
- [ ] Must not: change behavior for links without `view`

**Out of scope.** Sharing a link from inside the app (copy-to-clipboard can come later).

**Pointers.** `apps/viewer/src/app.rs`; `apps/viewer/src/ui.rs`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass.

### SHARE-06: Map touch gestures to the camera

- Labels: agent-ready
- Size: S
- Depends on: none
- Why: promise 7 says "phones included". Gesture logic belongs in `basil-core`, so it can be
  tested without a browser.

**Outcome.** The core input mapping turns one-finger drags into orbits, two-finger drags into
pans, and pinches into zooms toward the pinch center.

**Acceptance criteria**
- [ ] The input mapping accepts multi-pointer input and emits camera commands
- [ ] Unit tests cover the three gestures, and a pinch whose fingers don't move changes nothing
      (INP-001)
- [ ] CAM-001 holds for one-finger orbit
- [ ] Must not: change mouse, wheel or keyboard behavior; their fixtures stay unchanged

**Out of scope.** The browser (SHARE-07); touch selection.

**Pointers.** `crates/basil-core/src/input.rs` (`InputBindings`);
`conformance/fixtures/input-drag-orbit.json`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass.

### SHARE-07: Track several pointers on the canvas

- Labels: agent-ready
- Size: S
- Depends on: SHARE-06
- Why: the web host follows a single pointer today (`crates/basil-web/src/input.rs`).

**Outcome.** On a phone or tablet, the viewer orbits, pans and pinch-zooms with fingers.

**Acceptance criteria**
- [ ] The web host tracks active pointers by id and feeds them to SHARE-06's mapping
- [ ] A WebDriver test with touch pointer actions orbits and pinches the canvas, or the pull
      request explains why WebDriver can't and shows a phone recording instead
- [ ] Must not: change mouse behavior

**Out of scope.** Selection and editing by touch.

**Pointers.** `crates/basil-web/src/input.rs` (`pointerdown`, pointer capture).

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass.

### SHARE-08: Fit the viewer on a phone screen

- Labels: agent-ready
- Size: M
- Depends on: none
- Why: promise 7. The tiled layout assumes a desktop window.

**Outcome.** At 390 × 844 CSS pixels, the viewport and the timeline header are usable, and the
other panels fold away.

**Acceptance criteria**
- [ ] Below a width breakpoint, the entity panel and the blackprint collapse behind buttons, and
      the viewport fills the screen
- [ ] Play, pause and the date scrubber stay reachable
- [ ] A WebDriver test at 390 × 844 checks that the viewport covers most of the window and that
      Play is clickable
- [ ] Must not: change the desktop layout above the breakpoint

**Out of scope.** Editing on phones.

**Pointers.** `apps/viewer/index.html`; `apps/viewer/style.css`; `apps/viewer/src/ui.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --browser` pass, and the pull request
shows screenshots at both sizes.

### SHARE-09: Decide where shared projects and the viewer are hosted

- Labels: needs-decision
- Size: S
- Depends on: none
- Why: a link needs a public viewer and somewhere to put project files. Both are outward-facing
  choices, with consequences for cost and for client confidentiality.

**Outcome.** A recorded decision on where the viewer is published and where project files
live.

**Acceptance criteria**
- [ ] It decides the viewer's public URL (for example GitHub Pages from `cargo xtask build`)
- [ ] It decides where architects put project files (their own storage, or a Basil-run
      service) and states what that means for client confidentiality
- [ ] The tasks it implies are filed by the shape-tasks rules
- [ ] Must not: publish anything before the decision

**Out of scope.** Accounts and billing.

**Pointers.** `cargo xtask build` in `xtask/src/main.rs`; `.github/workflows/ci.yml`.

**Done when.** `cargo xtask docs-check` passes, and a person has recorded the decision.
