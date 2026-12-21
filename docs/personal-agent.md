# Connect your own agent

Use a trusted adapter running on your computer. The adapter translates the
following requests for your model and holds any provider credentials. A model
API URL or an MCP server alone cannot answer this protocol. If your adapter
uses a hosted model, check its data policy before connecting.

Open **Agent**, enter the adapter port and press **Connect**. Choose a single
component and **Ask for move** to share its details. Check the translation
in metres before applying it. Undo works in the same viewer. Broken service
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
| Broken end | `{"type":"repair","id":2,"run":5,"side":"end","component":8,"start":[0,0.6,0],"bends":[[0,0,0]],"end":[0,-0.6,0],"target":[1,-0.6,0]}` | `{"id":2,"bends":[[0,0,0],[1,0,0]]}` |

Numbers in the examples are rounded. Echo the request ID once. Positions and
translations use metres, dates use UTC seconds. Move deltas use world axes.
Repair points use the run's local frame. Return the complete ordered list of
interior bends, up to 64. An empty list means a straight connection. Keep each
bend within 1,000 m of a point in the request, and each move within 1,000 m.
Basil rejects anything farther. For a valid repair, Basil
sets the broken end to the target, keeps the opposite end and both attachments,
and checks that adjacent points are distinct. This checks contact only.
The trades still assess clearance, slope and code compliance.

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
