# 0007. AI acts through commands; models are pluggable

- Status: Accepted
- Date: 2026-12-06, revised 2026-12-25

## Context

Basil aims to be AI-native: a model does the work while a person steers and can still change
anything by hand ([vision](../vision.md)). Users should be able to bring their own model, hosted
or local. The options are to embed one provider's SDK, to build a custom agent runtime, or to
expose what Basil can do as tools that any agent can call.

## Decision

1. A model changes Basil only through the session, by the same operations as a person. There is
   no side channel.
2. Basil offers agents a few tools, each a task such as "sequence a building", written by hand
   and served over open protocols, MCP first. It doesn't offer a tool for every `Command` and
   `Action`: there are about 90, and models choose badly from long lists.
3. An agent proposes, and the person keeps the change or not. A person can let their agent edit
   directly instead. That is off until they turn it on, and an agent can't.
4. No model provider's SDK goes into `basil-core`, `basil-render` or `basil-session`. A host
   may offer a model picker, and credentials stay with the user.
5. Each collaborator can connect their own agent. Basil detects broken connections
   independently of AI. An agent that Basil can call, through the
   [personal adapter](../personal-agent.md), proposes a repair without being asked. One that
   calls Basil over MCP sees the break and proposes when its person asks. Declining leaves the
   project unchanged, and manual repair remains available.

## Consequences

A model can do no more than a user can. The invariants validate its changes, and undo reverts
them. An agent can do only what a tool covers, so some requests will fail until a tool grows,
and the tools' descriptions have to be written and kept true by hand. Still open: whether the
project file records that a model made a change (AGENT-07). The
[plan](../plans/active/agent-command-surface.md) has the tools, how an agent reaches the open
project, and why.

**To reverse it:** the tools are one module over the session. Changing the protocol, generating
the tools or removing them touches that module and the hosts that serve it, not the engine or
project files.
