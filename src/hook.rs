//! Codex and Claude Code plugins. A hook emits a decision, never executes a tool.
use serde_json::{Value, json};
use std::io::Read;
use std::path::Path;
use supertoken::{Advice, Plan, Result, Session, Shell};

const INTRO: &str =
    "Shell @st find WORD or @st bind NAME VERB ARGS. Patch +@st TEMPLATE NAME. Escape @@st.";
const CLAUDE_INTRO: &str = "Bash/PowerShell @st find WORD or @st bind NAME VERB ARGS. Write content or Edit new_string: line @st TEMPLATE NAME. Escape @@st.";
const MAX_PATCH: usize = 1024 * 1024;

// Codex names its shell tool "Bash" even when it runs PowerShell on Windows.
const CODEX_SHELL: Shell = if cfg!(windows) {
    Shell::PowerShell
} else {
    Shell::Bash
};

#[derive(Clone, Copy, PartialEq)]
pub enum Host {
    Codex,
    Claude,
}

pub fn stdio(host: Host) -> Result<i32> {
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
    let key = match host {
        Host::Codex => "PLUGIN_DATA",
        Host::Claude => "CLAUDE_PLUGIN_DATA",
    };
    let data = std::env::var_os(key).map(std::path::PathBuf::from);
    if event["hook_event_name"] == "SessionStart"
        && let Some(root) = data.as_deref()
    {
        expire_counts(root);
    }
    let response = match host {
        Host::Codex => handle(&event, &exe),
        Host::Claude => handle_claude(&event, &exe),
    };
    println!("{response}");
    Ok(0)
}

fn context(event: &str, text: &str) -> Value {
    json!({"hookSpecificOutput":{"hookEventName":event,"additionalContext":text}})
}

fn startup(input: &Value, intro: &str) -> Value {
    let text = input["cwd"]
        .as_str()
        .map(Path::new)
        .filter(|p| p.is_absolute())
        .map(|p| Session::guidance(p, intro))
        .unwrap_or_else(|| intro.into());
    context("SessionStart", &text)
}

fn handle(input: &Value, exe: &Path) -> Value {
    let event = input["hook_event_name"].as_str().unwrap_or("");
    let tool = input["tool_name"].as_str().unwrap_or("");
    let cmd = input["tool_input"]["command"].as_str().unwrap_or("");
    if event == "SessionStart" {
        return startup(input, INTRO);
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
            if let Some(suggestion) = observe(input, sid, CODEX_SHELL, cmd) {
                return suggestion;
            }
            return json!({});
        }
        "Bash" => (),
        "apply_patch"
            if cmd
                .lines()
                .any(|line| line.strip_prefix('+').is_some_and(marked)) => {}
        _ => return json!({}),
    }
    let rewrite = || -> Result<String> {
        if tool == "Bash" {
            if escaped {
                return shell_literal(CODEX_SHELL, &line[1..]);
            }
            let request = request.unwrap().trim_start_matches([' ', '\t']);
            if let Some(source) = run_body(request) {
                return expand_command(input, sid, CODEX_SHELL, source);
            }
            return host_shell(CODEX_SHELL, request, sid.ok_or("missing session id")?, exe);
        }
        let cwd = Path::new(input["cwd"].as_str().ok_or("missing workspace")?);
        if !cwd.is_absolute() {
            return Err("expected an absolute workspace".into());
        }
        let session = Session::patch_session(cwd, sid)?;
        let mut counts = [0; 3];
        let result = patch(&session, cmd, &mut counts)?;
        if let Some(id) = sid {
            let _ = session.proposed(id, counts);
        }
        Ok(result)
    };
    match rewrite() {
        Ok(command) => json!({"hookSpecificOutput":{"hookEventName":event,
            "permissionDecision":"allow","updatedInput":{"command":command}}}),
        Err(reason) => deny(event, &reason),
    }
}

fn deny(event: &str, reason: &str) -> Value {
    json!({"hookSpecificOutput":{"hookEventName":event,
        "permissionDecision":"deny","permissionDecisionReason":format!("SuperToken: {reason}")}})
}

