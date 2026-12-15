# SITE: Put it on its site

The building sits on land, and Basil's niche is the site and time together. The f64 core
already holds survey-scale coordinates (CAM-017, REN-003), but the project has no location,
the sun shines from a fixed direction (`SUN_DIRECTION` in `crates/basil-render/src/frame.rs`),
and the [terrain plan](../plans/active/terrain-and-survey.md) (owner Jack) has no first input
yet. This epic covers promise 3 in the [roadmap](../roadmap.md).

```mermaid
graph TD
  USR01["USR-01 Interviews"]:::ext -.-> SITE01["SITE-01 First terrain input (person)"]
  SAVE02["SAVE-02 Save and load"]:::ext --> SITE02["SITE-02 Project location"]
  SITE02 --> SITE03["SITE-03 Survey coordinates on hover"]
  SITE02 --> SITE04["SITE-04 Real sun"]
  SITE04 --> SITE05["SITE-05 Time of day"]
  SITE02 --> IFC08["IFC-08 Georeference"]:::ext
  SITE01 --> SITE06["SITE-06 Terrain plan"]
  MESH02["MESH-02 Mesh type"]:::ext --> SITE06
  SITE06 --> SITE07["SITE-07 Terrain over time (person)"]
  classDef ext stroke-dasharray: 5 5
```

### SITE-01: Choose the first terrain input

