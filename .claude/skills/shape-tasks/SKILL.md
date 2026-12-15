---
name: shape-tasks
description: Use when turning research, a picked opportunity, a roadmap epic, an approved plan or a vague request into backlog tasks for Basil, when writing or reviewing a GitHub issue meant for a coding agent, when picking up a task from docs/backlog/, or when the backlog may be stale after merges.
---

# Shape tasks

A task is a contract: one outcome, one pull request, and a command that proves it is done.
Agents shape and groom the backlog. People approve plans, decisions and spec changes. The
backlog is [docs/backlog/](../../../docs/backlog/README.md), and the sources behind these
rules are in
[docs/research/2026-12-agent-task-practices.md](../../../docs/research/2026-12-agent-task-practices.md).

## Shaping

1. **Start from an approved source and link it:** an opportunity a person picked, a roadmap
   epic, an approved plan, or a person's request. Don't invent work.
2. **Read the code the task touches.** Every pointer must be a path that exists today.
3. **Slice vertically.** Each task leaves Basil working, with a change someone can observe.
   Split the task when any of these holds:
   - It has more than seven criteria.
   - Its title needs an "and".
   - It touches crates with no reason to change together.
   - It waits on a choice nobody has made. Split that choice off as its own
     `needs-decision` task.
4. **Fill every slot of the template.** A slot you can't fill means the task isn't ready.
5. **Label and size it** (tables below).
6. **Read it cold.** Read the task as an agent hired this morning that has only the repo.
   List the questions you would ask. If any answer would change the work, put the answer in
   the task.
7. **File it** in the epic's file in `docs/backlog/`, and add a row to the index in
   `docs/backlog/README.md`.

## Template

```markdown
### EPIC-NN: Verb-first title with no "and"

- Labels: agent-ready
- Size: S
- Depends on: EPIC-NN, or none
- Why: one or two sentences, linking the evidence and its grade

**Outcome.** One sentence describing what someone can observe when it's done.

**Acceptance criteria**
- [ ] A pass/fail check someone can observe, naming the invariant IDs that must still hold
- [ ] A "must not" check: what stays unchanged
- [ ] (three to seven criteria in all)

**Out of scope.** What not to do, even if it's tempting.

**Pointers.** Paths, types and docs to start from. No pasted code.

**Done when.** `cargo xtask lint` and `cargo xtask test --native` pass (add `--browser` for
basil-web, basil-wasm or apps/viewer), and the pull request shows: the evidence.
```

IDs use the epic's code and two digits (`IFC-03`). Three digits would look like an invariant
ID to `cargo xtask docs-check`. For a proposed invariant, write "a new SCH invariant: ...",
never an unused ID like `SCH-099`.

## Labels

| Label | When | Who moves it on |
|---|---|---|
| `agent-ready` | Every slot is filled, the cold read passed, nothing is waiting on a decision, and the size is S or M | Any agent may take it |
| `needs-plan` | Bigger than one pull request, or several crates change together. Write `docs/plans/active/...` from the template; the plan's steps become tasks | A person approves the plan |
| `needs-decision` | A product or architecture choice comes first: a library, a format, a scope cut. Usually it ends in an ADR | A person decides, then the task is re-shaped |
| `spec-change` | It adds or changes an invariant, changes a fixture's expected values or the format fixtures use, or changes or removes something in the public JavaScript API (`types.d.ts`). Additions to the API, such as a new `Action`, don't count; say so in the pull request | A person approves the pull request |
| `cleanup` | Debt, refactoring or doc gardening, with no change in behavior | Merges on green checks |

| Size | Meaning |
|---|---|
| S | One pull request, about 400 changed lines at most (generated files excluded), mostly one crate |
| M | One pull request across a few crates. The pull request explains the design in a paragraph |
| L | Not a task yet. Label it `needs-plan` |

Tasks may be shaped ahead of the plan or decision they wait on, so the dependency graph is
visible early. Each one lists the plan task under "Depends on", and when the plan is approved,
groom them against it.

Some tasks only a person can do: interviews, repository settings, accepting an ADR. Give them
`Labels: none (a person's task)`, and write "person" in the index's Labels column.

## Taking a task

- **Take only `agent-ready` tasks, and claim them first.** Skip a task whose issue is
  assigned or that has an open pull request (`gh pr list --search PHASE-01`). Assign its
  issue to yourself, and open a draft pull request titled `PHASE-01: <the task's title>` whose
  body says `Closes #N` ([how we work](../../../docs/how-we-work.md)). Before the backlog
  moves to issues, the draft pull request alone is the claim.
- **Stop and report at a boundary.** That means an invariant, a fixture's expected values, a
  new dependency, a change or removal in the public API, or a file outside the task's
  pointers. Stopping there is the right behavior, not a failure.
- **Never change a test's expected values to make it pass.** If the test is wrong, that is a
  `spec-change` for a person to approve.
- **When you finish,** merging closes the issue. Before the move to issues, set the task's
  status to `Done (#N)` in the same pull request. Anything you found but didn't do becomes a
  new task, filed by these same rules.

## Grooming

When the backlog may be stale (after merges, or when asked), check each open task against
`main`. Each one is in one of these states:

| State | What to do |
|---|---|
| Resolved | Every criterion is met: mark it `Done`, linking the pull request |
| Partial | Rewrite it so only the unmet criteria remain |
| Stale | Its pointers have moved: update them |
| Obsolete | Set it to `Dropped`, with one line in the task saying why |
| Valid | Leave it alone |

Never mark a task done while any criterion is unmet. Gaps that review finds become new tasks;
an approved plan or invariant is not rewritten to match the code.

## Common mistakes

| Mistake | Fix |
|---|---|
| "Improve the timeline" | Name the observable change: "Dragging a node past a weekend snaps to Monday" |
| Criteria like "works correctly" or "is fast" | A check that can fail: a test name, a budget in ms or MB, an invariant ID |
| An epic dressed as a task | Size L: label it `needs-plan` |
| No out-of-scope line | Agents over-deliver. Name the tempting neighbor and exclude it |
| A task that carries a decision ("pick a format and implement it") | Split it into a `needs-decision` task and an implementation task |
| Pasting code into the task | Point to the path and the function |
