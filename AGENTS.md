# AGENTS.md

Basil is a 4D (3D + time) construction engine in Rust: a deterministic core, a WebAssembly
viewer for the browser and a native desktop spike. Building teams use it to lay out a building,
coordinate systems and plan installation, directly or through AI agents. Detailed
component modeling is outside the
[vision](docs/vision.md). This file is the map for coding agents and people alike.
Details live in the docs it links to.

## Before you finish

A change is done when these pass:

| Check | Command | When |
|---|---|---|
| Lint | `cargo xtask lint` | Always. fmt, clippy on native and wasm32 with every warning denied, `docs-check` and `check-arch` |
| Tests | `cargo xtask test --native` | Always. Core, conformance suite, fixtures, render invariants, generated-file drift |
| Browser | `cargo xtask test --browser` | When you touch `basil-ifc`, `basil-web`, `basil-wasm` or `apps/viewer` (needs Chrome) |

`cargo xtask ci` runs all three. The git pre-commit hook runs `lint`. If a fixture changes on
purpose, re-record it with `cargo xtask bless` and say why in the PR.

## Map

| Path | What it is | Depends on |
|---|---|---|
| `crates/basil-core` | Pure Rust: camera, input, 4D scene, schedule, the engine reducer | glam, serde, thiserror, ts-rs only |
| `crates/basil-ifc` | Reads IFC files: an architect's model as elements and groups, from bytes so it runs in the browser ([ADR 0009](docs/decisions/0009-read-ifc-with-ifc-lite.md)) | core |
| `crates/basil-render` | `FrameData` (f64 to camera-relative f32), the `Renderer` trait, wgpu | core |
| `crates/basil-session` | Everything a person does with a model: selection, gizmos, undo, playback, `Action`s, UI text | core, render |
| `crates/basil-web` | `WebViewer`: a session on a canvas with DOM input | session, render, core |
| `crates/basil-wasm` | JavaScript bindings and the generated `types.d.ts` | web, session, render, core |
| `crates/basil-conformance` | The spec: invariant registry, property suites, fixture replay | core |
| `crates/basil-sample` | The demo project | core |
| `apps/viewer` | Browser demo (Trunk), its worker that reads IFC files ([ADR 0014](docs/decisions/0014-read-files-in-a-worker.md)) and its WebDriver tests | web, ifc, sample, core |
| `apps/cli` | `basil mcp`: functions coding agents call on model files and the open project, over MCP | session, ifc, core |
| `apps/desktop` | Native demo (gpui, macOS only) | session, render, sample, core |
| `xtask` | All automation (`cargo xtask help`) | |

A crate depends only on the crates its row lists, and nothing depends on an app;
`cargo xtask check-arch` (part of `lint`) checks this. Dev-dependencies are exempt.

## Rules

1. **Commands in, observations out.** Every state change is a serializable `Command` (engine)
   or `Action` (session). Tests and bindings check observations, never internals
   ([ADR 0002](docs/decisions/0002-commands-in-observations-out.md)).
2. **Pure core, thin hosts.** No GPU, web or I/O code in `basil-core`. Behavior lives in
   `basil-session`; apps translate platform input and draw session state.
3. **f64 in the core, camera-relative f32 on the GPU**
   ([ADR 0003](docs/decisions/0003-f64-core-camera-relative-f32.md)). The world is
   right-handed, Z-up, in meters; time is UTC seconds
   ([ADR 0004](docs/decisions/0004-z-up-meters-utc-seconds.md)).
4. **Everything is Rust.** No hand-written JavaScript and no Node
   ([ADR 0005](docs/decisions/0005-everything-in-rust.md)).
5. **The invariants are the spec.** [docs/invariants.md](docs/invariants.md) is generated from
   `crates/basil-conformance/src/registry.rs`. Adding tests is free. Changing an invariant, or
   a fixture's expected values, is a spec change: say so in the PR, and a person approves it.
6. **The lints are the style guide** ([ADR 0006](docs/decisions/0006-one-lint-gate.md)). No
   `unwrap` or `panic!` outside tests: use `?`, or `expect("why this can't fail")`. To silence
   a lint, put `#[expect(lint, reason = "...")]` on the smallest item. Never loosen
   `[workspace.lints]` to get a change through.
7. **Generated files are not edited by hand:** `docs/invariants.md`,
   `crates/basil-wasm/src/types.d.ts` and `conformance/fixtures/*.json`.

## How work flows

All work moves toward the [roadmap](docs/roadmap.md). It is a task (take one labeled
`agent-ready` from the [backlog](docs/backlog/README.md), or its GitHub issue) or a plan, and
it names the epic it serves. Claim a task before you start: assign it to yourself and open a
draft PR titled with its ID. [How we work](docs/how-we-work.md) has the rules. The
`user-research` and `shape-tasks` skills in `.claude/skills/` find and write new work.

1. **Research:** read the code and docs the change touches.
2. **Plan** anything bigger than a small fix in `docs/plans/active/`, from the
   [template](docs/plans/TEMPLATE.md): the goal as checks you can observe, then steps, each with
   its test. A person approves the plan before the code.
3. **Implement** in small commits that each pass `cargo xtask lint`.
4. **Verify** with the checks above. In the PR, list the invariants touched and show the
   evidence: test output, and screenshots for viewer changes.
5. **Record** a decision that outlives the change as an ADR
   ([how](docs/decisions/README.md)), close the task (`Closes #N`, or `Done` in the backlog
   index before the move to issues), and move a finished plan to `docs/plans/done/`.

## Docs

- [docs/vision.md](docs/vision.md): who Basil is for and where it is going
- [docs/how-we-work.md](docs/how-we-work.md): how the goal, the work and who is doing it are
  tracked, so ideas can run in parallel
- [docs/roadmap.md](docs/roadmap.md): what 1.0 promises building teams, and the epics that get
  there
- [docs/backlog/](docs/backlog/README.md): the tasks, with labels, sizes and dependencies
- [docs/research/](docs/research/README.md): the evidence behind them, each finding graded
- [docs/glossary.md](docs/glossary.md): lifespan, predecessor, lag, status, system and more
- [docs/decisions/](docs/decisions/README.md): architecture decision records
- [docs/plans/](docs/plans/README.md): plans in progress and finished
- [docs/tech-debt.md](docs/tech-debt.md): known debt, worst first
- [README.md](README.md): the user guide, viewer controls, and the Rust and JavaScript APIs

`cargo xtask docs-check` (part of `lint`) fails on a broken link, an unknown invariant ID, or an
ADR missing from the index.

## Agents and models

Any coding agent can work here. This file is the shared instructions ([agents.md](https://agents.md)),
and `CLAUDE.md` imports it for Claude Code. The agent hooks are plain commands, so any agent can
run them: `cargo xtask agent-hook post-edit` formats after an edit, and
`cargo xtask agent-hook stop` checks the work before the agent finishes.
`.claude/settings.json` wires them up for Claude Code.