- Labels: needs-decision
- Size: S
- Depends on: none (USR-01's answers inform it)
- Why: "Which input do our first users actually have? That decides what comes first"
  ([terrain plan](../plans/active/terrain-and-survey.md)). Desk research couldn't answer it
  ([research](../research/2026-12-architects-draft-to-construction.md)).

**Outcome.** The terrain plan names its first input, and why.

**Acceptance criteria**
- [ ] The plan's owner picks one: a LandXML TIN, a GeoTIFF DEM, IFC site geometry, or public
      elevation data, citing what architects said they receive
- [ ] It answers where parsing and reprojection happen (which crate), given AGENTS.md rule 2
- [ ] Must not: write the plan's steps yet; that is SITE-06, after mesh geometry exists

**Out of scope.** Point clouds.

**Pointers.** [docs/plans/active/terrain-and-survey.md](../plans/active/terrain-and-survey.md).

**Done when.** `cargo xtask docs-check` passes, and the plan records the choice.

### SITE-02: Store the project's location

- Labels: agent-ready
- Size: S
- Depends on: SAVE-02
- Why: survey readouts, the real sun and georeferenced IFC all need to know where the project
  is.

**Outcome.** A project carries its coordinate system name, survey origin, latitude and
longitude, true north and UTC offset, saved with the project.

**Acceptance criteria**
- [ ] The fields live in the project file (as SAVE-01 decided) and in the scene, set by a
      command so undo and replay work (ADR 0002)
- [ ] A new project's location is empty, and everything that reads it handles that
- [ ] The editor offers the fields for a person to type in
- [ ] A test saves and loads a located project and compares every field
- [ ] Must not: reproject between coordinate systems; store, don't transform

**Out of scope.** Looking up a location from an address.

**Pointers.** `crates/basil-core/src/engine.rs` (`Command`); the project format from SAVE-02;
`apps/viewer/src/panel.rs` (the editor).

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass.

### SITE-03: Show survey coordinates on hover

- Labels: agent-ready
- Size: S
- Depends on: SITE-02
- Why: architects and surveyors talk in eastings, northings and elevation. Showing them is the
  first visible proof that Basil places things where the survey says.

**Outcome.** Hovering any point shows its eastings, northings and elevation in the project's
coordinate system.

**Acceptance criteria**
- [ ] The readout shows E, N and Z to the millimeter, computed in f64 from the survey origin
- [ ] The text comes from `basil-session`, so every host shows the same numbers
- [ ] A session test checks the readout at a point 5×10^6 m from the origin
- [ ] Must not: show anything when the project has no location

**Out of scope.** Picking a point to copy its coordinates.

**Pointers.** `crates/basil-session/src/describe.rs`; `Engine::pick` in
`crates/basil-core/src/engine.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass, and the pull request
shows the readout.

### SITE-04: Light the scene with the real sun

- Labels: agent-ready
- Size: M
- Depends on: SITE-02
- Why: shadows at the real place and date are how architects judge a site: daylight, overshadowing
  of neighbors, and the shadow studies planners ask for. Graded Assumed, since no page
  confirming those requirements could be opened yet; USR-01 asks. Basil already has the
  inputs: time on the timeline, and the location from SITE-02.

**Outcome.** In Render mode, the sun's direction follows the project's latitude, longitude and
true north, and the timeline's date and time, so shadows move during playback.

**Acceptance criteria**
- [ ] The session computes the sun direction from location and time, and passes it through
      `FrameData` (it carries a sun vector already)
- [ ] Tests check the computed sun against a published solar-position algorithm to within 0.5°
      at three dates and two latitudes
- [ ] With no location set, the fixed `SUN_DIRECTION` is used, so existing render tests are
      unchanged
- [ ] When the sun is below the horizon, the scene is lit without cast shadows
- [ ] Must not: change any render invariant's expected pixels

**Out of scope.** Sky color, and shadow-hour reports.

**Pointers.** `SUN_DIRECTION` and `FrameData` in `crates/basil-render/src/frame.rs`;
`crates/basil-render/src/wgpu_backend/mod.rs`; playback time in `crates/basil-session/src/lib.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass, and the pull request
shows the same view at 9:00, 12:00 and 15:00.

### SITE-05: Set the time of day for shadow studies

- Labels: agent-ready
- Size: S
- Depends on: SITE-04
- Why: the timeline moves by days, but shadow studies compare hours on fixed dates, such as the
  solstices.

**Outcome.** A time-of-day control sets the hour shown, in the site's local time, without
moving the schedule date.

**Acceptance criteria**
- [ ] A session `Action` sets the time of day; playback keeps the hour as days advance
- [ ] The viewer shows the local time next to the date, using the project's UTC offset
- [ ] A WebDriver test sets 15:00 and checks the shown time
- [ ] Must not: change install status: an element's status depends on the date, as before

**Out of scope.** Animating through the hours of a day.

**Pointers.** `crates/basil-session/src/action.rs`; the timeline header in
`apps/viewer/src/sequence.rs`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass.

### SITE-06: Plan the terrain import

- Labels: needs-plan
- Size: S
- Depends on: SITE-01, MESH-02
- Why: promise 3. Terrain is a mesh, so the plan can only be concrete once mesh geometry
  exists.

**Outcome.** The terrain plan has approved steps, each with its files and test, which become
tasks.

**Acceptance criteria**
- [ ] The steps cover at least importing the chosen input as a ground mesh in a new crate,
      drawing contour lines in the paper style, and placing the surface in the project's
      coordinate system
- [ ] It proposes the invariant the plan already hints at: a bound on the round-trip error of
      a survey point
- [ ] It sets a size budget for the browser (triangles, file size)
- [ ] Must not: start implementation before a person approves

**Out of scope.** Cut and fill over time (SITE-07).

**Pointers.** [Terrain plan](../plans/active/terrain-and-survey.md); MESH-02's geometry type.

**Done when.** `cargo xtask docs-check` passes, and the plan's status is Approved.

### SITE-07: Decide how terrain changes over time

- Labels: needs-decision
- Size: S
- Depends on: SITE-06
- Why: the terrain plan asks whether existing and proposed grade are two lifespans or one
  surface that changes. It can wait until after 1.0 if interviews don't raise it.

**Outcome.** The terrain plan records the decision, with any invariant it needs.

**Acceptance criteria**
- [ ] The decision and its reason are in the terrain plan, or an ADR if it sets a convention
- [ ] Any new invariant is drafted for a person to approve
- [ ] Must not: implement in the same change

**Out of scope.** Earthwork quantities.

**Pointers.** [Terrain plan](../plans/active/terrain-and-survey.md), "Risks and open
questions".

**Done when.** `cargo xtask docs-check` passes, and a person has approved the decision.
