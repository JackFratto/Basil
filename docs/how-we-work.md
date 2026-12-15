# How we work

How Basil's people and agents track the goal, the work and who is doing it. Several ideas can
be in progress at once, and all of it still moves toward the same goal. It follows what teams
running agents in parallel do in late 2026
([research](research/2026-12-tracking-parallel-work.md)): the goal and the specs in the
repository, the queue of tasks in an issue tracker. The decision is
[ADR 0008](decisions/0008-goal-in-the-repo-tasks-in-issues.md).

## The layers

Each layer points up to the one above it, so any change can be traced to the goal it serves.

| Layer | Where | What it holds |
|---|---|---|
| Vision | [vision.md](vision.md) | Who Basil is for, and the principles |
| Roadmap | [roadmap.md](roadmap.md) | The shared goal: what 1.0 promises, and the epics that get there |
| Plans | [plans/](plans/README.md) | Work bigger than one pull request, each naming its epic |
| Tasks | GitHub Issues, seeded from [backlog/](backlog/README.md) | One pull request each, in its epic |
| Pull requests | GitHub | The work in progress, and the record of what is done |

The repository holds the goal and changes by pull request. GitHub holds the queue and changes
every day. The evidence behind the roadmap is in [research/](research/README.md), and
decisions that outlive a change are in [decisions/](decisions/README.md).

Until the backlog moves to GitHub Issues (FAC-11), the task files in `backlog/` are the queue,
under the same rules: read "the task" below as either.

## Two ways in

Work enters as a task or as a plan. Both are first-class.

- **A task** is one outcome and one pull request, written with the
  [shape-tasks](../.claude/skills/shape-tasks/SKILL.md) skill. As an issue, it uses the
  [task form](../.github/ISSUE_TEMPLATE/task.yml) and is a sub-issue of its epic.
- **A plan** is for anything bigger than one pull request, written from the
  [template](plans/TEMPLATE.md) in `plans/active/`. Its owner can carry out the steps or turn
  them into tasks.

Either way, it names the roadmap epic it serves. Work that serves no epic is allowed: say so,
and why it is worth doing now. If that keeps happening, the roadmap is missing an epic, and the
fix is a pull request to the roadmap.

An agent's own step-by-step list stays in its plan or its pull request. Don't file every step as
a task: the queue is for work a person or another agent might pick up.

## Ideas go in freely

Anyone on the team can write an idea down as a task or a draft plan, without asking first.
Writing it down is not a commitment: the roadmap's order says what comes first. Agents write
down what a person asked for and the gaps they find, not ideas of their own
([research](research/2026-12-agent-task-practices.md)).

Don't delete someone else's idea to disagree with it. Edit it, or close it as dropped with one
line saying why, where they can see it.

## Who is doing what

A claim and a shared record of what is done are both needed: with claims alone, most duplicate
work remains ([research](research/2026-12-tracking-parallel-work.md), finding 5).

- **Claim:** assign the task's issue to yourself, and open a draft pull request as soon as you
  start. Its title starts with the task ID or the plan's name
  (`PHASE-01: Group the model by a property`), and its body says `Closes #N`.
- **Check first:** skip a task that is assigned or has an open pull request
  (`gh pr list --search PHASE-01`). Pick other work, or talk to whoever has it. Agents working
  under a person's GitHub account all show as that person, so the open pull request is what
  tells them apart.
- **Done:** merging the pull request closes the issue. Before the move to issues, the pull
  request sets the backlog index's status to `Done (#N)` instead.
- **Keep work in progress small:** when several of your pull requests are waiting for review,
  finish those before you start more.
- **Plans** say where they stand in their status line: Draft, Approved, Done or Dropped.
- **Branches** start with the kind of change and include the task ID when there is one
  (`feature/phase-01-group-by`).

## Gates

Writing work down needs no approval. These need a person:

| Gate | Who | Where |
|---|---|---|
| Starting a plan's work | A person approves the plan | The plan's status line |
| A product or architecture choice (`needs-decision`) | A person decides | The task, or an ADR |
| Changing the spec (`spec-change`) | A person approves the pull request | The pull request |
| Changing what 1.0 promises | A person approves the pull request | `roadmap.md` |

Everything else merges when its checks pass (AGENTS.md, "Before you finish").

## Keeping it true

- **When a pull request merges,** its task is done, and a finished plan moves to
  `plans/done/`.
- **After merges, or when asked,** an agent grooms the open tasks against `main` with the
  shape-tasks skill: what is done, partly done, stale or obsolete.
- **When work lands that the roadmap didn't expect,** update the roadmap in a pull request of
  its own, so the goal on paper stays the one we are working toward.
