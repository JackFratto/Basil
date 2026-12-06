//! Replay every `conformance/fixtures/*.json` on the reference engine.
//! `BASIL_BLESS=1` (re)records the `expect` block of each fixture.

use basil_conformance::fixtures::{Expected, fixtures_dir, load_all};
use basil_core::Engine;

#[test]
fn fixtures_replay() {
    let bless = std::env::var_os("BASIL_BLESS").is_some();
    let all = load_all(&fixtures_dir());
    assert!(
        !all.is_empty(),
        "no fixtures found in {}",
        fixtures_dir().display()
    );
    let mut failures = Vec::new();
    for (path, mut fixture) in all {
        let mut engine = Engine::new();
        let obs = match fixture.replay(&mut engine) {
            Ok(o) => o,
            Err(e) => {
                failures.push(format!("{}: {e}", path.display()));
                continue;
            }
        };
        if bless {
            fixture.expect = Some(Expected::from(&obs));
            let json = serde_json::to_string_pretty(&fixture).unwrap() + "\n";
            std::fs::write(&path, json).unwrap();
        } else if let Err(e) = fixture.compare(&obs) {
            failures.push(e);
        }
    }
    assert!(
        failures.is_empty(),
        "fixture failures:\n{}",
        failures.join("\n")
    );
}
