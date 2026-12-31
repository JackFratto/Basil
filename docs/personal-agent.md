# Connect your own agent

Use a trusted adapter running on your computer. The adapter translates the
following requests for your model and holds any provider credentials. A model
API URL or an MCP server alone cannot answer this protocol. If your adapter
uses a hosted model, check its data policy before connecting.

From a checkout of this repository, `cargo xtask agent` is such an adapter for any
command-line agent that reads a prompt on standard input and prints its answer. With
the viewer running (`cargo xtask dev`), for example:

```sh
cargo xtask agent -- claude -p --safe-mode --tools ""
```

It listens on port 4777. Each request runs the command once in an empty folder, with
this page and the request as its input. Turn the agent's tools off, as `--tools ""`
does here: names in an imported model are untrusted text, and an agent that can run
commands might follow instructions hidden in one. Stop the adapter before rebuilding
`xtask` on Windows, which locks a running program.

Open **Agent**, enter the adapter port and press **Connect**. Say what you'd like to
change in the bar over the view. It says how many parts asking shares, and sends them only
when you press **Ask**. Flip through the options and keep one or none. With a pipe or tray selected, **Ask for path**
suggests new bends for it. With a part that services connect to, **Ask for
order** suggests which of them go in first. Undo works in the same viewer. Broken service
ends are shared automatically while connected. Review each proposed path,
adjust bends if needed, then accept or decline. Click the warning itself for
manual repair. Disconnect before handing over to another collaborator.

## Adapter contract v1

Bind to 127.0.0.1. Accept JSON POST at `/basil` and respond with JSON.
Validate the Host and the expected viewer Origin. Reject other origins.
For [CORS](https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/CORS)
preflight allow that exact origin, POST and Content-Type. Return the same
allowed origin on responses. Never redirect. The viewer omits credentials.
The connection lasts for this page only. On disconnect pending replies lose
their authority. Reconnect to request fresh suggestions for outstanding breaks.

| Trigger | Request | Response |
|---|---|---|
| Connect | `{"type":"hello","version":1}` | `{"version":1}` |
| Move one part (not sent by this viewer) | `{"type":"move","id":1,"entity":8,"name":"Sink","origin":[-1.2,-0.04,1.2],"size":[0.56,0.48,0.2],"start":1804636800,"end":null}` | `{"id":1,"delta":[1,0,0]}` |
| Ask for path | `{"type":"path","id":3,"run":6,"name":"Cable tray","start":[0,0.6,0],"bends":[[0,0,0]],"end":[0,-0.6,0]}` | `{"id":3,"bends":[[0.25,0,0]]}` |
| Ask for order | `{"type":"order","id":4,"entity":7,"name":"Service counter","start":1804118400,"end":null,"services":[{"entity":5,"name":"Waste run","start":1804291200,"end":null,"linked":false}]}` | `{"id":4,"after":[5]}` |
| Broken end | `{"type":"repair","id":2,"run":5,"side":"end","component":8,"start":[0,0.6,0],"bends":[[0,0,0]],"end":[0,-0.6,0],"target":[1,-0.6,0]}` | `{"id":2,"bends":[[0,0,0],[1,0,0]]}` |

Numbers in the examples are rounded. Echo the request ID once. Positions and
translations use metres, dates use UTC seconds. Move deltas use world axes.
Repair and path points use the run's local frame. Return the complete ordered list of
interior bends, up to 64. An empty list means a straight connection. Keep each
bend within 1,000 m of a point in the request, and each move within 1,000 m.
Basil rejects anything farther. For a valid repair, Basil
sets the broken end to the target, keeps the opposite end and both attachments,
and checks that adjacent points are distinct. This checks contact only.
The trades still assess clearance, slope and code compliance.

A path request comes only from **Ask for path**, for a run that may already be
connected. Both ends stay where they are. The reply opens in the same review as
a repair, to adjust, accept or decline. An unchanged path counts as no reply.

An order request comes only from **Ask for order**. `services` lists the runs
that connect to the selected part or to another part of its group, and `linked`
says which it already installs after. Reply with the ones to install first.
Basil shows them to confirm, then adds the same next-day links as **Installs
after** in one undo step, which can move the part later. A reply can't remove
a link, set a date or name a service that wasn't listed.

Adapters written before these two requests still work. Return an error for a
type you don't support, and Basil says that no suggestion arrived.

### Designing in words

A `design` request carries what a person typed, with the parts around what they selected:

