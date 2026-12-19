# SAVE: Projects that persist

Today the viewer always opens the hard-coded sample (`load_project` in `apps/viewer/src/app.rs`),
and nothing can be saved. `Scene`, `Entity`, groups and systems already derive serde, so the
work is the format decision and wiring it to each host. This epic covers promise 2 in the
[roadmap](../roadmap.md), and SITE, SHARE and AGENT tasks wait on SAVE-02.

```mermaid
graph TD
  SAVE01["SAVE-01 Decide file format (person)"] --> SAVE02["SAVE-02 Save and load, versioned"]
  MESH01["MESH-01 Mesh plan"]:::ext -.-> SAVE01
  SAVE02 --> SAVE03["SAVE-03 Round-trip invariant"]
  SAVE02 --> SAVE04["SAVE-04 Open and save in viewer"]
  SAVE04 --> SAVE05["SAVE-05 Autosave"]
  SAVE04 --> SAVE06["SAVE-06 Drop a file to open"]
  SAVE02 --> SAVE07["SAVE-07 JavaScript API"]
  SAVE02 --> SITE02["SITE-02 Project location"]:::ext
  SAVE02 --> SHARE03["SHARE-03 Open from a link"]:::ext
  SAVE02 --> AGENT04["AGENT-04 CLI outline"]:::ext
  classDef ext stroke-dasharray: 5 5
```

### SAVE-01: Decide the project file format

- Labels: needs-decision
- Size: S
- Depends on: none (MESH-01 informs how meshes are stored)
- Why: every later epic stores something in a project (meshes, terrain, the coordinate system
  and location, saved views, links that survive re-import). The format is hard to change once
  architects have files.

**Outcome.** A Proposed ADR, accepted by a person, defines the project file.

**Acceptance criteria**
- [ ] The ADR covers the encoding (JSON, binary, or JSON with a binary part for meshes), what
      goes in (scene, groups, systems, location, saved views; view state or not), a version
      field, and how old versions migrate
- [ ] It says which crate owns (de)serialization, given that `basil-core` does no I/O
      (AGENTS.md rule 2)
- [ ] It estimates the file size of a 20,000-element model with meshes
- [ ] It is listed in `docs/decisions/README.md`
- [ ] Must not: include the implementation

**Out of scope.** Collaboration and sync formats.

**Pointers.** `crates/basil-core/src/scene.rs` (`Scene`, `Entity`, `Group`, `System`);
[ADR template](../decisions/TEMPLATE.md); `Command::SetGroups`, which already restores a
snapshot.

**Done when.** `cargo xtask docs-check` passes, and a person has set the ADR to Accepted.

### SAVE-02: Save and load projects with a version

- Labels: agent-ready
- Size: S
- Depends on: SAVE-01
- Why: promise 2, and the base for every host that opens a project.

**Outcome.** A project serializes to the decided format and loads back into an engine.

**Acceptance criteria**
- [ ] `save` and `load` in the crate the ADR names, writing the version field
- [ ] A unit test saves the sample project, loads it, and compares entity count, one entity's
      lifespan and one group's members
- [ ] Loading a file with an unknown future version fails with a clear error, not a panic
- [ ] Must not: add I/O to `basil-core`

**Out of scope.** The invariant (SAVE-03); hosts (SAVE-04, SAVE-07).

**Pointers.** `crates/basil-core/src/engine.rs` (`Engine::scene`); `crates/basil-sample/src/lib.rs`
(`reference_project`).

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass.

### SAVE-03: Pin save and load with a round-trip invariant

- Labels: spec-change
- Size: S
- Depends on: SAVE-02
- Why: a round-trip invariant keeps every later change to the scene saveable.

**Outcome.** The spec says saving then loading reproduces the scene exactly, and randomized
tests check it.

**Acceptance criteria**
- [ ] A new invariant in the registry: saving then loading reproduces every entity, group,
      system, lifespan and link exactly
- [ ] A property test checks it against randomized scenes. Include indexed geometry
      and IFC properties once available, with a nonzero world origin (ADR 0003)
- [ ] `cargo xtask bless` regenerates `docs/invariants.md`
- [ ] Must not: change other invariants