fn handle_claude(input: &Value, exe: &Path) -> Value {
    let event = input["hook_event_name"].as_str().unwrap_or("");
    if event == "SessionStart" {
        return startup(input, CLAUDE_INTRO);
    }
    if event != "PreToolUse" {
        return json!({});
    }
    let tool = input["tool_name"].as_str().unwrap_or("");
    let field = match tool {
        "Bash" | "PowerShell" => "command",
        "Write" => "content",
        "Edit" => "new_string",
        _ => return json!({}),
    };
    let text = input["tool_input"][field].as_str().unwrap_or("");
    let original = input["session_id"].as_str();
    let scoped = original
        .filter(|id| Session::valid_session(id))
        .map(|id| format!("claude_{id}"));
    let sid = scoped.as_deref();
    let rewritten = if field == "command" {
        let shell = if tool == "Bash" {
            Shell::Bash
        } else {
            Shell::PowerShell
        };
        let line = text.trim_start_matches([' ', '\t']);
        if line.starts_with("@@st ") {
            shell_literal(shell, &line[1..]).map(|command| (command, "allow"))
        } else if let Some(source) = line
            .strip_prefix("@st ")
            .and_then(|s| run_body(s.trim_start()))
        {
            expand_command(input, sid, shell, source).map(|cmd| (cmd, "ask"))
        } else if let Some(request) = line.strip_prefix("@st ") {
            sid.ok_or("missing session id".into())
                .and_then(|id| host_shell(shell, request, id, exe))
                .map(|command| (command, decision(request)))
        } else {
            if let Some(suggestion) = observe(input, sid, shell, text) {
                return suggestion;
            }
            return json!({});
        }
    } else {
        // Lines already in the replaced text are context, like unchanged patch lines.
        let old = input["tool_input"]["old_string"].as_str().unwrap_or("");
        let mut keep = std::collections::HashMap::<&str, usize>::new();
        for line in old.lines().filter(|l| marked(l)) {
            *keep.entry(line).or_default() += 1;
        }
        let mut expand = std::collections::HashSet::new();
        for (i, line) in text.lines().enumerate() {
            if !marked(line) {
                continue;
            }
            if let Some(count) = keep.get_mut(line)
                && *count > 0
            {
                *count -= 1;
            } else {
                expand.insert(i);
            }
        }
        if expand.is_empty() {
            return json!({});
        }
        input["cwd"]
            .as_str()
            .map(Path::new)
            .filter(|cwd| cwd.is_absolute())
            .ok_or("expected an absolute workspace".into())
            .and_then(|cwd| Session::patch_session(cwd, sid))
            .and_then(|session| {
                let mut counts = [0; 3];
                let body = template_lines(&session, text, &expand, &mut counts)?;
                if let Some(id) = sid {
                    let _ = session.proposed(id, counts);
                }
                Ok(body)
            })
            .map(|body| (body, "ask"))
            .map_err(|e| format!("{e}. Write @@st for a literal @st line"))
    };
    match rewritten {
        Ok((value, decision)) => {
            // Claude Code replaces the whole input, so keep timeout, file_path and the rest.
            let mut updated = input["tool_input"].clone();
            updated[field] = value.into();
            let mut out = json!({"hookEventName":event,"permissionDecision":decision,
                "updatedInput":updated});
            if decision == "ask" {
                out["permissionDecisionReason"] = if field == "command"
                    && text
                        .trim_start()
                        .strip_prefix("@st ")
                        .is_some_and(|s| run_body(s.trim_start()).is_some())
                {
                    "SuperToken: review the expanded shell command"
                } else if field == "command" {
                    "SuperToken: this request saves to a dictionary file"
                } else {
                    "SuperToken: review the expanded template"
                }
                .into();
            }
            json!({"hookSpecificOutput":out})
        }
        Err(reason) => deny(event, &reason),
    }
}

// Allow skips the permission prompt. Requests that write a dictionary file must ask.
fn decision(request: &str) -> &'static str {
    let mut words = request.split_whitespace();
    let saves = |word| matches!(word, Some("project" | "global"));
    let first = words.next();
    if saves(first) || (first == Some("bind") && saves(words.next())) {
        "ask"
    } else {
        "allow"
    }
}

fn shell_literal(shell: Shell, text: &str) -> Result<String> {
    if shell == Shell::PowerShell {
        return quote(text);
    }
    Ok(format!("printf '%s\\n' {}", bash_quote(text)?))
}

