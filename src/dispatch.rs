use crate::{Output, Plan, Result, Session, Vocabulary, run};
use std::fmt::Write;

const LIMIT: usize = 64 * 1024;
const MAX_BATCH: usize = 16;

fn bounded(mut text: String) -> String {
    const MARK: &str = "\n[truncated at 64 KiB]";
    if text.len() > LIMIT {
        text.truncate(text.floor_char_boundary(LIMIT - MARK.len()));
        text.push_str(MARK);
    }
    text
}

// Only fixed command fields are tokenized. A search tail is one argument.
// Quoting the entire pattern removes one pair of delimiters, never shell syntax.
pub(crate) fn parse_request<'a>(line: &'a str, vocab: &Vocabulary) -> Vec<&'a str> {
    let line = line.trim_start_matches([' ', '\t']);
    if let Some(body) = line.strip_prefix("$\"").and_then(|s| s.strip_suffix('"')) {
        return vec!["fmt", body];
    }
    let mut args: Vec<_> = line.split_whitespace().collect();
    let mut start = match args.as_slice() {
        ["capture", _, ..] => 2,
        ["preview" | "stats" | "fill" | "fresh", ..] => 1,
        ["bind", "project" | "session" | "global", _, ..] => 3,
        ["bind", _, ..] => 2,
        _ => 0,
    };
    if matches!(args.get(start), Some(&"git" | &"pwsh" | &"aliases")) {
        start += 1;
    }
    let Some(verb) = args.get(start) else {
        return args;
    };
    let alias = vocab.aliases.get(*verb);
    let prefix = alias
        .map(|s| s.split_whitespace().collect::<Vec<_>>())
        .unwrap_or_default();
    let mut full = prefix.clone();
    if alias.is_some() {
        full.extend_from_slice(&args[start + 1..]);
    } else {
        full.extend_from_slice(&args[start..]);
    }
    let pattern = match full.as_slice() {
        ["inter" | "fmt" | "expand", ..] => 1,
        ["rx", flag, _, ..] if flag.starts_with('-') => 3,
        ["rx", _, ..] | ["match", _, ..] | ["inspect", "grep", ..] => 2,
        _ => return args,
    };
    if prefix.len() > pattern {
        return args;
    }
    let mut n = start + pattern - prefix.len() + usize::from(alias.is_some());
    if args.first() == Some(&"bind") && args.get(n) == Some(&"--") {
        n += 1;
    }
    if args.len() <= n {
        return args;
    }
    let mut rest = line;
    for word in &args[..n] {
        rest = &rest.trim_start()[word.len()..];
    }
    rest = rest.strip_prefix(char::is_whitespace).unwrap_or_default();
    if pattern >= 2 {
        for q in ['"', '\''] {
            if let Some(body) = rest.strip_prefix(q).and_then(|s| s.strip_suffix(q)) {
                rest = body;
                break;
            }
        }
    }
    args.truncate(n);
    args.push(rest);
    args
}

fn run_checked(root: &std::path::Path, plan: Plan, capped: bool) -> Result<Output> {
    if capped && let Plan::Raw(path) = &plan {
        let full = crate::actions::checked_file(root, path)?;
        if full.metadata().map_err(|e| e.to_string())?.len() > (LIMIT + 3) as u64 {
            return Err(
                "raw exceeds 64 KiB, use read for ranges or the CLI for the whole file".into(),
            );
        }
    }
    let exact = capped && matches!(plan, Plan::Raw(_));
    let out = run(root, plan)?;
    if exact && out.stdout.len() > LIMIT {
        return Err("raw exceeds 64 KiB".into());
    }
    Ok(out)
}

impl Session {
    pub fn resolve_line(&self, line: &str) -> Result<Plan> {
        self.resolve(&parse_request(line, &self.vocab))
    }

    /// Only snippets are displayable. Their contents never become new requests.
    pub fn display(&mut self, line: &str) -> Result<String> {
        if line.len() > 8192 || line.contains('\0') {
            return Err("invalid display request".into());
        }
        self.refresh()?;
        let plan = self.resolve(&parse_request(line, &self.vocab))?;
        match plan {
            Plan::Snippet(value) if value.len() <= LIMIT => {
                self.record_display(line, &value);
                Ok(value)
            }
            Plan::Snippet(_) => Err("display exceeds 64 KiB".into()),
            _ => Err("display only accepts text or snippets. Capture the result first".into()),
        }
    }

    /// CLI arguments retain shell quoting. A batch argument is one complete request.
    pub fn execute(&mut self, words: &[&str], persistent: bool) -> Result<Output> {
        match words {
            ["stats" | "suggest" | "accept", ..] => {
                let info = self.usage_command(words, persistent)?;
                run(self.root(), info)
            }
            ["batch", entries @ ..] => self.batch(entries, persistent),
            ["bind", rest @ ..] => self.bind(rest, persistent),
            _ => {
                let plan = self.read_request(words, persistent)?;
                self.run_item(words, plan, persistent, true)
            }
        }
    }

