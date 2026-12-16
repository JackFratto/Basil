# What published evidence says about the 20 pilot questions

- Date: 2026-12-15
- Question: Before any interview, what do published data and practitioners' own accounts say
  about the 20 questions in the [pilot interview guide](2026-12-market-fit-interviews.md)?
- Decision it informs: which questions the USR-01 interviews must answer because nothing
  published does, which follow-ups to add, and whether the opportunity ranking should change
  before the first interview.
- Method: desk research on 15 December 2026, covering trade press, surveys, contract guidance,
  vendor documentation, one peer-reviewed survey and practitioner forums (AIA Community Hub,
  BiggerPockets, and the issue tracker of Autodesk's Revit IFC exporter). Reddit could not be
  reached. Autodesk's forums, Graphisoft's community, Capterra, Fiverr and Upwork refused
  automated reads (see [Sources](#sources)). Forum posts are graded Reported, not Observed,
  because we cannot verify who wrote them and they were not answering our questions. No
  interviews.

Published sources give context for 16 of the 20 questions. None of them answers a question
for a real project: the hours, the money and the buyer still have to come from interviews.
Three findings are new. In occupied healthcare renovations the architect, not the contractor,
draws the order of work, as 2D phasing diagrams in the construction documents (Reported, one
firm). Contractors' BIM specialists make most 4D models, mostly to communicate with clients,
and designers prefer coarse weekly steps (Reported, a survey of 61 people, 2019). And
Revit gives elements new IFC GlobalIds when a new phase is created, which threatens re-import
keyed on GlobalId (Reported by a user in an open issue on Autodesk's exporter). Everything here is
Reported, Inferred or Gap, so the interviews remain the first next step.

## Question by question

| # | What published evidence suggests | Best grade | Findings |
|---|---|---|---|
| 1 | The months that vary are spent in design, permit review and financing. After the permit, US housing starts in 1.4 to 2.4 months. No source counts staff hours | Reported. Hours: Gap | 1–3, 5 |
| 2 | Money clears most owner delays: contractors attribute postponements to funding (37%) and financing (34%). Permit approval is the other gate | Reported | 1, 4 |
| 3 | In occupied renovations the architect draws the phasing during construction documents, for infection control and life safety. Elsewhere 4D mostly serves client communication | Reported | 6, 8 |
| 4 | For 4D, the contractor's BIM or VDC staff. For renovation phasing diagrams, the architect, and the contractor refines them | Reported | 6–8 |
| 5 | No source | Gap | |
| 6 | Diagrammatic 2D phasing plans in the construction documents. From contractors, a 4D slider, a video or a PDF flipbook | Reported | 6, 7 |
| 7 | One account: the contractor layered constructability notes on the architect's phasing plan before mobilizing, and clinical staff approved it | Reported | 6 |
| 8 | Linking schedule items to model elements by hand, again whenever links break. Revit can issue new GlobalIds when a phase is created | Reported | 7, 13, 16 |
| 9 | No source measures hours per update | Gap | 16 |
| 10 | No source | Gap | |
| 11 | Architects hand over the native model under a signed release. No source gives the shares of native files, IFC and PDF | Reported. Shares: Gap | 11, 15 |
| 12 | Revit's IFC export can change GlobalIds, and it forces a single site and building above the storeys. How often receivers must repair files is unknown | Reported. Rate: Gap | 13, 15 |
| 13 | Designers lean toward weekly steps for client communication. Planners want daily or hourly steps for logistics, and 95% want to split elements such as slabs | Reported | 9 |
| 14 | Only a vendor's figure of 20–25% with an unnamed source, and the site features that trigger extra permit review (critical areas, trees, septic) | Reported (weak) | 2, 23 |
| 15 | Releases, non-reliance disclaimers and the AIA's BIM exhibits. An insurer says to get legal advice first | Reported | 11, 12 |
| 16 | Version compare exists (in Revit it needs Autodesk's cloud). Whether architects use it is unknown | Reported | 14 |
| 17 | By contract, the architect redesigns to meet the budget at no charge and the owner pays for change orders. 4D upkeep sits with the contractor | Reported, Inferred | 17–19 |
| 18 | List prices only: SYNCHRO 4D starts at $4,980 a year. What a firm actually paid is unknown | Reported. Spend: Gap | 20, 22 |
| 19 | The top barriers to adopting technology are training, integration and resistance to change. Architects who skip construction software most often call it "not relevant to us" | Reported. Approval: Gap | 10, 21, 22 |
| 20 | Only the firm can answer | Gap | |

## Findings

| # | Finding | Grade | Source |
|---|---|---|---|
| 1 | Census data put the time from building permit to construction start at 1.4 months for US single-family homes and 2.4 months for buildings of 2+ units in 2025. The 2+ unit record was 2.8 months, in 2022 and 2023. Permit to completion for multifamily was 18.9 months | Reported | [CalculatedRisk, Jun 2026](https://calculatedrisk.substack.com/p/housing-starts-average-length-of); [NAHB, Sep 2026](https://eyeonhousing.org/2026/09/shorter-apartment-construction-time-in-2025/) |
| 2 | A Seattle architecture firm lists what slows permits: reviewer workload, environmentally critical areas, on-site septic ("weeks or months"), trees that need arborist reports and site-plan changes, design boards that meet monthly ("you can easily lose a month"), and incomplete submittals that "reset" the review clock. It gives no overall duration. Basis: residential work in the Puget Sound region | Reported | [Board & Vellum, Nov 2025](https://www.boardandvellum.com/blog/factors-that-impact-permit-timing/) |
| 3 | On an investor forum, posters put the time from plans to construction start at "three weeks to 14 months" depending on the jurisdiction, and two San Francisco posters at 1.5 to 2 years from submittal. An architect wrote that design changes required by planning are usually "an additional service". The thread dates from 2017 | Reported | [BiggerPockets, Jul 2017](https://www.biggerpockets.com/forums/44/topics/468213-how-long-do-plans-permits-and-approvals-take) |
| 4 | 63% of 951 US contractors said an owner postponed or canceled a project in the previous six months (surveyed November to December 2025). The reasons: funding uncertainty 37%, unavailable or expensive financing 34%, rising costs 23% | Reported | [AGC and Sage, Jan 2026](https://www.agc.org/news/2026/01/08/contractors-have-dampened-expectations-2026-apart-data-centers-and-power-projects-amid-worries-about) |
| 5 | No source we opened measures staff hours between design approval and the start of construction, or what cleared the last obstacle. We looked at AIA, AGC, Census and NAHB, the BiggerPockets and AIA forums, and Archinect search results | Gap | |
| 6 | In occupied healthcare renovations, one architecture firm provides "diagrammatic phasing plans for every phase of construction within the construction documents". They show "where construction boundaries are and what utility tie-ins may require a shut-down". The facility's clinical staff approve the plan, and then the contractor will "layer on their constructability notes". An infection control risk assessment comes before design, and interim life safety measures, which need approval from the authority having jurisdiction, "often" add phases | Reported | [High-Profile, May 2026](https://www.high-profile.com/the-phasing-plan-is-the-project-construction-sequencing-in-active-healthcare-facilities/) (a project manager at QA+M Architecture) |
| 7 | "Usually, a BIM manager or someone else in the VDC team at the general contractor" makes the 4D model. "Manually assigning schedule line items to model elements" is "labor intensive". Stakeholders see a slider, a video or "a PDF flipbook or storyboard", and an outdated model "becomes an ineffective planning" tool (vendor, reviewed by a contractor's VDC director) | Reported | [Procore, updated Sep 2026](https://www.procore.com/library/4d-bim) |
| 8 | A survey of 61 people who make 4D simulations, most working to the UK BIM Level 2 standard, found that 62.3% had used 4D, mainly to communicate with the client or between contractors and subcontractors. 70% of simulations were made by BIM technicians, coordinators or 4D specialists and 30% by project managers or planners, but 68% said planners should make them. Lead designers and engineers were 9 of the 61 respondents. Surveyed 2017 to 2018 | Reported | [Butkovic, Heesom and Oloke, ITcon, Jun 2019](https://www.itcon.org/papers/2019_14-ITcon-Butkovic.pdf) |
| 9 | In the same survey, simulations stepped weekly (41%), monthly (21%), daily or every two days (21%) or hourly (7%). Lead designers leaned toward weekly steps and saw 4D as a tool for communicating with clients. Planners preferred daily steps for construction. 95% said splitting geometry, such as a slab into pours, makes 4D more useful. The authors write that client briefings need "a low level of temporal detail with some high graphic content" | Reported | [Butkovic et al., Jun 2019](https://www.itcon.org/papers/2019_14-ITcon-Butkovic.pdf) |
| 10 | 60% of 329 AIA members surveyed used "construction management software (e.g., BlueBeam Revu, PlanGrid, Procore)". Firms that declined or dropped it said "Not relevant to us" (45%), "Cost was too high" (32%) and "Too difficult to implement" (27%). A partner or architect makes technology decisions in firms of up to 49 people, and IT staff in firms of 50 to 99 | Reported | [AIA, 2021](https://www.aia.org/sites/default/files/2024-12/21002_AIA_Tech_Culture_Report_v4_10-10-21.pdf) (commissioned by the AIA Manufacturers Council) |
| 11 | An architect in a design-build team was asked to sign off on the contractor's coordination model. Other architects replied: "When we do provide the BIM model to someone, we have them sign a release" and "Anyone requesting access should sign a release of liability for its use". They also advised pushing back if the BIM execution plan gives coordination to the trade contractor. 7 posts, May to November 2025 | Reported | [AIA Community Hub, 2025](https://communityhub.aia.org/discussion/bim-coordination-model-and-design-build) |
| 12 | Shared models "are usually accompanied by a disclaimer stating that the model cannot be relied upon". AIA E201-2022 lets one model version be a contract document, with reliance "limited to the uses identified". An insurer advises getting legal and insurance advice before signing any BIM agreement | Reported | [AIA Contract Documents, Jun 2022](https://learn.aiacontracts.com/articles/6517505-aia-contract-documents-bim-series-part-4-bim-as-a-contract-document-can-it-be-done/); [AXA XL, Feb 2023](https://axaxl.com/fast-fast-forward/articles/whats-up-docs_aias-new-bim-and-digital-practice-documents) |
| 13 | Revit derives an element's IFC GUID from its `UniqueId` and keeps it consistent between exports ("it doesn't change between exports") unless the `UniqueId` changes. An open issue on Autodesk's exporter, filed in 2018, reports that creating a new phase gives elements new GUIDs, which "break the relation to external databases". Another open issue, from 2025, says the spatial hierarchy is "hardcoded to IfcSite > IfcBuilding > IfcBuildingStorey", which rules out projects with several buildings | Reported | [The Building Coder](https://jeremytammik.github.io/tbc/a/1459_ifc_guid_uniqueid.html); [revit-ifc #65, Nov 2018](https://github.com/Autodesk/revit-ifc/issues/65); [revit-ifc #877, Jun 2025](https://github.com/Autodesk/revit-ifc/issues/877) |
| 14 | Revit's Coordination Model Changes marks objects added, modified or deleted between two versions of a linked model. It "requires an Autodesk account and access to Autodesk Construction Cloud projects", and it reads IFC from Revit 2025.1 | Reported | [Autodesk, Revit 2026 help](https://help.autodesk.com/cloudhelp/2026/ENU/Revit-Collaborate/files/GUID-E6770E4B-D5E5-4A3C-81F3-5150D88C54CE.htm) |
| 15 | No source we could open says which file passes between teams at handoff (native, IFC or PDF), or how often the receiving team repairs it. The NBS 2025 summary gives no figure for this, we found no Dodge figure, and Autodesk's and Graphisoft's forum threads refused automated reads | Gap | |
| 16 | No source measures the hours to update a 4D sequence after a design change. Navisworks' "Synchronize" updates tasks "with the latest associated data", such as start and end dates. The help page does not say that model attachments are updated. The Stanford CIFE study of 3D/4D effort (TR172) refused automated reads | Gap | [Autodesk, Navisworks help](https://help.autodesk.com/cloudhelp/2016/ENU/Navisworks/files/GUID-A7B5BC92-1455-46B9-8B9E-2C0B02AF856E.htm) |
| 17 | 600 US construction professionals (49% general contractors, 36% trades, 15% owners) said they lose more than 14 hours a week: 5.5 looking for project data, almost 5 resolving conflicts and nearly 4 dealing with mistakes and rework. They attributed 26% of rework to poor communication and 22% to poor project information (vendor-sponsored, 2018) | Reported | [Construction Dive on PlanGrid and FMI, Aug 2018](https://www.constructiondive.com/news/industry-could-be-overspending-177b-per-year-study-finds/529450/) |
| 18 | Under AIA B101-2017, if bids exceed the budget the owner may require the architect to redesign "at no additional charge". Under B103, further revisions are "paid as additional services". During construction "only the parties to the agreement", the owner and contractor, may approve changes to cost or time, and the owner-architect agreement should pay the architect's time on changes | Reported | [AIA, Mar 2019](https://www.aia.org/resource-center/what-architects-obligation-design-budget); [AIA Best Practices (Schinnerer)](https://www.aia.org/sites/default/files/2025-12/AIA_BestPractices_Ano-dramaapproachtochangesandchange.pdf) |
| 19 | Three firms absorb different parts of the cost. The architect absorbs redesign up to the budget, the contractor maintains the 4D links, and the owner carries delay and financing. The firm that pays for sequence upkeep is usually not the architect | Inferred | Findings 4, 7, 18 |
| 20 | SYNCHRO 4D lists at "$4,980.00 USD" for a "12-month Virtuoso subscription" with "1 license". A 4D outsourcing vendor asks for "a coordinated 3D BIM model and a construction timeline", or builds the model from 2D drawings, and lists architects among its clients. It publishes no prices | Reported | [Bentley, checked Dec 2026](https://www.bentley.com/software/synchro-4d); [HitechDigital, checked Dec 2026](https://www.hitechdigital.com/construction-sequencing-and-scheduling) (vendor) |
| 21 | 417 managers who decide or influence technology purchases, in 8 countries (11% from architecture), named their barriers to adoption. Lack of training led at 32%, then integration 27%, resistance to change 26%, budget 19%, "lack of clear ROI or business case" 15% and leadership buy-in 14%. Paper persists mainly for physical signatures and approvals (46%). Surveyed in summer 2024 by Hanover Research for a vendor | Reported | [Bluebeam AEC Technology Outlook 2025](https://pages.bluebeam.com/rs/476-NKM-026/images/2410-GLOB-CN-TF-AEC-Tech-Outlook-25_en-US.pdf) |
| 22 | No source says what evidence convinced an approver to buy a phasing or 4D tool or service, or what an architecture firm spends on phasing work. Price pages for Navisworks and freelance 4D work refused automated reads | Gap | |
| 23 | A vendor of subsurface surveys says unforeseen site conditions delay "approximately 20-25% of projects". It cites an unnamed study in the Journal of Construction Engineering and Management | Reported | [Kiwa, Apr 2025](https://www.kiwa.com/ca/en-ca/insights/stories/the-ground-truth-why-understanding-underground-site-conditions-matters/) (vendor) |
| 24 | Occupied renovations, healthcare first, are the clearest case where the architect owns the order of work during design and has to revise it as the design develops. Their current deliverable is a 2D diagram | Inferred | Finding 6 |
| 25 | The variable months are in design, permit review and owner financing, which Basil cannot shorten directly. A pilot can show staff hours saved per revision sooner than an earlier start date | Inferred | Findings 1–4 |
| 26 | For an architect's purpose, which is communicating with the client and the authority having jurisdiction, storey or zone order at weekly steps may be enough. Durations and finer links matter more to the contractor's planners. This bears on [PHASE-06](../backlog/phase.md) | Inferred | Findings 6, 8, 9 |
| 27 | Running the IFC-14 comparison on real exports should include a pair exported across a Revit phase change. Merging a revision ([IFC-11](../backlog/ifc.md)) may need a fallback match for elements whose GlobalId changed | Inferred | Finding 13 |
| 28 | A hosted link to a model raises the same release and reliance questions as handing over the model file | Inferred | Findings 11, 12 |

## Opportunities

The outcome, from the [vision](../vision.md): an architect gets from a design draft to the
start of construction faster. This updates the ranking in the
[pilot guide](2026-12-market-fit-interviews.md). All four needs are still **Assumed** for
Basil's users.

1. **Phase a building that stays occupied during construction.** In practitioners' words, the
   architect provides "diagrammatic phasing plans for every phase of construction within the
   construction documents", showing "where construction boundaries are and what utility
   tie-ins may require a shut-down" (finding 6).
   - Ideas: phase by zone and room, not only by storey. Export a plan view of each phase that
     can go in the construction documents, and send clinical staff the live link.
   - Riskiest assumption: the diagrams take enough time to be worth replacing, when a 2D
     diagram in Revit may be quick. Test: recruit at least two USR-01 architects who worked on
     an occupied renovation (healthcare, schools, labs), and ask questions 6, 8 and 9 about
     their last phasing plan.
2. **Keep a sequence usable through a design change.** "Once the model is outdated, it becomes
   an ineffective planning" tool (finding 7). A new Revit phase gives elements new GUIDs, which
   "break the relation to external databases" (finding 13).
   - Ideas: match by GlobalId, and fall back to type, storey and geometry when GlobalIds
     change. Tell the architect which Revit actions issue new IDs.
   - Riskiest assumption: GlobalIds hold across real pairs of exports. Test: run the IFC-14
     comparison on the USR-02 pair, plus one pair exported before and after a Revit phase
     change.
3. **Show a client the order of work without a specialist.** 4D is used "significantly for
   client briefings and marketing", which need "a low level of temporal detail with some high
   graphic content" (finding 9).
   - Ideas: storey or zone order with weekly steps. Put effort into appearance and quick setup
     rather than durations.
   - Riskiest assumption: architects make these at all, when contractors' BIM specialists make
     most 4D (finding 8). Test: questions 3 to 5. Count the projects, out of the last three,
     where the architect rather than the contractor showed the sequence.
4. **Share a model without taking on liability for it.** "When we do provide the BIM model to
   someone, we have them sign a release" (finding 11). Models "are usually accompanied by a
   disclaimer stating that the model cannot be relied upon" (finding 12).
   - Ideas: a read-only link that shows a non-reliance notice the recipient accepts, a
     version stamp and an expiry date. The owner of the project chooses who can open it.
   - Riskiest assumption: firms' contracts and insurers allow a link hosted by a third party.
     Test: ask question 15, and ask for the firm's model release template.

## What only real users can answer

No source answers questions 5, 9, 10 and 20, or how this works on a specific project for
1, 2, 11, 12, 14, 17, 18 and 19 (findings 5, 15, 16 and 22). Use the
[20-question guide](2026-12-market-fit-interviews.md) as written, ask about the last real
project, don't pitch, and add these follow-ups:

- **Question 3:** if the last project was an occupied renovation, ask for the phasing sheet
  and who approved it.
- **Question 8:** ask whether a new Revit phase or a new file was created between exports.
  Either can break GlobalId matching.
- **Question 13:** offer a scale: by storey, by zone, by week, by day.
- **Question 15:** ask whether every model handed over goes with a release or disclaimer, and
  whether a hosted link would need one.
- **Question 18:** ask whether phasing or 4D was ever bought as a service, from whom and for how
  much.

## Sources

Opened on 15 December 2026:

- [CalculatedRisk, Housing starts: average length of time](https://calculatedrisk.substack.com/p/housing-starts-average-length-of), 17 Jun 2026
- [NAHB, Shorter apartment construction time in 2025](https://eyeonhousing.org/2026/09/shorter-apartment-construction-time-in-2025/), 7 Sep 2026
- [AGC and Sage, 2026 Construction Hiring and Business Outlook (release)](https://www.agc.org/news/2026/01/08/contractors-have-dampened-expectations-2026-apart-data-centers-and-power-projects-amid-worries-about), 8 Jan 2026
- [Board & Vellum, Factors that impact permit timing](https://www.boardandvellum.com/blog/factors-that-impact-permit-timing/), 20 Nov 2025
- [BiggerPockets, How long do plans, permits and approvals take?](https://www.biggerpockets.com/forums/44/topics/468213-how-long-do-plans-permits-and-approvals-take), Jul 2017
- [High-Profile, The phasing plan is the project](https://www.high-profile.com/the-phasing-plan-is-the-project-construction-sequencing-in-active-healthcare-facilities/), 21 May 2026
- [Procore, 4D BIM](https://www.procore.com/library/4d-bim), updated 30 Sep 2026
- [Butkovic, Heesom and Oloke, The need for multi-LOD 4D simulations, ITcon vol. 24](https://www.itcon.org/papers/2019_14-ITcon-Butkovic.pdf), Jun 2019
- [AIA, Technology, Culture, & the Future of the Architectural Firm](https://www.aia.org/sites/default/files/2024-12/21002_AIA_Tech_Culture_Report_v4_10-10-21.pdf), 2021
- [Bluebeam, AEC Technology Outlook 2025](https://pages.bluebeam.com/rs/476-NKM-026/images/2410-GLOB-CN-TF-AEC-Tech-Outlook-25_en-US.pdf), late 2024 (vendor)
- [AIA Community Hub, BIM coordination model and design-build](https://communityhub.aia.org/discussion/bim-coordination-model-and-design-build), May to Nov 2025
- [AIA Contract Documents, BIM as a contract document](https://learn.aiacontracts.com/articles/6517505-aia-contract-documents-bim-series-part-4-bim-as-a-contract-document-can-it-be-done/), 16 Jun 2022
- [AXA XL, AIA's new BIM and digital practice documents](https://axaxl.com/fast-fast-forward/articles/whats-up-docs_aias-new-bim-and-digital-practice-documents), 24 Feb 2023
- [The Building Coder, Consistency of IFC GUID and UniqueId](https://jeremytammik.github.io/tbc/a/1459_ifc_guid_uniqueid.html), undated
- [Autodesk revit-ifc issue #65](https://github.com/Autodesk/revit-ifc/issues/65), 2 Nov 2018, open
- [Autodesk revit-ifc issue #877](https://github.com/Autodesk/revit-ifc/issues/877), 19 Jun 2025, open
- [Autodesk, Revit 2026 help: Coordination Model Changes](https://help.autodesk.com/cloudhelp/2026/ENU/Revit-Collaborate/files/GUID-E6770E4B-D5E5-4A3C-81F3-5150D88C54CE.htm), undated
- [Autodesk, Navisworks help: refresh tasks to reflect project changes](https://help.autodesk.com/cloudhelp/2016/ENU/Navisworks/files/GUID-A7B5BC92-1455-46B9-8B9E-2C0B02AF856E.htm), 2016 edition
- [Construction Dive, Industry could be overspending $177B per year](https://www.constructiondive.com/news/industry-could-be-overspending-177b-per-year-study-finds/529450/), 7 Aug 2018
- [AIA, What is the architect's obligation to design to budget?](https://www.aia.org/resource-center/what-architects-obligation-design-budget), 4 Mar 2019, updated 15 Apr 2019
- [AIA Best Practices, A no-drama approach to changes and change orders](https://www.aia.org/sites/default/files/2025-12/AIA_BestPractices_Ano-dramaapproachtochangesandchange.pdf), contributed by Victor O. Schinnerer, undated
- [Kiwa, The ground truth](https://www.kiwa.com/ca/en-ca/insights/stories/the-ground-truth-why-understanding-underground-site-conditions-matters/), 2 Apr 2025 (vendor)
- [Bentley, SYNCHRO 4D](https://www.bentley.com/software/synchro-4d), checked 15 Dec 2026 (vendor)
- [HitechDigital, Construction sequencing and scheduling](https://www.hitechdigital.com/construction-sequencing-and-scheduling), checked 15 Dec 2026 (vendor)
- [Eleco, BIM implementation](https://eleco.com/?p=41012), 5 Jan 2026 (vendor; nothing cited)

Tried and refused, so no figures from them appear above: Autodesk's community forums and
Graphisoft's community (HTTP 403), Capterra, Fiverr, Upwork and Autodesk's Navisworks product
page (403), the Stanford CIFE report TR172 (403), Penn State's BIM Project Execution Planning
Guide (403), Healthcare Design magazine (403), Autodesk University (403), Autodesk's blog
post on the FMI report (403), and NAIOP (TLS failure). Reddit is blocked for these tools.
