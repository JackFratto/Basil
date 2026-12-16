# IFC sample files

## Two storeys

[`TwoStoreys.ifc`](TwoStoreys.ifc) is an original synthetic IFC4 model under the
repository license. The project, Courtyard site and Studio building share an origin
at (0, 0, 0) with Z up. Lengths are millimetres. Both the file and the building's
aggregation list put Upper before Ground to catch accidental use of file order.

| Product | GlobalId | Parent or container |
|---|---|---|
| Courtyard | `0Basil0000000000000002` | Two storeys (project) |
| Studio | `0Basil0000000000000003` | Courtyard |
| Upper | `0Basil0000000000000004` | Studio, elevation 3000 mm |
| Ground | `0Basil0000000000000005` | Studio, elevation 0 mm |
| Lobby wall | `0Basil0000000000000009` | Ground |
| Gallery wall | `0Basil0000000000000011` | Upper |

Each rectangular profile is centred on its placement and extruded along +Z.
The Lobby wall has `Pset_WallCommon.FireRating` equal to `REI60`.

| Wall | Local centre at base (mm) | Length × thickness × height (mm) | World minimum (m) | World maximum (m) |
|---|---|---|---|---|
| Lobby | (2000, 100, 0) | 4000 × 200 × 2800 | (0, 0, 0) | (4, 0.2, 2.8) |
| Gallery | (2000, 1100, 0) | 3000 × 200 × 2600 | (0.5, 1, 3) | (3.5, 1.2, 5.6) |

## buildingSMART house

`Building-Architecture-IFC2X3.ifc`, `Building-Architecture-IFC4.ifc` and
`Building-Architecture-IFC4X3.ifc` are `Simple-Scene/Building-Architecture.ifc` from
buildingSMART's [Sample-Test-Files](https://github.com/buildingSMART/Sample-Test-Files), in its
IFC 2.3.0.1, IFC 4.0.2.1 and IFC 4.3.2.0 folders, unchanged.

(C) buildingSMART International Ltd. Licensed under the
[Creative Commons Attribution 4.0 International License](https://creativecommons.org/licenses/by/4.0/).

## Compare two local IFC exports

Build the native example from the workspace root. Run the executable directly so that
Cargo cannot echo the file arguments if the command fails. Use `overlap.exe` on Windows.

```sh
cargo build -p basil-ifc --example overlap
target/debug/examples/overlap crates/basil-ifc/tests/data/Building-Architecture-IFC2X3.ifc crates/basil-ifc/tests/data/Building-Architecture-IFC4.ifc
```

Expected output for the public files above, with the older export first

```text
old_products=19 new_products=20 matched=19 old_only=0 new_only=1 ambiguous=0
```

For your own revisions, substitute the two authorized local paths. The first two
counts include every product. Each distinct, case-sensitive GlobalId contributes to
one of the remaining counts. An ID repeated in either file counts once as ambiguous.
A match means the ID occurs exactly once in each export. The product may have changed.

The example prints only counts on success. On failure it exits with a generic error
and no report. Only share aggregate results you have permission to share.
