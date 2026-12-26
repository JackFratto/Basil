# PHASE: Phase it

Basil already has install logic that drives dates (SCH-001 to SCH-005) and a sequence editor.
What an architect lacks is speed. An imported model has thousands of elements, and linking them
one by one is the slow, manual step the 4D research found everywhere
([finding 7](../research/2026-12-architects-draft-to-construction.md#findings)). This epic
covers promise 4 in the [roadmap](../roadmap.md). An IFC building already has storeys after
IFC-04. Sequence them directly. Group by is for architects who want a different breakdown.

```mermaid
graph TD
  PHASE01["PHASE-01 Group-by action"] --> PHASE02["PHASE-02 Group by in panel"]
  PHASE07["PHASE-07 Link rules (person)"] --> PHASE03["PHASE-03 Sequence-children action"]
  PHASE03 --> PHASE04["PHASE-04 Sequence in panel"]
  PHASE04 --> PHASE08["PHASE-08 Replay saved sequence"]
  IFC07["IFC-07 Open IFC"]:::ext --> PHASE08
  SAVE03["SAVE-03 Round trip"]:::ext --> PHASE08
  SAVE04["SAVE-04 File controls"]:::ext --> PHASE08
  PHASE05["PHASE-05 Color by phase"]
  USR01["USR-01 Interviews"]:::ext --> PHASE06["PHASE-06 Durations? (person)"]
  IFC04["IFC-04 Storey groups"]:::ext -.-> PHASE03
  PHASE03 --> AGENT06["AGENT-06 Agents propose"]:::ext
  classDef ext stroke-dasharray: 5 5
```

### PHASE-01: Group the model by a property in one undoable step

- Labels: agent-ready
- Size: S
- Depends on: none
- Why: opportunity 1. Some sequences follow trades or element types instead of storeys.

**Outcome.** A session action rebuilds the group tree with one group per value of a property,
and one undo restores the previous tree.

**Acceptance criteria**
- [x] A new `Action`, `GroupBy { property }`, creates one group per distinct value of the
      property (`type`, `system` or a storey property), named after the value
- [x] Elements without the property go into a group named "Other"
- [x] It applies as one edit (`Session::edit`), a single undo restores the previous groups
      exactly, and GRP-001 holds
- [x] Must not: change any date, pose or link between elements (a test compares every entity
      before and after). Links between the old groups go with them, and the viewer says how many

**Out of scope.** The panel (PHASE-02); nesting by two properties.

**Pointers.** `crates/basil-session/src/action.rs`; `Session::perform` and `Session::edit` in
`crates/basil-session/src/lib.rs`; `Command::SetGroups` and `Command::SetGroup` in
`crates/basil-core/src/engine.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass, and the pull request
says the API gained an `Action`.

### PHASE-02: Offer Group by in the entity panel

- Labels: agent-ready
- Size: S
- Depends on: PHASE-01
- Why: opportunity 1, in the app.

**Outcome.** A **Group by** menu next to **+ Group** regroups the model by type, system or
storey.

**Acceptance criteria**
- [x] The menu lists type, system and storey, each if at least one element has it. An imported
      building can have hundreds of other properties
- [x] Choosing one performs `GroupBy`, and the panel's tree updates
- [x] A WebDriver test groups the sample by type, checks the group names, and undoes it
- [x] Must not: change the panel's other controls

**Out of scope.** Saving groupings as presets.

**Pointers.** `new-group` in `apps/viewer/index.html`; `apps/viewer/src/panel.rs`;
`apps/viewer/tests/browser.rs`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass, and the pull request shows a screenshot.

### PHASE-03: Sequence a group's children by elevation

- Labels: agent-ready
- Size: S
- Depends on: PHASE-07
- Why: opportunity 1. Bottom-up by storey is the first sequence nearly every building gets.

**Outcome.** A session action links a group's child groups lowest first, so playback builds
them one after another ([ADR 0015](../decisions/0015-link-groups.md)).

**Acceptance criteria**
- [x] A serializable `Action` sequences sibling groups by the median height of their elements'
      undersides, or by panel order when asked. Heights that match to the centimeter keep their
      listed order, and empty groups are skipped
- [x] Use the chosen lag (default one day) and one link per pair of neighbors. Each group moves as
      a block, earlier if need be. A new lag or order replaces the links between those groups
- [x] One undo restores the exact links and dates. Repeating an identical sequence adds
      no history entry. SCH-001 to SCH-005 hold
- [x] Test a building with two child storeys in reverse file order and multiple
      elements per storey. Also exercise a nested group in the sample
- [x] Must not: remove or overwrite links between elements. Refuse conflicts and cycles with
      a reason and no partial changes to dates, links or history (SCH-002)

**Out of scope.** The panel (PHASE-04); durations (PHASE-06).

**Pointers.** `Command::Link` in `crates/basil-core/src/engine.rs`;
`crates/basil-core/src/schedule.rs`, `crates/basil-session/src/action.rs`,
`crates/basil-session/src/lib.rs` (`Session::edit`) and `crates/basil-session/src/tests.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass. Show the
before and after dates and note the additive action in the pull request.

### PHASE-04: Offer Sequence in the panel

- Labels: agent-ready
- Size: S
- Depends on: PHASE-03
- Why: opportunity 1, in the app.

**Outcome.** With a group selected, **Sequence** links its children bottom-up, and playback
shows the result.

**Acceptance criteria**
- [x] A **Sequence** button appears for a selected group with at least two eligible
      child groups, including an imported building. No regrouping is required
- [x] It asks for the lag in days, with one day as the default
- [x] A WebDriver test sequences a level group in the sample, plays the timeline, and checks
      the install order in the sequence drawer
- [x] A conflict shows the session's reason and leaves the previous sequence visible
- [x] Must not: appear for a single element

**Out of scope.** Editing the order before applying it.

**Pointers.** `apps/viewer/src/panel.rs`; `apps/viewer/src/sequence.rs`;
`apps/viewer/tests/browser.rs`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass and the pull request shows the control and the resulting timeline.

### PHASE-05: Color the model by phase

- Labels: agent-ready
- Size: S
- Depends on: none
- Why: architects present phasing as colors ("phase 1 blue, phase 2 green"). Install status
  shows progress at a date, not which phase an element belongs to.

**Outcome.** A **Phase** coloring colors each element by its phase, in every view mode, with a
legend. An imported building's top-level group is its site, so a phase is the outermost group
with a link to or from another or, with no such links, a group at the first level that has two
or more.

**Acceptance criteria**
- [x] A new coloring key, alongside the existing `@status` pseudo-key, colors by phase,
      with a palette that stays stable when groups are renamed
- [x] REN-018 holds: the coloring applies in every view mode (a render test)
- [x] The display wheel (Z) and the switcher offer it, with a legend naming each group
- [x] Must not: change the existing colorings or their palettes

**Out of scope.** Editing phase colors in the legend.

**Pointers.** `ColorBy` and `ColorBy::STATUS` in `crates/basil-render/src/frame.rs`;
`Action::SetColoring` in `crates/basil-session/src/action.rs`; `apps/viewer/src/wheel.rs`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass, and the pull request shows the sample colored by phase.

### PHASE-06: Decide whether 1.0 needs durations and start-to-start links

- Labels: needs-decision
- Size: S
- Depends on: USR-01
- Why: Basil's links are finish-to-start with a lag, and an install date has no duration. The
  4D research calls fuller CPM table stakes for contractors' schedules, but architects may only
  need phasing. Only interviews can tell.

**Outcome.** A recorded decision: either install dates and lags are enough for 1.0, or a plan
adds durations and other link types.

**Acceptance criteria**
- [ ] The decision cites the interview findings it rests on
- [ ] If the answer is "add them", a plan in `docs/plans/active/` proposes the SCH invariant
      changes, labeled `spec-change`
- [ ] The roadmap's "Not in 1.0" list matches the decision
- [ ] Must not: change the schedule engine in the same change

**Out of scope.** Calendars and resources.

**Pointers.** `crates/basil-core/src/schedule.rs`; SCH-001 to SCH-005 in
[invariants](../invariants.md); [roadmap](../roadmap.md).

**Done when.** `cargo xtask docs-check` passes, and a person has signed off the decision.

### PHASE-07: Decide how to link storeys at building scale

- Labels: needs-decision
- Size: S
- Depends on: none
- Why: [Link](../../crates/basil-core/src/engine.rs) can replace an existing lag and
  [the timeline](../../crates/basil-session/src/sequence.rs) draws each predecessor
  (Observed). Linking every pair across two floors of 1,000 elements creates a million edges.

**Outcome.** A reviewer can predict what will move when a lower-floor element is
delayed after sequencing.

**Acceptance criteria**
- [x] Work through two floors with two elements each, one existing link and a one-day
      lag. List resulting links and dates, then delay a different lower-floor element
      and give the expected dates again
- [x] Compare the link count and editing cost of the proposed rule with linking every
      pair for 1,000 elements on each floor. State what appears in the timeline
- [x] Specify how to order nested, empty and equal-elevation groups, and which source
      of elevation to use for imported storeys and the sample
- [x] Preserve user lags, one-step undo and SCH-001 to SCH-005. Explain conflict handling
      and update PHASE-03 and PHASE-04 to match the decision
- [x] Must not: implement the action or silently introduce a new link type. If the
      decision requires a spec change, split it out for approval first

**Out of scope.** Calendars, resources, durations and manual sequence editing.

**Pointers.** [Schedule](../../crates/basil-core/src/schedule.rs),
[sample hierarchy](../../crates/basil-sample/src/lib.rs), [ADR template](../decisions/TEMPLATE.md),
[decision index](../decisions/README.md).

**Done when.** `cargo xtask docs-check` passes and a person accepts the recorded decision
with the worked example and link counts.

### PHASE-08: Replay a saved IFC sequence in Chrome

- Labels: agent-ready
- Size: S
- Depends on: IFC-07, PHASE-04, SAVE-03, SAVE-04
- Why: [promises 1, 2 and 4](../roadmap.md#what-10-promises) meet in one workflow.
  Separate sample tests could pass while a reload loses the architect's work (Inferred).

**Outcome.** A single WebDriver test proves that a sequenced IFC survives closing
the viewer and opening the saved project.

**Acceptance criteria**
- [x] Open IFC-15 through the file picker, select the building and sequence it with
      the default lag. Check the two walls install exactly one UTC day apart
- [x] Scrub to each install date and check the walls' statuses, first one in place,
      then both. One undo restores the original dates and links, redo restores the sequence
- [x] Save, open the downloaded project in a fresh page and compare the walls' GlobalIds,
      storeys, dates and the link between the storeys. Scrub again and get the same statuses
- [x] Must not: inject a prepared scene, inspect private state, wait a fixed number of
      seconds or depend on a client's file

**Out of scope.** New controls, visual baselines and re-importing a revised IFC.

**Pointers.** [WebDriver tests](../../apps/viewer/tests/browser.rs),
[timeline](../../apps/viewer/src/sequence.rs), [sample data](../../crates/basil-ifc/tests/data/README.md).

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass. Show the test name and the two timeline states in the pull request.
