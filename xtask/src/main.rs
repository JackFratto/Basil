//! `cargo xtask <command>`: Basil project automation, in Rust (no Node, no shell scripts).

#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a CLI reports to its terminal"
)]

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Duration;

type Result<T = ()> = std::result::Result<T, String>;

const HELP: &str = "\
cargo xtask <command>

  setup      Install/check the toolchain: wasm-bindgen-cli (matching Cargo.lock), trunk,
             and a chromedriver matching the local Chrome (cached in target/webdriver)
  dev        Serve the demo viewer with live reload (trunk serve) on http://localhost:5173
  desktop    Run the native desktop app (gpui, macOS). BASIL_BENCH=<frames> orbits and
             reports frame costs, then exits
  build      Release build of the demo viewer (apps/viewer/dist) and the npm package
  package    Generate the typed npm package from basil-wasm into target/npm/basil
  test       Run every test tier:
               1. native: core, conformance suite, fixtures, render invariants, generated docs/types
               2. wasm-bindgen tests in headless Chrome (fixture replay through the JS API, canvas viewer)
               3. WebDriver end-to-end tests driving the demo app with real mouse/keyboard input
             Flags: --native (tier 1 only), --browser (tiers 2 and 3 only)
  ci         fmt check + clippy (native and wasm32) + every test tier
  bless      Re-record fixture expectations and regenerate docs/invariants.md and types.d.ts
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    let result = match args.first().map(String::as_str) {
        Some("setup") => setup(),
        Some("dev") => dev(&rest),
        Some("desktop") => desktop(&rest),
        Some("build") => build(),
        Some("package") => package(),
        Some("test") => test(&rest),
        Some("ci") => ci(),
        Some("bless") => bless(),
        _ => {
            print!("{HELP}");
            Ok(())
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("\nxtask: {e}");
            ExitCode::FAILURE
        }
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives one level below the workspace root")
        .to_path_buf()
}

fn cargo() -> Command {
    let mut c = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    c.current_dir(root());
    c
}

fn run(mut cmd: Command) -> Result {
    let shown = format!(
        "{} {}",
        cmd.get_program().to_string_lossy(),
        cmd.get_args()
            .map(|a| a.to_string_lossy())
            .collect::<Vec<_>>()
            .join(" ")
    );
    eprintln!("\x1b[1m$ {shown}\x1b[0m");
    let status = cmd
        .status()
        .map_err(|e| format!("could not start `{shown}`: {e}"))?;
    status
        .success()
        .then_some(())
        .ok_or(format!("`{shown}` failed ({status})"))
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The wasm-bindgen version in Cargo.lock; the CLI must match it exactly.
fn wasm_bindgen_version() -> Result<String> {
    let lock = std::fs::read_to_string(root().join("Cargo.lock")).map_err(|e| e.to_string())?;
    let mut lines = lock.lines();
    while let Some(line) = lines.next() {
        if line == "name = \"wasm-bindgen\"" {
            let v = lines.next().unwrap_or_default();
            return Ok(v
                .trim_start_matches("version = ")
                .trim_matches('"')
                .to_string());
        }
    }
    Err("wasm-bindgen not found in Cargo.lock".into())
}

// ---------------------------------------------------------------------------------- setup

fn setup() -> Result {
    let want = wasm_bindgen_version()?;
    let have = output("wasm-bindgen", &["--version"]).unwrap_or_default();
    if !have.ends_with(&want) {
        let mut c = cargo();
        c.args([
            "install",
            "wasm-bindgen-cli",
            "--locked",
            "--version",
            &want,
        ]);
        run(c)?;
    }
    if output("trunk", &["--version"]).is_none() {
        let mut c = cargo();
        c.args(["install", "trunk", "--locked"]);
        run(c)?;
    }
    let driver = chromedriver()?;
    eprintln!(
        "\nready:\n  wasm-bindgen {want}\n  {}\n  chromedriver {}",
        output("trunk", &["--version"]).unwrap_or_default(),
        driver.display()
    );
    Ok(())
}

fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_file(&path, name) {
                return Some(found);
            }
        } else if path.file_name().is_some_and(|n| n == name) {
            return Some(path);
        }
    }
    None
}

/// A chromedriver for the local Chrome: `$CHROMEDRIVER`, else one cached in `target/webdriver`,
/// else downloaded (matching the installed Chrome) by thirtyfour's WebDriver manager.
fn chromedriver() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("CHROMEDRIVER")
        .map(PathBuf::from)
        .filter(|p| p.exists())
    {
        return Ok(p);
    }
    let cache = root().join("target/webdriver");
    let exe = if cfg!(windows) {
        "chromedriver.exe"
    } else {
        "chromedriver"
    };
    if let Some(p) = find_file(&cache, exe) {
        return Ok(p);
    }
    eprintln!(
        "downloading a chromedriver matching the local Chrome into {} ...",
        cache.display()
    );
    let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    rt.block_on(async {
        use thirtyfour::prelude::*;
        let manager = thirtyfour::manager::WebDriverManager::builder()
            .match_local()
            .cache_dir(cache.clone())
            .download_timeout(Duration::from_secs(300))
            .build();
        let mut caps = DesiredCapabilities::chrome();
        caps.set_headless().map_err(|e| e.to_string())?;
        let driver = manager
            .launch(caps)
            .await
            .map_err(|e| format!("could not start Chrome: {e}"))?;
        driver.quit().await.map_err(|e| e.to_string())
    })?;
    find_file(&cache, exe).ok_or_else(|| "chromedriver download did not produce a binary".into())
}

