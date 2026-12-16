# IFC sample files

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
