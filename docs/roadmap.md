# Roadmap to 1.0

- Status: Living. Our current best guess at the goal; change it by pull request, and a person
  approves changes to what 1.0 promises ([how we work](how-we-work.md))
- Evidence: [Architects: from design draft to the start of construction](research/2026-12-architects-draft-to-construction.md)

The [vision](vision.md) spans the first layout through installation planning. A team can
start in the viewer with Draw and Insert, or bring in an existing building. In both cases
the goal is to see architecture, structure, plumbing and electrical work together,
try alternatives and check the order of work.

**Lead demo.** [Move a café counter](plans/active/cafe-coordination.md). Start with
the existing viewer, then add editable pipe and cable routes. Each collaborator
can edit directly or connect their own agent. Basil flags broken connections.
The connected agent automatically proposes a repair for the person to accept,
modify or decline. Verify the same issue can be resolved manually without AI.
Repeat on a house before taking on larger buildings.

The seven release checks below cover the IFC workflow. The café plan proposes a
further check for layout and trade coordination, pending review for 1.0.

## What 1.0 promises

Demonstrate each of these on a real project:

1. **Open.** An IFC4 export from Revit or ArchiCAD opens in the browser with real geometry.
   Every element keeps its GlobalId, name, type, storey and properties.
2. **Keep.** A project saves to a file and reopens with the same scene: entities, groups,
   systems, dates and links.
3. **Place.** The model sits on terrain from survey data, at its true coordinates, with the
   precision CAM-017 and REN-003 already guarantee, lit by the sun for that place and date.
4. **Phase.** A team member groups the model by storey, type or system and sequences it, in
   minutes and with undo, and the schedule logic holds (SCH-001 to SCH-005). The phases print as
   drawings to scale (DRW-001 to DRW-003).
5. **Delegate.** An MCP client does step 4 through the same commands, and undo reverts what it
   did.
6. **Revise.** A revised IFC re-imports. For elements whose GlobalId is unchanged, groups and
   links survive, and a report lists what is new, changed or gone.
7. **Share.** A link opens the saved project read-only in a browser, phones included.

Detailed component modeling stays outside Basil. The MVP uses existing parts and
project assets. A curated asset library can be reconsidered after the MVP. Each
collaborator brings their own optional agent. A shared agent is outside the MVP.

Checking whether a known connection has broken is separate from finding arbitrary
collisions between solids. The team can inspect fit visually.
1.0 excludes automated clash detection, engineering calculations, construction documents (phase
drawings can go in them, but details and door schedules stay in the architect's own tool), full CPM
(start-to-start links, calendars, resources), P6 or MS Project import, permit and code checks,
real-time co-editing, and point clouds.

## Epics

```mermaid
graph LR
  USR[Study project teams] -.-> SITE
  USR -.-> PHASE
  FAC[Factory groundwork] --> IFC
  MESH[Mesh geometry] --> IFC[Open the project model]
  MESH --> SITE[Put it on its site]
  SAVE[Projects that persist] --> SITE
  SAVE --> IFC
  IFC -.-> PHASE[Phase it]
  SAVE --> AGENT[Let a model do the work]
  PHASE --> AGENT
  SAVE --> SHARE[Share a live link]
```

Solid arrows mean the later epic needs some of the earlier one's work. Dotted arrows mean the
earlier epic informs or improves the later one without blocking it: interviews can reorder
SITE and PHASE, and PHASE works on the sample project before IFC storeys arrive. The tasks, and
the task-level path to 1.0, are in the [backlog](backlog/README.md#the-path-to-10).

| Epic | What the team gets | Promise | First step |
|---|---|---|---|
| [USR](backlog/users.md) Study project teams | Evidence about layout, fit and sequence | All | Interview architects and observe a café review with trades |
| [LAYOUT](backlog/layout.md) Assemble a building | Place components and sketch services manually or by agent | Proposed | Build the café sample and replay the counter move |
| [FAC](backlog/factory.md) Factory groundwork | Agents can work faster and more safely | All | Require CI before merging (FAC-01). Architecture and license checks landed in #5 |
| [MESH](backlog/mesh.md) Mesh geometry | Meshes are drawn and outlined, picked, moved, snapped and saved. It is the long pole: IFC and terrain draw through it | 1, 3 | Draw meshes on blackprints |
| [SAVE](backlog/save.md) Projects that persist | Work that survives a reload | 2 | Autosave to browser storage |
| [IFC](backlog/ifc.md) Open the project model | Their own building | 1, 6 | A file's building parts become elements, with their shapes, storeys and properties. The viewer opens or imports one. Next, keep where it is on the map, and take in a revision |
| [SITE](backlog/site.md) Put it on its site | The building on its land | 3 | Store the project's location, then light it with the real sun. Terrain waits on the first input (the [terrain plan](plans/active/terrain-and-survey.md)) |
| [PHASE](backlog/phase.md) Phase it | A sequence in minutes | 4 | Groups are sequenced lowest first, regrouped by type, system or storey, colored by phase, and issued as phase drawings. Next, show the drawings to architects (PHASE-13) and watch architects do it on their own models (USR-04) |
| [AGENT](backlog/agent.md) Let a model do the work | Describe it; a model does it | 5 | An agent can look at the open project and propose changes to it. Next, plan how to measure it on real buildings (AGENT-08), the last step of the [approved plan](plans/active/agent-command-surface.md) |
| [SHARE](backlog/share.md) Share a live link | A link instead of a video | 7 | Read-only mode, and touch input |

Every task and plan names the epic it serves. When work keeps landing outside these epics, the
roadmap is missing one: add it here in a pull request.

## Order

**First IFC demonstration.** An architect opens a two-storey IFC4 in the browser, selects the
building, sequences its storeys, plays it, then saves and reopens the same sequence. Use the
imported tree directly. Measure time to playback and where people need help. This tests the
[first research opportunity](research/2026-12-architects-draft-to-construction.md#opportunities)
before committing to more controls.

**First revision.** Test GlobalId overlap on paired exports as soon as they are available.
Once the first demonstration works, show what changed on a revised export, apply it, check
that the architect's work survived and undo it. A matching ID alone cannot prove this.

**Release review.** Use the interviews and first sessions to order real site placement,
delegated phasing and phone sharing. Run the week-long pilot with three architects once
they can share their work. Record evidence for all seven promises and resolve whether
the café check belongs in 1.0 before calling it done.

The [backlog](backlog/README.md#waves) lists the next tasks and what to demonstrate at each step.

After 1.0, the research points to: help with construction documents, model pre-checks before
permit submittal, P6 export for the contractor, and clash detection.
