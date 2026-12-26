# Agent command surface

- Status: Draft
- Owner: unassigned
- Links: [ADR 0007](../../decisions/0007-ai-acts-through-commands.md) (proposed), [vision](../../vision.md)

## Goal

Any model can drive Basil: load a project, ask what is in it, edit it, reschedule it and undo,
through tools generated from the Rust types, with no model provider's SDK in the core. Done
when an MCP client can load the sample project, list its entities, move one and undo the move,
and the conformance fixtures replay through the same path.

## Research

What already exists:

- `Command` (`crates/basil-core/src/engine.rs`) and `Action` (`crates/basil-session/src/action.rs`)
  are serializable, so a tool call can be one of them as JSON.
- `conformance/fixtures/*.json` are command sequences with expected observations, replayed
  natively and through the WASM bindings. A third host can replay them too.
- `BasilEngine` is a headless JavaScript API, and `types.d.ts` is generated from the Rust types
  with ts-rs.
- [SolidCraft](https://github.com/tangency-labs/solidcraft) runs one set of commands behind its
  desktop app, browser app, headless CLI and MCP server.

## Steps

A first slice came with the [phase plan](../done/phase-a-building.md): `apps/cli` serves two MCP tools,
`outline` and `sequence`, that read files and write new ones. Their schemas are written by hand
and it adds no dependency. It settles none of the questions below.

1. Generate JSON Schemas for `Command` and `Action` from the Rust types, commit them, and check
   them for drift the way `types.d.ts` is checked. Test: a drift test like `docs_in_sync`.
2. Add a headless native host, `apps/cli`, that runs a session: `basil run <fixture>` and
   `basil commands`. Test: every fixture replays through it.
3. Add `basil mcp`, an MCP server over stdio. Its tools are the commands and actions, plus
   read-only queries (the outline, observations). Test: the goal's load, list, move and undo
   scenario, scripted.
4. As [café coordination](cafe-coordination.md) actions land, expose the same observations
   and edits to the agent. Test moving a component, inspecting fit, revising pipe and
   cable paths and reordering installation. Compare results with direct edits, then
   change an agent-created route by hand and undo both edits in turn.
5. Test automatic proposals with a connected test agent. When Basil flags a broken
   connection, notify the current user's agent and request a proposed route without
   a prompt. Keep the preview separate from the project and undo history. The
   person can accept, modify then accept, or decline. Apply only their approved
   version through the session. Verify that a declined or stale proposal changes
   nothing, and that the warning and manual repair work without an agent.
6. A viewer panel for choosing an agent can wait. Each collaborator supplies their
   own optional connection. Keep credentials with that user and out of project files.

## Risks and open questions

- Tools at the session level (selection, undo) or the engine level, or both?
- Keeping the tool list small enough for models to choose well.
- How a change records that a model made it, so people can see and undo it.
- Where keys live when the browser talks to a hosted model.
