# Open a real building

- Status: Approved by Nick on 2026-12-24, with its four new invariants
- Owner: Nick with Claude
- Epic: [IFC](../../backlog/ifc.md), with [MESH](../../backlog/mesh.md) (promises 1 and 6)
- Links: [ADR 0009](../../decisions/0009-read-ifc-with-ifc-lite.md),
  [ADR 0012](../../decisions/0012-meshes-in-entities.md) (accepted),
  [mesh plan](mesh-geometry.md), [roadmap](../../roadmap.md)

## Goal

An architect picks an IFC file and sees their own building in Basil: walls with their doorways,
stairs, roofs and windows, in the paper style, grouped by storey. They design in it like anything
else in Basil. They can also import a file into the project they already have, such as an
engineer's model or a stair. When the design changes, they open the new export, review what
changed, and keep their moves, dates and links.

It covers every open IFC task (IFC-06 to IFC-13) and what they need: MESH-04, MESH-05, MESH-10,
SAVE-03 and SITE-02. Steps 1 to 6 are pull request #26, which opens and imports files. Steps 7 to 9
follow in their own (Nick, 2026-12-24).

Done when, in Chrome:

1. Opening the two-storey model shows both walls. Clicking one shows its storey and properties,
   and its bounds match the documented values to within 1 mm.
2. A ray through a wall's window opening doesn't hit the wall, even with the wall turned to an
   odd angle.
3. Every product in the file is accounted for: shown, without a shape, or failed with a reason.
4. A cancelled, broken or empty file leaves the project, view and undo history as they were. The
   next try works without a reload.
5. While a 5,000-wall file is read, the viewer still orbits, with no main-thread stall over
   200 ms. Placing the finished model stalls it for 2 s at most.
6. Orbiting 20,000 mesh elements holds a 95th percentile frame time of 33.34 ms or less.
7. Applying a revision keeps dates, links and hand-made moves on surviving elements. One undo
   restores the project exactly, and re-importing the same file changes nothing.

## Research

A throwaway spike on 2026-12-24 ran `ifc-lite-geometry` 33.0.0, matching the parser version the
tree already uses, on a Ryzen 7 9700X.

- **Shapes come back exact.** Dividing out a product's placement gives its own axes: a wall turned
  to an odd angle measures 4.0000 × 0.2000 × 3.0000 m. This settles the mesh plan's open question
  about rotation.
- **Openings need a separate call.** `process_element`, which IFC-01's spike used, leaves doorways
  filled. None of the four sample files checked has an opening, so the tests need a new one.
- **Openings are what costs time.** Reading generated walls, each with one window opening:

  | Walls | File | Native time | Triangles | Different shapes |
  |---|---|---|---|---|
  | 1,000 | 0.9 MB | 0.4 s | 32,000 | 5 |
  | 5,000 | 4.7 MB | 2.0 s (2.5 s in a Chrome worker) | 160,000 | 5 |
  | 20,000 | 19.4 MB | 8.0 s | 640,000 | 5 |

  IFC-07 calls for a worker above 2 s, so IFC-09 is needed from the start. These walls repeat far
  more than a real building's parts do. In the bridge sample, 48 products have 23 different shapes.
- **A worker needs no hand-written JavaScript.** Trunk builds a second Rust binary and generates
  its loader. It came to 3.2 MB of WASM, 1.27 MB compressed, separate from the viewer.
- **Georeferencing has a trap.** The samples' `IfcMapConversion` scale is 0.001 because their
  lengths are millimetres. Applied to lengths already in metres, it shrinks the building a
  thousandfold.
- **Outlines are slow on the CPU.** `FrameData::from_engine` took 18 to 48 ms for 20,000 boxes
  ([mesh plan](mesh-geometry.md)), so meshes need that plan's GPU outlines.
