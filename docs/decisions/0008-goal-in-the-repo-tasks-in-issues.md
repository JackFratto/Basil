# 0008. The goal in the repository, the tasks in issues

- Status: Proposed
- Date: 2026-12-14

## Context

People and agents work on Basil at the same time, each on their own branch. In December 2026 a
roadmap and backlog (#3) and five viewer plans (#4) were written in parallel, and neither knew
about the other. Without one place that shows the goal and the work toward it, parallel work
drifts apart, and two agents can take the same task.

Teams that run agents in parallel keep the goal and the specs in the repository and run the
queue of tasks in an issue tracker: OpenAI's Symphony, GitHub Copilot, Linear's agents and many
open-source factories work this way. Coordination needs both a claim and a shared record of what
is finished; a claim alone leaves most duplicate work in place
([research](../research/2026-12-tracking-parallel-work.md)).

The alternatives were everything in the repository (a Markdown backlog with a status column,
like Backlog.md), or an agent-native tracker such as Beads. A status column turns every claim
into a commit that parallel branches fight over. Beads is built for an agent's fine-grained
steps beside a team tracker, and is more machinery than two people and a few agents need.

## Decision

- The goal lives in the repository: `docs/vision.md`, then `docs/roadmap.md` and its epics.
  Plans live in `docs/plans/`, research in `docs/research/`.
- Tasks live in GitHub Issues, one per task, with the backlog's template and labels. Epics are
  parent issues; "Depends on" is a blocked-by dependency. Until the backlog moves (FAC-11),
  `docs/backlog/` stands in under the same rules.
- Every task and plan names the roadmap epic it serves, or says it serves none and why.
- An assignee and a draft pull request claim a task. Merging closes it, and that is the record
  of what is done.
- Anyone on the team may write work down. People approve plans, decisions, spec changes and
  changes to what 1.0 promises.
- An agent's own step-by-step list stays in its plan or pull request, not in the queue.

The working rules are in [How we work](../how-we-work.md).

## Consequences

- Anyone can see what is in progress (assigned issues, open pull requests) and why (the epic
  each names), from GitHub, a phone included.
- Claiming work costs nothing and touches no branch.
- Two places to look: the repository for the goal, GitHub for the queue. Each links to the
  other.
- Someone grooms the queue after merges, or it goes stale.
- Work outside the roadmap is visible rather than forbidden, so the roadmap has to keep up with
  what we actually build.
