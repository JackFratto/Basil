# 20 questions to guide Basil's first pilot

- Date: 2026-12-15
- Research focus: Who loses time or money when a design changes before construction.
- Decision it informs: Choose the first customer, workflow and measurable result for a paid trial.
- Method: Interview guide based on [architect research](2026-12-architects-draft-to-construction.md). No interviews yet.
- Desk evidence: [what published evidence says about these questions](2026-12-market-fit-desk-evidence.md), with follow-ups to add.

Start with the last project that reached construction. Follow one decision from the person
who requested the work to the person who paid for it. Whether architects own enough of
that work to buy Basil is still **Assumed**.

## What only real users can answer

For a 30-minute [USR-01 interview](../backlog/users.md), start with the **eight bold
questions**. Pick follow-ups that fit the person's role. Save 17–20 for a separate
conversation with the budget owner. Get permission for anonymized notes, omit client
details and wait until the end to show Basil.

### Find the first customer

| # | Ask about the last project | What the answer could change |
|---|---|---|
| 1 | **What took the most unexpected staff time between design approval and starting on site?** | Which problem deserves the first pilot |
| 2 | **What finally cleared the biggest obstacle to starting construction?** | Whether to measure earlier starts or staff hours saved |
| 3 | **When, if ever, did someone need to see the order of construction to make a design decision?** | Whether phasing belongs in design or later in preconstruction |
| 4 | **Who actually prepared the answer for that decision?** | Whether to build first for architects, contractors or a BIM team |
| 5 | **On how many of your last three projects did the same problem come up?** | Which project types justify repeat use |

If sequencing never came up, follow the work named in question 1. Record the absence
of demand. Note project type, delivery method and when the contractor joined.

### Find the work worth replacing

| # | Ask the person doing the work | What the answer could change |
|---|---|---|
| 6 | **Can you walk me through the last drawing, model or schedule you sent to resolve it?** | What Basil must produce to replace an existing step |
| 7 | What did the recipient do differently after seeing it? | Whether a live link adds value over a drawing or video |
| 8 | **When the design next changed, what did you have to rebuild or check by hand?** | Whether to prioritize revision handling over faster initial setup |
| 9 | **How many hours did each person spend on that update, including checking and corrections?** | The baseline a pilot needs to beat |
| 10 | When did a drawing or meeting solve the same problem well enough on its own? | Where to keep the product simple or skip a market segment |

### Test what Basil actually needs to do

| # | Ask the architect or model coordinator | What the answer could change |
|---|---|---|
| 11 | Which file actually passed between teams at the last handoff? | Whether IFC is a practical entry point |
| 12 | What, if anything, had to be repaired before the receiving team could use that file? | Which import failures to address first |
| 13 | What was the simplest level of schedule detail that let the team make the decision? | Whether storey order is enough or zones, durations or dependencies matter |
| 14 | What site information last changed the planned order of work? | Which survey input to support first, or whether terrain can wait |
| 15 | What restrictions applied the last time you shared a project model outside the firm? | Whether a local file, private link or hosted viewer is viable |
| 16 | How did you check the last model or schedule change someone else prepared before accepting it? | What review and undo controls automated phasing needs |

### Establish who pays

| # | Ask the principal or budget owner | What the answer could change |
|---|---|---|
| 17 | Who absorbed the cost of the extra work on that project? | Which firm has a financial reason to buy |
| 18 | What did you last pay for a tool or service to handle this work? | The spending Basil could realistically replace |
| 19 | What evidence convinced the person who approved that purchase? | Who needs to see the pilot and what success must look like |
| 20 | Which upcoming review could we use to compare your current method with a trial on the same work? | Whether there is a real project, decision date and next step |

## Compare the evidence

Record one anonymous row per project. Mark estimates and leave unknowns blank. A second
account of the same project can corroborate an incident. Count that project once.

| Project type | Decision | Who did the work | Who paid | Current method | Revisions | Staff hours per revision | Actual delay | Next step taken |
|---|---|---|---|---|---|---|---|---|
| | | | | | | | | |

Ask for a redacted walkthrough or two permitted exports under [USR-02](../backlog/users.md).
For a pilot, compare total hours for equivalent work accepted by the recipient, including
export, cleanup and review. Repeat on the next revision. Track any change in start date
separately. A scheduled trial shows interest. Payment and repeat use give stronger evidence.

## Findings

| # | Finding | Grade | Source |
|---|---|---|---|
| 1 | Earlier research describes contractors doing much of the manual linking between construction tasks and model elements. Links can break across revisions. | Reported | [Architect research, finding 7](2026-12-architects-draft-to-construction.md#findings) |
| 2 | The person exporting a model and the team that benefits financially from updating a sequence may work for different firms. | Inferred | [Findings 7 and 8](2026-12-architects-draft-to-construction.md#findings) |
| 3 | The research in this repository gives no measured time or cost for an architect to update a sequence. The overall project timeline is an estimate. | Gap | [Findings 1 and 16](2026-12-architects-draft-to-construction.md#findings), [vision](../vision.md) |

## Opportunities to test

Ranked by what we should learn first. All three needs are **Assumed**.

1. **Keep a sequence usable through a design change.** Basil could preserve the work tied to
   unchanged elements. Compare two versions to see who actually maintains
   the sequence. If a contractor owns the updates and cost, interview that team next.
2. **Answer an early buildability question before the next review.** Basil could show the
   proposed order of work on the site. The risk is that the decision depended on missing
   information or approval. Trace what finally allowed the decision to be made.
3. **Help a reviewer act on a proposed sequence.** Basil could share a read-only view.
   The risk is that a marked-up drawing already works well. Ask the recipient to show
   what they received and explain which decision it changed.

## Sources

- [Architects, from design draft to the start of construction](2026-12-architects-draft-to-construction.md), 2026-12-09.
- [Vision](../vision.md), [roadmap](../roadmap.md) and [user research tasks](../backlog/users.md), reviewed 2026-12-15.
