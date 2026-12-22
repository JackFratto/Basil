# Connect your own agent

Use a trusted adapter running on your computer. The adapter translates the
following requests for your model and holds any provider credentials. A model
API URL or an MCP server alone cannot answer this protocol. If your adapter
uses a hosted model, check its data policy before connecting.

Open **Agent**, enter the adapter port and press **Connect**. Choose a single
component and **Ask for move** to share its details. Check the translation
in metres before applying it. With a pipe or tray selected, **Ask for path**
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
| Ask for move | `{"type":"move","id":1,"entity":8,"name":"Sink","origin":[-1.2,-0.04,1.2],"size":[0.56,0.48,0.2],"start":1804636800,"end":null}` | `{"id":1,"delta":[1,0,0]}` |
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
