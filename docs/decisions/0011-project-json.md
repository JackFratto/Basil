# 0011. Versioned JSON scene snapshots

- Status: Accepted
- Date: 2026-12-20

## Context

The café needs to reopen with the same attachment intent and install order.
There is no released project format yet. Existing conformance data uses JSON
and the current scene is self-contained.

## Decision

Use a UTF-8 JSON object with integer version 1 and a scene. The scene owns
entities, groups, systems, terrain and the project tolerance. Omitted routes
mean ordinary geometry and an omitted tolerance uses the existing scene
default. Require a version, reject unknown versions and explicitly migrate
older versions before validation when the format evolves.

The session crate encodes bytes and rebuilds an engine through its commands.
Hosts handle file I/O. Leave camera, selection, time cursor, tool state, agent
connections, proposals, history and derived warnings out. Location and saved
views can be added as optional project fields when they exist.

## Consequences

At an assumed 500 bytes per entity, 20,000 boxes take about 10 MB. Unique
meshes with 100 vertices at 30 bytes and 150 triangles at 12 bytes each
would add about 96 MB in text, before normals or material data. This is a
planning estimate. Revisit shared meshes and a binary payload with MESH-01
before committing to a mesh representation. A separate version lets readers
reject unsupported files without changing an open project.

The decision can be reversed. Only `basil_session::project` knows the format, so
another one means a new ADR that supersedes this one and changes inside that module.
It costs little until people have saved files. After that, the replacement also keeps
a reader for version 1, so their projects still open.
