//! `docs/invariants.md` must match the registry. Regenerate with `BASIL_BLESS=1`.

use basil_conformance::registry::render_markdown;
use std::path::Path;

#[test]
fn invariants_doc_matches_registry() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/invariants.md");
    let want = render_markdown();
    if std::env::var_os("BASIL_BLESS").is_some() {
        std::fs::write(&path, &want).unwrap();
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        have == want,
        "docs/invariants.md is out of date with the invariant registry.\n\
         Run: BASIL_BLESS=1 cargo test -p basil-conformance --test docs_in_sync"
    );
}
