mod hook;
#[cfg(feature = "mcp")]
mod mcp;

use std::{
    io::{self, Write},
    path::PathBuf,
};
use supertoken::{Result, Session};

fn cli() -> Result<i32> {
    let argv: Vec<_> = std::env::args().skip(1).collect();
    if argv == ["--version"] || argv == ["version"] {
        println!(
            "SuperToken {} (SQLite {})",
            env!("CARGO_PKG_VERSION"),
            rusqlite::version()
        );
        return Ok(0);
    }
    if argv == ["hook"] {
        return hook::stdio(hook::Host::Codex);
    }
    if argv == ["hook", "claude"] {
        return hook::stdio(hook::Host::Claude);
    }
    let words: Vec<_> = argv.iter().map(String::as_str).collect();
    if let [mode @ ("plugin" | "plugin-encoded"), sid, line] = words.as_slice() {
        let line = if *mode == "plugin" {
            line.to_string()
        } else {
            hook::decode(line)
        };
        let out = Session::plugin_line(
            &std::env::current_dir().map_err(|e| e.to_string())?,
            sid,
            &line,
        )?;
        io::stdout()
            .write_all(out.as_bytes())
            .map_err(|e| e.to_string())?;
        return Ok(0);
    }
    let (root, request) = match words.as_slice() {
        ["--root", path, rest @ ..] => (PathBuf::from(path), rest),
        ["--root"] => return Err("--root requires a directory".into()),
        rest => (PathBuf::from("."), rest),
    };
    if matches!(request, [] | ["help" | "--help" | "-h"]) {
        println!("{}", supertoken::HELP);
        return Ok(0);
    }
    let mut session = Session::open(&root)?;
    match request {
        #[cfg(feature = "mcp")]
        ["mcp"] => {
            mcp::serve(session)?;
            Ok(0)
        }
        ["write", filename, rest @ ..] => {
            supertoken::write_new(session.root(), filename, session.resolve(rest)?)?;
            println!("Created {filename}");
            Ok(0)
        }
        _ => {
            let out = session.execute(request, false)?;
            if let Err(e) = io::stdout().write_all(out.stdout.as_bytes())
                && e.kind() != io::ErrorKind::BrokenPipe
            {
                return Err(e.to_string());
            }
            eprint!("{}", out.stderr);
            Ok(out.code)
        }
    }
}

fn main() {
    std::process::exit(cli().unwrap_or_else(|e| {
        eprintln!("st: {e}");
        2
    }));
}