    fn read_request(&mut self, words: &[&str], persistent: bool) -> Result<Plan> {
        if let ["fresh", args @ ..] = words {
            if !persistent {
                return Err("fresh requires a plugin or MCP session".into());
            }
            let plan = self.resolve(args)?;
            if !plan.is_read() {
                return Err(
                    "fresh requires read, tail, raw, match, rx or a file read alias".into(),
                );
            }
            Ok(plan)
        } else {
            self.request(words, persistent)
        }
    }

    fn bind(&mut self, words: &[&str], persistent: bool) -> Result<Output> {
        let (scope, words) = match words {
            [s @ ("session" | "global" | "project"), rest @ ..] => (*s, rest),
            _ => ("session", words),
        };
        if scope == "session" && !persistent {
            return Err("CLI: bind project|global NAME VERB ... [-- ARGS]".into());
        }
        let [name, rest @ ..] = words else {
            return Err("bind [SCOPE] NAME VERB ... [-- ARGS]".into());
        };
        self.enabled("aliases")?;
        let split = rest.iter().position(|v| *v == "--").unwrap_or(rest.len());
        let prefix = &rest[..split];
        let value = prefix.join(" ");
        Vocabulary::default().add("aliases", name, &value)?;
        if crate::GROUPS
            .iter()
            .any(|g| self.vocab.group(g).is_some_and(|m| m.contains_key(*name)))
        {
            return Err(format!("word {name} already exists"));
        }
        // Resolve exactly as a future alias would. Only the suffix is call-specific.
        let mut call = prefix.to_vec();
        if split < rest.len() {
            call.extend_from_slice(&rest[split + 1..]);
        }
        let plan = self.resolve(&call)?;
        let is_read = plan.is_read();
        let out = run_checked(self.root(), plan, persistent)?;
        if out.code == 0 {
            self.define(scope, "aliases", name, &value)?;
            if persistent && is_read {
                self.usage.reads += 1;
            }
        }
        Ok(out)
    }

    fn run_item(
        &mut self,
        words: &[&str],
        plan: Plan,
        persistent: bool,
        hint: bool,
    ) -> Result<Output> {
        let show = hint && matches!(plan, Plan::Git(_) | Plan::Pwsh { .. });
        let cap = match &plan {
            Plan::Pwsh { script, count, .. } if script.starts_with("Select-String") => {
                Some((*count, "match limit reached, refine the search"))
            }
            Plan::Pwsh { script, count, .. } if script.contains(" -Skip ") => {
                Some((*count, "range filled, request the next range if needed"))
            }
            _ => None,
        };
        let baseline = persistent.then(|| plan.baseline()).flatten();
        let count_result = matches!(plan, Plan::Snippet(_) | Plan::Summary(..));
        let history_plan = (persistent && plan.is_read()).then(|| plan.clone());
        let mut out = run_checked(self.root(), plan, persistent)?;
        if out.code == 0 && persistent && (baseline.is_some() || count_result) {
            self.record(words, baseline);
            if let Some(plan) = history_plan {
                self.usage.reads += 1;
                let fresh = words.first() == Some(&"fresh");
                if fresh || (self.usage.threshold > 0 && self.vocab.behavior.guided()) {
                    let capture = self
                        .memory
                        .text
                        .iter()
                        .find(|(k, v)| {
                            self.active.contains("text")
                                && !self.usage.declared.contains(*k)
                                && **v == out.stdout
                        })
                        .map(|(k, _)| k.as_str());
                    self.usage
                        .history
                        .remember(&plan, &mut out.stdout, fresh, capture);
                }
            }
            if let Some((limit, note)) = cap
                && limit >= 40
                && out.stdout.lines().count() >= limit as usize
            {
                out.stderr.push_str(&format!("\n[{note}]"));
            }
            if show && let Some(tip) = self.hint() {
                out.stderr.push_str(&format!("\n[hint: {tip}]"));
            }
        }
        Ok(out)
    }

