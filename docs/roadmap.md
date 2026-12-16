# Roadmap to 1.0

- Status: Living. Our current best guess at the goal; change it by pull request, and a person
  approves changes to what 1.0 promises ([how we work](how-we-work.md))
- Evidence: [Architects: from design draft to the start of construction](research/2026-12-architects-draft-to-construction.md)

Basil 1.0 is for architects. An architect opens their own model, puts it on its site, phases it
(or has a model phase it), and sends a live link. When the design changes, they re-import it
without losing the sequence. Basil reads the model; it does not author one. The research found
that authoring is crowded and funded, while sequences built by hand break on every revision.

## What 1.0 promises

1.0 ships when each of these can be shown on a real architect's model:

1. **Open.** An IFC4 export from Revit or ArchiCAD opens in the browser with real geometry.
   Every element keeps its GlobalId, name, type, storey and properties.
2. **Keep.** A project saves to a file and reopens with the same scene: entities, groups,
   systems, dates and links.
3. **Place.** The model sits on terrain from survey data, at its true coordinates, with the
   precision CAM-017 and REN-003 already guarantee, lit by the sun for that place and date.
4. **Phase.** The architect groups the model by storey, type or system and sequences it, in
   minutes and with undo, and the schedule logic holds (SCH-001 to SCH-005).
5. **Delegate.** An MCP client does step 4 through the same commands, and undo reverts what it
   did.
6. **Revise.** A revised IFC re-imports. For elements whose GlobalId is unchanged, groups and
   links survive, and a report lists what is new, changed or gone.
7. **Share.** A link opens the saved project read-only in a browser, phones included.

**Not in 1.0:** authoring building elements, construction documents, clash detection, full CPM
(start-to-start links, calendars, resources), P6 or MS Project import, permit and code checks,
real-time co-editing, and point clouds.

## Epics

```mermaid
graph LR
  USR[Talk to architects] -.-> SITE
  USR -.-> PHASE
  FAC[Factory groundwork] --> IFC
  MESH[Mesh geometry] --> IFC[Open the architect's model]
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

| Epic | What the architect gets | Promise | First step |
|---|---|---|---|
| [USR](backlog/users.md) Talk to architects | Evidence from real users instead of desk research | All | Five interviews (a person) |
| [FAC](backlog/factory.md) Factory groundwork | Agents can work faster and more safely | All | Require CI before merging (FAC-01). Architecture and license checks landed in #5 |
| [MESH](backlog/mesh.md) Mesh geometry | Nothing yet, but it is the long pole: IFC and terrain draw through it | 1, 3 | Plan mesh geometry |
| [SAVE](backlog/save.md) Projects that persist | Work that survives a reload | 2 | Decide the file format |
| [IFC](backlog/ifc.md) Open the architect's model | Their own building | 1, 6 | Product listing landed in #7. Check identity across exports and read storeys |
| [SITE](backlog/site.md) Put it on its site | The building on its land | 3 | Store the project's location, then light it with the real sun. Terrain waits on the first input (the [terrain plan](plans/active/terrain-and-survey.md)) |
| [PHASE](backlog/phase.md) Phase it | A sequence in minutes | 4 | Decide how to link storeys, then test the action on the sample |
| [AGENT](backlog/agent.md) Let a model do the work | Describe it; a model does it | 5 | Approve the [agent command surface plan](plans/active/agent-command-surface.md) |
| [SHARE](backlog/share.md) Share a live link | A link instead of a video | 7 | Read-only mode, and touch input |

Every task and plan names the epic it serves. When work keeps landing outside these epics, the
roadmap is missing one: add it here in a pull request.

## Order

**First demonstration.** An architect opens a two-storey IFC4 in the browser, selects the
building, sequences its storeys, plays it, then saves and reopens the same sequence. Use the
imported tree directly. Measure time to playback and where people need help. This tests the
[first research opportunity](research/2026-12-architects-draft-to-construction.md#opportunities)
before committing to more controls.

**First revision.** Test GlobalId overlap on paired exports as soon as they are available.
Once the first demonstration works, show what changed on a revised export, apply it, check
that the architect's work survived and undo it. A matching ID alone cannot prove this.

**Complete 1.0.** Use the interviews and first sessions to order real site placement,
delegated phasing and phone sharing. Run the week-long pilot with three architects once
they can share their work. Record evidence for all seven promises before calling 1.0 done.

The [backlog](backlog/README.md#waves) lists the next tasks and what to demonstrate at each step.

After 1.0, the research points to: help with construction documents, model pre-checks before
permit submittal, P6 export for the contractor, and clash detection.
