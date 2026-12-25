# Move a café counter

- Status: Draft for review. Proposed 1.0 check
- Owner: Nick and Jack to choose a facilitator
- Epic: LAYOUT, with [USR](../../backlog/users.md) and [AGENT](../../backlog/agent.md)
- Links: [Vision](../../vision.md), [roadmap](../../roadmap.md), [Draw](draw-tool.md)

## Goal

A café owner wants a shorter queue at the door. Move the service counter one metre
along the wall. A designer, plumber and electrician can see what still fits, revise
the sink drain and power route, and agree what goes in before the counter blocks
access. Each collaborator can do their part directly or through their own AI agent and
continue editing the same work either way.

## Research

The [viewer](../../../README.md) already supports Draw, Insert, dimensions, system
colors and playback. Use blocks for the counter and sink, waste pipe and cable tray
for the services. This lets us test the decision without waiting for IFC or modeling
a coffee machine or curating a library. Editable routes, connection warnings and
the [agent tools](agent-command-surface.md) are planned work.

## Steps

1. **Try the layout now.** In the viewer, draw a floor and wall. Place the counter,
   sink and services. Keep a drain connection and electrical panel fixed. Move the
   counter and sink together. Check that the team can identify the disconnected
   runs and explain which work becomes inaccessible after installation. Ask about
   the last similar change on a real job before showing Basil.
2. **Sketch the routes.** Plan edits in `basil-core` and `basil-session` before
   implementing them. Sketch a pipe and a cable path between endpoints, move a bend
   and undo it. Check that endpoints, system identity and unrelated parts stay put.
   Inspect the paths against the counter in the viewer. Save and reopen once SAVE
   is available and check the same paths and system assignments.
3. **Check connections without AI.** Start with connected runs. Move the counter,
   sink and power outlet, leaving the runs in place. Verify Basil marks each
   disconnected endpoint. Reconnect the drain manually. Only the drain warning
   should clear. Undo the repair and check that its warning returns.
4. **Review an automatic proposal.** Repeat the move with the user's own agent
   connected. Without a prompt, it proposes a repair. Preview the change against
   the original route. Test accepting it, moving a bend before accepting, and
   declining it in separate runs. Only the accepted version should affect the
   project. Declining leaves the warning and the user's original move intact.
   Undo an accepted repair and check the break is visible again.
5. **Play the change.** In the session and viewer, put the counter in too early.
   Scrub to the date access closes, inspect what remains to install and change
   the dependencies. Replay with both runs in place before the counter. Undo
   and check that the original order returns.
6. **Repeat through an agent.** From the same starting scene, have each collaborator
   ask their agent to inspect positions, dimensions and dates, explain what is in
   the way, and apply the agreed edits. Compare the observed positions, paths,
   dependencies and playback with the direct version. Adjust an agent edit by
   hand and a manual edit by agent. Check undo in both directions.
7. **Test the value.** Record in `docs/research/` who spotted each issue, time
   to agreement, where outside tools were needed and whether playback changed
   a decision from the still view. Repeat with a bathroom move in a house.
   Use the results to decide which checks belong in 1.0.

## Risks and open questions

- Visual review helps people discuss fit. It does not certify a pipe slope,
  electrical load or code compliance. Leave detailed part geometry to asset authors.
- Start with one shared project and take turns. Simultaneous editing can wait.
- If the agent is unavailable or a proposal arrives after a manual repair, keep
  manual editing available and discard proposals for breaks that no longer exist.
