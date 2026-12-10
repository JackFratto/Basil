# How agent-run teams turn research into tasks (December 2026)

- Date: 2026-12-09
- Question: What do current software-factory practices say about producing user research and
  tasks that coding agents can carry out?
- Decision it informs: how Basil's [user-research](../../.claude/skills/user-research/SKILL.md)
  and [shape-tasks](../../.claude/skills/shape-tasks/SKILL.md) skills work
- Method: desk research, August to December 2026 sources, pages opened and read

The sources agree on a split. Agents gather evidence, draft and sort. People talk to users and
decide at every gate. Every finding carries its evidence. Every task is one pull request with an
observable outcome, pass/fail criteria, explicit non-goals and a command that proves it is done.

## Discovery: agents draft, people decide

| Practice | Source |
|---|---|
| "Agent: drafts, sorts and builds. Never decides at a gate." People talk to users, set the kill line and decide | [Stephan, Nov 2026](https://speakerdeck.com/andyman3000/product-discovery-with-ai) |
| "The loop proposes; the owner disposes." Draft epics state a hypothesis and open questions; nothing reaches the build queue until the owner marks it validated; a few new epics per weekly cycle at most | [on-par #371, Jul to Oct 2026](https://github.com/on-par/software-factory/issues/371) |
| Faster building without more discovery gives "more output, not better output." Prototypes test feasibility and usability; desirability needs real conversations | [INNOQ, May 2026](https://www.innoq.com/en/blog/2026/05/the-agentic-trio/) |
| Bad input at one layer corrupts the layers above it ("house of cards"), so validate interview synthesis before building the opportunity tree on it | [Product Talk on Vistaly, Oct 2026](https://www.producttalk.org/generating-opportunity-solution-trees-with-ai-how-vistaly-rebuilt-its-product-around-interview-synthesis-evals-and-repair-loops/) |
| Two human-run factories refuse to invent a backlog: work comes from the operator's issues or an approved PRD | [ai-software-factory](https://github.com/coleam00/ai-software-factory), [Product-Factory](https://github.com/Mat-Agh/Product-Factory) |

## Keeping AI research honest

- **Synthetic users are hypotheses, not evidence.** Use them for desk research and hypotheses,
  never "final decision-making" or "a replacement for real-user research". They are sycophantic:
  "every idea is often seen as a good one"
  ([NN/g](https://www.nngroup.com/articles/synthetic-users/), 2024, still the reference).
- **Say where every finding came from.** Never present synthetic or inferred findings as
  real-user findings (NN/g; Stephan).
- **State the hypothesis and its open questions** for each opportunity (on-par #371).
- **A missing number is a finding.** If no source measures something, say so rather than filling
  the gap.

## What a task needs

Four guides published from August to December 2026 agree on most of the contract
([Stride](https://www.stride.page/learn/ai-coding-agents/writing-stories-for-coding-agents),
[Modem](https://modem.ai/guides/how-to-give-coding-agents-an-executable-backlog),
[Toppa](http://toppa.com/2026/trustworthy-ai-coding-writing-and-implementing-issues/),
[Pragmatic Stack](https://pragmaticstack.in/ticket-as-contract)):

1. **Outcome** as behavior someone can observe, not an implementation.
2. **Acceptance criteria** that pass or fail, including "must not" cases. Split the task when
   they run past about seven, or when the title has an "and".
3. **Out of scope** and what must not change. Agents over-deliver without them.
4. **Pointers** to files and patterns, not pasted code, which goes stale.
5. **Done when:** the commands to run and the evidence the pull request shows.
6. **One task, one context window, one pull request** (Modem, crediting Backlog.md).
7. **Readiness test:** could "a competent contractor, hired this morning" start without a
   meeting? Toppa has an agent with no context read the issue cold before work starts.

They disagree on the user-story sentence (central for Toppa, optional for Stride) and on size
limits (a criteria count for Stride and Toppa, a diff budget for Pragmatic Stack).

## What stays with people

Unresolved product decisions, security-sensitive and irreversible work, and anything with no
automatable check (Stride, Modem, Pragmatic Stack). An agent that "stops at an unexpected
boundary has behaved correctly" (Pragmatic Stack): a public contract, a new dependency, a
weakened test or a file outside the named modules.

## Verification an agent can't game

- "The implementation agent cannot edit its own acceptance evidence"
  ([re:cinq, Nov 2026](https://re-cinq.com/blog/building-agent-factories)). The
  ai-software-factory hides holdout scenarios from builders, and merges are decided by "two
  reviewers that did not write it".
- Cheap deterministic checks first. In one re:cinq-reported weekend run, 101 of 322 extra agent
  rounds came from lint and 91 from spec-link failures; the author estimates early checks would
  have avoided at least 170 (self-reported).
- Gaps found after implementation become new tasks; the spec is not rewritten to match the code.
  Spec Kit's "converge" step "appends traceable tasks for remaining gaps"
  ([Spec Kit](https://github.github.com/spec-kit/), 1.0 in August 2026).
- Field gains "attenuate sharply between writing code and shipping reliable software"
  ([Bhati, Sep 2026](https://arxiv.org/abs/2609.04681)), a synthesis paper with no new
  measurements.

## How Basil applies it

| Practice | Basil |
|---|---|
| Agents draft research; findings carry provenance | [user-research](../../.claude/skills/user-research/SKILL.md): every finding is graded Observed, Reported, Inferred or Assumed |
| People pick what gets built | The research note ends in ranked opportunities; a person picks before tasks are shaped |
| Tasks are contracts | [shape-tasks](../../.claude/skills/shape-tasks/SKILL.md) and the [issue form](../../.github/ISSUE_TEMPLATE/task.yml) share one template |
| Gates sized to risk | Labels `agent-ready`, `needs-plan`, `needs-decision`, `spec-change`, `cleanup` ([backlog](../backlog/README.md)) |
| Acceptance evidence protected | The invariants are the spec (AGENTS.md rule 5); `spec-change` work needs a person's approval |
| Cheap checks first | `cargo xtask lint` in hooks and CI ([ADR 0006](../decisions/0006-one-lint-gate.md)) |
| Skills portable across agents | Skills follow the [Agent Skills format](https://agentskills.io/specification): `name` and `description` frontmatter, under 500 lines. Claude Code reads `.claude/skills/` ([docs](https://code.claude.com/docs/en/skills)); Codex reads `.agents/skills/` ([docs](https://developers.openai.com/codex/skills)); any agent can read the files directly |
