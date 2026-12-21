# Keep café connections and review personal agent repairs

- Status: Approved by Nick in [PR #19](https://github.com/JackFratto/Basil/pull/19) planning
- Owner: Nick with Codex
- Epic: [LAYOUT](../../backlog/layout.md)
- Links: [Café coordination](cafe-coordination.md), [ADR 0007](../../decisions/0007-ai-acts-through-commands.md), [project format](../../decisions/0011-project-json.md)

## Goal

Reopen the café with the same outstanding work. A collaborator can ask their
agent to move a selected component, see proposed repairs after moving the
counter and decide each one. Manual work and undo remain available throughout.

## Research

The scene already carries the routes, intended contacts, tolerance and install
graph. CON-001 derives warnings. The viewer shares one session with its tools.
Reuse its route overlay and undo stack. Keep Jack's drawing, dock, panel,
catalog and rendering code independent.

SAVE-02 has no implementation. Start with the versioned scene codec in ADR 0011.
The [general agent plan](agent-command-surface.md) includes a separate CLI,
schemas, MCP and storey sequencing. A second project loaded in that process
would have a separate history. Take the smaller live interface anticipated by
LAYOUT-11. Leave the general AGENT tasks and ADR 0007 approval for their own
review. Use existing serde_json and web-sys fetch features. No provider SDK.

## Steps

1. **LAYOUT-10.** In basil-session save scene JSON and restore a fresh engine
   through validated commands. Compare entire scenes and warnings at both café
   offsets, intact and after repairing just one contact. Exercise missing targets,
   a route-free file and unknown versions. Run lint and native tests.
2. **LAYOUT-11.** Review the personal connection below before implementation.
   Document the wire examples, data boundaries and failure cases. Check docs,
   lint and native tests.
3. **LAYOUT-12.** Implement selection inspection and confirmed movement in
   basil-session and the viewer. Test with two scripted loopback clients in
   Chrome. Record the exchange, screenshot the result and undo manually.
4. **LAYOUT-13.** Track outstanding contacts in the session and deliver them
   after settled edits. Assert two requests for the group move, none on
   repaint, unchanged history on reply and safe failure, duplicate, stale,
   cross-client and disconnected cases. Check the browser transport too.
5. **LAYOUT-14.** Compare draft and installed paths in the existing route
   tool. Test decline, accept, move a bend then accept, stale edits and undo
   with the other service unchanged. Capture separate Chrome screenshots.

Run lint and native tests at each stop and browser tests for viewer changes.
Keep generated fixtures and invariant definitions unchanged.

## Personal connection

[Adapter v1](../../personal-agent.md) defines the wire examples and human decisions.

A person selects their local adapter port and explicitly connects in one
viewer tab. Use JSON POST to loopback only, no credentials, redirects, project
tokens, remote URL or automatic reconnect. The adapter must allow the viewer
origin. A handshake precedes sharing. Disconnect, replacement or page exit
ends the connection. Ignore late replies from any former connection.
A collaborator taking over first disconnects, then connects their adapter.

Only on explicit request share the selected component's ID, name, position,
dimensions and dates. A returned translation needs confirmation for that
same selection and snapshot. Automatic requests carry a run ID, side,
component ID, run-local path and current contact positions. No properties,
other scene data, camera, user identity or history are needed for repairs.

For example, after a sink moves, request the waste run's end with its old
point, target and bends. The reply supplies bends for this request alone.
Basil fixes the endpoint to the intended contact and preserves the opposite
end. Show the proposed path over the old one. The person may change a bend
and accept once through SetRoute, or decline and leave the flag in place.

One request per connection and affected endpoint revision. Invalidate on
changes to the path, run pose, attachment target or tolerance, including undo
through a repaired state. Keep unrelated previews. Reject invalid geometry
and replies that do not match the active request. A missing target, timeout,
failed adapter or declined suggestion leaves the manual repair path available.

## Risks and open questions

Only connect trusted local software. A local adapter may itself use a hosted
model. Browser network permissions may prevent a connection. Keep errors
visible and retain manual controls. A preview checks connectivity only.
Slope, clearance and code compliance remain trade decisions.