```json
{"type":"design","id":5,"words":"open up the entrance, keep the sink near the drain",
 "today":1804636800,
 "parts":[{"entity":7,"name":"Service counter","type":"Equipment","group":"Counter assembly",
   "at":[-0.4,-0.2,0.2],"size":[2.8,0.8,0.9],"turn":0,"start":1804118400,"end":null,
   "change":true}],
 "connections":[{"run":5,"parts":[3,8]}],
 "catalog":[{"asset":"partition","name":"Partition","size":[3,0.12,2.8]}],
 "earlier":[{"words":"make room for a queue","kept":false,"option":{"title":"Slide east",
   "steps":[{"type":"move","entities":[7,8,9],"delta":[0.5,0,0]}]}}]}
```

`at` is the centre of a part's underside, in metres, with Z up. `size` is its width, depth
and height along its own axes, and `turn` is degrees counterclockwise about the vertical,
seen from above. Only parts with `change` set may be changed. The others are there to
design around. They include parts that `start` after `today` or `end` before it, so leave
room for what comes later. `connections` lists the pipes and trays that join parts. `earlier` holds
up to four previous rounds, oldest first, with the option on screen when the person asked
again, or null. "Like that" means that option. If it was `kept`, the parts already show it.

Reply with one to three options that differ in a way the person would notice:

```json
{"id":5,"options":[
 {"title":"Slide east","steps":[{"type":"move","entities":[7,8,9],"delta":[1,0,0]}]},
 {"title":"Turn to the wall","steps":[{"type":"turn","entities":[7,8,9],"degrees":90}]},
 {"title":"Shorter, with a screen","steps":[
  {"type":"resize","entity":7,"size":[2.2,0.8,0.9]},
  {"type":"add","asset":"partition","at":[1.6,-0.9,0.2],"turn":90,"size":[1.5,0.12,1.2]},
  {"type":"remove","entities":[9]}]}]}
```

- `move` shifts parts together. `turn` turns them together about the centre of their
  shared bounds. `resize` keeps the centre of the underside where it is.
- `add` places a catalog asset by the centre of its underside. `turn` and `size` are
  optional.
- Steps apply in order, at most 40 in an option. Titles are at most 40 characters.
- Parts resting on another part, such as a sink on a counter, don't follow it. Move them
  too. Keep parts inside the room, off each other and on the surface they stand on.
- Pipes and trays never follow. Basil flags the ends that no longer meet and asks for a
  repair separately, so don't avoid a good layout because of them, and don't move them.

Basil drops an option that breaks these rules and shows the rest as previews. Nothing
changes until the person keeps one. The viewer waits 120 seconds for this reply and 30
for the others.

The example repair keeps the pipe from the fixed drain to the first bend,
then runs across to the moved sink. The second bend can be moved before
accepting. One acceptance creates one undo step. Declining preserves both
warnings after the counter move. The cable tray stays independent.

The viewer sends a request once per affected contact revision after editing
settles. Camera moves and redraws do not repeat it. A missing component has
no target and needs manual attention. Invalid data, timeout or a failed
request leaves the model and history intact. **Ask again** then sends a new
request, with a new ID, for that break alone. A repair reply cannot request
a move, approve a change or issue arbitrary commands.

## Letting an agent work on the open project

`basil mcp` uses the same port and checks for a second purpose, where the agent asks and the
viewer answers ([README](../README.md#let-your-agent-work-on-a-building)). It isn't an adapter, so
Basil sends it none of the requests above. It listens on port 4778.

| Viewer sends | Reply |
|---|---|
| `{"type":"hello","version":1}` | `{"version":1,"tools":17}`: the number is this tab's |
| `{"type":"next","viewer":17,"done":null}` | Held up to 20 seconds. Then `{"id":1,"tool":"find","arguments":{"name":"sink"}}`, `{}` if nothing was asked, or `{"replaced":true}` once another tab connected |
| `{"type":"next","viewer":17,"done":{"id":1,"found":{}}}` | The next call. A call that failed has `error`, in words, in place of `found` |
| `{"type":"bye","viewer":17}` | `{}` |

The viewer runs only the tools in `crates/basil-session/src/tools.rs`. `outline` and `find` read.
`change` and `sequence` propose, and the person keeps the proposal or not. With **Let it edit
without asking** ticked they edit at once, and `undo` takes back the agent's own last change. No
tool can tick it. Once an agent has proposed something, each answer has `yourLastChange`, whose
`outcome` is `waiting`, `kept`, `discarded`, `outdated` (what it touches changed first), `undone` or
`withdrawn`. A proposal stays for the person to choose after its agent stops. One that
replaces another they hadn't decided on has to be opened before it can be kept.