- **Different shapes need merging.** Measured on 2026-12-24 after step 1, before outlines: Chrome
  158, 1920 × 1080, RTX 3070, 20,000 elements of 32 triangles, median of 20 frames.

  | Elements | Building `FrameData` | Submitting, Inspect | Submitting, Render |
  |---|---|---|---|
  | Boxes | 18 ms | 0.4 ms | 0.4 ms |
  | Meshes of 5 shapes | 18 ms | 0.4 ms | 0.4 ms |
  | Meshes of 20,000 shapes | 20 ms | 52 ms | 102 ms |
  | The same, merged into shared buffers | 20 ms | 2.4 ms | 2.5 ms |
  | Merged, 4,000 shapes, a tenth of them glass | 20 ms | 7.4 ms | 7.4 ms |

  Repeats cost nothing extra, but one draw for each different shape misses the 33.34 ms budget by
  itself. So the fallback in step 3 is needed, and it comes before step 2, because outlines will
  use the same buffers. Glass is not merged, since it is blended in order of distance.
- **The frame budget holds.** Measured on 2026-12-24 after steps 2 and 3 with
  `crates/basil-wasm/tests/orbit.rs`, on the same computer (Chrome 158.0.8127.108): 20,000
  elements of 32 triangles (640,000 in all), a fiftieth of them glass. Each time is the worst of
  Wireframe, Inspect and Render over 30-second orbits, three for each mode, or one with everything
  selected.

  | Elements | Frame, median | Frame, 95th percentile | Building `FrameData`, 95th | Submitting, 95th |
  |---|---|---|---|---|
  | 40 shapes | 17.6 ms | 18.2 ms | 3.0 ms | 3.2 ms |
  | 16,000 shapes | 17.6 ms | 18.2 ms | 3.0 ms | 6.3 ms |
  | 16,000 shapes, all selected | 23.5 ms | 24.9 ms | 17.3 ms | 7.3 ms |

  Selecting everything keeps the frame in budget, but building takes longer than the mesh plan's
  8 ms. A slower graphics card was not measured.
- **Nested parts already work.** `spatial_structure` puts a roof's slabs in the same group as the
  roof.

- **All 18 building and infrastructure files in buildingSMART's Simple-Scene samples import** in
  30 ms or less each, with every product accounted for and none failed.
