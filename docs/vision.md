# Vision

Basil shortens the time between the first sketch and a design the team can build.
The 4D viewer is where people design together. They assemble a building on its site,
see how the parts fit, and play through how it will go up. When the design changes,
they can revisit the same decisions in space and time.

## Who it is for

Architects, builders, plumbing and electrical teams, and BIM and VDC coordinators all
make decisions about the same building. Start with small projects such as cafés and
houses. Leave high-rise projects for later.

In the [first demo](plans/active/cafe-coordination.md), the café counter moves.
Where can the sink drain go now? Can the cable tray still pass behind the cabinets?
Which parts have to go in before the counter closes access? A designer, plumber
and electrician should be able to answer from the same scene.

## What people design in Basil

**The team designs the building by assembling it.** Start with a rough layout on a
site, ready-made parts, an imported model, or a combination. Draw a floor to size,
place a beam, try a different position for a pipe, then scrub through installation.
The question is whether the arrangement works, both when finished and along the way.

**Trades can change the layout.** Move components, sketch and revise pipe and cable
routes, inspect fit and adjust installation order. An electrician can sketch a route
directly and ask their agent to change when it goes in.

**A broken connection needs a decision.** When moving the sink disconnects its drain,
Basil flags the break and leaves the pipe in place. The plumber can fix it manually.
If they have connected their own AI agent, it automatically proposes a repair. They
can accept the proposal, modify it before accepting, or decline it. Only an accepted
repair changes the route. The flag remains until the connection is restored.

**Individual component models come from elsewhere.** Choose and place a fitting in
the scene. Use a specialist tool to model its threads, edit its mesh or build a
parametric family of fittings. The same boundary applies to AI actions. Use existing
parts and project assets for the MVP. Revisit a curated asset library after the MVP.

## Principles

1. **People direct the work.** Anyone can lay out, sequence, check and revise the scene
   by hand or with an agent. People decide whether to apply proposed repairs.
   A model acts through the same `Command`s and `Action`s as the UI, so the same invariants
   check its changes, undo reverts them, and they can be replayed
   ([ADR 0007](decisions/0007-ai-acts-through-commands.md), proposed).
2. **Bring your own agent.** Each collaborator can connect a compatible agent of their
   choice, hosted or local, or work without one. Basil gives it a few tools, each
   a task, over an open protocol. The MVP needs no shared project agent.
3. **Contextualism.** A building is designed for its place, so the place comes first. The
   terrain, its survey and what surrounds the building belong in the same 4D scene, and the
   land is drawn so you read it before the building on it: topographically, with contours,
   in neutral tones that leave color to the design
   ([plan](plans/active/terrain-and-survey.md)). The views follow how architects draw a
   building in its context, which is why axonometric views come next
   ([plan](plans/active/axonometric-views.md)). The f64 core already holds survey-scale
   coordinates: CAM-017 and REN-003 check that precision holds 10^7 m from the origin.
4. **Time is first-class.** Every element has a lifespan and install logic, so the model and
   the schedule cannot disagree.
5. **The spec is executable.** Invariants and fixtures pin the behavior, so people and agents
   can change the code quickly without breaking it.

## How we will know it helps

Look for less time from a proposed change to an agreed layout and fewer decisions
reopened on site. Ask the people on both sides of a recent change who spotted it,
what they had to redraw or resend, and how long they waited for a decision.
Our earlier estimate of three to six months from draft to construction is unverified.

- How much of the time is coordination: clash rounds, RFIs, and model and schedule updates?
- How much is waiting on approvals and permits, which software can prepare for but not shorten?
- How much comes from surprises on site that better survey data would have shown earlier?

The first desk research
([Architects: from design draft to the start of construction](research/2026-12-architects-draft-to-construction.md))
found no published measure of any of these. Check what architects report against
the experience of builders and trades on the same projects.

## Inspiration

[SolidCraft](https://github.com/tangency-labs/solidcraft) is an open-source parametric CAD app
in Rust. Everything a user can do in it is a command with JSON parameters
([Hackaday](https://hackaday.com/2026/10/17/solidcraft-is-parametric-automation-friendly-cad-for-desktop-and-browser/)),
and its desktop app, browser app, headless CLI and MCP server all run the same commands. Basil
has the first half already: serializable commands and actions, JSON fixtures and a typed
JavaScript API. The [agent command surface](plans/active/agent-command-surface.md) plan is the
second half.
