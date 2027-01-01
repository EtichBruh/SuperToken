//! Compact responses are explicit. Ordinary reads and captures remain literal.
use crate::{Plan, Result, actions::READ, storage::fingerprint};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fmt::Write;
use std::io::{BufRead, BufReader};
use std::path::Path;

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct History {
    entries: VecDeque<Seen>,
    pub saved: usize,
}

#[derive(Serialize, Deserialize)]
struct Seen {
    key: i64,
    body: i64,
    start: usize,
    lines: Vec<i64>,
}

impl History {
    // At most 4096 line fingerprints across 32 recent reads. The file is
    // always read again so changing bytes invalidate even same-size edits.
    pub fn remember(
        &mut self,
        plan: &Plan,
        text: &mut String,
        fresh: bool,
        captured: Option<&str>,
    ) {
        if text.len() > 64 * 1024 {
            return;
        }
        let (key, start) = match plan {
            Plan::Pwsh {
                script: READ,
                path,
                data,
                ..
            } => (
                fingerprint(("read", path)),
                data.parse::<usize>().unwrap_or(1),
            ),
            _ => (fingerprint(plan.preview()), 0),
        };
        let body = fingerprint(text.as_str());
        let lines: Vec<_> = if start > 0 {
            text.split_inclusive('\n').map(fingerprint).collect()
        } else {
            Vec::new()
        };
        let mut reply = None;
        if fresh {
            if let Some(word) = captured {
                reply = Some(format!("[same as capture, use @st display {word}]"));
            } else if start == 0 {
                if self
                    .entries
                    .iter()
                    .rev()
                    .find(|e| e.key == key)
                    .is_some_and(|e| e.body == body)
                {
                    reply = Some("[unchanged]".into());
                }
            } else {
                let mut skipped = 0;
                let mut diff = String::new();
                for (offset, line) in text.split_inclusive('\n').enumerate() {
                    let n = start + offset;
                    let previous = self
                        .entries
                        .iter()
                        .rev()
                        .filter(|e| e.key == key)
                        .find_map(|e| e.lines.get(n.checked_sub(e.start)?));
                    if previous == Some(&lines[offset]) {
                        skipped += 1;
                    } else {
                        write!(diff, "{n}: {line}").unwrap();
                    }
                }
                if skipped > 0 {
                    let compact = format!("[{skipped}/{} unchanged]\n{diff}", lines.len());
                    if skipped == lines.len() || compact.len() < text.len() {
                        reply = Some(compact);
                    }
                }
            }
        }
        if let Some(result) = reply {
            self.saved += text.len().saturating_sub(result.len());
            *text = result;
        }
        self.entries.retain(|e| !(e.key == key && e.start == start));
        self.entries.push_back(Seen {
            key,
            body,
            start,
            lines,
        });
        while self.entries.len() > 32
            || self.entries.iter().map(|e| e.lines.len()).sum::<usize>() > 4096
        {
            self.entries.pop_front();
        }
    }
}

// Read an existing log only. Keep the first diagnostics and latest result
// lines, in source order. The summary never infers success from missing errors.
pub(crate) fn summary(path: &Path, limit: usize) -> Result<String> {
    if !path.is_file() {
        return Err("expected a regular log file".into());
    }
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut errors = Vec::new();
    let mut results = VecDeque::new();
    let mut last = VecDeque::new();
    let mut total = 0;
    for line in BufReader::new(file).lines() {
        let line = line.map_err(|e| e.to_string())?;
        total += 1;
        if line.trim().is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        let entry = (total, line[..line.floor_char_boundary(480)].to_owned());
        if [
            "test result:",
            "build succeeded",
            "build failed",
            "passed!",
            "failed!",
            "tests passed",
            "tests failed",
            " finished ",
            "total tests:",
            "tests run:",
            " collected ",
            " passed",
            " failed",
            "error(s)",
            "warning(s)",
        ]
        .iter()
        .any(|term| lower.contains(term))
        {
            results.push_back(entry.clone());
            if results.len() > limit {
                results.pop_front();
            }
        }
        if errors.len() < limit / 2
            && !lower.ends_with(" ... ok")
            && ["error", "failed", "exception", "panic", "fatal", "failure:"]
                .iter()
                .any(|term| lower.contains(term))
            && !lower.contains(" 0 failed")
            && lower.trim_start() != "0 error(s)"
        {
            errors.push(entry.clone());
        }
        last.push_back(entry);
        if last.len() > limit {
            last.pop_front();
        }
    }
    for entry in results.into_iter().rev().chain(last.into_iter().rev()) {
        if errors.len() >= limit {
            break;
        }
        if !errors.iter().any(|(n, _)| *n == entry.0) {
            errors.push(entry);
        }
    }
    errors.sort_by_key(|(n, _)| *n);
    let mut out = format!("[log excerpt, {} of {total} lines]\n", errors.len());
    for (n, line) in errors {
        writeln!(out, "{n}: {line}").unwrap();
    }
    Ok(out)
}
