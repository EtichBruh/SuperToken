mod hook;
mod mcp;

use std::{
    io::{self, Write},
    path::PathBuf,
};
use supertoken::{Result, Session};

fn cli() -> Result<i32> {
    let argv: Vec<_> = std::env::args().skip(1).collect();
    if argv == ["hook"] {
        return hook::stdio();
    }
    let words: Vec<_> = argv.iter().map(String::as_str).collect();
    let (root, request) = match words.as_slice() {
        ["--root", path, rest @ ..] => (PathBuf::from(path), rest),
        ["--root"] => return Err("--root requires a directory".into()),
        rest => (PathBuf::from("."), rest),
    };
    let mut session = Session::open(&root)?;
    match request {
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
