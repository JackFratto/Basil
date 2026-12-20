# 0010. Keep service routes on their runs

- Status: Proposed
- Date: 2026-12-20

## Context

A plumber can move a sink without moving the waste run. The team needs to see
which end lost contact, even if a different fixture is nearby. A schedule link
only says when an element can be installed. It cannot describe an attachment.

## Decision

Store an optional path on the run entity. Its start, bends and end are in metres
in the run's local frame. Each end can name a component ID and a point in that
component's frame. Only this explicit attachment establishes intent. Keep the
run's identity, system, group, dates and schedule links on the entity.

Use the same serializable edit for direct and delegated changes. Derive warnings
from the current poses and route, including missing components. Never move the
run or reschedule work when checking contact.

## Consequences

Existing entity history covers route edits. A component can be removed and
restored under its original ID without discarding the attachment. Hosts must
reserve IDs referenced by routes when allocating new components. Projects
without routes keep their existing serialized shape.

A run's box still supplies the visible geometry. [LAYOUT-08](../backlog/layout.md#layout-08-sketch-service-routes-in-the-viewer)
covers drawing and picking segments. A bend edit alone will not change that box.
