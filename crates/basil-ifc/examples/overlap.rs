//! Compare two local IFC files. Only aggregate counts may leave the process.

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<(), &'static str> {
    use std::io::{self, Write};

    let mut args = std::env::args_os().skip(1);
    let (Some(old), Some(new), None) = (args.next(), args.next(), args.next()) else {
        return Err("usage: overlap <old.ifc> <new.ifc>");
    };
    // Raw I/O and parser diagnostics may contain paths or data from the model.
    let old = std::fs::read(old).map_err(|_| "cannot read old export")?;
    let new = std::fs::read(new).map_err(|_| "cannot read new export")?;
    let report =
        basil_ifc::global_id_overlap(&old, &new).map_err(|_| "cannot parse IFC exports")?;
    writeln!(
        io::stdout().lock(),
        "old_products={} new_products={} matched={} old_only={} new_only={} ambiguous={}",
        report.old_products,
        report.new_products,
        report.matched.len(),
        report.old_only.len(),
        report.new_only.len(),
        report.ambiguous.len(),
    )
    .map_err(|_| "cannot write counts")
}

// Cargo also builds examples during browser tests. File paths only apply to the native host.
#[cfg(target_arch = "wasm32")]
fn main() {}
