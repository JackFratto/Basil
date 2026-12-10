# USR: Talk to architects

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

**Pointers.** The interview guide in
[the research note](../research/2026-12-architects-draft-to-construction.md#what-only-real-users-can-answer);
the [user-research skill](../../.claude/skills/user-research/SKILL.md).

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

**Out of scope.** Public sample files, which agents can find themselves (IFC-02).

**Pointers.** [IFC epic](ifc.md).

**Done when.** The corpus location and manifest are shared with whoever works on IFC-01.

### USR-03: Pilot Basil with three architects for a week

- Labels: none (a person's task)
- Size: M
- Depends on: IFC-07, SAVE-04, PHASE-04, SHARE-03
- Why: the [roadmap](../roadmap.md#order) calls 1.0 done only after a pilot on live projects.

**Outcome.** Three architects have used Basil on a live project for a week, and what they hit
is written down.

**Acceptance criteria**
- [ ] Three architects each open, phase and share their own model
- [ ] A note in `docs/research/` records what worked, what failed, and which promises in the
      roadmap held, with each finding graded Observed
- [ ] Every failure found becomes a backlog task (the shape-tasks skill)
- [ ] Must not: patch problems live without filing them

**Out of scope.** Pricing and contracts.

**Pointers.** [Roadmap promises](../roadmap.md#what-10-promises).

**Done when.** The pilot note is merged and its tasks are filed.
