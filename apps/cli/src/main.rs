//! `basil mcp [folder]`: Basil's functions for coding agents such as Claude Code and Codex, over
//! the Model Context Protocol. An agent starts it and talks to it on standard input and output.

#![expect(clippy::print_stderr, reason = "a command-line program")]

mod mcp;
mod tools;

use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "\
usage: basil mcp [folder]
Serves Basil's functions to a coding agent over MCP, on standard input and output. They read
models in the folder (this one, if none is given) and write new project files there.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let folder = match args[..] {
        ["mcp"] => ".",
        ["mcp", folder] => folder,
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let served = tools::Folder::new(Path::new(folder))
        .and_then(|folder| mcp::serve(&folder, std::io::stdin().lock(), std::io::stdout().lock()));
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("basil mcp: {e}");
            ExitCode::FAILURE
        }
    }
}
