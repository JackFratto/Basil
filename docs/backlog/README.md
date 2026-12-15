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

Thick arrows mark the longest chain. Yellow nodes are a person's decision or approval. Every
other node is work an agent can do once the nodes before it are done.

```mermaid
graph LR
  subgraph Decide["Decide (people)"]
    SAVE01["SAVE-01 File format"]:::person
    MESH01["MESH-01 Mesh plan"]:::person
    IFC01["IFC-01 IFC library"]:::person
    AGENT01["AGENT-01 Agent plan"]:::person
    SITE01["SITE-01 Terrain input"]:::person
    USR01["USR-01 Interviews"]:::person
  end
  FAC03["FAC-03 cargo-deny"] ==> IFC01
  IFC01 ==> IFC02["IFC-02 List products"]
  MESH01 ==> MESH02["MESH-02 Mesh type"]
  MESH02 ==> IFC06["IFC-06 IFC to meshes"]
  IFC02 ==> IFC06
  MESH02 --> MESH04["MESH-04 Render meshes"]
  IFC06 --> IFC07["IFC-07 Open IFC in viewer"]
  MESH04 --> IFC07
  IFC06 ==> IFC10["IFC-10 Revision report"]
  IFC10 ==> IFC11["IFC-11 Re-import plan"]:::person
  IFC11 ==> IFC13["IFC-13 Re-import keeps sequence"]
  SAVE01 --> SAVE02["SAVE-02 Save and load"]
  SAVE02 --> SAVE04["SAVE-04 Open and save in viewer"]
  SAVE02 --> SITE02["SITE-02 Project location"]
  SITE02 --> SITE04["SITE-04 Real sun"]
  SITE01 --> SITE06["SITE-06 Terrain plan"]
  MESH02 --> SITE06
  PHASE03["PHASE-03 Sequence action"] --> PHASE04["PHASE-04 Sequence in panel"]
  AGENT01 --> AGENT03["AGENT-03 CLI"]
  SAVE02 --> AGENT04["AGENT-04 CLI outline"]
  AGENT03 --> AGENT04
  AGENT04 --> AGENT06["AGENT-05, 06 MCP"]
  SHARE01["SHARE-01 Read-only"] --> SHARE03["SHARE-03 Open from a link"]
  SAVE02 --> SHARE03
  USR01 -.-> SITE01
  IFC07 --> PILOT["USR-03 Pilot, then 1.0"]:::person
  SAVE04 --> PILOT
  PHASE04 --> PILOT
  SHARE03 --> PILOT
  IFC13 ==> PILOT
  classDef person fill:#fff3c4,stroke:#b58900
```

Mesh geometry (MESH) is the long pole: IFC geometry, terrain and the pilot all wait on it, so
its plan comes first. Reading IFC without geometry (IFC-02 to IFC-05) can proceed in parallel.

## Waves

| Wave | Starts when | Tasks |
|---|---|---|
| 1 | Now | Agents: FAC-02 to FAC-06, FAC-10, PHASE-01, PHASE-03, PHASE-05, SHARE-01, SHARE-06, SHARE-08, and drafts of MESH-01 and FAC-07. People: USR-01, USR-02, FAC-01, SAVE-01, AGENT-01, SITE-01, SHARE-09 |
| 2 | SAVE-01, MESH-01, IFC-01 and AGENT-01 are decided | SAVE-02 to SAVE-07, MESH-02, MESH-03, MESH-06 to MESH-09, IFC-02 to IFC-05, AGENT-02, AGENT-03, PHASE-02, PHASE-04, SHARE-02, SHARE-07, FAC-08, FAC-09 |
| 3 | MESH-02 and SAVE-02 are done | MESH-04, MESH-05, IFC-06 to IFC-08, SITE-02 to SITE-05, SHARE-03 to SHARE-05, AGENT-04 to AGENT-06 |
| 4 | IFC-06 and IFC-07 are done | IFC-09 to IFC-13, MESH-10, SITE-06, AGENT-08, then the USR-03 pilot |

