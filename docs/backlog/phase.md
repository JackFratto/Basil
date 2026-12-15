# PHASE: Phase it

Basil already has install logic that drives dates (SCH-001 to SCH-005) and a sequence editor.
What an architect lacks is speed. An imported model has thousands of elements, and linking them
one by one is the slow, manual step the 4D research found everywhere
([finding 7](../research/2026-12-architects-draft-to-construction.md#findings)). This epic
covers promise 4 in the [roadmap](../roadmap.md). Every task works on the sample project today,
and gets more useful once IFC storeys arrive (IFC-04).

```mermaid
graph TD
  PHASE01["PHASE-01 Group-by action"] --> PHASE02["PHASE-02 Group by in panel"]
  PHASE03["PHASE-03 Sequence-children action"] --> PHASE04["PHASE-04 Sequence in panel"]
  PHASE05["PHASE-05 Color by phase"]
  USR01["USR-01 Interviews"]:::ext --> PHASE06["PHASE-06 Durations? (person)"]
  IFC04["IFC-04 Storey groups"]:::ext -.-> PHASE03
  PHASE03 --> AGENT08["AGENT-08 Model phasing eval"]:::ext
  classDef ext stroke-dasharray: 5 5
```

### PHASE-01: Group the model by a property in one undoable step

- Labels: agent-ready
- Size: S
- Depends on: none
- Why: opportunity 1. Grouping is the first step of phasing.

**Outcome.** A session action rebuilds the group tree with one group per value of a property,
and one undo restores the previous tree.

**Acceptance criteria**
- [ ] A new `Action`, `GroupBy { property }`, creates one group per distinct value of the
      property (`type`, `system` or a storey property), named after the value
- [ ] Elements without the property go into a group named "Other"
- [ ] It applies as one edit (`Session::edit`), a single undo restores the previous groups
      exactly, and GRP-001 holds
- [ ] Must not: change any date, link or pose (a test compares every entity's lifespan and pose
      before and after)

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
- [ ] The menu lists the properties at least one element has, starting with type, system and
      storey
- [ ] Choosing one performs `GroupBy`, and the panel's tree updates
- [ ] A WebDriver test groups the sample by type, checks the group names, and undoes it
- [ ] Must not: change the panel's other controls

**Out of scope.** Saving groupings as presets.

**Pointers.** `new-group` in `apps/viewer/index.html`; `apps/viewer/src/panel.rs`;
`apps/viewer/tests/browser.rs`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass, and the pull request shows a screenshot.

### PHASE-03: Sequence a group's children by elevation

- Labels: agent-ready
- Size: S
- Depends on: none (IFC-04's storey groups make it real)
- Why: opportunity 1. Bottom-up by storey is the first sequence nearly every building gets.

**Outcome.** A session action links a group's child groups lowest first, so playback builds
them one after another.

**Acceptance criteria**
- [ ] A new `Action` sequences the selected group's child groups by lowest elevation, or by
      panel order when asked
- [ ] Each child group's elements install after the previous child's elements, with a chosen
      lag (default one day), using `Command::Link`
- [ ] It applies as one edit, and SCH-001 to SCH-005 hold afterwards
- [ ] A session test on the sample checks that the levels install in elevation order
- [ ] Must not: remove links the user made. It only adds links, and it is refused, changing
      nothing, if it would close a cycle (SCH-002)

**Out of scope.** The panel (PHASE-04); durations (PHASE-06).

**Pointers.** `Command::Link` in `crates/basil-core/src/engine.rs`;
`crates/basil-core/src/schedule.rs`; `crates/basil-session/src/action.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass.

### PHASE-04: Offer Sequence in the panel

- Labels: agent-ready
- Size: S
- Depends on: PHASE-03
- Why: opportunity 1, in the app.

**Outcome.** With a group selected, **Sequence** links its children bottom-up, and playback
shows the result.

**Acceptance criteria**
- [ ] A **Sequence** button appears for a selected group with at least two child groups
- [ ] It asks for the lag in days, with one day as the default
- [ ] A WebDriver test sequences a level group in the sample, plays the timeline, and checks
      the install order in the sequence drawer
- [ ] Must not: appear for a single element

**Out of scope.** Editing the order before applying it.

**Pointers.** `apps/viewer/src/panel.rs`; `apps/viewer/src/sequence.rs`;
`apps/viewer/tests/browser.rs`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass.

### PHASE-05: Color the model by phase

- Labels: agent-ready
- Size: S
- Depends on: none
- Why: architects present phasing as colors ("phase 1 blue, phase 2 green"). Install status
  shows progress at a date, not which phase an element belongs to.

**Outcome.** A **Phase** coloring colors each element by its top-level group, in every view
mode, with a legend.

**Acceptance criteria**
- [ ] A new coloring key, alongside the existing `@status` pseudo-key, colors by top-level
      group, with a palette that stays stable when groups are renamed
- [ ] REN-018 holds: the coloring applies in every view mode (a render test)
- [ ] The display wheel (Z) and the switcher offer it, with a legend naming each group
- [ ] Must not: change the existing colorings or their palettes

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
