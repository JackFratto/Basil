# FAC: Factory groundwork

Checks that make agent work cheaper and safer, ahead of what 1.0 brings in: new dependencies
(an IFC library, an MCP library) and new scene behavior (meshes, saving, re-import). Most rows
come from [tech-debt.md](../tech-debt.md). None of this is visible to architects. It is here
because every later epic runs faster on top of it.

```mermaid
graph LR
  FAC01["FAC-01 Labels and required CI (person)"]
  FAC02["FAC-02 check-arch"] -.-> IFC02["IFC-02 basil-ifc crate"]:::ext
  FAC03["FAC-03 cargo-deny"] --> IFC01["IFC-01 Choose IFC library"]:::ext
  FAC04["FAC-04 Split session lib.rs"]
  FAC05["FAC-05 File-size ratchet"]
  FAC06["FAC-06 PR template"]
  FAC07["FAC-07 Scene observation"] --> FAC08["FAC-08 Native scene fixtures"] --> FAC09["FAC-09 Browser scene fixtures"]
  FAC10["FAC-10 Register edit invariants"] -.-> MESH08["MESH-08 Box-only scaling"]:::ext
  FAC01 --> FAC11["FAC-11 Backlog to issues (person)"]
  classDef ext stroke-dasharray: 5 5
```

### FAC-01: Create the backlog labels and require CI before merging

