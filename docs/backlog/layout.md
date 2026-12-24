# LAYOUT: Assemble a building

The [café plan](../plans/active/cafe-coordination.md) is the proposed demonstration
for the [vision](../vision.md). The tasks below describe product intent from the
[roadmap](../roadmap.md). Customer benefit is still assumed. LAYOUT-16 tests it.

Use [the first four tasks](#layout-01-build-a-small-café-sample) for a visible demo.
The service boxes illustrate gaps. LAYOUT-07 is the first automatic diagnosis.
The [approved live adapter](../personal-agent.md) uses a narrower session interface.
[Designing in words](../plans/active/design-with-your-agent.md) builds on it with options to flip through.
The separate CLI, MCP tools and storey sequencing stay in the AGENT backlog.

Use existing boxes, system colors, moves and playback without IFC or a new asset
library. LAYOUT-05 and LAYOUT-11 require human review before dependent work starts.
Recheck those tasks against the approved plans. No task here changes the release criteria.

```mermaid
graph TD
  L1["LAYOUT-01"]
  L1 --> L2["LAYOUT-02"]
  L1 --> L3["LAYOUT-03"]
  L2 --> L4["LAYOUT-04"]
  L3 --> L4["LAYOUT-04"]
  L5["LAYOUT-05"]
  L5 --> L6["LAYOUT-06"]
  L6 --> L7["LAYOUT-07"]
  L2 --> L7["LAYOUT-07"]
  L6 --> L8["LAYOUT-08"]
  L3 --> L8["LAYOUT-08"]
  L7 --> L9["LAYOUT-09"]
  L8 --> L9["LAYOUT-09"]
  L7 --> L10["LAYOUT-10"]
  SAVE02["SAVE-02"] --> L10["LAYOUT-10"]
  L11["LAYOUT-11"]
  L11 --> L12["LAYOUT-12"]
  L10 --> L12["LAYOUT-12"]
  L12 --> L13["LAYOUT-13"]
  L7 --> L13["LAYOUT-13"]
  L9 --> L14["LAYOUT-14"]
  L13 --> L14["LAYOUT-14"]
  L4 --> L15["LAYOUT-15"]
  L14 --> L15["LAYOUT-15"]
  L10 --> L15["LAYOUT-15"]
  SAVE04["SAVE-04"] --> L15["LAYOUT-15"]
  L4 --> L16["LAYOUT-16"]
```

### LAYOUT-01: Build a small café sample

- Labels: agent-ready
- Size: S
- Depends on: none
- Why: [Café plan](../plans/active/cafe-coordination.md) (proposed). The counter move needs a
  repeatable starting point before route editing exists.

**Outcome.** A second sample loads through the core with a service wall, floor, counter, sink,
outlet, fixed drain, electrical panel, waste run and cable tray.

**Acceptance criteria**
- [ ] Keep the original sample available. Use existing boxes and systems. Group the counter, sink
      and outlet separately from fixed services. Give each part a stable ID. Document the
      sink-to-waste and outlet-to-tray contact points on the boxes.
- [ ] At zero and SURVEY_OFFSET, the engine accepts groups then entities unchanged. Check GRP-001
      and SYS-001. Leave one metre of clear wall for the move. Reuse existing terrain and verify
      that all parts remain over level ground.
- [ ] Leave room in the sample time range for a date before either service. Date both services
      before the counter. Link both to the counter with positive lag and check SCH-001 without
      rescheduling on load.
- [ ] Must not change reference_project, the default viewer, shared fixtures or dependencies.

**Out of scope.** Detailed assets, route logic, UI and IFC.

**Pointers.** `crates/basil-sample/src/lib.rs` (Project, Builder, reference_project,
project_is_grouped_and_its_logic_already_holds).

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass and the PR shows the tested
parts, bounds and install dates.

### LAYOUT-02: Replay the counter move through core commands

- Labels: agent-ready
- Size: S
- Depends on: LAYOUT-01
- Why: [Café plan](../plans/active/cafe-coordination.md) (proposed). The sample must expose both
  gaps even before the viewer can label them.

**Outcome.** A native test reproduces the move and the installation decision from public scene
observations.

**Acceptance criteria**
- [ ] Load the sample and move the three movable parts one metre along the wall in a single
      SetPoses command. Check both endpoint gaps grow from zero to one metre at
      both offsets.
- [ ] Verify fixed points, runs, IDs, systems, spacing within the group and links remain
      unchanged. Restore the original poses and verify both gaps close.
- [ ] In a fresh copy remove both service links and request an early counter date. Restore the two
      links and verify the counter follows both runs under SCH-001 to SCH-004.
- [ ] Must not introduce a second scheduler, production connection rules or a new conformance
      fixture.

**Out of scope.** Session undo, UI and automatic diagnosis.

**Pointers.** `crates/basil-sample/src/lib.rs` tests, `crates/basil-core/src/engine.rs` (Command,
EntityPose) and `crates/basil-core/src/scene.rs` (world_bounds). Keep changes in basil-sample.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass and the PR shows before and
after gaps and dates, measured from the documented contact points.

### LAYOUT-03: Open the café in the viewer

- Labels: agent-ready
- Size: S
- Depends on: LAYOUT-01
- Why: [Café plan](../plans/active/cafe-coordination.md) (proposed). Reviewers need a repeatable
  way to see the scenario.

**Outcome.** An opt-in café URL frames the sample on first load.

**Acceptance criteria**
- [ ] Document the proposed ?sample=cafe entry in the root README. Frame the counter and both
      services at a date when all are installed.
- [ ] In WebDriver select the sink, verify its name and system, and scrub back to before counter
      installation.
- [ ] Must not change the default project, its camera or existing links. Unknown sample names
      retain the default.

**Out of scope.** Project browser, file import and a catalog.

**Pointers.** `apps/viewer/src/app.rs` (load_project, run), `apps/viewer/tests/browser.rs`,
`README.md`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass and the PR shows the URL and a framed screenshot.

### LAYOUT-04: Replay the café installation decision in Chrome

- Labels: agent-ready
- Size: S
- Depends on: LAYOUT-02, LAYOUT-03
- Why: [Café plan](../plans/active/cafe-coordination.md) (proposed). The team should see why
  installation order matters before adding automation.

**Outcome.** A reviewer can reproduce the counter move and the loss of access using existing
controls.

**Acceptance criteria**
- [ ] Use the existing selection and move controls for the one metre change along the wall.
      Observe both gaps and fixed services, then undo and redo the move.
- [ ] Remove the two install links and schedule the counter early. Scrub to show the counter
      blocking access before services arrive. Restore the links, verify both services precede the
      counter, then undo the link changes and compare dates.
- [ ] Add a short walkthrough including system colors and Alt dimensions. Check SCH-001 and
      DIM-003.
- [ ] Must not require AI, editable routes, file loading or new playback controls.

**Out of scope.** Automatic conflict detection and storey sequencing.

**Pointers.** `apps/viewer/tests/browser.rs` (sequence_editor_links_reschedules_and_unlinks),
`apps/viewer/src/sequence.rs`, `README.md`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass and the PR shows before and after screenshots and the WebDriver result.

### LAYOUT-05: Plan editable service connections

- Labels: needs-plan
- Size: S
- Depends on: none
- Why: [Café plan](../plans/active/cafe-coordination.md) (proposed). The existing scene has boxes
  and schedule predecessors. Neither defines the intent of a plumbing connection.

**Outcome.** A person approves a route design with observable examples for the café.

**Acceptance criteria**
- [ ] Specify stable identities for a route and its two intended component endpoints, local
      attachment positions, world transforms, bends and system membership. Separate physical
      connections from schedule links.
- [ ] Define connection tolerance in metres, boundary cases at survey offsets, invalid inputs,
      deletion, undo, save compatibility and how a change invalidates a pending proposal.
- [ ] Describe rendering and picking with existing primitives where feasible. List any new
      invariants, fixture or API effects for approval. Confirm the task boundaries below.
- [ ] Must not implement code, infer all connections by proximity or require an IFC mesh.

**Out of scope.** Automatic routing, engineering checks and fabrication parts.

**Pointers.** `docs/plans/TEMPLATE.md`, `crates/basil-core/src/scene.rs` (Geometry, Pose,
System), `crates/basil-core/src/engine.rs`, `crates/basil-session/src/action.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass and the PR shows the
approved plan with examples at, above and below tolerance.

### LAYOUT-06: Edit a service path through commands

- Labels: agent-ready
- Size: M
- Depends on: LAYOUT-05
- Why: [Café plan](../plans/active/cafe-coordination.md) (proposed). Manual editing and agent
  tools need a common operation.

**Outcome.** An observed path identifies its system, intended attachments, endpoints and ordered
bends.

**Acceptance criteria**
- [ ] Create one waste path and one electrical path using the approved plan. Move a bend through a
      serialized command. Observe fixed endpoints, stable identity and unchanged system.
- [ ] Reject invalid references and nonfinite coordinates without partial changes. Exercise
      component removal and restoration as specified in the plan.
- [ ] Repeat at survey offsets and compare local distances. Keep SYS-001 and SCH-002 passing.
- [ ] Must not move the other route, infer schedule links or change unrelated geometry.

**Out of scope.** UI gestures and automatic repair.

**Pointers.** `crates/basil-core/src/scene.rs`, `crates/basil-core/src/engine.rs` and the
LAYOUT-05 plan.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass and the PR shows the
command sequence and observed paths.

### LAYOUT-07: Report disconnected endpoints

- Labels: agent-ready
- Size: S
- Depends on: LAYOUT-06, LAYOUT-02
- Why: [Café plan](../plans/active/cafe-coordination.md) (proposed). A person working offline
  needs the same warning as someone with an agent.

**Outcome.** A read-only observation lists the affected route, endpoint, intended component and
gap in metres.

**Acceptance criteria**
- [ ] Bind the café runs to their intended endpoints. The original layout reports no breaks. The
      one metre move reports exactly the two moved ends in deterministic order.
- [ ] Test both sides of the approved tolerance, equality, survey offsets and an unrelated nearby
      part. Moving both sides together preserves a valid connection.
- [ ] Reconnect only the drain and observe just the electrical warning. Restore the poses and
      paths and observe no warnings.
- [ ] Must not modify paths, install links, dates or undo history, or call an AI provider.

**Out of scope.** General clash detection and automatic rerouting.

**Pointers.** `crates/basil-core/src/scene.rs`, `crates/basil-core/src/engine.rs`,
`crates/basil-sample/src/lib.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass and the PR shows the
ordered warnings before and after repair.

### LAYOUT-08: Sketch service routes in the viewer

- Labels: agent-ready
- Size: M
- Depends on: LAYOUT-06, LAYOUT-03
- Why: [Café plan](../plans/active/cafe-coordination.md) (proposed). Trades need to propose a path
  in context.

**Outcome.** A person can draw a pipe or cable path between two components and adjust its bends.

**Acceptance criteria**
- [ ] Use serializable session actions. In Chrome sketch both paths on the café sample, selecting
      endpoints and at least one bend. Check system colors and visible segment placement.
- [ ] Move one bend, check that both ends stay fixed and undo and redo the edit. Escape cancels an
      unfinished sketch without leaving geometry.
- [ ] Must not change Draw, Insert, navigation or the other service.

**Out of scope.** Automatic proposals and a parts library.

**Pointers.** `crates/basil-session/src/action.rs`, `crates/basil-session/src/draw.rs`,
`apps/viewer/src/app.rs`, `apps/viewer/tests/browser.rs`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass and the PR shows a screenshot and replay of sketch, bend edit and cancel.

### LAYOUT-09: Repair flagged connections manually

- Labels: agent-ready
- Size: M
- Depends on: LAYOUT-07, LAYOUT-08
- Why: [Café plan](../plans/active/cafe-coordination.md) (proposed). The trade must remain able to
  fix a break with no agent connected.

**Outcome.** Selecting a warning locates the broken end and lets the user reconnect it.

**Acceptance criteria**
- [ ] Open the café with both routes attached. Move the counter group. Flag the two affected ends
      while leaving the existing runs visible in place.
- [ ] With no agent, identify each service and gap, reconnect just the drain and verify only the
      power warning remains.
- [ ] One undo restores the drain break. Redo repairs it. Canceling leaves the route and warning
      intact.
- [ ] Must not change unrelated paths or installation order.

**Out of scope.** AI proposals and automated engineering checks.

**Pointers.** `crates/basil-session/src/lib.rs` (edit, undo), `crates/basil-session/src/action.rs`
, `apps/viewer/src/panel.rs`, `apps/viewer/tests/browser.rs`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass and the PR shows screenshots of two warnings and then one.

### LAYOUT-10: Round-trip the café connections

- Labels: agent-ready
- Size: S
- Depends on: LAYOUT-07, SAVE-02
- Why: [Café plan](../plans/active/cafe-coordination.md) (proposed). The same intent must survive
  reopening even with a repair outstanding.

**Outcome.** Reopening restores the routes and reproduces the remaining warning.

**Acceptance criteria**
- [ ] Round-trip the intact café and a copy with one repaired connection. Compare attachments,
      ordered bends, systems, component IDs, dates and install links.
- [ ] Recompute the same warnings on load. Verify older route-free projects follow the agreed
      compatibility rule.
- [ ] Must not persist agent credentials, pending previews or transient warnings as project data.

**Out of scope.** New file controls and autosave.

**Pointers.** `docs/backlog/save.md` (SAVE-02), `crates/basil-core/src/scene.rs`,
`crates/basil-sample/src/lib.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass and the PR shows a
round-trip test for both states.

### LAYOUT-11: Plan the personal agent connection

- Labels: needs-plan
- Size: S
- Depends on: none
- Why: [Café plan](../plans/active/cafe-coordination.md) (proposed). A command server alone does
  not tell a connected agent that an endpoint broke in the live viewer.

**Outcome.** An approved plan explains how a collaborator connects an optional agent to the
current session.

**Acceptance criteria**
- [ ] Define the connection, per-user lifetime, event delivery, deduplication, failure handling
      and what context leaves the session. Cover disconnection and switching collaborators.
- [ ] Describe a preview tied to the affected route revision. Separate explicit user-directed
      edits from automatic proposals. Only a person can approve a proposed repair.
- [ ] Specify how both the viewer and test client observe the same edits and undo history. List
      new dependencies and API decisions for review.
- [ ] Must not require a shared agent, store secrets in the project or silently apply a proposal.

**Out of scope.** Hosted service, chat UI and simultaneous editing.

**Pointers.** `docs/plans/active/agent-command-surface.md`,
`docs/decisions/0007-ai-acts-through-commands.md`, `crates/basil-session/src/lib.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass and the PR shows the
approved plan and a request, preview and approval example.

### LAYOUT-12: Connect a personal agent to the live session

- Labels: agent-ready
- Size: M
- Depends on: LAYOUT-11, LAYOUT-10
- Why: [Café plan](../plans/active/cafe-coordination.md) (proposed). A collaborator must see the
  effects of their own instructions.

**Outcome.** An opt-in client inspects and edits the same session as the person.

**Acceptance criteria**
- [ ] Using the approved connection, inspect a selected component, its dimensions and install
      dates, then move it by explicit request. Verify the change in the viewer and undo it
      manually.
- [ ] Disconnect and attach a second client in turn. Confirm the first no longer receives events
      or controls the project. A disconnected viewer still works manually.
- [ ] Must not expose credentials to the project or require one provider.

**Out of scope.** Background repair and shared project agents.

**Pointers.** `docs/plans/active/agent-command-surface.md`, `crates/basil-session/src/lib.rs`,
`apps/viewer/src/app.rs`, `apps/viewer/tests/browser.rs`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass and the PR shows a scripted client transcript and a viewer screenshot.

### LAYOUT-13: Request a repair when a connection breaks

- Labels: agent-ready
- Size: M
- Depends on: LAYOUT-12, LAYOUT-07
- Why: [Café plan](../plans/active/cafe-coordination.md) (proposed). The user should see a
  proposed solution without prompting their agent.

**Outcome.** A newly observed break automatically requests a non-mutating proposal from the
connected agent.

**Acceptance criteria**
- [ ] Use a scripted client. Move the counter group and verify both affected endpoints reach the
      client with current positions and route identity. Repainting causes no repeat requests.
- [ ] Return a proposed path. Check the observed preview while the project and undo history remain
      unchanged.
- [ ] Exercise absent, failed, duplicate and stale responses, including a late reply after manual
      repair. Discard invalid proposals and retain only current warnings.
- [ ] Must not grant the automatic response an edit or approval path.

**Out of scope.** Human review controls and automatic application.

**Pointers.** `docs/plans/active/agent-command-surface.md`, `crates/basil-session/src/action.rs`
, `crates/basil-session/src/lib.rs`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass and the PR shows request
counts and project observations for each outcome.

### LAYOUT-14: Review a proposed repair in the viewer

- Labels: agent-ready
- Size: M
- Depends on: LAYOUT-09, LAYOUT-13
- Why: [Café plan](../plans/active/cafe-coordination.md) (proposed). Each trade decides what to
  apply.

**Outcome.** A person can inspect, adjust, accept or decline a proposed path in the café.

**Acceptance criteria**
- [ ] Preview beside the current run. Declining preserves the move, original route, warning and
      undo history.
- [ ] In separate runs accept as shown and edit a bend before accepting. Only the confirmed path
      is committed in one undoable step. Check the other service is unchanged.
- [ ] Undo restores the break. Change the affected route while a preview is open and verify a
      stale preview cannot be accepted.
- [ ] Must not require an agent for manual repair or hide unresolved warnings on failure.

**Out of scope.** Bulk acceptance and autonomous edits.

**Pointers.** `apps/viewer/src/panel.rs`, `apps/viewer/tests/browser.rs`,
`crates/basil-session/src/lib.rs` (edit, undo).

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass and the PR shows screenshots of preview, modified acceptance and decline.

### LAYOUT-15: Replay the café with mixed editing

- Labels: agent-ready
- Size: S
- Depends on: LAYOUT-04, LAYOUT-14, LAYOUT-10, SAVE-04
- Why: [Café plan](../plans/active/cafe-coordination.md) (proposed). A complete rehearsal must
  show that each trade can switch between direct and delegated work.

**Outcome.** A scripted café walkthrough reaches equivalent project observations with and without
an agent.

**Acceptance criteria**
- [ ] Run the move, both route repairs and installation correction manually and through a scripted
      personal agent. Ask the agent to inspect fit and dates before editing.
- [ ] Edit an accepted path by hand and a hand-drawn path by explicit instruction. Undo and redo
      each. Compare paths, gaps, systems, links and playback at the same dates.
- [ ] Save and reopen via the viewer. Verify the agreed layout and order survive and no agent
      reconnects from the file.
- [ ] Must not depend on a live provider or IFC export.

**Out of scope.** Market validation and performance targets.

**Pointers.** `apps/viewer/tests/browser.rs`, `docs/plans/active/cafe-coordination.md` and
`docs/backlog/save.md`.

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass and the PR shows both WebDriver runs and matching observations with screenshots.

### LAYOUT-16: Observe a café review with trades

- Labels: none (a person's task)
- Size: S
- Depends on: LAYOUT-04
- Why: [Café plan](../plans/active/cafe-coordination.md) (proposed). Whether playback changes a
  real decision remains an assumption.

**Outcome.** A facilitator records which coordination decisions improve over a still view.

**Acceptance criteria**
- [ ] Before showing Basil, ask a designer, plumber and electrician about a recent layout change.
      Record what moved, who noticed and time to agreement.
- [ ] Use the same café layout first as a still and then with playback. Record per role what
      changed, missing information, help and outside tools. Report no difference when observed.
- [ ] Repeat the decision with a bathroom move on a house. Compare results and recommend whether
      the café check belongs in 1.0 for human review.
- [ ] Must not infer demand from internal tests or publish identifying details.

**Out of scope.** Pricing, replacing USR-01 or waiting for the agent.

**Pointers.** `docs/research/README.md`, `docs/plans/active/cafe-coordination.md` and
`docs/backlog/users.md`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass and the PR shows anonymized
notes with evidence grades and a recommendation.