- **Real exports import in 0.2 to 1.4 s.** Measured on 2026-12-24 on the same computer, before and
  after the reader was made faster:

  | File | Size | Elements | Before | Now | In Chrome, before | Now |
  |---|---|---|---|---|---|---|
  | Office, ArchiCAD 22 | 12 MB | 2,243 | 2.3 s | 0.9 s | 3.2 s | 1.2 s |
  | Clinic, Revit | 13 MB | 2,855 | 0.5 s | 0.3 s | 0.7 s | 0.4 s |
  | Clinic structure, Revit | 19 MB | 1,078 | 0.5 s | 0.2 s | | |
  | Clinic HVAC, Revit | 27 MB | 3,967 | 0.9 s | 0.6 s | 1.0 s | 0.6 s |
  | House, ArchiCAD 25 | 74 MB | 3,614 | 2.2 s | 1.4 s | 2.8 s | 1.7 s |
  | 5,000 generated walls | 5 MB | 5,000 | 1.9 s | 0.1 s | | |
  | 20,000 generated walls | 19 MB | 20,000 | 7.5 s | 0.4 s | | |

  It now goes through the file once, reads each part in its own axes, where openings are quick to
  cut, and reads parts that say the same only once. The first five files are from buildingSMART's
  [Community Sample Test Files](https://github.com/buildingsmart-community/Community-Sample-Test-Files)
  (IFC2X3, CC BY 4.0) and aren't in this repository: `1807_EP_AR_v18` (© Esplan), the Medical-Dental
  Clinic (BSI, 2020) and `Molio_with_URIs`. A new reader can be compared with an old one on them.
- **What the real files showed.** Every product is accounted for. Step 6 handled these:
  - The house has 91 walls with a centre line and no body. They now count as without a shape, not
    as failed.
  - Two parts were reported as incomplete in the geometry library's own words. Their shapes are
    right, so they aren't reported.
  - Revit winds some faces of ceilings and other solids backwards. They now face out, except on
    461 steel joists whose pieces touch along their edges. Basil draws both sides of a solid mesh,
    so this only shows on a ghost.

### Approaches to reading a large file

| Approach | For | Against |
|---|---|---|
| **A. A worker with its own WASM (recommended)** | The page stays live. Cancel really stops it. A crash on a bad file can't take unsaved work with it. Only people who open an IFC download the reader | A second binary, and the result has to be sent across |
| B. Small batches on the page | No second binary | The viewer's download grows by about 3 MB for everyone. One slow product still stalls the page, and a crash loses the project |
| C. A server or command-line converter | Fastest | Files leave the browser, or people install something |

## Decisions to approve

1. **Read in a worker (approach A).** IFC-09 stops being conditional.
   *To reverse:* the reader stays a plain function on bytes, so it can move back.
2. **Open starts a project; Import adds to the one you have,** as one undo step. The backlog only
   has Open. Import is what lets people design around a file they brought.
   *To reverse:* remove the menu item. Imported elements stay ordinary entities.
3. **A building keeps its own axes, and the project stores where it is.** Its location is
   eastings, northings, height, rotation and coordinate system. IFC-08 asked for elements at map
   coordinates, which would leave a building turned 60° to the drawing grid, as the sample house
   is. Survey coordinates are worked out from the location when shown.
   *To reverse:* the stored location holds everything needed to move the elements.
4. **One entity per product, in one color.** It takes the color of its largest surface, so a
   window's frame and glass share one.
   *To reverse:* split products by material in a later import.
5. **Files are written as version 2, with each different shape stored once.** Version 1 still
   opens. The worker sends its result in the same form. An older build refuses version 2 rather
   than misreading it. This brings forward the change ADR 0012 left until a file passed 50 MB.
   *To reverse:* a new version, keeping a reader for this one.
6. **Each imported element remembers what the file said:** the project's and element's GlobalIds,
   its placement, name, type and group, and a digest of its shape and properties. That tells the
   architect's edits from the file's.
   *To reverse:* the record is optional. Without it, an element is no longer updated from a file.

### What a revision does (IFC-11)

| Case | Result |
|---|---|
| Shape or file properties changed | Take the new ones. List any property edited in Basil that this replaces |
| Moved in the file only | Take the new position |
| Moved in Basil only | Keep the person's position |
| Moved in both | Keep the person's, and list it to check |
| Name, type or group | Take the file's, unless changed in Basil |
| Dates and links | Always keep |
| New element | Add it to its storey, on the date its storey starts, with no links. List it |
| Gone from the file | Remove it. List each link that goes with it. Other dates stay (SCH-005) |
| Failed to convert, or its GlobalId repeats | Keep the old one, and say so. Never treat it as gone |
| Fewer than half the elements match | Before offering Apply, warn that IDs may have been reissued or that it is another building |

Elements drawn in Basil are never touched.

## New invariants

Each is a spec change. Approving this plan approves them.

| Invariant | Test | Task |
|---|---|---|
| A mesh at a 5×10^6 m offset renders like one at the origin, in every mode | Render test, as REN-003 | MESH-04 |
| Saving then loading reproduces every element, group, system, date, link and the location exactly | Property test over random scenes with shared meshes | SAVE-03 |
| Applying the file a project already has changes nothing | Property test over generated models with edits made in Basil | IFC-13 |
| Applying a revision never changes a surviving element's dates, or a link between two of them, and one undo restores the scene exactly | Property test over generated revisions | IFC-13 |

## Steps

Each step is at least one commit that passes `cargo xtask lint` and the native tests.

**Part 1: see a real building**

1. **Draw meshes (MESH-04).** Done. `basil-render`: upload each shape once, draw repeats as
   instances, in every mode, with shadows, coloring, ghosts and glass. Test: the first invariant,
   and REN-016 and REN-018 with meshes.
2. **Outline meshes (MESH-05),** after the merging in step 3. Done. The mesh plan's decision 5:
   edges prepared once and chosen in the vertex shader. Test: a flat wall shows no diagonals, a
   cylinder shows its silhouette, and nothing shimmers as the camera moves.
3. **Hold the frame budget (MESH-10).** Done. Merge shapes used once or a few times into large
   buffers, where each vertex names its element and the shader looks up that element's pose and
   color. Shapes with many repeats stay instanced. Then, once step 2 is in, measure 20,000 mostly
   different shapes as well as repeated ones.
4. **Turn products into entities (IFC-06).** Done, except the location, which comes with step 7.
   `ImportedModel` (groups, entities, location, report) goes in `basil-core`, so `basil-session`
   can use it without depending on `basil-ifc`. The reader cuts openings, skips products that
   aren't building parts (openings, grids, annotations), shares repeated shapes, and reports the
   rest, including parts that lost a piece or an opening. Test: a new sample with a turned
   wall, a door and a window; the two-storey bounds; every product reconciled; the fuzz tests.
5. **Save shapes once (SAVE-03).** Done, with the location to add to the invariant in step 7.
   `project.rs` version 2, and [ADR 0013](../../decisions/0013-write-each-shape-once.md). Test:
   the second invariant (SAVE-001), and a committed version 1 file.
6. **Open and import (IFC-07, IFC-09).** The worker, and **Open…** and **Import…** in the File
   menu, with progress, Cancel, and a summary such as "214 elements · 3 without a shape · 1
   couldn't be read". Spaces start hidden. Fix what the real files showed (Research). Test: "done
   when" 1 to 5 in Chrome. Done, with the measurements in
   [ADR 0014](../../decisions/0014-read-files-in-a-worker.md).
7. **Keep the location (SITE-02, IFC-08).** `Command::SetLocation`, saved and undoable, with its
   fields in the panel. Test: a known point of the sample house converts to its survey
   coordinates within 1 mm.

**Part 2: survive a revision**

8. **Compare and merge (IFC-10, IFC-11, IFC-13).** In `basil-session`: a report from the open
   project and a new `ImportedModel`, then the merge as one `Session::edit`. Test: the last two
   invariants, and one small case per row of the table above.
9. **Review in the viewer (IFC-12).** **Update from IFC…** lists new, changed, gone and to check.
   Picking a row shows the element. Apply or Cancel. Test: revise a saved and sequenced project in
   Chrome, apply it, undo it.

The mesh and backlog docs, the README guide and the `AGENTS.md` map change with the step they
describe.

**Size.** About 5,500 to 6,500 lines with tests and docs, an estimate. #25 added 2,516. Steps 1
to 6 are useful alone, so they merge first.

## Not in this plan

- Phase plans as 2D drawings, and meshes on blackprints (MESH-09). Imported groups show as their
  bounds on a blackprint until then.
- Other asset formats, such as glTF. `ImportedModel` is the way in for them.
- Functions that agents call. Imported elements are ordinary entities, so they will be there for
  agents to use.
- Writing IFC, matching elements whose GlobalId changed, and terrain from a file.

## Risks and open questions

- **No export from a studio we know yet** ([USR-02](../../backlog/users.md)). The published ones
  above are IFC2X3 from Revit and ArchiCAD. None is a recent IFC4 export, or two versions of one
  building, which part 2 needs.
- **GlobalIds can change** when a phase is added in Revit
  ([finding 13](../../research/2026-12-market-fit-desk-evidence.md)). The half-match warning
  catches the worst case. Matching by shape is later work.
- **Two files can share a project GlobalId,** for example when made from one template. Updating
  the wrong one should show up as few matches.
- **Curved and very detailed parts** may have many more triangles than these walls. Step 4
  records counts, and ifc-lite has a quality setting to lower.
- **Steps 1 to 3 change `basil-render`,** so agree the timing with Jack.
