---
name: user-research
description: Use when deciding what Basil should build next, when a roadmap epic or backlog task needs evidence about what architects or other users need, or when asked to research users, workflows, competitors or a market for Basil.
---

# User research

Agents gather and sort evidence; people talk to users and decide what gets built. The output
is a research note in `docs/research/` in which every finding is graded by where it came
from. It ends with ranked opportunities, and with the questions only real users can answer.

Architects are the first user ([docs/vision.md](../../../docs/vision.md)). The reasons behind
these rules are in
[docs/research/2026-12-agent-task-practices.md](../../../docs/research/2026-12-agent-task-practices.md).

## Evidence grades

Every finding gets one grade. The grade sets what the finding can justify.

| Grade | What it is | What it can justify |
|---|---|---|
| **Observed** | Seen or heard from real users: an interview, a pilot, usage data, a support thread. Say who and when. Code read in this repo also counts, for findings about Basil itself | Building |
| **Reported** | A published page you opened: a survey, study, standard, vendor documentation or trade press. Give the date and the basis (sample size, region, who published it) | Context and direction. Not proof that our users need it |
| **Inferred** | Your reasoning from Observed or Reported findings | A hypothesis to test |
| **Assumed** | Believed but unchecked. This includes anything from an AI persona or "synthetic user" | A test to run |
| **Gap** | Searched for and not found. Say where you looked | A question for real users, or for more research |

## Steps

1. **Frame it.** Write one sentence for the question and one for the decision it informs.
2. **Read what exists first:** `docs/vision.md`, `docs/roadmap.md`, `docs/research/`, and the
   code the question touches. Extend settled research; don't redo it.
3. **Gather.** Open every page you take a figure from; a search snippet is not a source. Mark
   vendor claims as self-reported. When sources disagree, show both.
4. **Write the note** from the template below as `docs/research/YYYY-MM-topic.md`, and add a
   row for it to `docs/research/README.md`.
5. **Hand over.** Give the person the ranked opportunities and stop. Shape tasks only from the
   opportunities they pick (the `shape-tasks` skill).

## The note

```markdown
# Title that names the subject

- Date: YYYY-MM-DD
- Question: one sentence
- Decision it informs: one sentence
- Method: desk research, interviews (n = ...), code audit or pilot

The answer in two or three sentences, with its strongest evidence and its grade.

## Findings

| # | Finding | Grade | Source |
|---|---|---|---|
| 1 | One claim, with its number and unit | Reported | [Publisher, Mon YYYY](url) |

## Opportunities

The outcome, then at most five opportunities, ranked. For each one:
- **The need**, in the user's words where you have them
- **Ideas** for how Basil could meet it
- **Riskiest assumption**, and the cheapest test of it

## What only real users can answer

The open questions, and a short interview guide. Ask about the last real project, not
hypotheticals, and don't pitch.

## Sources

Every page opened, with its date.
```

## Rules

- **Graded or cut.** A finding with no grade does not go in the note.
- **Personas generate questions, never findings.** Output from a simulated user is Assumed, and
  it flatters ideas.
- **Gaps are findings.** "No source measures X" goes in the table, graded Gap.
- **Figures from a page you couldn't open stay out.** That includes a page that returned an
  error, and one that only reached you as a search snippet.
- **At most five opportunities**, ranked. A person picks; you don't.
- **Needs in the user's words, solutions in Basil's.** A need written as a feature ("needs IFC
  import") hides the reason, and with it the other ways to meet the need.

## Common mistakes

| Mistake | Fix |
|---|---|
| Citing a search result you never opened | Open the page, or leave the claim out |
| A vendor's number given as fact | "Vendor-reported", with the vendor named |
| Opportunities that are a feature list | Rewrite each one as the user's need; put features under Ideas |
| Writing backlog tasks in the note | Stop at opportunities; tasks come after a person picks |
| Every finding Reported, with nothing from real users | Say so in the answer, and make the interview guide the first next step |
