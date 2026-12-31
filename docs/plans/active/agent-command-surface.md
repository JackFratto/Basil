# Let agents work on the open project

- Status: Approved by Nick on 2026-12-25 (AGENT-01)
- Owner: Nick, with Claude Code
- Epic: [AGENT](../../backlog/agent.md)
- Links: [ADR 0007](../../decisions/0007-ai-acts-through-commands.md),
  [vision](../../vision.md)

## Goal

A person has a building open in the viewer and Claude Code, Codex or another agent in a
terminal. They ask the agent for a change, see it proposed in the viewer, and keep it or not.

Done when, with a real agent and a real IFC house open:

- "Sequence the storeys two days apart" shows a proposal in the viewer. Nothing changes until
  the person keeps it. Keeping it is one undo step, and undo restores every date and link.
- "Move the counter a metre east" does the same, with the counter drawn where it would go.
- With direct edits turned on, the agent moves an element and takes the move back itself.
- The outcome equals the same edit made by hand, in a test.

## Research

What exists:

- `basil mcp` (`apps/cli`) serves two tools, `outline` and `sequence`. They read a file and
  write a new one, so an agent can't see or change what is open in the viewer, and the person
  has to open the result.
- The viewer can connect to a program on the person's computer
  ([personal agent](../../personal-agent.md), `apps/viewer/src/agent.rs`). There, Basil asks and
  the agent answers. Here the agent asks.
- `crates/basil-session/src/design/mod.rs` already turns an agent's steps (`move`, `turn`, `resize`,
  `add`, `remove`) into a proposal: checked, drawn as ghosts, described by its effects, worked
  out again when the project changes, and kept as one undo step.
- `Command` and `Action` have about 90 variants between them. Most actions are about the view
  or a tool in the hand, such as `BrushSize`, and are no use to an agent.

What others do, read in December 2026:

- Autodesk's [Revit server](https://help.autodesk.com/cloudhelp/ENU/ADSKMCP-RevitMcp/files/ADSKMCP_RevitMcp_revit_mcp_server_html.html)
  (a technical preview) is a small program the agent starts, which reaches the Revit that is
  running with a model open. Its stable tools are few: 8 that read and 3 that write. Another 28
  are experimental.
- Figma's [desktop server](https://developers.figma.com/docs/figma-mcp-server/local-server-installation)
  works with what is selected in the open file. Its
  [tool that edits](https://developers.figma.com/docs/figma-mcp-server/write-to-canvas) goes
  through Figma's own servers. Basil has none.
- Microsoft's [guidance](https://microsoft.github.io/mcp-azure-security-guide/adoption/build/tool-design/)
  is at most 15 tools, each a task, not one for every call an API has.

Ways to reach the open project:

| Option | For | Against |
|---|---|---|
| **The viewer connects to `basil mcp`** (chosen) | One project and one undo history. Works with any MCP client. The viewer already connects to a local port | The person presses Connect once |
| The agent edits the file and the viewer reloads it | Little to build | Overwrites unsaved work and loses undo |
| [WebMCP](https://github.com/webmachinelearning/webmcp): the page offers its tools to the browser | No connection to make | Made for agents in the browser. An agent in a terminal needs an extension, and it was still a Chrome trial when last documented |

## Decisions

1. **Tools work on the session, never the engine.** The session is where undo, proposals and
   the checks on them are. Engine commands aren't offered.
2. **Five tools, written by hand.** `outline` and `sequence` stay, and leaving out `file` means
   the open project. New are `find` (elements by name, type, group or selection, with their
   place, size, dates and properties), `change` (a title and the steps `design.rs` knows) and
   `undo` (only the agent's own last change). Add a step to `change` before adding a tool, and
   a tool only when an agent fails a real task without it. Nothing is generated from `Command`
   or `Action`, so AGENT-02 is dropped.
3. **Agents propose.** `sequence` and `change` on the open project put a proposal in the viewer
   and return at once. The agent's next answer from Basil says whether it was kept.
4. **Direct edits are the person's setting.** A checkbox in the Agent card, off at each
   connection. An agent can't turn it on. Each direct edit is one undo step.
5. **Undo says who.** An agent's change reads "Agent: Move counter" in the undo history.
   Whether the project file records it too is left to AGENT-07.
6. **No new crates.** The MCP server exists, in about 100 lines. Tool schemas are
   written by hand, and the link uses the HTTP the viewer already speaks.
7. **Basil can't wake an MCP agent.** MCP is
   [retiring](https://modelcontextprotocol.io/specification/2026-07-28/changelog) the feature
   that let a server ask for a model's answer. So `outline` lists broken connections, and the
   agent proposes a repair when its person asks. Unprompted repairs stay with the personal
   adapter, which Basil can call.

**To reverse this:** the tools are one module in `basil-session`, and the link is one file in
each app. Removing the link leaves the file tools as they are today. If WebMCP reaches terminal
agents, the page can offer the same module's tools and the link can go.

## Steps

1. **An agent can look at the open project** (AGENT-05).
   - Move the tools from `apps/cli/src/tools.rs` into `basil-session`, to run on a `Session`.
     The file tools open one and call them. Add `find`.
   - `basil mcp` also listens on 127.0.0.1, checking Host and Origin as `xtask/src/agent.rs`
     does. After the person presses Connect, the viewer asks it for the next call, runs it on
     its session and posts the answer.
   - Test: a scripted MCP client gets the same outline from the open project in Chrome as from
     its saved file. A page from another origin is refused. A viewer tab behind another window
     still answers.
   - Built as planned. The viewer keeps one request waiting at `basil mcp`, because Chrome slows
     a hidden tab's timers but not a reply that arrives. The contract is in
     [personal-agent.md](../../personal-agent.md#letting-an-agent-work-on-the-open-project).
   - `find` follows Anthropic's
     [advice on tools](https://www.anthropic.com/engineering/writing-tools-for-agents): 20
     elements unless asked for more, properties only on request, at most 40,000 characters, and an
     answer that left some out says how to get them. An error says what would work.
2. **An agent can propose a change** (AGENT-06).
   - `sequence` and `change` make proposals, with the setting for direct edits and `undo`.
   - Test: the goal's four checks, the last by comparing scenes.
   - Built as planned, in `crates/basil-session/src/design/propose.rs`: a proposal is a round of
     options with one option, so it is drawn, checked and kept as those are. `undo` without direct
     edits only withdraws a proposal that waits, since undoing a kept one would change the project
     unasked. A sequence moves nothing to draw, so its card lists the groups with their dates.
   - Added `schedule`, a step that dates single elements. Asked to phase a real house, Claude Code
     saw that the file puts the ground floor and the roof in one group, and had no way to give them
     different days.
3. **Try it on real models** (AGENT-08) before adding tools.

## Risks and open questions

- **Names in a model can hold instructions**, and an agent in a terminal can do more than edit
  Basil. Proposals protect the project, not the computer. The tools tell the agent to treat
  names as data, and the agent's own permissions are the real guard. Say so where the README
  explains connecting.
- **A browser slows tabs that are out of sight.** If one stops answering, the tool says to bring
  Basil to the front. Step 1 tests this first, because it could change the design.
- **A viewer on an https site** must ask Chrome for
  [permission](https://developer.chrome.com/docs/modern-web-guidance/guides/security/local-network-access)
  to reach the person's computer. One served from localhost shouldn't need to. This matters once
  Basil is hosted.
- **Two agents at once** need two ports, and the viewer connects to one. That is enough until
  someone needs more.
- **For Nick and Jack:** does the viewer's bar for asking in words stay once this works? Both
  would do much the same. This plan leaves it alone, to decide after AGENT-06.
