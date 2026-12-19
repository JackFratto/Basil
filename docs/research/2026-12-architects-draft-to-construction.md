# Architects: from design draft to the start of construction

- Date: 2026-12-09
- Question: What should Basil 1.0 do for architects to shorten the stretch from a design draft
  to the start of construction?
- Decision it informs: what 1.0 includes, and in what order ([roadmap](../roadmap.md))
- Method: desk research (December 2026), an audit of Basil's code, and the team's earlier 4D
  research (December 2026). No interviews yet.

Basil 1.0 should read the architect's own model rather than author one. It should then put that
model on its site and in sequence, and keep both through every revision. The case rests on three
things. Architects author elsewhere. Browser and agent-native authoring is now funded and
crowded (Reported). Sequences built by hand break on every model revision (Reported). Basil
already has a 4D engine with survey-scale precision; what it lacks is the plumbing to read a real
project (Observed in code). No finding here comes from architects themselves yet, so the
interview guide below is the first next step.

## Findings

| # | Finding | Grade | Source |
|---|---|---|---|
| 1 | No source we opened measures how long architects spend between a design draft and the start of construction, or where those months go. The vision's 3 to 6 months is still an estimate. Building departments benchmark plan-review time (397 departments, April to June 2026), but the figures are for members only | Gap | [ICC, Dec 2026](https://www.iccsafe.org/building-safety-journal/bsj-hits/member-survey-on-permitting-and-development-practices-reveal-insights-on-training-permit-fees-review-speed-and-more/) |
| 2 | Construction documents are the largest phase of an architect's fee in the usual illustration: SD 15%, DD 20%, CD 40%, bidding 5%, CA 20% (design-bid-build). CD falls to 30 to 32% under CM-at-risk and design-build, and to 20% under IPD. "AIA does not prescribe" a split | Reported | [OpenExamPrep, Oct 2026](https://open-exam-prep.com/study-guides/are-pjm/budgeting-communication/fee-allocation-project-phases) |
| 3 | 74% of US architecture firms used AI in day-to-day operations in 2025 (nearly 900 firms) | Reported | [AIA Firm Survey, Nov 2026](https://www.aia.org/about-aia/press/new-aia-firm-survey-report-reveals-trends-shaping-business-architecture) |
| 4 | 48% of firm leaders are "currently engaging with AI", but only 7% of firms have a formal AI training program. Two-thirds expect to invest more in AI in 2027 | Reported | [AIA/Deltek ABI, Sep 2026](https://www.aia.org/resource-center/abi-august-2026-architecture-firm-billings-continue-decline) |
| 5 | Agent-native browser BIM authoring has launched. In Motif Design, "agents take on the routine work, the laying out, the scheduling, the drafting and documentation", and models stream "live from Revit and Rhino" (vendor) | Reported | [Motif, Sep 2026](https://motif.io/blog/we-are-building-again) |
| 6 | The other AI-native BIM startups target design and coordination: Arcol (concept design), Snaptrude (collaboration around Revit), Qonic (model validation, for contractors and quantity surveyors), Augmenta (MEP routing, alpha). None is described as targeting construction | Reported | [Barvea roundup, Mar 2026](https://barvea.com/en/blog/agentic-bim-startups-challenging-revit-2026) |
| 7 | 4D today is run by contractors and built by hand. Linking model elements to tasks is the costliest step, links "commonly break during exports, renaming, or version changes", and most stakeholders see a video | Reported | [Procore, 2026](https://www.procore.com/en-au/library/4d-bim); [Doukari et al., 2022](https://www.frontiersin.org/journals/built-environment/articles/10.3389/fbuil.2022.998309/full) |
| 8 | Designers break a model down by element (one slab per floor) and builders by work zone and pour. Teams agree a shared location breakdown, often after both the model and the schedule exist | Reported | [Eleco, 2026](https://eleco.com/?p=41012) |
| 9 | IFC is the open exchange format. Every element carries a GlobalId, and the schema can hold schedules (`IfcWorkSchedule`, `IfcTask`) | Reported | [buildingSMART, IfcTask](https://ifc43-docs.standards.buildingsmart.org/IFC/RELEASE/IFC4x3/HTML/lexical/IfcTask.htm) |
| 10 | A Rust/WebAssembly IFC toolkit exists: ifc-lite, MPL-2.0, reading IFC2X3, IFC4, IFC4X3 and IFC5, with georeferencing support in recent releases (v16.0.0, 7 Dec 2026). Its performance claims are the maintainers'. Only `ifc-lite-core` is confirmed as a published crate | Reported | [ifc-lite](https://github.com/LTplus-AG/ifc-lite) |
| 11 | AI plan review is in use or on trial at named US agencies, including Austin and LA County (Archistar), Honolulu (CivCheck), and Laguna Beach and Buena Park (CrossBeam). The tools flag issues and people decide. Honolulu reports residential review about 60% faster (as relayed by a vendor) | Reported | [CrossBeam guide, checked Oct 2026](https://www.crossbeam-permits.com/ai-plan-review-buyers-guide) (vendor); [Pirros, Nov 2026](https://www.pirros.com/blog/ai-plan-review) (vendor) |
| 12 | In Basil today, geometry is boxes only (`Geometry::Box`). Nothing can be saved or loaded, although `Scene` and `Entity` already serialize. There is no import or export, links are finish-to-start with a lag, there is no terrain, and input handles a single pointer. The agent surface is a draft plan, and the conformance fixtures cover only the camera | Observed | `crates/basil-core/src/scene.rs`, `apps/viewer/src/app.rs`, `crates/basil-web/src/input.rs`, `conformance/fixtures/` |
| 13 | The f64 core holds survey precision: CAM-017 (camera at 10^7 m) and REN-003 (rendering at 5×10^6 m) | Observed | `docs/invariants.md` |
| 14 | Architects author in their own tools, and authoring is crowded and funded (findings 5, 6). Basil gains more by reading their model than by competing to author it | Inferred | Findings 5, 6, 9 |
| 15 | Designs change weekly through design development and construction documents. So anything an architect sets up in Basil (groups, sequence) must survive a re-import, keyed on GlobalId. Otherwise the link decay contractors suffer (finding 7) hits architects too | Inferred | Findings 7, 9 |
| 16 | No architect has been interviewed for this note. Every finding about what architects need is Reported or Inferred | Gap | |

## Opportunities

The outcome, from the [vision](../vision.md): an architect gets from a design draft to the
start of construction faster.

1. **"Let me see my building on its site, in sequence, without a specialist."**
   - Ideas: open an IFC export in the browser, place it on terrain from survey data, group by
     storey and type, sequence it and play it.
   - Riskiest assumption: architects will bring their own IFC into a new tool to see site and
     sequence. Test: five architects each open their own export in a 30-minute session; count
     who gets to playback, and note what they ask for.
2. **"Every revision breaks whatever I set up."**
   - Ideas: re-import keyed on GlobalId, keeping groups and links, with a report of what is
     new, changed or gone.
   - Riskiest assumption: GlobalIds stay stable across exports from Revit and ArchiCAD. Test:
     export the same project twice, a week apart, and compare the GlobalIds.
3. **"Setting up phasing is tedious. I'd rather describe it."**
   - Ideas: the agent command surface (MCP), grouping by storey, type and system automatically,
     and a model that proposes a sequence the architect can undo.
   - Riskiest assumption: a model can propose a credible first sequence from IFC storeys and
     types. Test: three real models; an architect rates each proposed sequence.
4. **"Clients and contractors want to see the plan, so I send renders or a video."**
   - Ideas: a read-only link to a saved project that opens on a phone.
   - Riskiest assumption: people open a link rather than ask for a video. Test: send links
     during the pilot and count opens.
5. **"Each permit correction round costs weeks."**
   - Ideas: an agent pre-checks the model for completeness before submittal.
   - Riskiest assumption: architects would run a pre-check in Basil rather than in the tool
     their city uses (finding 11). Test: ask in interviews. This is after 1.0.

Recommended for 1.0: opportunities 1 to 4. The [roadmap](../roadmap.md) turns them into epics.

## What only real users can answer

- Where did the weeks go on your last project between design development and the start of
  construction?
- When did a contractor first see your model, and what did they ask for?
- Have you had to show phasing or sequence? How (renders, video, markups)? Who was it for?
- What site data did you receive (format, coordinate system)? Were there site surprises?
- What do you model in, and have you exported IFC? What broke?
- If one task in that stretch could go to an AI agent, which would it be?

Interview guide, 30 minutes. Ask about the last real project, not hypotheticals, and don't
show Basil until the end. Then ask for an IFC export of a real or sample project to use as test
data. Opportunity 2's GlobalId test needs two exports of the same project.

## Sources

- [AIA, New AIA Firm Survey Report (press release)](https://www.aia.org/about-aia/press/new-aia-firm-survey-report-reveals-trends-shaping-business-architecture), 9 Nov 2026
- [AIA, ABI August 2026](https://www.aia.org/resource-center/abi-august-2026-architecture-firm-billings-continue-decline), 23 Sep 2026
- [ICC, 2026 Member Survey on Permitting and Development Practices](https://www.iccsafe.org/building-safety-journal/bsj-hits/member-survey-on-permitting-and-development-practices-reveal-insights-on-training-permit-fees-review-speed-and-more/), 1 Dec 2026
- [OpenExamPrep, Fee Allocation Across Project Phases](https://open-exam-prep.com/study-guides/are-pjm/budgeting-communication/fee-allocation-project-phases), Oct 2026
- [Motif, Introducing Motif Design](https://motif.io/blog/we-are-building-again), 9 Sep 2026
- [Barvea, Agentic BIM startups](https://barvea.com/en/blog/agentic-bim-startups-challenging-revit-2026), 22 Mar 2026
- [Procore, 4D BIM](https://www.procore.com/en-au/library/4d-bim), 2026
- [Doukari, Seck & Greenwood, Frontiers in Built Environment](https://www.frontiersin.org/journals/built-environment/articles/10.3389/fbuil.2022.998309/full), 2022
- [Eleco, BIM implementation](https://eleco.com/?p=41012), 2026
- [buildingSMART, IFC 4.3 IfcTask](https://ifc43-docs.standards.buildingsmart.org/IFC/RELEASE/IFC4x3/HTML/lexical/IfcTask.htm)
- [LTplus-AG, ifc-lite](https://github.com/LTplus-AG/ifc-lite), v16.0.0, 7 Dec 2026
- [CrossBeam, AI plan review buyer's guide](https://www.crossbeam-permits.com/ai-plan-review-buyers-guide), facts checked 30 Oct 2026 (vendor)
- [Pirros, AI plan review](https://www.pirros.com/blog/ai-plan-review), 10 Nov 2026 (vendor)
