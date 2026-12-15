# How agent-run teams track parallel work (December 2026)

- Date: 2026-12-14
- Question: How do teams running several coding agents and people at once track the goal, the
  queue of work, and who is doing what, so work runs in parallel without drifting or
  duplicating?
- Decision it informs: [ADR 0008](../decisions/0008-goal-in-the-repo-tasks-in-issues.md) and
  [How we work](../how-we-work.md)
- Method: desk research, April to December 2026 sources, pages opened and read. Most sources
  are vendors describing their own products.

Teams keep the goal and the specs in the repository and run the queue of tasks in an issue
tracker. The tracker is where agents pick up work, an assignee or a draft pull request claims
it, and merging closes it. Agent-native trackers such as Beads hold an agent's fine-grained
steps beside the team's tracker, not instead of it. Coordination needs both a claim and a
shared record of what is done; a claim alone leaves most duplicate work in place.

## Findings

| # | Finding | Grade | Source |
|---|---|---|---|
| 1 | The issue tracker is the queue in about half of the open-source factories listed (the rest use files in the repository or a local database): OpenAI's Symphony turns a Linear board into "a control plane for coding agents", one agent workspace per open issue (April 2026); Claude Code PM turns GitHub Issues into a queue, one agent per issue in its own worktree; addyosmani/factory uses GitHub issues as its work queue | Reported | [OpenAI, Apr 2026](https://openai.com/index/open-source-codex-orchestration-symphony/); [awesome-software-factories](https://github.com/varun1505/awesome-software-factories) |
| 2 | The large platforms work the same way. Assigning a GitHub issue to Copilot starts the agent, which raises a pull request and requests a review when it's done. Linear hands issues to its own agent, Codex, Cursor or Claude Code, and the work comes back as a draft pull request under the repository's existing review rules | Reported (vendor) | [GitHub Docs](https://docs.github.com/en/copilot/how-tos/use-copilot-agents/cloud-agent/use-cloud-agent-on-github); [Linear Docs](https://linear.app/docs/linear-cloud-coding-agent) |
| 3 | Thoughtworks moved Beads, a Git-backed tracker for coding agents, to Trial in November 2026: "many of our developers now use it by default with coding agents". Agents keep their fine-grained tasks in it while teams plan and prioritize in tools like Linear, and it syncs with Linear, Jira and GitHub Issues. It has grown heavier (Dolt storage, work leases), and clients on different versions can't share a store | Reported | [Thoughtworks Radar, Nov 2026](https://www.thoughtworks.com/en-us/radar/tools/beads) |
| 4 | Markdown backlogs in the repository exist (Backlog.md keeps tasks as Markdown files and serves them to agents over MCP; Ralph-style loops read a PRD file), but the listed examples run one loop or one person's agents | Inferred | [Backlog.md](https://github.com/MrLesk/Backlog.md); [awesome-software-factories](https://github.com/varun1505/awesome-software-factories) |
| 5 | In a simulation with 32 synthetic agents, no coordination wasted 78% of effort on duplicate work, advisory locks alone 64%, and locks plus a shared record of finished work 0%: "mutual exclusion and conflict-free shared state are jointly necessary". The agents were deterministic programs, not language models | Reported | Sarkar, arXiv:2606.19616, as summarized by [Vaughan, Jun 2026, updated Dec 2026](https://codex.danielvaughan.com/2026/06/20/before-the-pull-request-multi-agent-coordination-codex-cli-grite-duplicate-work-prevention/) |
| 6 | "Track open agent PRs as work in progress. If several are waiting for review, finish the existing work before launching more tasks." Start with two or three agents, and give each the directories it owns | Reported | [CircleCI, Oct 2026](https://circleci.com/blog/parallel-coding-agents/) |
| 7 | GitHub Issues holds a dependency graph natively: blocked-by dependencies (generally available August 2025), sub-issues and issue types (April 2025), all settable from the `gh` CLI (v2.94.0, June 2026) | Reported (vendor) | [GitHub changelog, Aug 2025](https://github.blog/changelog/2025-08-21-dependencies-on-issues/); [Jun 2026](https://github.blog/changelog/2026-06-10-manage-sub-issues-types-and-dependencies-from-github-cli/) |
| 8 | No source we found compares a Markdown backlog with an issue tracker for a team of two people and a few agents | Gap | |

## Opportunities

1. **Run the queue in GitHub Issues** (findings 1, 2, 7). Tasks become issues with the same
   template, epics become parent issues, and "Depends on" becomes blocked-by. Riskiest
   assumption: the 73 drafted tasks are worth filing before anyone has groomed them. Test:
   file one epic first and see whether people and agents use the issues.
2. **Claim with a draft pull request, record completion on `main`** (findings 2, 5, 6). This
   works before and after the move to issues.
3. **Keep an agent's own step list out of the team's queue** (finding 3). It lives in the plan
   or the pull request. Revisit Beads or a claims file if four or more agents run at once.

## How Basil applies it

| Practice | Basil |
|---|---|
| The goal and the specs live in the repository | `docs/vision.md`, `docs/roadmap.md`, `docs/plans/`, and the invariants |
| The issue tracker is the queue | GitHub Issues, seeded from `docs/backlog/` (FAC-11). Until then the backlog files stand in, under the same rules |
| An assignee or a draft pull request claims work | A draft pull request titled with the task ID, and the assignee once tasks are issues |
| A shared record of what is done | The merged pull request closes the issue; until then, the backlog index's `Done (#N)` |
| Limit work in progress | Finish pull requests that wait for review before starting more |
| Team tasks and agent steps are kept apart | Tasks in the backlog; an agent's steps in its plan or pull request |
| Not adopted yet | Beads and claim files with locks: more than two people and a few agents need today |
