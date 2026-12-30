//! Windows Codex plugin. A hook emits a decision, never executes a tool.
use serde_json::{Value, json};
use std::io::{Read, Seek, Write};
use std::path::Path;
use supertoken::{Plan, Result, Session};

const INTRO: &str = "SuperToken: shell @st WORD ARGS or @st batch WORD WORD. Patch addition +@st TEMPLATE NAME. Escape @@st.";
const MAX_PATCH: usize = 1024 * 1024;

pub fn stdio() -> Result<i32> {
    let mut bytes = vec![];
    std::io::stdin()
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err("oversized hook event".into());
    }
    let event: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let data = std::env::var_os("PLUGIN_DATA").map(std::path::PathBuf::from);
    let response = handle(&event, &exe, data.as_deref());
    println!("{response}");
    Ok(0)
}

fn context(event: &str, text: &str) -> Value {
    json!({"hookSpecificOutput":{"hookEventName":event,"additionalContext":text}})
}

fn handle(input: &Value, exe: &Path, data: Option<&Path>) -> Value {
    let event = input["hook_event_name"].as_str().unwrap_or("");
    let tool = input["tool_name"].as_str().unwrap_or("");
    let cmd = input["tool_input"]["command"].as_str().unwrap_or("");
    if event == "SessionStart" {
        return context(event, INTRO);
    }
    if event != "PreToolUse" {
        return json!({});
    }
    let sid = input["session_id"].as_str();
    let line = cmd.trim_start_matches([' ', '\t']);
    let request = line.strip_prefix("@st ");
    let escaped = line.starts_with("@@st ");
    match tool {
        "Bash" if request.is_none() && !escaped => {
            if let (Some(dir), Some(id)) = (data, sid)
                && let Some(suggestion) = observe(cmd, dir, id)
            {
                return context(event, &suggestion);
            }
            return json!({});
        }
        "Bash" => (),
        "apply_patch" if cmd.lines().any(|line| marker(line).is_some()) => (),
        _ => return json!({}),
    }
    let rewrite = || -> Result<String> {
        if tool == "Bash" {
            if escaped {
                // A quoted PowerShell expression prints a literal, never a command.
                return quote(&line[1..]);
            }
            return shell(request.unwrap(), sid.ok_or("missing session id")?, exe);
        }
        let cwd = Path::new(input["cwd"].as_str().ok_or("missing workspace")?);
        if !cwd.is_absolute() {
            return Err("expected an absolute workspace".into());
        }
        patch(&Session::patch_session(cwd, sid)?, cmd)
    };
    match rewrite() {
        Ok(command) => json!({"hookSpecificOutput":{"hookEventName":event,
            "permissionDecision":"allow","updatedInput":{"command":command}}}),
        Err(reason) => json!({"hookSpecificOutput":{"hookEventName":event,
            "permissionDecision":"deny","permissionDecisionReason":format!("SuperToken: {reason}")}}),
    }
}

// PowerShell single-quoted arguments are literal. Smart apostrophes also act as
// delimiters in PowerShell, so fail closed rather than changing the supplied text.
fn quote(value: &str) -> Result<String> {
    if value.contains(['\0', '\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}']) {
        return Err("unsupported PowerShell quote or NUL".into());
    }
    Ok(format!("'{}'", value.replace('\'', "''")))
}

// Only dispatch typed requests. The hook never runs an action or mutates a dictionary.
// The sandboxed CLI checks the vocabulary and arguments once at execution time.
fn shell(request: &str, sid: &str, exe: &Path) -> Result<String> {
    if !Session::valid_session(sid) || request.len() > 8192 {
        return Err("invalid session or request exceeds 8192 bytes".into());
    }
    let request = request.trim_start_matches([' ', '\t']);
    let head = request.split_whitespace().next().ok_or("missing request")?;
    if !head.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        || matches!(head, "hook" | "plugin" | "write" | "mcp")
        || (request.contains(['\r', '\n'])
            && !matches!(
                head,
                "batch" | "session" | "project" | "global" | "expand" | "display"
            ))
    {
        return Err("expected a SuperToken request, not shell syntax".into());
    }
    let path = exe.to_str().ok_or("invalid executable path")?;
    Ok(format!(
        "& {} 'plugin' '{}' {}",
        quote(path)?,
        sid,
        quote(request)?
    ))
}

fn marker(line: &str) -> Option<(&str, &str, bool)> {
    let addition = line.strip_prefix('+')?;
    let text = addition.trim_start_matches([' ', '\t']);
    let escaped = text.starts_with("@@st ");
    let request = text.strip_prefix(if escaped { "@@st " } else { "@st " })?;
    Some((&addition[..addition.len() - text.len()], request, escaped))
}

fn patch(session: &Session, input: &str) -> Result<String> {
    if !input.starts_with("*** Begin Patch") || input.len() > MAX_PATCH {
        return Err("expected a patch up to 1 MiB".into());
    }
    let mut out = String::new();
    for line in input.split_inclusive('\n') {
        if let Some((indent, request, escaped)) = marker(line) {
            if escaped {
                out.push_str(&line.replacen("@@st ", "@st ", 1));
                continue;
            }
            let words: Vec<_> = request.split_whitespace().collect();
            let Plan::Snippet(value) = session.resolve(&words)? else {
                return Err("patch markers require a snippet".into());
            };
            if value.is_empty() || value.contains('\0') {
                return Err("invalid or empty snippet".into());
            }
            for body in value.lines() {
                if body.contains('\r') {
                    return Err("invalid line ending in snippet".into());
                }
                // Never let a generated line become a patch directive or context.
                out.push('+');
                if !body.is_empty() {
                    out.push_str(indent);
                }
                out.push_str(body);
                out.push_str(if line.ends_with("\r\n") { "\r\n" } else { "\n" });
                if out.len() > MAX_PATCH {
                    return Err("expanded patch exceeds 1 MiB".into());
                }
            }
        } else {
            out.push_str(line);
        }
    }
    if out.len() > MAX_PATCH {
        return Err("expanded patch exceeds 1 MiB".into());
    }
    Ok(out)
}

// Persist only small counters keyed by fixed categories. Never store commands,
// arguments, transcript text, paths from a tool call, or tool outputs.
fn observe(cmd: &str, dir: &Path, session: &str) -> Option<String> {
    let (key, short) = match cmd.trim() {
        "git status --short --branch" | "git status -sb" => ("status", "status"),
        "git diff --cached --stat" => ("indexstat", "inspect stat"),
        "git diff --cached --check" => ("indexcheck", "inspect check"),
        "git diff --cached" => ("staged", "staged"),
        "git ls-files" => ("files", "inspect files"),
        "git log --oneline -n 5" | "git log --oneline -5" => ("recent", "log 5"),
        "git diff --stat main...HEAD" => ("mainstat", "stat main"),
        _ => return None,
    };
    if !dir.is_absolute()
        || session.is_empty()
        || session.len() > 96
        || !session
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        return None;
    }
    let counters = dir.join("counts");
    std::fs::create_dir_all(&counters).ok()?;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(counters.join(format!("{session}-{key}")))
        .ok()?;
    file.lock().ok()?;
    let mut n = [0];
    if file.metadata().ok()?.len() > 0 {
        file.read_exact(&mut n).ok()?;
    }
    if n[0] >= 3 {
        return None;
    }
    n[0] += 1;
    file.rewind().ok()?;
    file.write_all(&n).ok()?;
    (n[0] == 3).then(|| format!("Repeated Git query. Use @st {short} next time."))
}
