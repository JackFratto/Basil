//! `cargo xtask check-arch`: the crate map in `AGENTS.md`, checked against `cargo metadata`.
//!
//! Each row of the map names a crate's directory and the crates it may depend on. A crate's
//! normal and build dependencies on our own crates must be in its row, and a row ending in
//! "only" lists every dependency the crate may have, ours or not. Dev-dependencies aren't
//! checked.

use std::path::Path;

use super::{Result, cargo, root};

const ARCH_HELP: &str = "\
How to fix: remove the dependency, or, if the architecture should change, change the crate's row
in the map in AGENTS.md (in a pull request of its own, so a person sees the change). The map keeps
basil-core pure and the hosts thin (AGENTS.md, rules 1 and 2).";

/// One of our crates, and the names of its normal and build dependencies.
#[derive(Debug)]
struct Member {
    name: String,
    /// Relative to the workspace root, with `/` separators: `crates/basil-core`.
    dir: String,
    deps: Vec<String>,
}

/// One row of the map: a crate's directory and the names in its "Depends on" column.
#[derive(Debug)]
struct Row {
    dir: String,
    allowed: Vec<String>,
    /// The column ends in "only": the list covers every dependency, not just our own crates.
    only: bool,
}

pub(super) fn run() -> Result {
    let root = root();
    let map =
        std::fs::read_to_string(root.join("AGENTS.md")).map_err(|e| format!("AGENTS.md: {e}"))?;
    let out = cargo()
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .output()
        .map_err(|e| format!("could not run `cargo metadata`: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "`cargo metadata` failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let metadata: serde_json::Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("could not read `cargo metadata` output: {e}"))?;
    let members = members(&metadata, &root);
    let problems = check(&map, &members)?;
    if problems.is_empty() {
        eprintln!(
            "check-arch: {} crates follow the map in AGENTS.md",
            members.len()
        );
        return Ok(());
    }
    Err(format!(
        "check-arch found {} problem(s):\n  {}\n{ARCH_HELP}",
        problems.len(),
        problems.join("\n  ")
    ))
}

/// Our crates, from `cargo metadata --no-deps` output.
fn members(metadata: &serde_json::Value, root: &Path) -> Vec<Member> {
    let packages = metadata["packages"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    packages
        .iter()
        .map(|p| {
            let manifest = Path::new(p["manifest_path"].as_str().unwrap_or_default());
            let dir = manifest.parent().unwrap_or(manifest);
            let dir = dir
                .strip_prefix(root)
                .unwrap_or(dir)
                .to_string_lossy()
                .replace('\\', "/");
            let deps = p["dependencies"]
                .as_array()
                .map_or(&[][..], Vec::as_slice)
                .iter()
                .filter(|d| d["kind"].as_str() != Some("dev"))
                .filter_map(|d| d["name"].as_str().map(str::to_string))
                .collect();
            Member {
                name: p["name"].as_str().unwrap_or_default().to_string(),
                dir,
                deps,
            }
        })
        .collect()
}

/// The rows of the table under `## Map` in `AGENTS.md`.
fn rows(map: &str) -> Result<Vec<Row>> {
    let rows: Vec<Row> = map
        .lines()
        .skip_while(|l| l.trim() != "## Map")
        .skip(1)
        .take_while(|l| !l.starts_with("## "))
        .filter_map(|l| {
            let cells: Vec<&str> = l.split('|').map(str::trim).collect();
            // `| `path` | what it is | depends on |` splits into five cells.
            let [_, path, _, depends, _] = cells.as_slice() else {
                return None;
            };
            let dir = path.strip_prefix('`')?.strip_suffix('`')?;
            let (list, only) = match depends.strip_suffix(" only") {
                Some(list) => (list, true),
                None => (*depends, false),
            };
            let allowed = list
                .split(',')
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(str::to_string)
                .collect();
            Some(Row {
                dir: dir.to_string(),
                allowed,
                only,
            })
        })
        .collect();
    if rows.is_empty() {
        return Err(
            "couldn't read the map in AGENTS.md: expected a table under `## Map` with rows like \
             `| `crates/basil-core` | what it is | glam, serde only |`"
                .into(),
        );
    }
    Ok(rows)
}

/// Every dependency that breaks the map, as a sentence.
fn check(map: &str, members: &[Member]) -> Result<Vec<String>> {
    let rows = rows(map)?;
    let ours = |name: &str| members.iter().any(|m| m.name == name);
    // The map writes our crates without the prefix: `core` is `basil-core`.
    let resolve = |name: &str| {
        let prefixed = format!("basil-{name}");
        if ours(&prefixed) {
            prefixed
        } else {
            name.to_string()
        }
    };
    let mut problems = Vec::new();
    for m in members {
        let Some(row) = rows.iter().find(|r| r.dir == m.dir) else {
            problems.push(format!(
                "{} ({}) has no row in the map in AGENTS.md: add one that says what it may \
                 depend on",
                m.name, m.dir
            ));
            continue;
        };
        let allowed: Vec<String> = row.allowed.iter().map(|n| resolve(n)).collect();
        for dep in &m.deps {
            if (ours(dep) || row.only) && !allowed.contains(dep) {
                let list = if row.allowed.is_empty() {
                    "nothing of ours".to_string()
                } else {
                    format!(
                        "{}{}",
                        row.allowed.join(", "),
                        if row.only { " only" } else { "" }
                    )
                };
                problems.push(format!(
                    "{} depends on {dep}, but its row in the map allows {list}",
                    m.name
                ));
            }
        }
    }
    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: &str = "\
## Map

| Path | What it is | Depends on |
|---|---|---|
| `crates/basil-core` | Pure Rust | glam, serde only |
| `crates/basil-render` | Drawing | core |
| `apps/viewer` | Browser demo | render, core |

Text after the table.

## Rules
";

    fn member(name: &str, dir: &str, deps: &[&str]) -> Member {
        Member {
            name: name.into(),
            dir: dir.into(),
            deps: deps.iter().map(|d| (*d).to_string()).collect(),
        }
    }

    #[test]
    fn a_workspace_that_follows_the_map_passes() {
        let members = [
            member("basil-core", "crates/basil-core", &["glam", "serde"]),
            member(
                "basil-render",
                "crates/basil-render",
                &["basil-core", "wgpu"],
            ),
            member(
                "basil-viewer",
                "apps/viewer",
                &["basil-render", "basil-core", "js-sys"],
            ),
        ];
        assert_eq!(check(MAP, &members), Ok(vec![]));
    }

    #[test]
    fn breaking_the_map_names_each_dependency_and_unmapped_crate() {
        let members = [
            member("basil-core", "crates/basil-core", &["glam", "wgpu"]),
            member("basil-render", "crates/basil-render", &["basil-viewer"]),
            member("basil-viewer", "apps/viewer", &[]),
            member("basil-ifc", "crates/basil-ifc", &["basil-core"]),
        ];
        let problems = check(MAP, &members).expect("the map parses");
        assert_eq!(
            problems,
            [
                "basil-core depends on wgpu, but its row in the map allows glam, serde only",
                "basil-render depends on basil-viewer, but its row in the map allows core",
                "basil-ifc (crates/basil-ifc) has no row in the map in AGENTS.md: add one that \
                 says what it may depend on",
            ]
        );
    }
}
