//! `basil mcp [folder]`: Basil's functions for coding agents such as Claude Code and Codex, over
//! the Model Context Protocol. An agent starts it and talks to it on standard input and output.

#![expect(clippy::print_stderr, reason = "a command-line program")]

mod link;
mod mcp;
mod tools;

use link::Link;
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "\
usage: basil mcp [--port 4778] [--origin http://localhost:5173] [folder]
Serves Basil's functions to a coding agent over MCP, on standard input and output. They read
models in the folder (this one, if none is given) and write new project files there. They also
read the project open in Basil, once a person connects it to the port under Agent. The origin is
where Basil is served from.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let Some((port, origin, folder)) = parse(&args) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let served = tools::Folder::new(Path::new(folder)).and_then(|folder| {
        let link = Link::listen(port, origin);
        mcp::serve(
            &tools::Reach { folder, link },
            std::io::stdin().lock(),
            std::io::stdout().lock(),
        )
    });
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("basil mcp: {e}");
            ExitCode::FAILURE
        }
    }
}

fn parse<'a>(args: &[&'a str]) -> Option<(u16, &'a str, &'a str)> {
    let (mut port, mut origin, mut folder) = (link::DEFAULT_PORT, link::DEFAULT_ORIGIN, None);
    let ["mcp", rest @ ..] = args else {
        return None;
    };
    let mut rest = rest;
    loop {
        rest = match rest {
            ["--port", n, rest @ ..] => {
                port = n.parse().ok()?;
                rest
            }
            ["--origin", site, rest @ ..] => {
                origin = site;
                rest
            }
            [path, rest @ ..] if folder.is_none() && !path.starts_with("--") => {
                folder = Some(*path);
                rest
            }
            [] => return Some((port, origin, folder.unwrap_or("."))),
            _ => return None,
        };
    }
}