fn host_shell(shell: Shell, request: &str, sid: &str, exe: &Path) -> Result<String> {
    let request = check(request, sid)?;
    let path = exe.to_str().ok_or("invalid executable path")?;
    if shell == Shell::PowerShell {
        // Windows PowerShell 5.1 drops double quotes from native arguments.
        if request.contains('"') || request.ends_with('\\') {
            let encoded = request
                .replace('%', "%25")
                .replace('"', "%22")
                .replace('\\', "%5C");
            return Ok(format!(
                "& {} 'plugin-encoded' '{sid}' {}",
                quote(path)?,
                quote(&encoded)?
            ));
        }
        return Ok(format!(
            "& {} 'plugin' '{sid}' {}",
            quote(path)?,
            quote(request)?
        ));
    }
    // Git Bash would otherwise rewrite /unix/paths inside arguments to Windows paths.
    let prefix = if cfg!(windows) {
        "MSYS2_ARG_CONV_EXCL='*' "
    } else {
        ""
    };
    let path = if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.into()
    };
    Ok(format!(
        "{prefix}{} plugin '{sid}' {}",
        bash_quote(&path)?,
        bash_quote(request)?
    ))
}

/// Undo the PowerShell 5.1 argument encoding above.
pub fn decode(value: &str) -> String {
    value
        .replace("%22", "\"")
        .replace("%5C", "\\")
        .replace("%25", "%")
}

fn bash_quote(value: &str) -> Result<String> {
    if value.contains('\0') {
        return Err("unsupported NUL".into());
    }
    Ok(format!("'{}'", value.replace('\'', "'\\''")))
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
fn check<'a>(request: &'a str, sid: &str) -> Result<&'a str> {
    if !Session::valid_session(sid) || request.len() > 8192 {
        return Err("invalid session or request exceeds 8192 bytes".into());
    }
    let request = request.trim_start_matches([' ', '\t']);
    if request.starts_with("$\"") && request.ends_with('"') && request.len() >= 3 {
        return Ok(request);
    }
    let head = request.split_whitespace().next().ok_or("missing request")?;
    if !head.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        || matches!(head, "hook" | "plugin" | "write" | "mcp")
        || (request.contains(['\r', '\n'])
            && !matches!(
                head,
                "batch" | "session" | "project" | "global" | "expand" | "display" | "fmt" | "inter"
            ))
    {
        return Err("expected a SuperToken request, not shell syntax".into());
    }
    Ok(request)
}

fn run_body(request: &str) -> Option<&str> {
    request
        .strip_prefix("run")?
        .strip_prefix(char::is_whitespace)
}

fn expand_command(input: &Value, sid: Option<&str>, shell: Shell, body: &str) -> Result<String> {
    let id = sid.ok_or("missing session id")?;
    let cwd = input["cwd"]
        .as_str()
        .map(Path::new)
        .filter(|p| p.is_absolute())
        .ok_or("expected an absolute workspace")?;
    if body.len() > MAX_PATCH {
        return Err("command exceeds 1 MiB".into());
    }
    Session::patch_session(cwd, Some(id))?.render_command(body, shell)
}

fn marked(line: &str) -> bool {
    directive(line).is_some() || line.contains("@st{")
}

// Inline edit slots stay on one line. Whole-line markers handle multiline code.
// Never scan generated content or let it introduce another patch directive.
fn inline(session: &Session, mut source: &str, counts: &mut [usize; 3]) -> Result<String> {
    let mut out = String::new();
    while let Some(at) = source.find("@st{") {
        let literal = &source[..at];
        let tail = &source[at + 4..];
        if let Some(prefix) = literal.strip_suffix('@') {
            out.push_str(prefix);
            out.push_str("@st{");
            source = tail;
            continue;
        }
        let (field, rest) = tail
            .split_once('}')
            .ok_or("unclosed @st{word} in edit. Escape with @@st{word}")?;
        if field.contains('{') {
            return Err("nested inline slots are not allowed".into());
        }
        let value = snippet(session, &format!("fmt {{{field}}}"))?;
        if value.contains(['\r', '\n']) {
            return Err("use a whole-line marker for multiline snippets".into());
        }
        if out.len() + literal.len() + value.len() > MAX_PATCH {
            return Err("expanded line exceeds 1 MiB".into());
        }
        out.push_str(literal);
        out.push_str(&value);
        counts[0] += 1;
        counts[1] += field.len() + 5;
        counts[2] += value.len();
        source = rest;
    }
    out.push_str(source);
    Ok(out)
}

