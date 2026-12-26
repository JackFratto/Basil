# Phase a building

- Status: Approved by Nick on 2026-12-25; implemented, awaiting review
- Owner: Nick, with an agent
- Epic: [PHASE](../../backlog/phase.md)
- Covers: PHASE-01, 02, 03, 04, 05, 07 and 08, in one pull request. PHASE-06 waits for the
  architect interviews (USR-01)
- Links: [ADR 0015](../../decisions/0015-link-groups.md),
  [Open a real building](open-a-real-building.md), [tech debt](../../tech-debt.md)

## Goal

An architect opens their building, selects it, presses **Sequence** and plays it storey by
storey. The sequence is one link per pair of neighboring storeys, however many elements they
hold, and it survives saving and reopening. Done when:

1. Sequencing two storeys of 1,000 elements adds **one** link. Delaying any lower element past
   the rest of its storey delays the upper storey exactly as linking every pair would.
2. One undo restores every link and date exactly. Repeating the same sequence adds no undo step.
3. In Chrome, sequencing a 5,000-element building stalls the page for 200 ms at most, and
   playing it with the timeline open holds a 95th percentile frame time of 33.34 ms or less.
4. The timeline shows that building as one bar per storey. An opened storey draws only the rows
   in view.
5. A Chrome test opens the two-storey IFC, sequences it, scrubs, undoes, redoes, saves and
   reopens it with the same dates, storeys and link (PHASE-08).
6. **Group by** regroups by type, system or storey in one undoable step, without moving a date.
7. **Phase** coloring gives each storey of an imported building its own color, in every view
   mode.

Measured for goal 3 on a Windows desktop, with a release build in Chrome and 5,000 elements in
five storeys: sequencing stalls the page for 133 to 143 ms in four runs, and playback has a 95th
percentile frame time of 16.8 ms. Rebuilding every row of the Entities panel was most of the
first 315 ms, so unchanged rows are now kept, and the sheet is drawn a frame after the panels.

## Research

- **Links join elements only** (`Entity::predecessors` in `crates/basil-core/src/scene.rs`).
  Every pair across two floors of 1,000 is 1,000,000 links. Each is a line in the timeline and a
  record in the file, and editing them by hand is hopeless.
- **Rescheduling only moves dates later** (SCH-003). Sequencing at 7 days, then again at 1 day,
  would leave everything 7 days apart unless the action sets dates itself.
- **Imported elements all install on one day,** so an opened storey of 1,000 is a stack of 1,000
  timeline rows.
- **The Entities and Sequence panels draw every element.** Opening 20,000 stalls the page for
  1.4 s, of which the engine is 0.1 s ([tech debt](../../tech-debt.md)). Drawing the panels
  costs far more than scheduling.
- **An IFC's top-level group is its site or building.** PHASE-05 as written, by top-level group,
  would paint the whole building one color.
- **Groups have no elevation.** The IFC reader knows it (`elevation_m`), but the project doesn't
  keep it (it does now). Drawn and sample groups never had one.
- **Undo restores groups first, then elements** (`Change::between` in
  `crates/basil-session/src/lib.rs`). With links on groups, the state in between could push dates
  or be refused as a loop.