    fn batch(&mut self, entries: &[&str], persistent: bool) -> Result<Output> {
        if !(1..=MAX_BATCH).contains(&entries.len()) {
            return Err(format!("batch expects 1..={MAX_BATCH} requests"));
        }
        // Validate the entire read-only batch before launching any child.
        let mut plans = Vec::new();
        for (i, entry) in entries.iter().enumerate() {
            let item = parse_request(entry, &self.vocab);
            let Some(&verb) = item.first() else {
                return Err("empty batch item".into());
            };
            if matches!(
                verb,
                "project"
                    | "global"
                    | "session"
                    | "bind"
                    | "batch"
                    | "use"
                    | "leave"
                    | "capture"
                    | "write"
                    | "mcp"
            ) {
                return Err(format!("batch item {}: read-only requests only", i + 1));
            }
            let plan = self
                .read_request(&item, persistent && verb == "fresh")
                .map_err(|e| format!("batch item {}: {e}", i + 1))?;
            plans.push((item, plan));
        }

        if persistent {
            self.usage.batch(entries.len());
        }
        let mut stdout = String::new();
        let mut code = 0;
        let mut previous = Vec::new();
        let mut reads = Vec::new();
        let mut shortcut = None;
        for (i, (item, plan)) in plans.into_iter().enumerate() {
            let verb = item[0];
            if stdout.len() >= LIMIT {
                return Err("batch too large, split into smaller requests".into());
            }
            let literal_read = plan.is_read() && verb != "fresh";
            if literal_read && let Some((_, n)) = reads.iter().find(|(p, _)| *p == plan) {
                writeln!(stdout, "[{} {verb}] = [{n}]", i + 1).unwrap();
                if stdout.len() > LIMIT {
                    return Err("batch too large, split into smaller requests".into());
                }
                if persistent {
                    self.record(&item, plan.baseline());
                    self.usage.reads += 1;
                }
                continue;
            }
            let cache = literal_read.then(|| plan.clone());
            let (body, status) = match self.run_item(&item, plan, persistent, false) {
                Ok(out) => (out.stdout + &out.stderr, out.code),
                Err(message) => (message, 2),
            };
            if status == 0
                && let Some(plan) = cache
            {
                reads.push((plan, i + 1));
                if persistent && shortcut.is_none() {
                    shortcut = self.batch_shortcut(&item);
                }
            }
            write!(stdout, "[{} {verb}", i + 1).unwrap();
            if status != 0 {
                code = status;
                write!(stdout, " exit {status}").unwrap();
            }
            stdout.push(']');
            if body.is_empty() {
                stdout.push_str(" (empty)\n");
            } else if let Some((n, _)) = previous.iter().find(|(_, text)| text == &body) {
                writeln!(stdout, " = [{n}]").unwrap();
            } else {
                stdout.push('\n');
                stdout.push_str(&body);
                if !body.ends_with('\n') {
                    stdout.push('\n');
                }
                previous.push((i + 1, body));
            }
            if stdout.len() > LIMIT {
                return Err("batch too large, split into smaller requests".into());
            }
        }
        if persistent
            && stdout.len() + 512 < LIMIT
            && let Some(tip) = shortcut.or_else(|| self.hint())
        {
            writeln!(stdout, "[hint: {tip}]").unwrap();
        }
        Ok(Output {
            stdout,
            stderr: String::new(),
            code,
        })
    }

    /// One model-facing request. Only explicit batch mode interprets newlines as boundaries.
    pub fn line(&mut self, line: &str) -> Result<String> {
        let result = self.line_inner(line)?;
        if !matches!(
            line.split_whitespace().next(),
            Some("stats" | "suggest" | "help")
        ) {
            self.usage.account(line, result.len(), self.plugin);
        }
        Ok(result)
    }

    fn line_inner(&mut self, line: &str) -> Result<String> {
        if line.len() > 8192 || line.contains('\0') {
            return Err("expected up to 8192 bytes without NUL".into());
        }
        if line.trim() == "session clear" {
            *self = Self::open_with_dictionary(&self.root, self.dictionary.as_deref())?;
            return Ok("session cleared".into());
        }
        self.refresh()?;
        let line = line.trim_start_matches([' ', '\t']);
        self.usage.end_batch();
        let mut args = parse_request(line, &self.vocab);
        let mut capture = None;
        match args.as_slice() {
            ["batch", ..] if line.contains('\n') => {
                let (header, rest) = line.split_once('\n').unwrap();
                if header.trim() != "batch" {
                    return Err("put batch alone on the first line".into());
                }
                args = std::iter::once("batch").chain(rest.lines()).collect();
            }
            ["expand" | "fmt" | "inter", ..] => {}
            ["session" | "global" | "project", _, _, _, ..] => {
                let mut value = line;
                for word in &args[..3] {
                    value = &value.trim_start()[word.len()..];
                }
                args.truncate(3);
                args.push(value.strip_prefix(char::is_whitespace).unwrap_or_default());
            }
            _ if line.contains(['\r', '\n']) => {
                return Err("use batch for multiple requests".into());
            }
            ["capture", name, ..] => capture = Some(*name),
            _ => {}
        }
        let out = if let Some(name) = capture {
            let plan = self.resolve(&args[2..])?;
            let is_read = plan.is_read();
            let out = run_checked(self.root(), plan, true)?;
            if out.code == 0 {
                if out.stdout.len() > LIMIT || !out.stderr.is_empty() {
                    return Err("capture requires at most 64 KiB of stdout and no stderr".into());
                }
                self.define("session", "text", name, &out.stdout)?;
                if is_read {
                    self.usage.reads += 1;
                }
                return Ok(format!("saved text {name} in session"));
            }
            out
        } else {
            self.execute(&args, true)?
        };
        let text = out.stdout + &out.stderr;
        if out.code != 0 {
            Err(bounded(format!("exit {}\n{text}", out.code)))
        } else if text.is_empty() {
            Ok("(empty)".into())
        } else {
            Ok(bounded(text))
        }
    }
}