// ---------------------------------------------------------------------------------- build

fn trunk(args: &[&str]) -> Result {
    let mut c = Command::new("trunk");
    c.current_dir(root().join("apps/viewer")).args(args);
    run(c).map_err(|e| format!("{e}\n(install trunk with `cargo xtask setup`)"))
}

fn dev(extra: &[&str]) -> Result {
    let mut args = vec!["serve"];
    args.extend_from_slice(extra);
    trunk(&args)
}

fn desktop(extra: &[&str]) -> Result {
    let mut c = cargo();
    c.args(["run", "-p", "basil-desktop", "--"]).args(extra);
    run(c)
}

fn build() -> Result {
    trunk(&["build", "--release"])?;
    package()
}

fn package() -> Result {
    let mut c = cargo();
    c.args([
        "build",
        "-p",
        "basil-wasm",
        "--target",
        "wasm32-unknown-unknown",
        "--release",
    ]);
    run(c)?;
    let out = root().join("target/npm/basil");
    let _ = std::fs::remove_dir_all(&out);
    let mut c = Command::new("wasm-bindgen");
    c.current_dir(root()).args([
        "target/wasm32-unknown-unknown/release/basil_wasm.wasm",
        "--out-dir",
        out.to_str().ok_or("target dir path is not UTF-8")?,
        "--out-name",
        "basil",
        "--target",
        "web",
        "--typescript",
    ]);
    run(c)?;
    let version = env!("CARGO_PKG_VERSION");
    let manifest = format!(
        r#"{{
  "name": "@basil/engine",
  "version": "{version}",
  "description": "Basil VDC engine: Rust compiled to WebAssembly, WebGL2 rendering, 4D scenes. Generated by wasm-bindgen.",
  "type": "module",
  "main": "basil.js",
  "types": "basil.d.ts",
  "files": ["basil.js", "basil.d.ts", "basil_bg.wasm", "basil_bg.wasm.d.ts"],
  "sideEffects": false,
  "license": "MIT OR Apache-2.0"
}}
"#
    );
    std::fs::write(out.join("package.json"), manifest).map_err(|e| e.to_string())?;
    let readme = "# @basil/engine\n\nGenerated from `crates/basil-wasm` by `cargo xtask package`.\n\n\
```js\nimport init, { Viewer, BasilEngine } from \"@basil/engine\";\nawait init();\n\
const viewer = await Viewer.create(document.querySelector(\"canvas\"));\nviewer.frameAll();\n\
viewer.on((event) => console.log(event.type));\n```\n";
    std::fs::write(out.join("README.md"), readme).map_err(|e| e.to_string())?;
    let wasm = std::fs::metadata(out.join("basil_bg.wasm")).map_or(0, |m| m.len());
    eprintln!(
        "npm package: {} ({:.1} MB wasm)",
        out.display(),
        wasm as f64 / 1_048_576.0
    );
    Ok(())
}

// ---------------------------------------------------------------------------------- test

fn test(flags: &[&str]) -> Result {
    let native = !flags.contains(&"--browser");
    let browser = !flags.contains(&"--native");
    if native {
        // The desktop app is excluded: a test build of gpui is large and slow, and its only
        // tests (key mapping) run in CI's macOS job. `cargo xtask ci` still lints it.
        let mut c = cargo();
        c.args(["test", "--workspace", "--exclude", "basil-desktop"]);
        run(c)?;
    }
    if browser {
        let driver = chromedriver()?;
        // Tier 2: wasm-bindgen tests inside headless Chrome.
        let mut c = cargo();
        c.args([
            "test",
            "-p",
            "basil-wasm",
            "--target",
            "wasm32-unknown-unknown",
        ])
        .env("CHROMEDRIVER", &driver);
        run(c)?;
        // Tier 3: WebDriver drives the real demo app.
        trunk(&["build"])?;
        let mut c = cargo();
        c.args([
            "test",
            "-p",
            "basil-viewer",
            "--test",
            "browser",
            "--",
            "--ignored",
            "--test-threads=4",
        ])
        .env("CHROMEDRIVER", &driver);
        run(c)?;
    }
    Ok(())
}

fn ci() -> Result {
    let mut c = cargo();
    c.args(["fmt", "--all", "--check"]);
    run(c)?;
    let mut c = cargo();
    c.args([
        "clippy",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ]);
    run(c)?;
    let mut c = cargo();
    c.args([
        "clippy",
        "--target",
        "wasm32-unknown-unknown",
        "--all-targets",
        "-p",
        "basil-render",
        "-p",
        "basil-session",
        "-p",
        "basil-sample",
        "-p",
        "basil-web",
        "-p",
        "basil-wasm",
        "-p",
        "basil-viewer",
        "--",
        "-D",
        "warnings",
    ]);
    run(c)?;
    test(&[])
}

fn bless() -> Result {
    let mut c = cargo();
    c.args([
        "test",
        "-p",
        "basil-conformance",
        "--test",
        "fixtures",
        "--test",
        "docs_in_sync",
    ])
    .env("BASIL_BLESS", "1");
    run(c)?;
    let mut c = cargo();
    c.args(["test", "-p", "basil-wasm", "--test", "typescript"])
        .env("BASIL_BLESS", "1");
    run(c)
}
