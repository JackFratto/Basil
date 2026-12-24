# Design with your agent

- Status: Approved by Nick on 2026-12-24, including sharing the parts around the selection.
  Done in #25
- Owner: Nick with Claude
- Epic: [LAYOUT](../../backlog/layout.md), with [AGENT](../../backlog/agent.md)
- Links: [Vision](../../vision.md), [adapter contract](../../personal-agent.md),
  [ADR 0007](../../decisions/0007-ai-acts-through-commands.md) (proposed),
  [Draw](../active/draw-tool.md), [café coordination](../active/cafe-coordination.md)

## Goal

Working with an agent feels like a co-op build mode. The designer selects the counter, types
"open up the entrance, keep the sink near the drain" and keeps working. Up to three options
appear as ghosts in the building. They flip through them with `[` and `]`, see what each one
costs, breaks and delays, keep one with `K`, nudge it by hand, then say "like that, but leave
room for a queue". Every kept option is one undo step.

Today the agent has four fixed jobs (move one part, path, order, repair). A person can't tell it
what they want, gets one answer, and reads a move as "X +1, Y +0" instead of seeing it. The
repository also ships no adapter, so nobody can try this with a real model.

Done when:

1. In Chrome, with a scripted agent on the café: ask in words, flip three options, keep one, undo
   once, and the saved project is identical to the one before asking.
2. Flipping or discarding options changes neither the saved project nor the undo history.
3. Keeping an option that moves the sink raises the drain warning, and the existing repair
   proposal follows without another prompt.
4. The designer can select, orbit and edit other parts while the agent is thinking.
5. With a real model through the new adapter, at least 7 of 10 written café requests bring back
   one or more usable options. Record the count and the median wait in the pull request.