PHASE-06, AGENT-07 and SITE-07 are decisions taken when their inputs arrive.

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
| [USR-01](users.md) | Interview five architects about their last project | person | M | none | Todo |
| [USR-02](users.md) | Collect real IFC exports for testing | person | S | none | Todo |
| [USR-03](users.md) | Pilot Basil with three architects for a week | person | M | IFC-07, SAVE-04, PHASE-04, SHARE-03 | Todo |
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
| [MESH-01](mesh.md) | Plan mesh geometry | needs-plan, spec-change | S | none | Todo |
| [MESH-02](mesh.md) | Add a mesh geometry type with bounds | spec-change | S | MESH-01 | Todo |
| [MESH-03](mesh.md) | Pick meshes by their triangles | spec-change | S | MESH-02 | Todo |
| [MESH-04](mesh.md) | Render meshes in every view mode | spec-change | M | MESH-02 | Todo |
| [MESH-05](mesh.md) | Draw mesh outlines in the paper style | agent-ready | M | MESH-04 | Todo |
| [MESH-06](mesh.md) | Show dimensions for meshes on hover | agent-ready | S | MESH-02 | Todo |
| [MESH-07](mesh.md) | Snap to mesh bounds while moving | agent-ready | S | MESH-02 | Todo |
| [MESH-08](mesh.md) | Keep one-face scaling to boxes | agent-ready | S | MESH-02 | Todo |
| [MESH-09](mesh.md) | Draw meshes on blackprints | agent-ready | M | MESH-02 | Todo |
| [MESH-10](mesh.md) | Hold 30 fps on a 20,000-element mesh model | agent-ready | M | MESH-05 | Todo |
| [SAVE-01](save.md) | Decide the project file format | needs-decision | S | none | Todo |
| [SAVE-02](save.md) | Save and load projects with a version | agent-ready | S | SAVE-01 | Todo |
| [SAVE-03](save.md) | Pin save and load with a round-trip invariant | spec-change | S | SAVE-02 | Todo |
| [SAVE-04](save.md) | Open and save project files in the viewer | agent-ready | S | SAVE-02 | Todo |
| [SAVE-05](save.md) | Autosave to browser storage | agent-ready | S | SAVE-04 | Todo |
| [SAVE-06](save.md) | Open a file by dropping it on the viewport | agent-ready | S | SAVE-04 | Todo |
| [SAVE-07](save.md) | Expose save and load in the JavaScript API | agent-ready | S | SAVE-02 | Todo |
| [IFC-01](ifc.md) | Choose the IFC library | needs-decision | M | FAC-03 | Done (#6) |
| [IFC-02](ifc.md) | List the products in an IFC file | agent-ready | S | IFC-01, FAC-02 | Done (#7) |
| [IFC-03](ifc.md) | Map IFC classes to element types | agent-ready | S | IFC-02 | Todo |
| [IFC-04](ifc.md) | Build groups from the spatial structure | agent-ready | S | IFC-02 | Todo |
| [IFC-05](ifc.md) | Carry property sets and materials across | agent-ready | S | IFC-02 | Todo |
| [IFC-06](ifc.md) | Turn IFC products into mesh entities | agent-ready | M | IFC-02, MESH-02 | Todo |
| [IFC-07](ifc.md) | Open an IFC file in the viewer | agent-ready | M | IFC-06, MESH-04 | Todo |
| [IFC-08](ifc.md) | Place the model at its georeferenced coordinates | agent-ready | S | IFC-06, SITE-02 | Todo |
| [IFC-09](ifc.md) | Parse IFC off the main thread | agent-ready | M | IFC-07 | Todo |
| [IFC-10](ifc.md) | Report what changed between two IFC exports | agent-ready | S | IFC-05, IFC-06 | Todo |
| [IFC-11](ifc.md) | Plan merging a revised IFC into a project | needs-plan | S | IFC-10, SAVE-03 | Todo |
| [IFC-12](ifc.md) | Show the revision report in the viewer | agent-ready | S | IFC-10, IFC-07 | Todo |
| [IFC-13](ifc.md) | Re-import a revised IFC, keeping the sequence | spec-change | M | IFC-11 | Todo |
| [SITE-01](site.md) | Choose the first terrain input | needs-decision | S | none | Todo |
| [SITE-02](site.md) | Store the project's location | agent-ready | S | SAVE-02 | Todo |
| [SITE-03](site.md) | Show survey coordinates on hover | agent-ready | S | SITE-02 | Todo |
| [SITE-04](site.md) | Light the scene with the real sun | agent-ready | M | SITE-02 | Todo |
| [SITE-05](site.md) | Set the time of day for shadow studies | agent-ready | S | SITE-04 | Todo |
| [SITE-06](site.md) | Plan the terrain import | needs-plan | S | SITE-01, MESH-02 | Todo |
| [SITE-07](site.md) | Decide how terrain changes over time | needs-decision | S | SITE-06 | Todo |
| [PHASE-01](phase.md) | Group the model by a property in one undoable step | agent-ready | S | none | Todo |
| [PHASE-02](phase.md) | Offer Group by in the entity panel | agent-ready | S | PHASE-01 | Todo |
| [PHASE-03](phase.md) | Sequence a group's children by elevation | agent-ready | S | none | Todo |
| [PHASE-04](phase.md) | Offer Sequence in the panel | agent-ready | S | PHASE-03 | Todo |
| [PHASE-05](phase.md) | Color the model by phase | agent-ready | S | none | Todo |
| [PHASE-06](phase.md) | Decide whether 1.0 needs durations and start-to-start links | needs-decision | S | USR-01 | Todo |
| [AGENT-01](agent.md) | Approve the agent command surface plan | needs-decision | S | none | Todo |
| [AGENT-02](agent.md) | Generate JSON Schemas for commands and actions | agent-ready | M | AGENT-01 | Todo |
| [AGENT-03](agent.md) | Add a headless command-line host that replays fixtures | agent-ready | S | AGENT-01 | Todo |
| [AGENT-04](agent.md) | Print a project's outline from the command line | agent-ready | S | AGENT-03, SAVE-02 | Todo |
| [AGENT-05](agent.md) | Serve read-only MCP tools | agent-ready | M | AGENT-02, AGENT-04 | Todo |
| [AGENT-06](agent.md) | Let MCP clients edit with undo | agent-ready | M | AGENT-05 | Todo |
| [AGENT-07](agent.md) | Decide how a change records that a model made it | needs-decision | S | AGENT-01 | Todo |
| [AGENT-08](agent.md) | Measure whether a model can phase a real building | needs-plan | S | AGENT-06, PHASE-03, IFC-06 | Todo |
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
