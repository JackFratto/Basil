# 0009. Read IFC with ifc-lite

- Status: Accepted
- Date: 2026-12-14

## Context

Architects author their models in Revit, ArchiCAD or Rhino and exchange them as IFC, so Basil's
first promise is to open their IFC file
([roadmap](../roadmap.md); [findings 9, 10 and 14](../research/2026-12-architects-draft-to-construction.md#findings)).
The library that reads IFC has to meet four conditions:

- It's Rust, usable from crates.io without npm ([ADR 0005](0005-everything-in-rust.md)).
- It builds for `wasm32-unknown-unknown`, because the viewer runs in the browser.
- It reads IFC2X3, IFC4 and IFC4X3, the schemas architects export.
- Its licence fits a product licensed MIT OR Apache-2.0. `deny.toml` is the gate.

Five options were compared:

| | ifc-lite | oxideav-ifc | openbim-ifc | IfcOpenShell | web-ifc |
|---|---|---|---|---|---|
| Language | Rust | Rust | Rust | C++, Python bindings | C++ compiled to WASM |
| Licence | MPL-2.0 | MIT | AGPL-3.0, or commercial | LGPL-3.0 | MPL-2.0 |
| Usable as crates, without npm | Yes: v33.0.0, 7 Dec 2026, released weekly | Yes: v0.0.5, first released Jun 2026 | Yes: v0.42 | No | No: an npm package |
| Schemas | IFC2X3, IFC4, IFC4X3, IFC5 | A slice of IFC4 | Not tested: the licence rules it out | All | IFC2X3, IFC4, IFC4X3 |
| wasm32 | Builds, and runs in headless Chrome | Builds | Not tested | Through Emscripten, not as a Rust crate | Yes, through JavaScript |
| Products found in Building-Architecture (IFC4) | 20 of 20 | 7 | | | |

A spike tested the two Rust options with an MIT-compatible licence, plus ifc-lite under its own
licence. It used buildingSMART's sample files (CC BY 4.0). The spike code is on the
[`spike/ifc-01-library`](https://github.com/NickJaNinja/Basil/tree/spike/ifc-01-library/spikes/ifc-01)
branch.

ifc-lite's results, from a release build on a desktop PC, with Chrome measured through
wasm-bindgen-test:

| File | Size | Products | Listing them | Tessellating them |
|---|---|---|---|---|
| Building-Architecture, IFC2X3 | 90 KB | 19 | 0.4 ms | 14 products, 1,170 triangles, 2.1 ms |
| Building-Architecture, IFC4 | 138 KB | 20 | 0.1 ms (Chrome 0.2 ms) | 14 products, 1,170 triangles, 2.0 ms (Chrome 1.6 ms) |
| Building-Architecture, IFC4X3 | 138 KB | 20 | 0.1 ms | 14 products, 1,170 triangles, 1.9 ms |
| Building-Landscaping, IFC4 | 1.0 MB | 8 | 0.1 ms | 6 products, 4,811 triangles, 9.3 ms |
| Infra-Bridge, IFC4 | 1.7 MB | 77 | 0.3 ms (Chrome 0.8 ms) | 48 products, 13,292 triangles, 19 ms (Chrome 16 ms) |

- **Failures.** Every product had a GlobalId, and no product failed to tessellate.
- **WASM size.** Built with `opt-level = "s"` and LTO, before wasm-opt:
  - The parser (`ifc-lite-core`) is 0.32 MB.
  - The parser and geometry (`ifc-lite-geometry`) together are 5.1 MB.
  - For scale, Basil's own `basil_wasm.wasm` is 6.0 MB, built the same way.
- **GlobalIds and names.** The GlobalId is attribute 0, as IFC's 22-character string. The name
  is attribute 2, with STEP's string escapes decoded.
- **Which entities are products.** `is_subtype_of_for_schema` follows the inheritance of the
  file's own schema, so one test covers all three schemas.
- **Properties.** `ifc-lite-core` has no property-set API of its own. IFC-05 either follows
  `IfcRelDefinesByProperties` through its decoder or uses `ifc-lite-processing`.

oxideav-ifc found 7 of the house's 20 products and 22 of the bridge's 77. It types only part of
IFC4, and it's young: five releases in six months.

## Decision

- **Basil reads IFC with ifc-lite.** `ifc-lite-core` covers listing products, types, groups
  and properties (IFC-02 to IFC-05). `ifc-lite-geometry` is added when IFC-06 tessellates.
- **Only `basil-ifc` depends on ifc-lite**, and its public types are Basil's own. ifc-lite went
  through 33 major versions in a year, so this keeps each upgrade inside one crate. The
  workspace pins the major version, and upgrades are deliberate.
- **`basil-ifc` takes a file's bytes, not its path,** so the same code runs in the browser.
- **MPL-2.0 is allowed for the `ifc-lite-*` crates only.** Each crate gets an exception in
  `deny.toml`, pointing here, in the pull request that adds it to the tree. In practice:
  - We ship ifc-lite unmodified.
  - If we change ifc-lite's own files, we publish those changes, so fixes go upstream.
  - Our own code stays MIT OR Apache-2.0.

## Consequences

- IFC-02 to IFC-05 can start, and all three schemas work from the first task.
- Reading a file is fast enough to do in the browser's main thread. Products in a 1.7 MB file
  are listed in under a millisecond.
- **Geometry is the cost.** It adds up to about 4.7 MB of WASM before wasm-opt, so IFC-06 and
  IFC-07 measure it in the viewer's bundle and may load it on demand or in a worker (IFC-09).
- **The library moves fast.** Upgrades are a task each, checked by `basil-ifc`'s tests against
  the sample files.
- **A second licence is in the product.** Changes to ifc-lite go upstream rather than into a
  private fork.
- **If MPL-2.0 ever has to go,** oxideav-ifc is the MIT fallback. Today it would cost most of
  the schema coverage.
- **The decision can be reversed.** Only `basil-ifc` touches ifc-lite. A different library means
  a new ADR that supersedes this one, and changes inside that one crate. Its tests against the
  sample files say whether the replacement reads the same products.
