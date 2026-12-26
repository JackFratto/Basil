# Backlog

- Status: Living. A task here is an idea written down, not a commitment; edit it, add to it or
  drop it by pull request

The tasks that get Basil to the [1.0 roadmap](../roadmap.md), one file per epic. Each task is a
contract: one outcome, one pull request, and a command that proves it is done. Most are size S.
[How we work](../how-we-work.md) says how tasks, plans and pull requests fit together and how
work is claimed. The [shape-tasks skill](../../.claude/skills/shape-tasks/SKILL.md) says how to
write, take and groom tasks, and the [issue form](../../.github/ISSUE_TEMPLATE/task.yml) uses
the same fields. Each epic file opens with its own dependency diagram.

## The path to 1.0

**Lead demo — [move a café counter](layout.md).** Show the current layout, move the
counter, sink and outlet one metre, and play the installation twice. Can a plumber
and electrician see why access matters? Start with visible gaps. Add connection
warnings and optional agent proposals after the manual workflow works.

| Priority | Work | Evidence |
|---|---|---|
| Start now | LAYOUT-01 then LAYOUT-02 in basil-sample | Two gaps open. The counter follows both services when their install links are restored. |
| Show the change | LAYOUT-03 and LAYOUT-04, then LAYOUT-16 | Repeatable browser walkthrough and observations from trades on a café and house |
| Define routes in parallel | LAYOUT-05, then LAYOUT-06 to LAYOUT-09 | A person can sketch, move and repair a run with no agent. Only a restored connection clears its warning. |
| Keep the work | SAVE-01 and SAVE-02, then LAYOUT-10 | Attachments, bends and outstanding breaks survive reopening. |
| Bring your own agent | LAYOUT-11 to LAYOUT-14 with the [personal adapter](../personal-agent.md) | The connected agent proposes a repair. A person accepts, modifies or declines. |
| Rehearse the full demo | LAYOUT-15 after SAVE-04 and the above implementation work | Direct and agent edits agree after undo, playback and reopening. |

The [roadmap](../roadmap.md) keeps the seven IFC-based release checks. The café
exercise tests an additional candidate. Reuse the existing timeline and systems.
Storey sequencing, automatic clash detection, curated assets and simultaneous
editing are unnecessary for the first walkthrough.

