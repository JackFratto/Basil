# 0015. Install links can join groups

- Status: Accepted
- Date: 2026-12-25

## Context

The first sequence nearly every building gets is storey by storey. Install links join only
elements, so saying "Level 2 after Level 1" for two storeys of 1,000 elements takes 1,000,000
links. That is too many to draw, save or edit.

Linking each upper element to the latest one below takes 1,000 links, but goes wrong as soon as
another element becomes the latest. A milestone element between storeys takes 2,000 links, puts a
made-up element in the model and misses elements added later. Setting dates without links leaves
nothing to follow a delay.

## Decision

A group can install after other groups, each with a lag, as an element can after elements.

- Every element in the group, at any depth, installs at least the lag after the latest install
  date in the other group. An element obeys its own links too: the later date wins.
- An empty group passes its own wait on, so emptying a storey doesn't cut the one above loose.
- An element with no install date is already there. It holds nothing up, as with element links, and
  waits for no group: sequencing a renovation doesn't turn what stands there into new work. It gets
  a date only from a person, or from a link of its own to something dated.
- A loop through any mix of groups and elements is refused, whether it comes from a link, from
  moving an element or a group, or from a file. So is a link between a group and one inside it.
- Removing a group removes its links, and no date moves.
- Groups and elements that change together are restored together on undo, because the state in
  between could push dates or be a loop.
- Project files become version 3. Versions 1 and 2 still open.
- A storey from an IFC file keeps the elevation the file gives it, and sequencing lowest first goes
  by that. Where its elements are isn't enough: in a real house, 1,871 railings for the whole height
  are filed under the basement. If any group being sequenced has no elevation, their order comes
  from their elements.

**Example.** A1 and A2 are below, B1 and B2 above. B1 already follows A1 by 3 days. Sequence at 1
day, then delay A2:

| | A1 | A2 | B1 | B2 | Links |
|---|---|---|---|---|---|
| Before | 0 | 0 | 3 | 0 | A1→B1 (3 d) |
| After Sequence | 0 | 0 | 4 | 1 | A1→B1 (3 d), A→B (1 d) |
| A2 delayed to day 5 | 0 | 5 | 6 | 6 | the same |

Sequence moves B as a block to start a day after A, so B1 stays 3 days after B2. The delay then
pushes each only as far as it must.

## Consequences

- Two storeys need one link, whatever they hold. The scheduler adds two nodes per group, its start
  and its finish, so its work grows with elements plus links.
- Moving an element into a linked group can push dates, or be refused.
- SCH-001 to SCH-005 now speak of groups as well as elements.
- An older build refuses a version 3 file rather than losing its links.

It can be reversed with a later file version that turns each group link into element links, or
drops them and keeps the dates.
