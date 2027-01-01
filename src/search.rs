//! Bounded UTF-8 regex queries. Patterns, including global words, are data.
use crate::{Plan, Result, Session, actions};
use regex::RegexBuilder;
use std::fmt::Write;
use std::io::Read;
use std::path::Path;

const MAX_FILE: u64 = 8 * 1024 * 1024;
const MAX_OUTPUT: usize = 64 * 1024;
const MAX_MATCHES: usize = 100;

pub(crate) fn query(session: &Session, args: &[&str]) -> Result<Plan> {
    let (option, rest) = match args {
        [flag, rest @ ..] if flag.starts_with('-') => (*flag, rest),
        _ => ("", args),
    };
    let [path, pattern @ ..] = rest else {
        return Err("rx [-o|-gN|-CN] PATH PATTERN".into());
    };
    let mut pattern = pattern.join(" ");
    if let Some(key) = pattern.strip_prefix('@').filter(|v| crate::identifier(v)) {
        session.enabled("text")?;
        session.vocab.check_conflict(key)?;
        pattern = session
            .vocab
            .text
            .get(key)
            .ok_or("unknown regex text word")?
            .clone();
    }
    if pattern.is_empty() || pattern.len() > 4096 || pattern.contains('\0') {
        return Err("rx requires a pattern of 1–4096 bytes".into());
    }
    let count = |s: &str| {
        s.parse::<usize>()
            .map_err(|_| "expected a numeric rx option")
    };
    let (group, context) = match option {
        "" => (None, 0),
        "-o" => (Some(0), 0),
        s if s.starts_with("-g") => (Some(count(&s[2..])?), 0),
        s if s.starts_with("-C") => (None, count(&s[2..])?),
        _ => return Err("rx [-o|-gN|-CN] PATH PATTERN".into()),
    };
    if context > 20 {
        return Err("rx context limit is 20 lines".into());
    }
    Ok(Plan::Regex {
        path: actions::path_arg(session, path)?,
        pattern,
        group,
        context,
    })
}

pub(crate) fn search(
    path: &Path,
    pattern: &str,
    group: Option<usize>,
    context: usize,
) -> Result<String> {
    if !path.is_file() {
        return Err("expected a regular file".into());
    }
    let re = RegexBuilder::new(pattern)
        .size_limit(1024 * 1024)
        .dfa_size_limit(1024 * 1024)
        .build()
        .map_err(|e| format!("invalid regex: {e}"))?;
    if group.is_some_and(|g| g >= re.captures_len()) {
        return Err("regex capture group does not exist".into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_FILE + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE {
        return Err("rx file exceeds 8 MiB".into());
    }
    let text = std::str::from_utf8(&bytes).map_err(|_| "rx requires UTF-8")?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut out = String::new();
    if let Some(g) = group {
        // Group extraction scans the complete text so (?s) can span lines.
        for (i, caps) in re.captures_iter(text).enumerate() {
            if i >= MAX_MATCHES {
                out.push_str("[rx match limit reached]\n");
                break;
            }
            if let Some(m) = caps.get(g) {
                if out.len() + m.len() + 1 > MAX_OUTPUT {
                    return Err("rx output exceeds 64 KiB, refine the pattern".into());
                }
                writeln!(out, "{}", m.as_str()).unwrap();
            }
        }
    } else {
        // A rolling window avoids indexing every line in a large log and
        // coalesces overlapping context ranges without duplicate lines.
        let mut before = std::collections::VecDeque::new();
        let mut through = 0;
        let mut hits = 0;
        for (i, line) in text.lines().enumerate() {
            let n = i + 1;
            if re.is_match(line) {
                hits += 1;
                if hits > MAX_MATCHES {
                    out.push_str("[rx match limit reached]\n");
                    break;
                }
                through = n + context;
                for (j, prior) in before.drain(..) {
                    writeln!(out, "{j}: {prior}").unwrap();
                }
            }
            if n <= through {
                writeln!(out, "{n}: {line}").unwrap();
            } else if context > 0 {
                before.push_back((n, line));
                if before.len() > context {
                    before.pop_front();
                }
            }
            if out.len() > MAX_OUTPUT {
                return Err("rx output exceeds 64 KiB, refine the pattern".into());
            }
        }
    }
    if out.len() > MAX_OUTPUT {
        return Err("rx output exceeds 64 KiB, refine the pattern".into());
    }
    Ok(out)
}
