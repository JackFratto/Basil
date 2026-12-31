# Phase drawings

- Status: Approved (Nick approved the direction and its plans in advance on 2026-12-25, to review
  the result)
- Owner: Claude, directed by Nick
- Epic: PHASE
- Links: PHASE-09 to PHASE-14 in the [backlog](../../backlog/phase.md),
  [ADR 0016](../../decisions/0016-write-drawings-ourselves.md)

## Goal

An architect who has sequenced a building in Basil gets a set of phase drawings from it without
drawing anything: a cover with the program, a picture of every phase, and one sheet per phase with
its plans, quantities and notes, all to scale. It leaves Basil as a PDF to issue, a DXF to work on
in CAD and a table for the estimate. An agent can make the same set.

Checks:

- DRW-001: every element that goes in or comes out during a phase is on that phase's sheet, once.
- DRW-002: a plan is to scale, and its DXF is at the model's own coordinates.
- DRW-003: making drawings changes nothing in the project.
- A project's title block and its phases' notes save, reopen and undo.
- In Chrome, someone opens the drawings, writes a note, and downloads the PDF.

## Research

**What the sheets show in practice.** Four sources, all read on 2026-12-25:

| Source | What is on it |
|---|---|
| [Tenter House phasing diagrams](https://democracy.cityoflondon.gov.uk/documents/s209967/APPENDIX%20E%20Proposed%20Construction%20Stages%20Plan%201.pdf), David Walker Architects, May 2024 (one A3 sheet) | Four small axonometrics, one per phase, each phase in its own color with what exists in grey. Callouts say what to demolish, what to build, where the hoarding goes and which street closes. The title block has project, client, architect, number, status and revision |
| [Pierce Hall renovation, Exhibit G](https://pdc.ucr.edu/media/481/download), UC Riverside (pages 1 and 4 seen, 2 to 4 read) | A plan of every floor per phase at 1/32" = 1'-0". Most of the ink is notes: temporary barricades, which corridor and elevator stay open, escape routes as arrows. The logistics page has a key for fence, gates, crane and laydown |
| [The phasing plan is the project](https://www.high-profile.com/the-phasing-plan-is-the-project-construction-sequencing-in-active-healthcare-facilities/), High-Profile, May 2026 (one project manager's opinion) | "Diagrammatic phasing plans for every phase of construction" in the construction documents, with construction boundaries and the shut-downs that utility tie-ins need. Clinical staff approve them |
| [Revit phase filters](https://help.autodesk.com/cloudhelp/2023/ENU/RevitLT-DocumentPresent/files/GUID-DB104358-4D5A-494E-ACAE-BB8B4E72E572.htm), Autodesk | The four statuses architects know: new, existing, demolished, temporary |

**What it takes elsewhere.** [Revit's phasing workflow](https://help.autodesk.com/cloudhelp/2023/ENU/Revit-DocumentPresent/files/GUID-BFB8B3D4-6BFB-429B-AF94-7731D9FBCC1F.htm)
is to copy each view for each phase, then set a phase and a phase filter on every copy. Its
[phases](https://help.autodesk.com/cloudhelp/2023/ENU/Revit-DocumentPresent/files/GUID-BDCE1B94-58D0-401B-863B-2708D36D54EA.htm)
have an order and no dates. [Navisworks TimeLiner](https://help.autodesk.com/cloudhelp/2015/ENU/Navisworks/files/GUID-D67C4C58-153B-4653-B3A1-D694ECAF002A.htm)
has the dates, and exports pictures and an animation. We found nothing on phase sheets from
SYNCHRO, which isn't proof that it has none.

**What Basil has.** Every element has a date it goes in and one it comes out, so new, existing,
temporary and demolished follow from the model
([`Lifespan`](../../../crates/basil-core/src/time.rs)). `Scene::phases` says which groups are the
phases. The blackprint draws one group in plan and elevation as the hull of its corners, only on
screen.

**Choices.**

- *A set, made from the model.* Not a drawing editor: nobody arranges views or keeps them up to
  date. The cost is less control over a sheet, so the DXF is there for people who want their own.
- *Pages are described once and written three ways* (SVG on screen, PDF and DXF), so the PDF
  can't differ from the preview, and an agent without a browser makes the same file
  ([ADR 0016](../../decisions/0016-write-drawings-ourselves.md)).
- *Plans are cut 1.2 m above the floor*, and drawn as lines. Axonometrics are pictures, because
  hiding what is behind something is simple in pixels and not in lines.
- *Status is never only a color.* Demolished work is dashed and hatched, and temporary work has
  its own hatch, so a black and white print still reads.

## Steps

1. **Notes and the title block in the project.** `Group::note` and `Scene::info`, a
   `SetProjectInfo` command, and file version 4. Files: `basil-core/src/{scene,engine}.rs`,
   `basil-session/src/{lib,project}.rs`. Test: they save, reopen and undo, and version 3 opens.
2. **What happens in each phase.** `drawings/steps.rs`: phases (or months, or weeks) in order,
   with each element's status in each. Test: DRW-001.
3. **Outlines.** `drawings/outline.rs`: a shape cut at a height, and what is seen below the cut,
   for boxes and meshes alike. Test: an L-shaped wall cuts to an L with the right area.
4. **Plans and axonometrics.** `drawings/{plan,axo}.rs`: floors found from where walls stand,
   line weights by status, the work area, keynotes, crane reach and room names. Test: DRW-002.
5. **Sheets.** `drawings/sheet/`: cover, storyboard, and a sheet per phase with plans, picture,
   quantities, notes, legend and title block, on metric or US paper and scales. Removal can have
   sheets of its own. Test: each change is still counted once.
6. **Files.** `drawings/{svg,pdf,dxf,table}.rs`. Test: each parses, and names from a file can't
   break out of any of them.
7. **In the viewer.** A Drawings window: the sheets, a preview, the notes and title block, what
   to check before issuing, and downloads. Test: Chrome opens it, writes a note and downloads.
8. **For agents.** A `drawings` tool in `basil mcp` writes the PDF and says what is on each
   sheet. Test: the tool writes a PDF and never replaces a file.
9. **A renovation sample**, since the three-storey one has nothing existing or demolished.
10. **What the architect already said.** An IFC file marks elements as existing, new, temporary or
    to be demolished. Import keeps that as dates, Sequence moves a storey's removals with its new
    work, and playback starts a day before the first removal, so it can be seen. Tests:
    `a_renovation_says_what_is_there_and_what_comes_out`, `removals_move_with_their_storey`.

## Risks and open questions

- **Nobody has asked an architect yet.** The features rest on published sheets, not on interviews.
  Show the set to the architects in USR-01 before adding more.
- **A phase is a group, and groups overlap in time.** Finishes on Level 1 go in while Level 2 is
  framed. The sheet then shows the other work as "also under way", and the checks say which phases
  overlap. Drawing by month avoids it.
- **Demolition isn't in the install logic.** Sequence moves it with its storey, but a link moves
  install dates only, so a later delay leaves it behind. The checks point out new work that goes in
  before what stands in its place comes out.
- **Revit's demolition hasn't been tried with a real export.** On 2026-12-30, four public Revit
  exports with existing elements came in right. Revit writes `Phase Created`, not the standard's
  `Status`, unless someone maps it
  ([revit-ifc #250](https://github.com/Autodesk/revit-ifc/issues/250)). None had anything
  demolished, and [its exporter](https://github.com/Autodesk/revit-ifc/blob/master/Source/Revit.IFC.Export/Utility/ElementFilteringUtil.cs)
  leaves out what comes out in the exported phase, so a set may need two exports (PHASE-12).
  Phases with other names, or in other languages, come in as new.
- **The PDF uses Helvetica**, which has the letters of Western Europe only. The checks say so when
  a name needs others. To reverse the choice, embed a font.
- The roadmap leaves construction documents out of 1.0. These are phasing diagrams that can go in
  them. Details, schedules of doors and the rest stay out.