**Out of scope.** Migration from older versions, since there are none yet.

**Pointers.** `crates/basil-conformance/src/registry.rs`; `crates/basil-conformance/src/strategies.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass, and a person approves
the invariant.

### SAVE-04: Open and save project files in the viewer

- Labels: agent-ready
- Size: M
- Depends on: SAVE-02
- Why: promise 2, in the app architects use.

**Outcome.** **Save** downloads the current project, **Open** loads one, and **New from
sample** replaces the hard-coded startup project.

**Acceptance criteria**
- [ ] Offer Open (file picker), Save (download) and New from sample. Share one Open
      control with IFC-07 when both exist
- [ ] Confirm before replacing unsaved edits. Only a successful replacement clears
      history. Show that effect before confirmation
- [ ] Restore the loaded project's timeline without inheriting the sample's fixed range
- [ ] A WebDriver test saves the project, opens the downloaded file, and finds a known element
      with its dates
- [ ] Must not: lose the current project or its undo history on cancel, corrupt input or
      an unsupported version. Test all three with an unsaved edit, check the error for
      invalid files and retry successfully. Keep the sample contents unchanged

**Out of scope.** Drag and drop (SAVE-06); autosave (SAVE-05).

**Pointers.** `apps/viewer/src/app.rs` (`load_project`, `run`); the toolbar in
`apps/viewer/index.html`, `apps/viewer/Cargo.toml`, `crates/basil-web/src/viewer.rs`,
`crates/basil-session/src/lib.rs` (history and playback) and `apps/viewer/tests/browser.rs`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass, and the pull request shows a screenshot of the toolbar.

### SAVE-05: Autosave to browser storage

- Labels: agent-ready
- Size: S
- Depends on: SAVE-04
- Why: an architect who closes the tab expects their work to still be there.

**Outcome.** The current project survives a page reload without a manual save.

**Acceptance criteria**
- [ ] The project saves to IndexedDB (models with meshes exceed localStorage limits) after edits,
      at most once a second
- [ ] On load, the viewer reopens the autosaved project if there is one, else the sample
- [ ] A WebDriver test edits an element, reloads, and finds the edit
- [ ] Must not: autosave while a drag is in progress

**Out of scope.** Several projects, and cloud storage.

**Pointers.** `apps/viewer/src/app.rs`; `crates/basil-web/src/viewer.rs`; the `web-sys` features in
`apps/viewer/Cargo.toml` (IndexedDB isn't enabled yet).

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass.

### SAVE-06: Open a file by dropping it on the viewport

- Labels: agent-ready
- Size: S
- Depends on: SAVE-04
- Why: dragging a file in is the fastest way to open one, and IFC import (IFC-07) reuses the
  same drop handler.

**Outcome.** Dropping a project file on the viewport opens it. The handler dispatches by file
extension, so other formats can register.

**Acceptance criteria**
- [ ] Dropping a project file opens it, as Open does
- [ ] Dropping an unknown file type shows a short message and changes nothing
- [ ] The viewport shows a drop target while a file is dragged over it
- [ ] Must not: hand-write JavaScript (ADR 0005)

**Out of scope.** Dropping several files at once.

**Pointers.** `crates/basil-web/src/input.rs` (event wiring); `apps/viewer/src/app.rs`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass, with a WebDriver test if the driver can drop files, or a screen recording if not.

### SAVE-07: Expose save and load in the JavaScript API

- Labels: agent-ready
- Size: S
- Depends on: SAVE-02
- Why: Basil is also a platform ([README](../../README.md)), and embedders need to persist
  projects.

**Outcome.** `BasilEngine` and `Viewer` can export a project and load one, with generated
types.

**Acceptance criteria**
- [ ] `toProject()` and `loadProject(project)` on both, with `types.d.ts` regenerated
- [ ] A wasm-bindgen test round-trips a project through JavaScript and compares observations
- [ ] The README's JavaScript section shows the two calls
- [ ] Must not: change existing method signatures

**Out of scope.** File pickers.

**Pointers.** `crates/basil-wasm/src/lib.rs` (`BasilEngine`); `crates/basil-wasm/tests/web.rs`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass, and the pull request says the API grew by two methods.