The last seven feature pull requests (#17 to #19, #21 to #24) added 855 to 1,884 lines, median
1,082. This one is planned at about 2,200, tests and docs included.

## Research

What exists, and what it means here:

- `Session::edit` applies a list of commands all or nothing, as one undo step. Keeping an option
  is one call to it.
- `preview_box` in `crates/basil-session/src/lib.rs` already draws the Insert ghost. Options reuse
  it, so the renderer doesn't change.
- `broken_connections`, `describe::cost` and install dates already hold each option's
  consequences. Basil works them out; the model doesn't.
- An `Ask` in `crates/basil-session/src/agent.rs` is dropped on any selection change or edit. That
  is right for a one-part move and wrong here, so options get their own state.
- The viewer gives a reply 30 seconds and 16 KB. A model proposing three layouts may need longer.
- No architect has asked for this: it is the team's product direction, not a research finding
  ([evidence so far](../../research/2026-12-architects-draft-to-construction.md), finding 16).
  Authoring tools are crowded (findings 5, 6, 14), so this arranges parts and doesn't model them.

Approaches considered:

| Approach | For | Against |
|---|---|---|
| **A. Ghost options in the scene (recommended)** | Comparing and choosing is the fun part. The person decides. Builds on the adapter, undo and the Insert ghost | Adds a request to the contract |
| B. Chat panel, agent edits live | Familiar | Attention moves from the building to a transcript, and edits land before anyone agrees, against the vision's first principle |
| C. MCP server first ([plan](../active/agent-command-surface.md)) | The most general | Needs schemas and a CLI host first, with nothing new to see in the viewer |

A doesn't block C: options are lists of ordinary `Command`s, which MCP tools can produce later.

### What the person sees

```text
┌ Agent ──────────────────────────────────┐
│ Service counter + 2 parts               │
│ [ open up the entrance, keep the sink…] │
│ Shares 11 parts: names, sizes, dates    │
│                                         │
│  Now   [A Slide east]   B Turn   C Split│
│  Moves 3 parts · breaks 2 connections   │
│  Same cost · finishes the same day      │
│                                         │
│  Keep (K)   Discard (Esc)   Ask again   │
└─────────────────────────────────────────┘
```

**Now** is the current layout, so flipping gives an honest before and after. The facts under each
option are ones Basil calculated. There are no points, badges or scores: the game feel comes from
a quick, visible, reversible loop.

### The new request

`design` joins contract v1. Older adapters keep working, since it is sent only when a person asks.

- **Sent:** the words, the current day, the shown parts (ID, name, type, group, position, size,
  turn, dates, whether they may change), the known connections, the catalog's IDs and sizes, and
  up to four earlier rounds (the words, and the option kept). At most 200 parts, nearest the
  selection first. Selected parts may change. With nothing selected, every part sent may.
- **Returned:** one to three options, each with a short title and at most 40 steps. A step is
  `move`, `turn` (about vertical), `resize`, `add` (a catalog asset) or `remove`.
- **Refused:** unknown fields, parts that weren't marked as changeable, unknown assets, moves over
  1,000 m, and anything the engine rejects. A bad option is dropped and the good ones stay.
- **Never:** routes, links, dates, groups or systems. Those keep their own reviewed requests, and
  a pipe left behind is flagged rather than quietly rerouted.

## Steps

Each step is a commit that passes `cargo xtask lint`. Step 1 comes first because it can stop the
plan cheaply.

1. **Connect a real agent.** `cargo xtask agent --port 4777 -- <command>` answers the contract by
   running any command-line agent: the contract and the request go to its standard input, and the
   first JSON object it prints is the reply. It binds to 127.0.0.1, accepts only the viewer's
   origin, and runs the command in an empty folder. No provider SDK or new dependency.
   Files: `xtask/src/agent.rs` (new), `xtask/src/main.rs`, `docs/personal-agent.md`.
   Test: a stub command answers `hello` and `move`; a foreign origin, a timeout and non-JSON
   output fail cleanly. Then write the ten café requests and try them by hand against the draft
   `design` contract. **Under 7 usable, or a median over 30 seconds: stop, report, and rework the
   contract before building the rest.**
2. **Turn a reply into options.** Request and reply types, limits, and conversion to `Command`s.
   Each option runs on a scratch engine holding the same scene, which rejects invalid ones and
   yields the resulting parts. Added parts get their ID, name and install day the way Insert does;
   split that out of `add_element`.
   Files: `crates/basil-session/src/design.rs` (new), `lib.rs`.
   Test: `crates/basil-session/tests/design.rs` (new) covers every refusal above, one bad option
   among good ones, and a scene that serializes the same before and after.
3. **Show the consequences.** Per option: parts moved, added and removed, connections broken and
   mended, cost of parts added and removed, and the change in the last install date.
   Files: `design.rs`. Test: exact values on the café for sliding the counter assembly one metre
   (two breaks), adding a priced part and removing one.
4. **Flip, keep, discard.** Actions to show an option, step to the next or previous one, keep and
   discard, on `[`, `]`, `K` and Esc. The shown option draws as ghosts, with a faint outline where
   a part leaves. Keeping selects the changed parts with the Move tool ready. Selection and camera
   changes leave options alone. An edit drops only the options whose own parts changed, and
   recalculates the rest.
   Files: `design.rs`, `action.rs`, `lib.rs`, generated `types.d.ts` (additions only).
   Test: undo and redo of a kept option, a late reply after an unrelated edit and after a
   conflicting one, disconnecting, and opening another project.
5. **Put it in the viewer.** The card above: words, sharing line, options, facts, **Ask again**. It
   allows this request 120 seconds, shows that the agent is thinking, and can be cancelled. The
   words field ignores shortcuts, as other text fields do. The **Ask for move** button goes,
   because words cover it; the session and contract still accept `move`.
   Files: `apps/viewer/src/design.rs` (new), `agent.rs`, `index.html`, `routes.css`.
   Test: step 6.
6. **Play it through in Chrome.** Extend the scripted adapter with `design`. Walk checks 1 to 4
   from the goal, plus a refused reply and Esc.
   Files: `apps/viewer/tests/browser/routes/design.rs` (new), and `agent.rs` and `rehearsal.rs`
   beside it, which ask for moves in words now.
   Evidence: screenshots of each option, the kept layout and the repair that follows.
7. **Try it for real and write it down.** Run the ten requests in the viewer through the adapter
   and record the results. Update `README.md`, the contract, the LAYOUT backlog and this plan.

Run `cargo xtask ci` at the end. No invariant, fixture value or project format changes.

| Part | Lines, roughly |
|---|---|
| Adapter and its tests | 350 |
| Session: options, consequences, actions | 650 |
| Session tests | 450 |
| Viewer card | 300 |
| Browser tests | 300 |
| Docs | 150 |

**If it runs long,** cut in this order: `resize`, then the earlier rounds in **Ask again**. The
adapter, the ghosts and the consequences stay together, because each is hard to judge without the
others.

## Results

The ten café requests were run twice on 2026-12-24 with Claude through `cargo xtask agent`, its
tools off. Usable means that at least one option did what the words asked.

| Run | Usable | Median wait | Longest wait |
|---|---|---|---|
| Straight to the adapter, before the viewer work | 10 of 10 | 8.8 s | 12.2 s |
| In the viewer | 10 of 10 | 9.5 s | 14.7 s |

An eleventh request in the viewer, "like that, but leave more room for a queue by the counter",
built on the option on screen. This is one small room and one model, judged by Claude from the
replies and screenshots. It says nothing yet about larger buildings or what designers think.

What changed on the way:

- The words and options moved from the Agent card to a bar along the bottom of the view. In the
  card they covered the parts being designed.
- A plain block has no price, so an option that adds one now says "cost unknown for 1 part".
  It said "same cost" before.
- The agent sees parts of any date, but may change only those standing on the day in view.
- Undoing a kept option tells the agent that it is no longer in the layout.
- One option pushed the counter back into the drain. Basil doesn't detect clashes, so this is
  still the person's call.

## Out of scope

Streaming replies, voice, several agents at once, agent-drawn routes or schedules, saving
unchosen options, mesh ghosts beyond their bounding box, and packaging the adapter for people
without the repository. The last is the likely next step if this feels right.

## Risks and open questions

- **More is shared than today.** A request now sends the parts around the selection, not just one
  part. The card says how many before sending. Decision for Nick: accept this, or send only the
  selection, which leaves the agent blind to walls and drains.
- **Names in a model are untrusted text** and reach the agent's prompt. The adapter's docs must
  show how to run the agent with its tools turned off, and Basil accepts only the steps above.
- **Models can be weak at spatial reasoning.** Options may overlap a wall. Basil has no clash
  detection, so the person judges the ghost. Step 1 measures whether it is good enough.
- **Viewer overlap with Jack.** The work stays in new files and the Agent card. No unmerged branch
  of Jack's was on GitHub on 2026-12-24; ask before step 5.
- **Reversing it:** remove the request, the card and the actions. Saved projects hold no trace of
  options, so none need migrating.