fn marker(line: &str) -> Option<(&str, &str, bool)> {
    directive(line.strip_prefix('+')?)
}

fn directive(line: &str) -> Option<(&str, &str, bool)> {
    let text = line.trim_start_matches([' ', '\t']);
    let escaped = text.starts_with("@@st ");
    let request = text.strip_prefix(if escaped { "@@st " } else { "@st " })?;
    Some((&line[..line.len() - text.len()], request, escaped))
}

fn snippet(session: &Session, request: &str) -> Result<String> {
    let request = request.trim_end_matches(['\r', '\n']);
    let Plan::Snippet(value) = session.resolve_line(request)? else {
        return Err("patch markers require a snippet".into());
    };
    if value.is_empty() || value.contains('\0') {
        return Err("invalid or empty snippet".into());
    }
    if value.lines().any(|body| body.contains('\r')) {
        return Err("invalid line ending in snippet".into());
    }
    Ok(value)
}

fn template_lines(
    session: &Session,
    input: &str,
    expand: &std::collections::HashSet<usize>,
    counts: &mut [usize; 3],
) -> Result<String> {
    let mut out = String::new();
    for (index, line) in input.split_inclusive('\n').enumerate() {
        let before = out.len();
        let bare = line.strip_suffix('\n').unwrap_or(line);
        let bare = bare.strip_suffix('\r').unwrap_or(bare);
        match directive(line) {
            Some((indent, request, false)) if expand.contains(&index) => {
                let end = &line[bare.len()..];
                let value = snippet(session, request)?;
                for (i, body) in value.lines().enumerate() {
                    if i > 0 {
                        out.push_str(if end.is_empty() { "\n" } else { end });
                    }
                    if !body.is_empty() {
                        out.push_str(indent);
                    }
                    out.push_str(body);
                }
                // The marker's own line ending, or none at the end of the text.
                out.push_str(end);
                counts[0] += 1;
                counts[1] += line.len();
                counts[2] += out.len() - before;
            }
            Some((_, _, true)) if expand.contains(&index) => {
                out.push_str(&line.replacen("@@st ", "@st ", 1));
            }
            None if expand.contains(&index) => out.push_str(&inline(session, line, counts)?),
            _ => out.push_str(line),
        }
        if out.len() > MAX_PATCH {
            return Err("expanded text exceeds 1 MiB".into());
        }
    }
    Ok(out)
}

fn patch(session: &Session, input: &str, counts: &mut [usize; 3]) -> Result<String> {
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
            let before = out.len();
            for body in snippet(session, request)?.lines() {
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
            counts[0] += 1;
            counts[1] += line.len();
            counts[2] += out.len() - before;
        } else if line.starts_with('+') && line.contains("@st{") {
            out.push_str(&inline(session, line, counts)?);
        } else {
            out.push_str(line);
        }
        if out.len() > MAX_PATCH {
            return Err("expanded patch exceeds 1 MiB".into());
        }
    }
    Ok(out)
}

// Clean up day-old legacy counters from releases before 0.5.
fn expire_counts(dir: &Path) {
    if !dir.is_absolute() {
        return;
    }
    let path = dir.join("counts");
    if !path.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return;
    }
    let Ok(files) = path.read_dir() else { return };
    for entry in files.flatten() {
        let name = entry.file_name();
        let Some((id, kind)) = name.to_str().and_then(|n| n.rsplit_once('-')) else {
            continue;
        };
        if Session::valid_session(id)
            && matches!(
                kind,
                "root"
                    | "status"
                    | "indexstat"
                    | "indexcheck"
                    | "staged"
                    | "files"
                    | "recent"
                    | "mainstat"
            )
            && let Ok(m) = entry.path().symlink_metadata()
            && m.is_file()
            && m.len() == 1
            && let Ok(time) = m.modified()
            && time.elapsed().is_ok_and(|age| age.as_secs() > 86400)
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn observe(input: &Value, sid: Option<&str>, shell: Shell, cmd: &str) -> Option<Value> {
    Some(
        match Session::advise(Path::new(input["cwd"].as_str()?), sid?, shell, cmd)? {
            Advice::Hint(text) => context("PreToolUse", &text),
            Advice::Deny(reason) => deny("PreToolUse", &reason),
        },
    )
}
