# USR: Study project teams

The interviews and pilot below test the architect's workflow. Pair them with the
[café coordination study](../plans/active/cafe-coordination.md) to learn what builders,
plumbers and electricians need. Record each role's evidence separately.

Every finding about what architects need is still desk research
([finding 16](../research/2026-12-architects-draft-to-construction.md#findings)). These tasks
belong to a person. Agents can prepare material and write up notes, but they don't run
interviews. The answers feed four decisions: SITE-01 (terrain input), PHASE-06 (durations),
SITE-04's assumption about shadow studies, and the order of SITE, PHASE, AGENT and SHARE.

### USR-01: Interview five architects about their last project

- Labels: none (a person's task)
- Size: M
- Depends on: none
- Why: the riskiest assumptions behind opportunities 1 to 4 are untested
  ([research](../research/2026-12-architects-draft-to-construction.md#opportunities), graded
  Assumed).

**Outcome.** Five interview notes exist, and the architects research note has Observed
findings.

**Acceptance criteria**
- [ ] Five architects interviewed with the guide in the research note, about 30 minutes each
- [ ] One note per interview in `docs/research/`, anonymized (role and firm size, no names),
      with each finding graded Observed
- [ ] The architects note's findings table and opportunity ranking are updated, and anything
      that contradicts the [roadmap](../roadmap.md) is listed in its pull request
- [ ] Must not: show Basil before the interview questions are done

**Out of scope.** Selling, pricing, and building anything.

**Pointers.** Use the [eight core questions](../research/2026-12-market-fit-interviews.md#what-only-real-users-can-answer)
in the 20-question guide. Keep the buyer discussion separate. Grade the evidence with the
[user-research skill](../../.claude/skills/user-research/SKILL.md).

**Done when.** `cargo xtask docs-check` passes, and the updated note is merged.

### USR-02: Collect real IFC exports for testing

- Labels: none (a person's task)
- Size: S
- Depends on: none
- Why: IFC import can only be judged on real models, and opportunity 2's GlobalId test needs
  two exports of the same project.

**Outcome.** A private test corpus of at least three real IFC exports, with permission to use
them.

**Acceptance criteria**
- [ ] At least three IFC files from Revit or ArchiCAD, including one over 50 MB
- [ ] Two exports of the same project, made at least a week apart
- [ ] Written permission for each file: test use only, or also committing it to the repo
- [ ] A manifest listing each file's source tool, IFC schema, size and permission, kept with
      the files
- [ ] Must not: commit any client file to the repo without permission to publish it

**Out of scope.** Public samples and synthetic test models (IFC-15).

**Pointers.** [IFC epic](ifc.md).

**Done when.** Authorized testers can access the corpus and manifest privately. Use
the pair for IFC-14 and document the export settings and known edits so a low overlap
can be investigated.

### USR-03: Pilot Basil with three architects for a week

- Labels: none (a person's task)
- Size: M
- Depends on: PHASE-08, SHARE-03, SHARE-09
- Why: the [roadmap](../roadmap.md#order) calls 1.0 done only after a pilot on live projects.

**Outcome.** Three architects have used Basil on a live project for a week, and what they hit
is written down.

**Acceptance criteria**
- [ ] Three architects each open, phase, save, reopen and share their own model with
      an authorized recipient using the hosting method agreed in SHARE-09
- [ ] Record how many recipients open the link and play the sequence, where they get
      stuck and whether they ask for a video instead
- [ ] A note in `docs/research/` records what worked, what failed, and which promises in the
      roadmap held, with each finding graded Observed
- [ ] Every failure found becomes a backlog task (the shape-tasks skill)
- [ ] Must not: patch problems live without filing them

**Out of scope.** Pricing and contracts.

**Pointers.** [Roadmap promises](../roadmap.md#what-10-promises).

**Done when.** The pilot note is merged and its tasks are filed.

### USR-04: Observe first playback on an architect's own model

- Labels: none (a person's task)
- Size: M
- Depends on: IFC-07, PHASE-04
- Why: [opportunity 1](../research/2026-12-architects-draft-to-construction.md#opportunities)
  assumes architects can phase their own buildings in minutes (Assumed).

**Outcome.** We know how many of five architects reach playback unaided and what
stops the others.

**Acceptance criteria**
- [ ] Run five 30-minute sessions with permission to use each architect's multi-storey
      IFC4. USR-01 participants can return after the interview
- [ ] Start at the viewer with the export ready. Ask “Show me this building going up
      one floor at a time, starting at the bottom.” Give no instructions on controls
- [ ] Record time to a visible building and to correct playback, first obstacle and
      any help given. Count import failures and timeouts in the denominator
- [ ] Report unaided, assisted and incomplete attempts out of five, individual times
      for successes and how participants handled this on their last project
- [ ] Must not: publish names, files or identifiable screenshots, or treat a short
      playback time as evidence of months saved

**Out of scope.** Telemetry, a hosted trial and testing the full week of work (USR-03).

**Pointers.** [Interview guide](../research/2026-12-architects-draft-to-construction.md#what-only-real-users-can-answer),
[research index](../research/README.md), [phasing](phase.md).

**Done when.** `cargo xtask docs-check` passes and an anonymized Observed note links
the largest obstacle to an existing task or proposes one bounded fix.
