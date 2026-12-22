# Replay the café with mixed editing

- Status: Done. Nick asked for LAYOUT-15 to be planned and implemented together
- Owner: Nick with Claude
- Epic: [LAYOUT](../../backlog/layout.md)
- Links: [Café coordination](../active/cafe-coordination.md) steps 5 and 6,
  [adapter contract](../../personal-agent.md),
  [ADR 0007](../../decisions/0007-ai-acts-through-commands.md)

## Goal

Run the café twice in Chrome, once by hand and once through a scripted personal agent: move the
counter assembly, repair both services and correct an early counter install. Both runs end with
the same parts, routes, links, systems, warnings and playback. In a third run people and the
agent edit each other's work, undo it, save and reopen.

## Research

The adapter could answer only a move and a broken end. LAYOUT-15 also asks the agent to correct
the installation and to edit an unbroken, hand-drawn path when told to. The general agent tools
(AGENT-02 on) aren't built, and scripting those edits in the test would prove nothing about an
agent. So the live adapter gets two more requests. Both follow the rules it already has: sent
only when a person presses the button, no authority in the reply, one undo step after the
person confirms.

- **Path.** Shares the selected run's own path. The reply is bends, shown in the review a
  repair uses, so it can be adjusted, accepted or declined. Both ends stay put.
- **Order.** Shares the selected part's dates, and the names and dates of the services that
  connect to it or its group. The reply picks which of those go in first. Applying it adds the
  same next-day links as **Installs after**. It can't remove a link or set a date.

No dependency, project format, invariant, fixture or `types.d.ts` change.

## Steps

1. Add both requests to `crates/basil-session/src/agent.rs` and let `RouteTool::Review` show a
   path that has no warning. Test: `crates/basil-session/tests/agent.rs`, including stale,
   invalid and declined replies.
2. Add the two buttons in `apps/viewer/src/agent.rs`. Extend the contract in
   `docs/personal-agent.md`.
3. Add the walkthroughs in `apps/viewer/tests/browser/routes/rehearsal.rs`, with screenshots.

## Limitations

- The agent moves the counter, sink and outlet one at a time, because a move request covers one
  part. By hand they move as a group. The result is the same, with more undo steps.
- To reverse this, remove the two requests and their buttons. Saved projects aren't affected,
  and an adapter that doesn't know them only sees them when a person presses a button.