- **An established 4D tool schedules sets.** Navisworks TimeLiner can attach a whole selection
  set to one task
  ([Autodesk](https://help.autodesk.com/cloudhelp/2023/ENU/Navisworks-Timeliner/files/GUID-1D552D7F-1B92-4E82-A650-1CDFCCF93E35.htm)).

### Options for linking storeys

For two storeys of 1,000 elements:

| Option | Links | After a delay below | Verdict |
|---|---|---|---|
| Every pair | 1,000,000 | Right | Too many to draw, save or edit |
| Everything above follows the latest element below | 1,000 | Wrong once another element becomes the latest | Fails silently |
| A milestone element between storeys | 2,000 | Right until an element is added and not linked | Puts a made-up element in the model |
| Set dates, no links | 0 | Nothing follows | Not install logic |
| **A link between groups** | **1** | **Right, including for elements added later** | **Chosen** |

## Design

### Group links (PHASE-07, a spec change)

`Group` gains `predecessors`: other groups, each with a lag, as elements have.
"Level 2 after Level 1, 1 day" means every element in Level 2, at any depth, installs at
least 1 day after the latest install date in Level 1.

- Element links still work, and an element obeys both. The later date wins.
- An empty group passes its own wait on, so deleting everything on Level 2 doesn't cut Level 3
  loose from Level 1. Undated elements are already there: they don't hold anything up, as today,
  and wait for no group.
- A loop through any mix of groups and elements is refused with a reason, and nothing changes. A
  group can't be linked to one inside it.
- Moving an element into a linked group can push dates. The panel says how many moved.
- Deleting a group removes its links. No date moves, as when an element is deleted (SCH-005).

**Worked example.** A1 and A2 are below, B1 and B2 above. B1 already follows A1 by 3 days.
Sequence at 1 day, then delay A2:

| | A1 | A2 | B1 | B2 | Links |
|---|---|---|---|---|---|
| Before | 0 | 0 | 3 | 0 | A1→B1 (3 d) |
| After Sequence | 0 | 0 | 4 | 1 | A1→B1 (3 d), A→B (1 d) |
| A2 delayed to day 5 | 0 | 5 | 6 | 6 | the same |

Sequence moves B as a block, so B1 stays 3 days after B2.

**Cost.** The scheduler adds two nodes per group, its start and its finish, so a reschedule grows
in line with elements plus links. Two storeys of 1,000 need about 2,000 connections in memory,
built from membership and never saved.

*To reverse:* a later version can turn each group link into element links, or drop them and keep
the dates. The field is optional, so scenes without group links are unchanged.

### Sequence (PHASE-03 and 04)

- **Order:** lowest first, by the elevation the IFC file gives each storey. If any group has none,
  such as drawn and sample ones, by the median height of the undersides of each group's elements,
  so one deep pile or tall shaft can't misplace a storey. That alone put the basement of a real
  house after its second floor. Heights that match to the centimeter keep their listed order. **As
  listed** is the other choice, for groups by trade. Groups with nothing to install are skipped.
- **Which groups:** the selected group's direct children. If it has only one, such as a site
  holding one building, use the first level below with two or more.
- **Dates:** the first group stays. Each next group moves as a block, keeping its internal
  spacing, to start the chosen lag after the previous one's last install. This can move work
  *earlier*, so changing 7 days to 1 does what it says. Element links still apply.
- **Again:** a new lag or order replaces the links between those sibling groups. Element links
  are never touched. The same lag and order change nothing.
- **In the panel:** **Sequence** beside a selected group, with a "days between" field (1), the
  order, and a line saying what will happen: "4 storeys, Jan 1 to Jan 4". A group's **After**
  list shows its links, with an editable lag and ×, as an element's does.

### Timeline

- A group can show as one bar: name, number of elements, first to last date. Group links run bar
  to bar and are selected and deleted like other links. Dragging a bar's ● onto another bar links
  the two groups.
- Projects over 200 elements open with groups as bars. Smaller ones look as they do today. The
  arrow on a bar opens it.
- Only the rows in view are drawn. This pays off the Sequence half of the tech-debt row. The
  Entities half stays.

### Group by and Phase coloring (PHASE-01, 02 and 05)

- **Group by** replaces the group tree, so links between the old groups go. Dates and element
  links stay. The message says so: "Grouped by type. 3 group links removed, dates kept."
- **Phase** colors by the outermost linked group an element is in. With no group links, it uses
  the first level that has two or more groups. The rest read "Not phased". Colors follow the
  group's ID, so renaming changes nothing.

## Steps

Each is a commit that passes `cargo xtask lint` and its tests.

1. **Record the decision.** ADR 0015, with PHASE-01 to 05, 07 and 08 in the backlog updated to
   match this plan. Test: `docs-check`.
2. **Group links in the core.** `scene.rs`, `schedule.rs`, `engine.rs`: the field, one dependency
   graph for scheduling, install order and loop checks, and commands to link and unlink groups.
   Every command that changes groups or membership goes through it. Reword the SCH invariants to
   cover groups. Tests: conformance properties compare group links with linking every pair, on
   random small scenes; the worked example; a benchmark at 20,000 elements.
3. **Undo and files.** Restore groups and elements in one command. Project version 3, still
   opening 1 and 2; an older build refuses it rather than losing links. `project.rs`, `lib.rs` in
   `basil-session`. Tests: undo and redo of sequencing, regrouping and deleting a group are exact;
   round trip.
4. **Sequence and Group by actions.** `action.rs` and a new `phase.rs` in `basil-session`. Tests:
   storeys in reverse file order; nested, empty and equal-height groups; 7 days then 1; a refused
   loop changes nothing; Group by moves no date.
5. **Timeline bars and rows in view.** `sequence.rs` in the session and the viewer. Tests: the
   layout at 5,000 elements; a browser test that the number of drawn nodes stays bounded, with
   storeys closed or open.
6. **Panel controls.** Sequence, a group's After list and Group by in `panel.rs`. Browser tests
   on the sample.
7. **Phase coloring.** `frame.rs`, `action.rs`, `wheel.rs`, with a legend. Tests: REN-018, and an
   imported building's storeys differ.
8. **The whole workflow in Chrome** (PHASE-08), and the two timings in the goal. Screenshots in
   the pull request. Update the tech-debt row and the backlog.

9. **Agents can sequence.** `basil mcp` in a new `apps/cli`: outline a file, try a sequence and
   save it as a new project. Tests run the program and compare what it saves with the same action
   in a session.

## Risks and open questions

- **Needs approval:** group links change the wording of the SCH invariants, the project file
  version and the public API.
- **Needs approval:** Sequence may move work earlier. The alternative, only ever later, protects
  hand-set dates but makes a shorter lag do nothing.
- **A storey still appears all at once,** because elements have one install date and no duration.
  Sequencing the groups inside a storey helps. Spreading work over days is PHASE-06.
- **Same-named storeys in two buildings** become one group under Group by storey. Sequencing the
  imported tree directly avoids it.
- **The core step is the risky one.** Loops can now come from moving an element between groups as
  well as from linking. The comparison with every-pair linking is there to catch mistakes.
- **Not included:** durations, calendars, moving a whole bar to a new date, and the Entities
  panel's own slowness.