**Parallel IFC demonstration — open, sequence, reopen.** Starting with a two-storey IFC4, select
the building, apply a one-day lag, scrub from the lower floor to both floors, undo, redo,
save and reopen. The same elements, dates and links must be there. [PHASE-08](phase.md#phase-08-replay-a-saved-ifc-sequence-in-chrome)
checks this in Chrome. [USR-04](users.md#usr-04-observe-first-playback-on-an-architects-own-model)
checks where architects get stuck on their own exports.

### IFC work

Check [PR #10](https://github.com/JackFratto/Basil/pull/10) before taking IFC-15
or IFC-04. Both were claimed together. The table tracks the IFC path only.

| Work | Start here | What this unlocks |
|---|---|---|
| Interviews | [USR-01 and USR-02](users.md) · Ask about the last real project and request two permitted exports of it | Test whether people need phasing and whether revisions keep element IDs |
| Design review | Draft [MESH-01](mesh.md) alongside [SAVE-01](save.md). Get a person to review mesh storage in both | Geometry that can survive a reload |
| Product metadata | Done in #24 ([plan](../plans/done/ifc-metadata.md)) | Types, properties and materials for IFC-06 to attach |
| Revision check | [Compare two permitted exports](../../crates/basil-ifc/tests/data/README.md#compare-two-local-ifc-exports) from USR-02 | Measure revision risk before writing a merge algorithm |

Check [open pull requests](https://github.com/JackFratto/Basil/pulls) before claiming work.
[Viewer overhaul](https://github.com/JackFratto/Basil/pull/4) and
[Draw](https://github.com/JackFratto/Basil/pull/12) landed. Coordinate new viewer
changes before editing panels, tools or playback. Sample terrain alone cannot
verify survey placement.

The diagram shows the IFC demonstration and revision. The index below lists dependencies
for every task. A label describes readiness once those dependencies are met.

```mermaid
graph LR
  MESH01["MESH-01 Plan"] --> MESH02["MESH-02 Mesh type"]
  MESH02 --> MESH03["MESH-03 Pick"]
  MESH02 --> MESH04["MESH-04 Draw"]
  IFC15["IFC-15 Two storeys"] --> IFC04["IFC-04 Storeys"]
  IFC04 --> IFC06["IFC-06 Build scene"]
  IFC03["IFC-03 Types"] --> IFC06
  IFC05["IFC-05 Properties"] --> IFC06
  MESH02 --> IFC06
  IFC06 --> IFC07["IFC-07 Open"]
  MESH03 --> IFC07
  MESH04 --> IFC07
  PHASE07["PHASE-07 Link rules"] --> PHASE03["PHASE-03 Sequence"]
  PHASE03 --> PHASE04["PHASE-04 Panel"]
  SAVE01["SAVE-01 Format"] --> SAVE02["SAVE-02 Save and load"]
  SAVE02 --> SAVE03["SAVE-03 Round trip"]
  SAVE02 --> SAVE04["SAVE-04 File controls"]
  IFC07 --> PHASE08["PHASE-08 Replay saved IFC"]
  PHASE04 --> PHASE08
  SAVE04 --> PHASE08
  SAVE03 --> PHASE08
  IFC14["IFC-14 Compare IDs"] --> IFC10["IFC-10 Revision report"]
  IFC06 --> IFC10
  IFC10 --> IFC11["IFC-11 Merge plan"]
  SAVE03 --> IFC11
  IFC10 --> IFC12["IFC-12 Preview"]
  IFC07 --> IFC12
  IFC11 --> IFC13["IFC-13 Keep sequence"]
  IFC12 --> IFC13
```

## Waves

These waves cover the IFC path. Independent tasks can start when their own dependencies
are met. A demonstration needs evidence from the whole workflow.

| Goal | Work to prioritize | Evidence |
|---|---|---|
| 1. Open a real building | MESH-01 to MESH-04, IFC-15 and IFC-03 to IFC-07. Start SAVE-01 and PHASE-07 alongside them | Select a known wall, verify its storey, dimensions from bounds and properties, and account for skipped products. A failed open leaves the prior project usable |
| 2. Keep a sequence | SAVE-02 to SAVE-04, PHASE-03, PHASE-04, PHASE-08, USR-04 | Chrome replays the saved sequence. Report unaided completions, time to playback and the first obstacle on real models |
| 3. Survive a revision | Use IFC-14 on the USR-02 pair. Follow with IFC-10 to IFC-13 | Compare two exports, review losses, apply, verify surviving dates and links, then undo |
| 4. Complete the [seven promises](../roadmap.md#what-10-promises) | PHASE-01 and PHASE-02 for alternate groupings, SITE and IFC-08 for placement, AGENT for delegation, SHARE for phone review, USR-03 for the pilot | Show each promise on a real project. Record failures and follow-up tasks |

**Keep the IFC demonstration small.** Use the file picker, imported storeys, existing
timeline and local files. Defer drag-and-drop, autosave, phase palettes and saved views.
IFC-07 reads files in a worker (IFC-09). Keep [MESH-10](mesh.md#mesh-10-hold-30-fps-on-a-20000-element-mesh-model)
as a separate performance check. A small test model cannot establish large-model performance.

## Labels

| Label | Meaning |
|---|---|
| `agent-ready` | Fully specified. Any agent may take it once its dependencies are done |
| `needs-plan` | A plan in `docs/plans/active/` comes first, and a person approves it. Tasks that depend on a plan were shaped ahead of it; the plan confirms or changes them |
| `needs-decision` | A person decides first (a library, a format, a scope cut), usually in an ADR |
| `spec-change` | Adds or changes an invariant, changes fixture expectations, or changes or removes public API. A person approves the pull request |
| `cleanup` | Debt or refactoring with no change in behavior |

Tasks labeled "none (a person's task)" are done by people, not agents.

## Index

Until the move to GitHub issues (FAC-11), status is `Todo`, `Done (#N)` or `Dropped` (with one
line in the task saying why). Work in progress is an open pull request whose title starts with
the task's ID, so check those before you take a task
([how we work](../how-we-work.md#who-is-doing-what)). The pull request that finishes a task
sets it to `Done`.

| ID | Task | Labels | Size | Depends on | Status |
|---|---|---|---|---|---|
| [LAYOUT-01](layout.md#layout-01-build-a-small-café-sample) | Build a small café sample | agent-ready | S | none | Done (#15) |
| [LAYOUT-02](layout.md#layout-02-replay-the-counter-move-through-core-commands) | Replay the counter move through core commands | agent-ready | S | LAYOUT-01 | Done (#15) |
| [LAYOUT-03](layout.md#layout-03-open-the-café-in-the-viewer) | Open the café in the viewer | agent-ready | S | LAYOUT-01 | Done (#16) |
| [LAYOUT-04](layout.md#layout-04-replay-the-café-installation-decision-in-chrome) | Replay the café installation decision in Chrome | agent-ready | S | LAYOUT-02, LAYOUT-03 | Done (#16) |
| [LAYOUT-05](layout.md#layout-05-plan-editable-service-connections) | Plan editable service connections | needs-plan | S | none | Done (#17) |
| [LAYOUT-06](layout.md#layout-06-edit-a-service-path-through-commands) | Edit a service path through commands | agent-ready | M | LAYOUT-05 | Done (#17) |
| [LAYOUT-07](layout.md#layout-07-report-disconnected-endpoints) | Report disconnected endpoints | agent-ready | S | LAYOUT-06, LAYOUT-02 | Done (#17) |
| [LAYOUT-08](layout.md#layout-08-sketch-service-routes-in-the-viewer) | Sketch service routes in the viewer | agent-ready | M | LAYOUT-06, LAYOUT-03 | Done (#18) |
| [LAYOUT-09](layout.md#layout-09-repair-flagged-connections-manually) | Repair flagged connections manually | agent-ready | M | LAYOUT-07, LAYOUT-08 | Done (#18) |
| [LAYOUT-10](layout.md#layout-10-round-trip-the-café-connections) | Round-trip the café connections | agent-ready | S | LAYOUT-07, SAVE-02 | Done (#19) |
| [LAYOUT-11](layout.md#layout-11-plan-the-personal-agent-connection) | Plan the personal agent connection | needs-plan | S | none | Done (#19) |
| [LAYOUT-12](layout.md#layout-12-connect-a-personal-agent-to-the-live-session) | Connect a personal agent to the live session | agent-ready | M | LAYOUT-11, LAYOUT-10 | Done (#19) |
| [LAYOUT-13](layout.md#layout-13-request-a-repair-when-a-connection-breaks) | Request a repair when a connection breaks | agent-ready | M | LAYOUT-12, LAYOUT-07 | Done (#19) |
| [LAYOUT-14](layout.md#layout-14-review-a-proposed-repair-in-the-viewer) | Review a proposed repair in the viewer | agent-ready | M | LAYOUT-09, LAYOUT-13 | Done (#19) |
| [LAYOUT-15](layout.md#layout-15-replay-the-café-with-mixed-editing) | Replay the café with mixed editing | agent-ready | S | LAYOUT-04, LAYOUT-14, LAYOUT-10, SAVE-04 | Done (#22) |
| [LAYOUT-16](layout.md#layout-16-observe-a-café-review-with-trades) | Observe a café review with trades | person | S | LAYOUT-04 | Todo |
| [USR-01](users.md) | Interview five architects about their last project | person | M | none | Todo |
| [USR-02](users.md) | Collect real IFC exports for testing | person | S | none | Todo |
| [USR-03](users.md) | Pilot Basil with three architects for a week | person | M | PHASE-08, SHARE-03, SHARE-09 | Todo |
| [USR-04](users.md#usr-04-observe-first-playback-on-an-architects-own-model) | Observe first playback on an architect's own model | person | M | IFC-07, PHASE-04 | Todo |
| [FAC-01](factory.md) | Create the backlog labels and require CI before merging | person | S | none | Todo |
| [FAC-02](factory.md) | Enforce the crate dependency rules with `cargo xtask check-arch` | agent-ready | S | none | Done (#5) |
| [FAC-03](factory.md) | Check licenses and advisories with cargo-deny | agent-ready | S | none | Done (#5) |
| [FAC-04](factory.md) | Split `basil-session/src/lib.rs` by responsibility | cleanup | M | none | Todo |
| [FAC-05](factory.md) | Fail on new oversized files, with a shrinking allowlist | agent-ready | S | none | Dropped |
| [FAC-06](factory.md) | Add a pull request template | agent-ready | S | none | Done (#3) |
| [FAC-07](factory.md) | Define the scene observation that fixtures compare | needs-decision, spec-change | S | none | Todo |
| [FAC-08](factory.md) | Replay scene fixtures natively | spec-change | S | FAC-07 | Todo |
| [FAC-09](factory.md) | Replay scene fixtures in the browser | agent-ready | S | FAC-08 | Todo |
| [FAC-10](factory.md) | Register the edit property tests as invariants | spec-change | S | none | Todo |
| [FAC-11](factory.md) | Move the backlog to GitHub issues | person | S | FAC-01 | Todo |
| [MESH-01](mesh.md) | Plan mesh geometry | needs-plan, spec-change | S | none | Done (#23) |
| [MESH-02](mesh.md) | Add a mesh geometry type with bounds | spec-change | S | MESH-01 | Done (#23) |
| [MESH-03](mesh.md) | Pick meshes by their triangles | spec-change | S | MESH-02 | Done (#23) |
| [MESH-04](mesh.md) | Render meshes in every view mode | spec-change | M | MESH-02 | Done (#26) |
| [MESH-05](mesh.md) | Draw mesh outlines in the paper style | agent-ready | M | MESH-04 | Done (#26) |
| [MESH-06](mesh.md) | Show mesh dimensions with Alt | agent-ready | S | MESH-02 | Done (#23) |
| [MESH-07](mesh.md) | Snap to mesh bounds while moving | agent-ready | S | MESH-02 | Done (#23) |
| [MESH-08](mesh.md) | Keep one-face scaling to boxes | agent-ready | S | MESH-02 | Done (#23) |
| [MESH-09](mesh.md) | Draw meshes on blackprints | agent-ready | M | MESH-05 | Todo |
| [MESH-10](mesh.md) | Hold 30 fps on a 20,000-element mesh model | agent-ready | M | MESH-05 | Done (#26) |
| [SAVE-01](save.md) | Decide the project file format | needs-decision | S | none | Done (#19) |
| [SAVE-02](save.md) | Save and load projects with a version | agent-ready | S | SAVE-01 | Done (#19) |
| [SAVE-03](save.md) | Pin save and load with a round-trip invariant | spec-change | S | SAVE-02 | Done (#26) |
| [SAVE-04](save.md) | Open and save project files in the viewer | agent-ready | M | SAVE-02 | Done (#21) |
| [SAVE-05](save.md) | Autosave to browser storage | agent-ready | S | SAVE-04 | Todo |
| [SAVE-06](save.md) | Open a file by dropping it on the viewport | agent-ready | S | SAVE-04 | Todo |
| [SAVE-07](save.md) | Expose save and load in the JavaScript API | agent-ready | S | SAVE-02 | Todo |
| [IFC-01](ifc.md) | Choose the IFC library | needs-decision | M | FAC-03 | Done (#6) |
| [IFC-02](ifc.md) | List the products in an IFC file | agent-ready | S | IFC-01, FAC-02 | Done (#7) |
| [IFC-03](ifc.md) | Map IFC classes to element types | agent-ready | S | IFC-02 | Done (#24) |
| [IFC-04](ifc.md) | Build groups from the spatial structure | agent-ready | S | IFC-15 | Done (#10) |
| [IFC-05](ifc.md) | Carry property sets and materials across | agent-ready | S | IFC-02 | Done (#24) |
| [IFC-06](ifc.md) | Turn IFC products into mesh entities | agent-ready | M | IFC-03, IFC-04, IFC-05, MESH-02 | Done (#26) |
| [IFC-07](ifc.md) | Open an IFC file in the viewer | agent-ready | M | IFC-06, MESH-03, MESH-04 | Done (#26) |
| [IFC-08](ifc.md) | Place the model at its georeferenced coordinates | agent-ready | S | IFC-06, SITE-02 | Todo |
| [IFC-09](ifc.md) | Parse IFC off the main thread | agent-ready | M | IFC-07 | Done (#26) |
| [IFC-10](ifc.md) | Report what changed between two IFC exports | agent-ready | S | IFC-06, IFC-14 | Todo |
| [IFC-11](ifc.md) | Plan merging a revised IFC into a project | needs-plan | S | IFC-10, SAVE-03 | Todo |
| [IFC-12](ifc.md) | Show the revision report in the viewer | agent-ready | S | IFC-10, IFC-07 | Todo |
| [IFC-13](ifc.md) | Re-import a revised IFC, keeping the sequence | spec-change | M | IFC-11, IFC-12 | Todo |
| [IFC-14](ifc.md#ifc-14-measure-globalid-overlap-between-exports) | Measure GlobalId overlap between exports | agent-ready | S | IFC-02 | Done (#9) |
| [IFC-15](ifc.md#ifc-15-add-a-two-storey-ifc4-test-model) | Add a two-storey IFC4 test model | agent-ready | S | IFC-02 | Done (#10) |
| [SITE-01](site.md) | Choose the first terrain input | needs-decision | S | none | Todo |
| [SITE-02](site.md) | Store the project's location | agent-ready | S | SAVE-02 | Todo |
| [SITE-03](site.md) | Show survey coordinates on hover | agent-ready | S | SITE-02 | Todo |
| [SITE-04](site.md) | Light the scene with the real sun | agent-ready | M | SITE-02 | Todo |
| [SITE-05](site.md) | Set the time of day for shadow studies | agent-ready | S | SITE-04 | Todo |
| [SITE-06](site.md) | Plan the terrain import | needs-plan | S | SITE-01, MESH-02 | Todo |
| [SITE-07](site.md) | Decide how terrain changes over time | needs-decision | S | SITE-06 | Todo |
| [PHASE-01](phase.md) | Group the model by a property in one undoable step | agent-ready | S | none | Done |
| [PHASE-02](phase.md) | Offer Group by in the entity panel | agent-ready | S | PHASE-01 | Done |
| [PHASE-03](phase.md) | Sequence a group's children by elevation | agent-ready | S | PHASE-07 | Done |
| [PHASE-04](phase.md) | Offer Sequence in the panel | agent-ready | S | PHASE-03 | Done |
| [PHASE-05](phase.md) | Color the model by phase | agent-ready | S | none | Done |
| [PHASE-06](phase.md) | Decide whether 1.0 needs durations and start-to-start links | needs-decision | S | USR-01 | Todo |
| [PHASE-07](phase.md#phase-07-decide-how-to-link-storeys-at-building-scale) | Decide how to link storeys at building scale | needs-decision | S | none | Done |
| [PHASE-08](phase.md#phase-08-replay-a-saved-ifc-sequence-in-chrome) | Replay a saved IFC sequence in Chrome | agent-ready | S | IFC-07, PHASE-04, SAVE-03, SAVE-04 | Done |
| [PHASE-09](phase.md#phase-09-make-phase-drawings-from-the-model) | Make phase drawings from the model | agent-ready | L | PHASE-05 | Done |
| [PHASE-10](phase.md#phase-10-review-and-download-the-drawings-in-the-viewer) | Review and download the drawings in the viewer | agent-ready | M | PHASE-09 | Done |
| [PHASE-11](phase.md#phase-11-let-an-agent-make-the-drawings) | Let an agent make the drawings | agent-ready | S | PHASE-09 | Done |
| [PHASE-12](phase.md#phase-12-open-the-files-in-the-programs-architects-use) | Open the files in the programs architects use | person | S | PHASE-10 | Todo |
| [PHASE-13](phase.md#phase-13-show-the-drawings-to-architects) | Show the drawings to architects | person | S | PHASE-10 | Todo |
| [PHASE-14](phase.md#phase-14-draw-escape-routes-and-access-on-the-sheets) | Draw escape routes and access on the sheets | needs-plan | M | PHASE-13 | Todo |
| [AGENT-01](agent.md) | Approve the agent command surface plan | needs-decision | S | none | Done (#31) |
| [AGENT-02](agent.md) | Generate JSON Schemas for commands and actions | agent-ready | M | AGENT-01 | Dropped |
| [AGENT-03](agent.md) | Add a headless command-line host that replays fixtures | agent-ready | S | AGENT-01 | Dropped |
| [AGENT-04](agent.md) | Print a project's outline from the command line | agent-ready | S | AGENT-03, SAVE-02 | Dropped |
| [AGENT-05](agent.md) | Let an agent look at the open project | agent-ready | M | AGENT-01 | Todo |
| [AGENT-06](agent.md) | Let an agent propose changes to the open project | agent-ready | M | AGENT-05, PHASE-03 | Todo |
| [AGENT-07](agent.md) | Decide how a change records that a model made it | needs-decision | S | AGENT-01 | Todo |
| [AGENT-08](agent.md) | Measure whether a model can phase a real building | needs-plan | S | AGENT-06, IFC-06 | Todo |
| [SHARE-01](share.md) | Refuse edits in a read-only session | agent-ready | S | none | Todo |
| [SHARE-02](share.md) | Hide editing controls in read-only mode | agent-ready | S | SHARE-01 | Todo |
| [SHARE-03](share.md) | Open a project from a link | agent-ready | S | SAVE-02, SHARE-02 | Todo |
| [SHARE-04](share.md) | Save named views in the project | agent-ready | S | SAVE-02 | Todo |
| [SHARE-05](share.md) | Link to a saved view | agent-ready | S | SHARE-03, SHARE-04 | Todo |
| [SHARE-06](share.md) | Map touch gestures to the camera | agent-ready | S | none | Todo |
| [SHARE-07](share.md) | Track several pointers on the canvas | agent-ready | S | SHARE-06 | Todo |
| [SHARE-08](share.md) | Fit the viewer on a phone screen | agent-ready | M | none | Todo |
| [SHARE-09](share.md) | Decide where shared projects and the viewer are hosted | needs-decision | S | none | Todo |

## Moving to GitHub issues

Tasks belong in GitHub Issues, where agents and people claim them and merging closes them
([ADR 0008](../decisions/0008-goal-in-the-repo-tasks-in-issues.md)). FAC-11 moves them: each
epic becomes a parent issue, each task a sub-issue with the same title, labels and body, and
each "Depends on" a blocked-by dependency (`gh issue create`, `--blocked-by`). From then on the
issue is the source of truth, and this index links to it.
