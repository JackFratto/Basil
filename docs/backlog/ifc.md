# IFC: Open the architect's model

Architects author in Revit, ArchiCAD or Rhino, and IFC is the open format between them
([findings 9 and 14](../research/2026-12-architects-draft-to-construction.md#findings)). Basil
reads the model; it does not author one. This epic covers promises 1 and 6 in the
[roadmap](../roadmap.md). Reading starts without geometry (IFC-02 to IFC-05), so most of this
epic can proceed while mesh geometry (MESH) is built.

```mermaid
graph TD
  FAC03["FAC-03 cargo-deny"]:::ext --> IFC01["IFC-01 Choose library (person)"]
  IFC01 --> IFC02["IFC-02 List products"]
  FAC02["FAC-02 check-arch"]:::ext --> IFC02
  IFC02 --> IFC03["IFC-03 Element types"]
  IFC02 --> IFC04["IFC-04 Storey groups"]
  IFC02 --> IFC05["IFC-05 Properties, materials"]
  IFC02 --> IFC06["IFC-06 Tessellate to meshes"]
  MESH02["MESH-02 Mesh type"]:::ext --> IFC06
  IFC06 --> IFC07["IFC-07 Open in viewer"]
  MESH04["MESH-04 Render meshes"]:::ext --> IFC07
  IFC06 --> IFC08["IFC-08 Georeference"]
  SITE02["SITE-02 Project location"]:::ext --> IFC08
  IFC07 --> IFC09["IFC-09 Worker (if slow)"]
  IFC05 --> IFC10["IFC-10 Revision report"]
  IFC06 --> IFC10
  IFC10 --> IFC11["IFC-11 Plan re-import (person)"]
  SAVE03["SAVE-03 Round-trip"]:::ext --> IFC11
  IFC10 --> IFC12["IFC-12 Report in viewer"]
  IFC07 --> IFC12
  IFC11 --> IFC13["IFC-13 Re-import keeping sequence"]
  classDef ext stroke-dasharray: 5 5
```

### IFC-01: Choose the IFC library

- Labels: needs-decision
- Size: M
- Depends on: FAC-03
- Why: ifc-lite reads IFC in Rust and WebAssembly under MPL-2.0
  ([finding 10](../research/2026-12-architects-draft-to-construction.md#findings)), a
  license new to the tree. The policy from FAC-03 is what the choice is checked against.

**Outcome.** A Proposed ADR, backed by a spike and accepted by a person, names the IFC library.

**Acceptance criteria**
- [ ] The spike parses and tessellates at least three IFC files natively and on wasm32: public
      samples, plus the USR-02 corpus if it exists
- [ ] The ADR compares at least ifc-lite and IfcOpenShell, plus web-ifc against ADR 0005
      ("Everything is Rust"), on license, wasm32 support, crates usable without npm, parse
      time, WASM size and how GlobalIds and properties come through
- [ ] It records the license decision, and if MPL-2.0 is chosen, adds it to `deny.toml` with
      the reason
- [ ] Must not: merge the spike code. It stays on a branch, linked from the ADR

**Out of scope.** Writing IFC, and reading schedules (`IfcWorkSchedule`).

**Pointers.** [ifc-lite](https://github.com/LTplus-AG/ifc-lite);
[ADR 0005](../decisions/0005-everything-in-rust.md); [decisions](../decisions/README.md).

**Done when.** `cargo xtask docs-check` passes, and a person has set the ADR to Accepted.

### IFC-02: List the products in an IFC file

- Labels: agent-ready
- Size: S
- Depends on: IFC-01, FAC-02
- Why: the first slice of promise 1. It also creates the crate that every other IFC task
  extends.

**Outcome.** A new `basil-ifc` crate reads an IFC file and lists its products, with GlobalId,
name and IFC class.

**Acceptance criteria**
- [ ] `basil-ifc` depends on the chosen library, and the AGENTS.md map gains its row, allowing
      `core` for when IFC-06 creates entities. It reads bytes, not paths, so it runs in the
      browser and builds for wasm32
- [ ] It returns one record per `IfcProduct` with its GlobalId, name and class
- [ ] A native test reads a small public IFC sample, committed with its license noted beside
      it, and checks the product count and one GlobalId
- [ ] Must not: create entities yet; that comes with geometry (IFC-06)

**Out of scope.** Geometry, groups and properties.

**Pointers.** The workspace `Cargo.toml`; `AGENTS.md` (map table); `xtask/src/main.rs`
(`check-arch`, after FAC-02).

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass.

### IFC-03: Map IFC classes to element types

- Labels: agent-ready
- Size: S
- Depends on: IFC-02
- Why: the panel's type icons and system colors come from the `type` property. Architects'
  models are mostly walls, slabs, roofs, curtain walls, doors and windows, which the
  contractor-oriented catalog only partly covers.

**Outcome.** Each imported element gets a `type` that Basil knows, with an icon and color, and
rooms are hidden by default.

**Acceptance criteria**
- [ ] A table maps IFC classes to `props::types` where one exists (`IfcWall` and
      `IfcWallStandardCase` to Wall, `IfcSlab` to Slab, `IfcColumn` to Column, and so on), and
      to the class name otherwise
- [ ] New kinds for common architectural classes: roof, curtain wall, railing, covering,
      furniture and space, each with a duotone glyph and a color in its discipline's family
- [ ] `IfcSpace` elements import hidden (VIS-001), so rooms don't cover the building
- [ ] A test checks the mapping for every class in the table
- [ ] Must not: change existing kinds' glyphs or colors

**Out of scope.** Classifying elements by property (Uniformat, OmniClass).

**Pointers.** `props::types` in `crates/basil-core/src/scene.rs`; `crates/basil-session/src/kind.rs`
(`Kind::glyph`); the type icons section of the [README](../../README.md).

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass, and the pull request
shows the new icons.

### IFC-04: Build groups from the spatial structure

- Labels: agent-ready
- Size: S
- Depends on: IFC-02
- Why: architects think by storey, and storeys are what phasing sequences
  (PHASE-03 orders by elevation).

**Outcome.** An imported model's group tree is Site › Building › Storey, ordered by storey
elevation.

**Acceptance criteria**
- [ ] Each `IfcSite`, `IfcBuilding` and `IfcBuildingStorey` becomes a group, nested as in the
      file, and GRP-001 holds
- [ ] Each storey group records its elevation and is ordered by it
- [ ] Products contained in a storey join its group, and products with no container join a
      group named "Unplaced"
- [ ] A test checks one storey's members and the storey order
- [ ] Must not: create empty groups for spatial elements that hold nothing

**Out of scope.** Zones and `IfcSpace` grouping.

**Pointers.** `Group` and `GroupId` in `crates/basil-core/src/scene.rs`;
`crates/basil-sample/src/lib.rs`, which builds nested groups the same way.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass.

### IFC-05: Carry property sets and materials across

- Labels: agent-ready
- Size: S
- Depends on: IFC-02
- Why: hovering an element should show what the architect specified: fire rating, finish,
  material.

**Outcome.** Each element's IFC property sets and material appear as entity properties.

**Acceptance criteria**
- [ ] Properties are named `Pset name.Property name`, with values as text and units where IFC
      gives them
- [ ] The material name fills the `material` property
- [ ] The GlobalId is stored as a property under one documented key
- [ ] A test checks two properties and the material of a known element
- [ ] Must not: drop properties silently. Values the library can't read are counted in a
      warning

**Out of scope.** Quantities and costs (`IfcElementQuantity`).

**Pointers.** `props` in `crates/basil-core/src/scene.rs`; `crates/basil-session/src/describe.rs`
(inspector text).

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass.

### IFC-06: Turn IFC products into mesh entities

- Labels: agent-ready
- Size: M
- Depends on: IFC-02, MESH-02
- Why: promise 1. This is where the architect's model becomes Basil entities.

**Outcome.** Importing an IFC file yields one mesh entity per product with geometry, carrying
the type, group and properties from IFC-03 to IFC-05.

**Acceptance criteria**
- [ ] Geometry is tessellated by the library and stored as mesh geometry, with each entity's
      origin at its placement in f64 (ADR 0003)
- [ ] Lengths convert to meters from the file's `IfcUnitAssignment` (Revit exports are often in
      millimeters)
- [ ] Imported entities get the import date as their install date and no links, so SCH-001 to
      SCH-005 hold trivially
- [ ] A test imports the public sample and checks one element's bounds against known values,
      to within 1 mm
- [ ] Must not: put the IFC library in `basil-core` (`check-arch` enforces it)

**Out of scope.** Georeferencing (IFC-08) and the viewer (IFC-07).

**Pointers.** The `basil-ifc` crate from IFC-02; `Geometry` in `crates/basil-core/src/scene.rs`
(after MESH-02); [ADR 0003](../decisions/0003-f64-core-camera-relative-f32.md).

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass.

### IFC-07: Open an IFC file in the viewer

- Labels: agent-ready
- Size: M
- Depends on: IFC-06, MESH-04
- Why: promise 1, in the app.

**Outcome.** An architect picks an IFC file (or drops one, once SAVE-06 lands), and their
building appears, framed, with its storey tree in the panel.

**Acceptance criteria**
- [ ] **Open** accepts `.ifc`, and progress shows while parsing
- [ ] The view frames the model when it's loaded, and the panel shows the storey tree
- [ ] The pull request reports parse time and peak memory in Chrome for the largest file
      available
- [ ] A WebDriver test opens a small sample IFC and finds a known element in the panel
- [ ] Must not: block the page's main thread for more than 2 s without progress showing. If it
      would, take IFC-09 next

**Out of scope.** Saving what was opened (SAVE-04 already saves any project).

**Pointers.** `apps/viewer/src/app.rs`; `apps/viewer/src/panel.rs`; `apps/viewer/index.html`;
`apps/viewer/tests/browser.rs`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass, and the pull request shows a screenshot of a real model.

### IFC-08: Place the model at its georeferenced coordinates

- Labels: agent-ready
- Size: S
- Depends on: IFC-06, SITE-02
- Why: promise 3. A model placed from survey data must land where the surveyor says
  ([terrain plan](../plans/active/terrain-and-survey.md)).

**Outcome.** An IFC with `IfcMapConversion` opens at its true eastings, northings and
elevation, and fills in the project's location.

**Acceptance criteria**
- [ ] `IfcMapConversion` (eastings, northings, orthogonal height, rotation, scale) sets world
      placement
- [ ] The project's coordinate system name comes from `IfcProjectedCRS` when present
      (SITE-02's fields)
- [ ] A test with a georeferenced sample checks one known point to within 1 mm, and CAM-017
      and REN-003 still hold
- [ ] Must not: reproject between coordinate systems

**Out of scope.** Terrain.

**Pointers.** The `basil-ifc` crate; [ADR 0003](../decisions/0003-f64-core-camera-relative-f32.md);
the Local/UTM toggle in `apps/viewer/src/app.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass.

### IFC-09: Parse IFC off the main thread

- Labels: agent-ready
- Size: M
- Depends on: IFC-07
- Why: only if IFC-07 measures more than 2 s of main-thread blocking on a real model.

**Outcome.** The page stays responsive while a large IFC parses.

**Acceptance criteria**
- [ ] Parsing runs in a Web Worker, and the viewer keeps rendering and responding to input
- [ ] The result is identical to parsing on the main thread (same entities, same order)
- [ ] The pull request reports before-and-after timings for the same file
- [ ] Must not: add hand-written JavaScript (ADR 0005)

**Out of scope.** Streaming partial models.

**Pointers.** `crates/basil-web/src/viewer.rs`; `apps/viewer/Trunk.toml`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass.

### IFC-10: Report what changed between two IFC exports

- Labels: agent-ready
- Size: S
- Depends on: IFC-05, IFC-06
- Why: promise 6 starts with knowing what changed. It is also the tool for opportunity 2's
  riskiest assumption: whether GlobalIds stay stable across exports
  ([research](../research/2026-12-architects-draft-to-construction.md#opportunities)).

**Outcome.** Given two IFC files, Basil lists elements that are new, gone, or changed in
geometry or properties, matched by GlobalId.

**Acceptance criteria**
- [ ] A function in `basil-ifc` returns the three lists with counts, plus elements whose type
      changed
- [ ] Geometry counts as changed when its bounds move by more than 1 mm, or its triangle count
      differs
- [ ] Tests cover each list with small constructed files
- [ ] The pull request runs it on USR-02's two exports of one project, if they exist, and
      reports how many GlobalIds survived
- [ ] Must not: modify any project; this only reports

**Out of scope.** Merging (IFC-13), and the viewer (IFC-12).

**Pointers.** The `basil-ifc` crate.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass.

### IFC-11: Plan merging a revised IFC into a project

- Labels: needs-plan
- Size: S
- Depends on: IFC-10, SAVE-03
- Why: promise 6. Designs change weekly, and a sequence that breaks on each revision is the
  link decay contractors already suffer
  ([finding 15](../research/2026-12-architects-draft-to-construction.md#findings)).

**Outcome.** An approved plan defines how a revised IFC merges into a saved project without
losing groups, links or dates.

**Acceptance criteria**
- [ ] It defines what happens to new, changed and removed elements, including a removed element
      that has successors (SCH-005), and new elements whose storey has a sequence
- [ ] It makes the merge one undoable step, and keeps the round-trip invariant (SAVE-03)
- [ ] It names its test data (USR-02's two exports) and confirms or changes IFC-13
- [ ] Must not: implement before a person approves

**Out of scope.** Matching elements whose GlobalId changed (fuzzy matching). Note it as a risk.

**Pointers.** `Command::UpsertEntities` and `Command::RemoveEntities` in
`crates/basil-core/src/engine.rs`; `Session::edit` in `crates/basil-session/src/lib.rs`.

**Done when.** `cargo xtask docs-check` passes, and a person has set the plan to Approved.

### IFC-12: Show the revision report in the viewer

- Labels: agent-ready
- Size: S
- Depends on: IFC-10, IFC-07
- Why: an architect re-exporting weekly wants to see what moved before trusting the model
  again.

**Outcome.** After choosing a revised IFC, the viewer shows new, changed and gone counts, and
clicking one selects those elements.

**Acceptance criteria**
- [ ] A panel lists the three counts from IFC-10, each expandable to its elements
- [ ] Selecting a row highlights the elements in 3D; gone elements are listed by name only
- [ ] The report text comes from `basil-session`, so every host shows the same words
- [ ] Must not: change the project; applying the revision is IFC-13

**Out of scope.** Visual diff styling in 3D.

**Pointers.** `crates/basil-session/src/describe.rs`; `apps/viewer/src/panel.rs`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass, and the pull request shows a screenshot.

### IFC-13: Re-import a revised IFC, keeping the sequence

- Labels: spec-change
- Size: M
- Depends on: IFC-11
- Why: promise 6. Shaped ahead of IFC-11's plan, which may change it.

**Outcome.** Applying a revision updates geometry and properties, while groups, links and dates
of elements with unchanged GlobalIds survive, as one undoable step.

**Acceptance criteria**
- [ ] The merge follows IFC-11's plan, and SCH-001 to SCH-005 and GRP-001 hold afterwards
- [ ] A new invariant from the plan holds, for example: re-importing the same file changes
      nothing
- [ ] One undo restores the project exactly
- [ ] A test applies USR-02's second export (or a constructed pair) and checks a link survives
- [ ] Must not: drop user-made links silently. The report lists any it had to remove

**Out of scope.** Fuzzy matching.

**Pointers.** IFC-11's plan; the `basil-ifc` crate; `Session::edit`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass, and a person approves
the invariant.
