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

impl Session {
    /// Only snippets are displayable. Their contents never become new requests.
    pub fn display(&mut self, line: &str) -> Result<String> {
        if line.len() > 8192 || line.contains('\0') {
            return Err("invalid display request".into());
        }
        self.refresh()?;
        let plan = if let Some(text) = line.strip_prefix("expand ") {
            self.resolve(&["expand", text])?
        } else {
            self.resolve(&line.split_whitespace().collect::<Vec<_>>())?
        };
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
                let plan = self.request(words, persistent)?;
                self.run_item(words, plan, persistent, true)
            }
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
        let mut call: Vec<_> = value.split_whitespace().collect();
        if split < rest.len() {
            call.extend_from_slice(&rest[split + 1..]);
        }
        let out = run(self.root(), self.resolve(&call)?)?;
        if out.code == 0 {
            self.define(scope, "aliases", name, &value)?;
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
        let exact = persistent && matches!(plan, Plan::Raw(_));
        let baseline = persistent.then(|| plan.baseline()).flatten();
        let mut out = run(self.root(), plan)?;
        if exact && out.stdout.len() > LIMIT {
            return Err(
                "raw exceeds 64 KiB, use read for ranges or the CLI for the whole file".into(),
            );
        }
        if out.code == 0
            && let Some(size) = baseline
        {
            self.record(words, size);
            if show && let Some(tip) = self.usage.hint() {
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
            let item: Vec<_> = if let Some(body) = entry.trim_start().strip_prefix("expand ") {
                vec!["expand", body]
            } else {
                entry.split_whitespace().collect()
            };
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
                .request(&item, false)
                .map_err(|e| format!("batch item {}: {e}", i + 1))?;
            plans.push((item, plan));
        }

        let mut stdout = String::new();
        let mut code = 0;
        let mut previous = Vec::new();
        for (i, (item, plan)) in plans.into_iter().enumerate() {
            let verb = item[0];
            if stdout.len() >= LIMIT {
                return Err("batch too large, split into smaller requests".into());
            }
            let (body, status) = match self.run_item(&item, plan, persistent, false) {
                Ok(out) => (out.stdout + &out.stderr, out.code),
                Err(message) => (message, 2),
            };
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
            && let Some(tip) = self.usage.hint()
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
        if line.len() > 8192 || line.contains('\0') {
            return Err("expected up to 8192 bytes without NUL".into());
        }
        self.refresh()?;
        let line = line.trim_start_matches([' ', '\t']);
        let mut args: Vec<_> = line.split_whitespace().collect();
        let mut capture = None;
        match args.as_slice() {
            ["batch", ..] if line.contains('\n') => {
                let (header, rest) = line.split_once('\n').unwrap();
                if header.trim() != "batch" {
                    return Err("put batch alone on the first line".into());
                }
                args = std::iter::once("batch").chain(rest.lines()).collect();
            }
            ["expand", ..] => {
                let body = line
                    .strip_prefix("expand")
                    .and_then(|s| s.strip_prefix(char::is_whitespace))
                    .unwrap_or_default();
                args = vec!["expand", body];
            }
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
            let out = run(self.root(), self.resolve(&args[2..])?)?;
            if out.code == 0 {
                if out.stdout.len() > LIMIT || !out.stderr.is_empty() {
                    return Err("capture requires at most 64 KiB of stdout and no stderr".into());
                }
                self.define("session", "text", name, &out.stdout)?;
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