- Labels: none (a person's task: repository settings)
- Size: S
- Depends on: none
- Why: the labels gate who may take a task, and "A red change can still merge"
  ([tech-debt.md](../tech-debt.md)).

**Outcome.** The five backlog labels exist on GitHub, and `main` requires green CI.

**Acceptance criteria**
- [ ] Labels `agent-ready`, `needs-plan`, `needs-decision`, `spec-change` and `cleanup` exist,
      with the descriptions from the [backlog README](README.md#labels)
- [ ] Branch protection on `main` requires the Native and Browser CI jobs, and blocks direct
      pushes
- [ ] The branch-protection row is deleted from `docs/tech-debt.md`
- [ ] Must not: delete GitHub's default labels that existing issues use

**Out of scope.** CODEOWNERS and automated review.

**Pointers.** `.github/workflows/ci.yml` (job names); `gh label create`.

**Done when.** `gh label list` shows the five labels, and a test pull request with a failing
check can't merge.

### FAC-02: Enforce the crate dependency rules with `cargo xtask check-arch`

- Labels: agent-ready
- Size: S
- Depends on: none
- Why: "Nothing stops a GPU, web or I/O dependency from entering `basil-core`"
  ([tech-debt.md](../tech-debt.md)). The IFC and terrain crates will bring I/O.

**Outcome.** `cargo xtask lint` fails when a crate breaks the dependency rules in AGENTS.md.

**Acceptance criteria**
- [ ] `cargo xtask check-arch` reads `cargo metadata --format-version 1` and passes on `main`
- [ ] It fails if `basil-core` depends on anything outside glam, serde, thiserror and ts-rs,
      or if a crate depends on one of our crates that its row in the AGENTS.md map doesn't
      list (dev-dependencies are exempt)
- [ ] Each failure names the rule, why it exists (with a link to AGENTS.md), and how to fix it
- [ ] `cargo xtask lint` runs it, and unit tests cover a passing and a failing metadata sample
- [ ] Must not: add a dependency to xtask (`serde_json` is already there)

**Out of scope.** Licenses and advisories (FAC-03); rules inside a crate.

**Pointers.** `xtask/src/main.rs` (`lint`, `Gate`); the map in `AGENTS.md`.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass, and the pull request
shows the failure message from a deliberately broken dependency.

### FAC-03: Check licenses and advisories with cargo-deny

- Labels: agent-ready
- Size: S
- Depends on: none
- Why: "No supply-chain checks" ([tech-debt.md](../tech-debt.md)). The IFC library decision
  (IFC-01) needs a license policy to be checked against.

**Outcome.** CI fails on a security advisory, or on a dependency license not on the allowlist.

**Acceptance criteria**
- [ ] A `deny.toml` whose license allowlist is exactly what the current tree uses, with the
      unusual entries explained in a comment
- [ ] The CI native job runs `cargo deny check advisories licenses` with a pinned cargo-deny;
      `lint` does not (it fetches the advisory database, and the pre-commit hook must stay
      fast and offline)
- [ ] `cargo deny check` passes on `main`, and the supply-chain row is deleted from
      `docs/tech-debt.md`
- [ ] Must not: allow MPL-2.0 beyond the crates that already use it, or any license the tree
      doesn't use yet. Allowing more is IFC-01's decision

**Out of scope.** Banning duplicate versions, and an xtask command for it.

**Pointers.** `.github/workflows/ci.yml`; `Cargo.lock`.

**Done when.** `cargo xtask lint` passes, and the pull request shows `cargo deny check` output.

### FAC-04: Split `basil-session/src/lib.rs` by responsibility

- Labels: cleanup
- Size: M
- Depends on: none
- Why: at 2,156 lines it is the largest source file, and every PHASE, SHARE and AGENT task
  edits it. "Big files cost agents context and attract more code"
  ([tech-debt.md](../tech-debt.md)).

**Outcome.** `crates/basil-session/src/lib.rs` is under 600 lines, and behavior is unchanged.

**Acceptance criteria**
- [ ] Code moves into modules named for what they do (for example selection, editing and
      history, hover, playback)
- [ ] The public API is unchanged: `cargo xtask bless` leaves `types.d.ts` and every fixture
      as they are
- [ ] Every test passes unchanged
- [ ] Must not: change behavior, rename public items, or edit test expectations

**Out of scope.** Splitting `tests.rs`, and the browser test file.

**Pointers.** `crates/basil-session/src/lib.rs`; the modules beside it (`action.rs`,
`describe.rs`, `sequence.rs`).

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass, and the pull request
lists the new modules with line counts. Best merged before the PHASE and SHARE session tasks
start, to avoid conflicts.

### FAC-05: Fail on new oversized files, with a shrinking allowlist

**Dropped** (2026-12-15): file length is a smell, not a gate. If big files become a problem, an
agent reviews them and files cleanup tasks, rather than a check capping them.

- Labels: agent-ready
- Size: S
- Depends on: none
- Why: 13 Rust files are over 800 lines ([tech-debt.md](../tech-debt.md)), and without a
  check the number grows.

**Outcome.** `cargo xtask lint` fails when a Rust file passes 1,200 lines, unless an
allowlisted file stays at or below its recorded size.

**Acceptance criteria**
- [ ] An allowlist records each current file over 1,200 lines and its line count
- [ ] A file not on the list fails at 1,201 lines; a listed file fails if it grows past its
      recorded count
- [ ] Files between 800 and 1,200 lines print a warning that doesn't fail
- [ ] The failure message says how to split the file, and points to this rule
- [ ] Must not: count generated files

**Out of scope.** Splitting the files themselves.

**Pointers.** `xtask/src/main.rs` (`lint`).

**Done when.** `cargo xtask lint` passes, and unit tests cover the three cases.

### FAC-06: Add a pull request template

- Labels: agent-ready
- Size: S
- Depends on: none
- Why: AGENTS.md asks every pull request to list the invariants it touches and show evidence,
  but nothing prompts for them.

**Outcome.** New pull requests open with sections for the task, invariants and evidence.

**Acceptance criteria**
- [ ] `.github/pull_request_template.md` has sections for the backlog task or issue, the plan
      if any, the invariants touched, evidence (test output, screenshots for viewer changes),
      and whether it is a spec change
- [ ] It is under 30 lines and links to AGENTS.md rather than repeating it
- [ ] Must not: add checkboxes nobody can verify

**Out of scope.** CODEOWNERS.

**Pointers.** "How work flows", step 4, in `AGENTS.md`.

**Done when.** `cargo xtask docs-check` passes.

### FAC-07: Define the scene observation that fixtures compare

- Labels: needs-decision, spec-change
- Size: S
- Depends on: none
- Why: all 15 fixtures replay camera commands and compare `CameraObservation` only. Saving,
  IFC import, re-import and the MCP host all change the scene, and fixtures are how one
  behavior is held across native code, the browser and future hosts
  ([agent plan](../plans/active/agent-command-surface.md)).

**Outcome.** A person-approved definition of what a scene fixture records and compares.

**Acceptance criteria**
- [ ] A short design (in the pull request, or an ADR if it sets a convention) lists the fields:
      entity ids, lifespans, links, groups and installation order, and what is left out
      (poses within a tolerance, or exactly)
- [ ] It shows one example fixture in the proposed format
- [ ] It says how camera-only fixtures stay valid unchanged
- [ ] Must not: change any existing fixture's expected values

**Out of scope.** Session-level fixtures (selection, undo).

**Pointers.** `crates/basil-conformance/src/fixtures.rs` (`Fixture`, `compare`);
`conformance/fixtures/frame-bounds.json`.

**Done when.** `cargo xtask docs-check` passes, and a person has approved the design.

### FAC-08: Replay scene fixtures natively

- Labels: spec-change
- Size: S
- Depends on: FAC-07
- Why: scene behavior (SCH invariants) is checked by property tests today, but not by
  language-neutral fixtures that other hosts can replay.

**Outcome.** Fixtures with scene commands replay natively and compare the scene observation.

**Acceptance criteria**
- [ ] The fixture format accepts the scene observation from FAC-07, and camera-only fixtures
      parse and pass unchanged
- [ ] Three new fixtures pin SCH-001, SCH-002 and SCH-005
- [ ] `cargo xtask bless` records scene expectations the same way it records camera ones
- [ ] Must not: change any existing fixture's expected values

**Out of scope.** The browser (FAC-09).

**Pointers.** `crates/basil-conformance/src/fixtures.rs`; `crates/basil-conformance/tests/fixtures.rs`;
`xtask/src/main.rs` (`bless`).

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass, and a person approves
the format change.

### FAC-09: Replay scene fixtures in the browser

- Labels: agent-ready
- Size: S
- Depends on: FAC-08
- Why: the JavaScript bindings must be held to the same scene behavior as native code, as they
  already are for the camera.

**Outcome.** The scene fixtures replay through the WASM API in headless Chrome.

**Acceptance criteria**
- [ ] Every scene fixture replays in `crates/basil-wasm/tests/web.rs` and matches its
      expectations
- [ ] A deliberately wrong expectation makes the browser test fail (shown in the pull request)
- [ ] Must not: change native fixture behavior

**Out of scope.** New fixtures.

**Pointers.** `crates/basil-wasm/tests/web.rs`; `crates/basil-conformance/src/fixtures.rs`
(`embedded`).

**Done when.** `cargo xtask lint`, `cargo xtask test --native` and `cargo xtask test --browser`
pass.

### FAC-10: Register the edit property tests as invariants

- Labels: spec-change
- Size: S
- Depends on: none
- Why: six property tests (`ent_001_move_is_exact` to `ent_006`) run in `engine_conformance!`,
  and the README calls them "the ENT invariants", but they are missing from the registry and
  from `docs/invariants.md`. Mesh editing (MESH-08) needs them in the spec. Found in the code,
  graded Observed.

**Outcome.** `docs/invariants.md` lists the six edit invariants, generated from the registry.

**Acceptance criteria**
- [ ] Each test gets a registry entry with a statement, a rationale and its test name, and
      `cargo xtask bless` regenerates `docs/invariants.md`
- [ ] Each statement says exactly what its test checks, no more (read the test before writing
      it)
- [ ] The README's "ENT invariants" mention links to the generated list
- [ ] Must not: change any test's behavior or expectations

**Out of scope.** New edit tests.

**Pointers.** `crates/basil-conformance/src/engine.rs` (`ent_001` to `ent_006`);
`crates/basil-conformance/src/registry.rs`; `crates/basil-conformance/src/lib.rs`
(`engine_conformance!`).

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass, and a person approves
the new entries.

### FAC-11: Move the backlog to GitHub issues

- Labels: none (a person's task: a person says when, then an agent can run the commands)
- Size: S
- Depends on: FAC-01
- Why: in late 2026, teams running agents in parallel run the queue in an issue tracker, where
  an assignee claims a task and merging closes it
  ([research](../research/2026-12-tracking-parallel-work.md), graded Reported;
  [ADR 0008](../decisions/0008-goal-in-the-repo-tasks-in-issues.md)).

**Outcome.** Every open task in `docs/backlog/` is a GitHub issue, under a parent issue for its
epic, with its dependencies set.

**Acceptance criteria**
- [ ] Each epic is a parent issue, and each open task is its sub-issue, with the task's title
      (ID first), labels and body
- [ ] Each "Depends on" is a blocked-by dependency, so `is:blocked` lists exactly the tasks
      still waiting
- [ ] The index in `docs/backlog/README.md` links each task to its issue, and the task files
      say the issue is now the source of truth
- [ ] Must not: file tasks marked `Done` or `Dropped`

**Out of scope.** A GitHub Project board, and automations.

**Pointers.** `docs/backlog/README.md` ("Moving to GitHub issues"); `gh issue create`, its
`--parent` and `--blocked-by` flags (gh 2.94 or later); `.github/ISSUE_TEMPLATE/task.yml`.

**Done when.** `gh issue list --label agent-ready` lists the agent-ready tasks, and
`cargo xtask docs-check` passes.
