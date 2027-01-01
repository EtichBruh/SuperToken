//! Passive PreToolUse learning. Only complete, supported command shapes qualify.
//! Never execute the original input or feed it to a shell parser.
use crate::{Session, Vocabulary, actions, identifier};
use std::path::Path;

// Exact Windows Codex runtime prefix. No arbitrary command is learned or saved.
pub(crate) const CODEX_PY: &str = "$env:PYTHONUTF8=1; $env:PYTHONIOENCODING='utf-8'; & ~/.cache/codex-runtimes/codex-primary-runtime/dependencies/python/python.exe";

#[derive(Clone, Copy, PartialEq)]
pub enum Shell {
    PowerShell,
    Bash,
}

struct Query {
    prefix: String,
    // Varying arguments are for this example only, never persisted.
    args: String,
    file: Option<String>,
}

fn unquote(s: &str) -> &str {
    for q in ['\'', '"'] {
        if let Some(inner) = s.strip_prefix(q).and_then(|v| v.strip_suffix(q)) {
            return inner;
        }
    }
    s
}

fn natural(s: &str) -> Option<u32> {
    s.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| s.parse().ok())
        .flatten()
}

fn file_query(shell: Shell, verb: &str, path: &str, args: String) -> Option<Query> {
    let path = unquote(path);
    if path.len() > 200 || path.starts_with('-') || (shell == Shell::Bash && path.contains('\\')) {
        return None;
    }
    let file = path.replace('\\', "/");
    let file = file.strip_prefix("./").unwrap_or(&file);
    if !file
        .chars()
        .all(|c| c.is_alphanumeric() || "._/-".contains(c))
        || file
            .split('/')
            .any(|part| part.is_empty() || part.starts_with('.'))
    {
        return None;
    }
    let lower = file.to_ascii_lowercase();
    if [
        "password",
        "credential",
        "secret",
        "private_key",
        "id_rsa",
        "id_ed25519",
        "apikey",
        "api_key",
    ]
    .iter()
    .any(|key| lower.contains(key))
        || lower.ends_with(".pem")
        || lower.ends_with(".key")
    {
        return None;
    }
    let target = if identifier(file) {
        format!("./{file}")
    } else {
        file.to_owned()
    };
    Some(Query {
        prefix: format!("{verb} {target}"),
        args,
        file: Some(file.into()),
    })
}

// Split only top-level separators. The pieces are independent examples, never
// shell source to execute. Stop at directory changes and skip ambiguous syntax.
fn segments(shell: Shell, cmd: &str) -> Option<Vec<&str>> {
    if cmd.len() > 8192 || cmd.contains(['\0', '`']) || cmd.contains("<<") || cmd.contains("$(") {
        return None;
    }
    let mut pieces = Vec::new();
    let mut quote = None;
    let mut start = 0;
    let mut chars = cmd.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if shell == Shell::Bash && c == '\\' && quote != Some('\'') {
            chars.next()?;
        } else if let Some(q) = quote {
            if c == q {
                quote = None;
            }
        } else if matches!(c, '\'' | '"') {
            quote = Some(c);
        } else if c == '{' && shell == Shell::Bash {
            // A plain list glob in an unrelated command (e.g. rg dir/{a,b})
            // contains no shell separators. Do not treat script blocks as lists.
            let (list, _) = cmd[i + 1..].split_once('}')?;
            if !list.contains(',')
                || !list
                    .chars()
                    .all(|c| c.is_alphanumeric() || ",_./-".contains(c))
            {
                return None;
            }
            chars.find(|(_, c)| *c == '}')?;
        } else if c == '#' || matches!(c, '(' | ')' | '{' | '}') {
            return None;
        } else if c == ';' || c == '\n' || c == '&' {
            let part = cmd[start..i].trim();
            if !part.is_empty() {
                pieces.push(part);
            }
            if pieces.len() > 32 {
                return None;
            }
            if c == '&' && chars.next()?.1 != '&' {
                return None;
            }
            start = i + c.len_utf8() + usize::from(c == '&');
        }
    }
    if quote.is_some() {
        return None;
    }
    let rest = cmd[start..].trim();
    if !rest.is_empty() {
        pieces.push(rest);
    }
    Some(pieces)
}

fn line_limit(words: &[&str], verb: &str) -> Option<u32> {
    match words {
        [cmd, "-n", n] if *cmd == verb => natural(n),
        [cmd, flag] if *cmd == verb => natural(flag.strip_prefix('-')?),
        _ => None,
    }
}

// Recognize the two common ways of selecting a contiguous range in Bash.
// Never discard an arbitrary pipe stage, a redirect or a processing filter.
fn pipeline<'a>(words: &[&'a str]) -> Option<(&'a str, u32, u32)> {
    let pipe = words.iter().position(|v| *v == "|")?;
    let (left, right) = (&words[..pipe], &words[pipe + 1..]);
    let (file, first_cmd) = left.split_last()?;
    if let ["tail", "-n", from] = first_cmd {
        return Some((
            file,
            natural(from.strip_prefix('+')?)?,
            line_limit(right, "head")?,
        ));
    }
    let end = line_limit(first_cmd, "head")?;
    if let ["tail", "-n", from] = right
        && let Some(n) = from.strip_prefix('+')
    {
        let start = natural(n)?;
        return Some((file, start, end.checked_sub(start)?.checked_add(1)?));
    }
    None
}

fn recognize(shell: Shell, cmd: &str) -> Option<Query> {
    if cmd.len() > 1024 || cmd.contains(['\n', '\r', '\0']) {
        return None;
    }
    let words: Vec<_> = cmd.split_ascii_whitespace().collect();
    let fixed = |s: &str| {
        Some(Query {
            prefix: s.into(),
            args: String::new(),
            file: None,
        })
    };
    let read = |file: &str, first: u32, count: u32| {
        if !(1..=100_000_000).contains(&first) || !(1..=2000).contains(&count) {
            return None;
        }
        file_query(shell, "read", file, format!("{first} {count}"))
    };
    let tail = |file: &str, count: &str| {
        let n = natural(count)?;
        if !(1..=2000).contains(&n) {
            return None;
        }
        file_query(shell, "tail", file, n.to_string())
    };
    let log = |n: &str| {
        let count = natural(n)?;
        (1..=500).contains(&count).then(|| Query {
            prefix: "log".into(),
            args: count.to_string(),
            file: None,
        })
    };
    match words.as_slice() {
        ["git", "rev-parse", "--show-toplevel"] => return fixed("inspect root"),
        ["git", "diff", "--cached", "--stat"] => return fixed("inspect stat"),
        ["git", "diff", "--cached", "--check"] => return fixed("inspect check"),
        ["git", "log", "--oneline", "-n", n] => return log(n),
        ["git", "log", "--oneline", flag] => return log(flag.strip_prefix('-')?),
        ["git", "diff", mode, range] => {
            let verb = match *mode {
                "--stat" => "stat",
                "--name-only" => "changed",
                _ => return None,
            };
            let branch = range.strip_suffix("...HEAD")?;
            if !matches!(
                branch,
                "main" | "master" | "develop" | "origin/main" | "origin/master"
            ) {
                return None;
            }
            return fixed(&format!("{verb} {branch}"));
        }
        _ => {}
    }
    if shell == Shell::Bash {
        if cmd.contains('|') {
            let spaced = cmd.replace('|', " | ");
            let parts: Vec<_> = spaced.split_ascii_whitespace().collect();
            let (path, first, count) = pipeline(&parts)?;
            return read(path, first, count);
        }
        return match words.as_slice() {
            ["head", flag, path] => read(path, 1, natural(flag.strip_prefix('-')?)?),
            ["tail", flag, path] => tail(path, flag.strip_prefix('-')?),
            ["grep" | "rg", "-inF" | "-niF", term, path]
                if unquote(term)
                    .chars()
                    .all(|c| c.is_alphanumeric() || "._-".contains(c)) =>
            {
                file_query(shell, "match", path, "TERM".into())
            }
            ["cat", path] => file_query(shell, "raw", path, String::new()),
            ["head", "-n", n, path] => read(path, 1, natural(n)?),
            ["tail", "-n", n, path] => tail(path, n),
            ["sed", "-n", range, path] => {
                let (start, end) = unquote(range).strip_suffix('p')?.split_once(',')?;
                let start = natural(start)?;
                read(
                    path,
                    start,
                    natural(end)?.checked_sub(start)?.checked_add(1)?,
                )
            }
            _ => None,
        };
    }
    // Normalize only command and option names. Preserve file spelling.
    // A literal search is useful even though match renders "line: text".
    // Never echo or retain a search term from a native command.
    if words
        .first()
        .is_some_and(|s| s.eq_ignore_ascii_case("Select-String") || s.eq_ignore_ascii_case("sls"))
    {
        let (mut path, mut term, mut simple) = (None, None, false);
        let mut options = words[1..].iter();
        while let Some(option) = options.next() {
            match option.to_ascii_lowercase().as_str() {
                "-path" | "-literalpath" if path.is_none() => path = options.next(),
                "-pattern" if term.is_none() => term = options.next(),
                "-simplematch" if !simple => simple = true,
                _ => return None,
            }
        }
        let text = unquote(term?);
        if !simple
            || text.is_empty()
            || !text
                .chars()
                .all(|c| c.is_alphanumeric() || "._-".contains(c))
        {
            return None;
        }
        return file_query(shell, "match", path?, "TERM".into());
    }
    let mut args = words.as_slice();
    if !matches!(
        args.first()?.to_ascii_lowercase().as_str(),
        "get-content" | "gc" | "cat" | "type"
    ) {
        return None;
    }
    args = &args[1..];
    let mut file = None;
    let mut mode = None;
    while let Some((&word, rest)) = args.split_first() {
        args = rest;
        let flag = word.to_ascii_lowercase();
        match flag.as_str() {
            "-path" | "-literalpath" if file.is_none() => {
                file = Some(*args.first()?);
                args = &args[1..];
            }
            "-raw" if mode.is_none() => mode = Some(("raw", "")),
            "-tail" | "-totalcount" | "-first" | "-head" if mode.is_none() => {
                mode = Some((
                    if flag == "-tail" { "tail" } else { "read" },
                    *args.first()?,
                ));
                args = &args[1..];
            }
            "|" if mode.is_none() => {
                let (&select, opts) = args.split_first()?;
                if !matches!(
                    select.to_ascii_lowercase().as_str(),
                    "select-object" | "select"
                ) {
                    return None;
                }
                let (skip, take) = match opts {
                    [a, x, b, y]
                        if a.eq_ignore_ascii_case("-Skip") && b.eq_ignore_ascii_case("-First") =>
                    {
                        (natural(x)?, natural(y)?)
                    }
                    [a, n] if a.eq_ignore_ascii_case("-First") => (0, natural(n)?),
                    [a, n] if a.eq_ignore_ascii_case("-Last") => return tail(file?, n),
                    _ => return None,
                };
                return read(file?, skip.checked_add(1)?, take);
            }
            _ if !word.starts_with('-') && file.is_none() => file = Some(word),
            _ => return None,
        }
    }
    match mode {
        Some(("read", n)) => read(file?, 1, natural(n)?),
        Some(("tail", n)) => tail(file?, n),
        // A whole-file read is only suggested for standalone commands.
        None | Some(("raw", _)) => file_query(shell, "raw", file?, String::new()),
        _ => None,
    }
}

pub enum Advice {
    Hint(String),
    Deny(String),
}

struct Opportunity {
    pattern: String,
    direct: String,
    binding: Option<(String, usize)>,
    bytes: usize,
    saved: usize,
    known: bool,
    file: bool,
    strict: bool,
}

impl Opportunity {
    fn hint(&self, hits: usize, threshold: usize, guided: bool) -> Option<String> {
        if guided && self.known && self.saved > 0 {
            return Some(format!("Shortcut: @st {}", self.direct));
        }
        if hits < threshold {
            return None;
        }
        if self.pattern == "launcher:codexpy" {
            return Some("Reuse the Python prefix: @st run {codexpy} SCRIPT.py".into());
        }
        if let Some((bind, repeat)) = &self.binding {
            let hint = format!("Next use: {bind}");
            if *repeat < self.direct.len()
                && self.bytes.saturating_sub(*repeat).saturating_mul(hits)
                    > hint.len() + bind.len().saturating_sub(*repeat)
            {
                return Some(hint);
            }
        }
        (self.saved >= 8).then(|| format!("Shortcut: @st {}", self.direct))
    }
}

impl Session {
    pub fn observe(root: &Path, sid: &str, shell: Shell, cmd: &str) -> Option<String> {
        match Self::advise(root, sid, shell, cmd)? {
            Advice::Hint(text) | Advice::Deny(text) => Some(text),
        }
    }

    pub fn advise(root: &Path, sid: &str, shell: Shell, cmd: &str) -> Option<Advice> {
        if !root.is_absolute() || !Self::valid_session(sid) {
            return None;
        }
        let launcher = shell == Shell::PowerShell
            && cmd
                .trim_start()
                .strip_prefix(CODEX_PY)
                .is_some_and(|tail| tail.starts_with(' '));
        let parts = if launcher {
            vec![cmd]
        } else {
            segments(shell, cmd)?
        };
        let single = parts.len() == 1 && parts[0] == cmd.trim();
        let queries: Vec<_> = parts
            .iter()
            .take_while(|part| {
                !matches!(
                    part.split_whitespace()
                        .next()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .as_str(),
                    "cd" | "pushd" | "popd" | "set-location" | "push-location" | "pop-location"
                )
            })
            .filter_map(|part| {
                if launcher {
                    Some((
                        *part,
                        Query {
                            prefix: "launcher:codexpy".into(),
                            args: String::new(),
                            file: None,
                        },
                    ))
                } else {
                    recognize(shell, part).map(|q| (*part, q))
                }
            })
            .take(16)
            .collect();
        if queries.is_empty() {
            return None;
        }
        let mut session = Self::open(root).ok()?;
        if !single
            && (!session.vocab.behavior.guided()
                || !session
                    .vocab
                    .behavior
                    .detect_compound_commands
                    .unwrap_or(true))
        {
            return None;
        }
        let mut observer = session.observer(sid).ok()??;
        let behavior = &session.vocab.behavior;
        let mut totals = crate::storage::Totals::default();
        let mut denial = None;
        let mut opportunities = Vec::new();
        let mut patterns = Vec::new();
        for (part, q) in &queries {
            let opportunity = session.opportunity(q, part.len());
            if let Some(o) = &opportunity
                && o.file
            {
                if single
                    && behavior.mode == Some(crate::behavior::Mode::Strict)
                    && o.strict
                    && o.saved >= 8
                    && !part.contains('|')
                {
                    denial = Some(format!("Use @st {} for this workspace read.", o.direct));
                    totals.blocked += 1;
                } else {
                    totals.reads += 1;
                    if o.saved > 0 {
                        totals.missed += 1;
                        totals.tokens += o
                            .bytes
                            .div_ceil(4)
                            .saturating_sub((o.direct.len() + 4).div_ceil(4));
                    }
                }
            }
            patterns.push(q.prefix.as_str());
            opportunities.push(opportunity);
        }
        let mut tips: Vec<String> = Vec::new();
        let threshold = session.usage.threshold as usize;
        let batch = !single && behavior.batches();
        observer
            .record(&patterns, totals, |i, hits| {
                if denial.is_some() || tips.len() >= if batch { 4 } else { 1 } {
                    return false;
                }
                let Some(o) = &opportunities[i] else {
                    return false;
                };
                let tip = if batch
                    && o.file
                    && o.saved >= 8
                    && o.direct.len() <= 40
                    && !o.pattern.starts_with("match ")
                {
                    Some(format!("Shortcut: @st {}", o.direct))
                } else {
                    o.hint(hits, threshold, behavior.guided())
                };
                let Some(tip) = tip else {
                    return false;
                };
                if !tips.is_empty()
                    && (!tip.starts_with("Shortcut: ") || !tips[0].starts_with("Shortcut: "))
                {
                    return false;
                }
                tips.push(tip);
                true
            })
            .ok()?;
        if let Some(reason) = denial {
            return Some(Advice::Deny(reason));
        }
        if tips.len() > 1 {
            let lines = tips
                .iter()
                .map(|t| t.trim_start_matches("Shortcut: @st "))
                .collect::<Vec<_>>()
                .join("\n");
            return Some(Advice::Hint(format!(
                "For independent reads next time:\n@st batch\n{lines}"
            )));
        }
        tips.pop().map(Advice::Hint)
    }

    /// A batch already uses SuperToken, but may be spelling out long paths.
    /// Suggest one existing word without altering the individual read bodies.
    pub(crate) fn batch_shortcut(&mut self, words: &[&str]) -> Option<String> {
        if !self.plugin || self.usage.threshold == 0 || !self.vocab.behavior.guided() {
            return None;
        }
        let [verb @ ("read" | "tail" | "raw"), path, args @ ..] = words else {
            return None;
        };
        let key = crate::storage::fingerprint((verb, path));
        if self.usage.suggested_paths.contains(&key) {
            return None;
        }
        let query = file_query(Shell::Bash, verb, path, args.join(" "))?;
        let opportunity = self.opportunity(&query, words.join(" ").len() + 4)?;
        if !opportunity.known || opportunity.saved < 8 {
            return None;
        }
        if self.usage.suggested_paths.len() >= 64 {
            self.usage.suggested_paths.pop_front();
        }
        self.usage.suggested_paths.push_back(key);
        Some(format!("Shortcut: @st {}", opportunity.direct))
    }

    fn opportunity(&self, q: &Query, bytes: usize) -> Option<Opportunity> {
        let mut o = Opportunity {
            pattern: q.prefix.clone(),
            direct: String::new(),
            binding: None,
            bytes,
            saved: 0,
            known: false,
            file: false,
            strict: false,
        };
        if q.prefix == "launcher:codexpy" {
            return self.active.contains("text").then_some(o);
        }
        let mut prefix = q.prefix.clone();
        let mut name = None;
        let literal_prefix = prefix.clone();
        if let Some(file) = &q.file {
            let full = actions::checked_file(self.root(), file).ok()?;
            let metadata = full.metadata().ok()?;
            if !metadata.is_file() || metadata.len() > 8 * 1024 * 1024 {
                return None;
            }
            let verb = prefix.split_once(' ')?.0;
            let stem = Path::new(file).file_stem()?.to_str()?;
            name = self.available_name(stem, verb);
            if verb == "raw" && metadata.len() > 65536 {
                return None;
            }
            o.file = true;
            o.strict =
                matches!(verb, "read" | "tail" | "raw") && (1..=64000).contains(&metadata.len());
            if self.active.contains("paths")
                && let Some((key, _)) = self
                    .vocab
                    .paths
                    .iter()
                    .filter(|(_, v)| v.trim_start_matches("./") == file)
                    .min_by_key(|(k, _)| k.len())
                && key.len() < file.len()
            {
                prefix = format!("{verb} {key}");
            }
        }
        let call = |prefix: &str| {
            if q.args.is_empty() {
                prefix.to_owned()
            } else {
                format!("{prefix} {}", q.args)
            }
        };
        let plan = self.resolve_line(&call(&literal_prefix)).ok()?;
        let mut direct = call(&prefix);
        if self.resolve_line(&direct).ok()? != plan {
            return None;
        }
        if self.active.contains("aliases") {
            for (key, value) in &self.vocab.aliases {
                let candidate = if value == &prefix || value == &literal_prefix {
                    call(key)
                } else {
                    key.clone()
                };
                if value.split_whitespace().next() == prefix.split_whitespace().next()
                    && candidate.len() < direct.len()
                    && self.resolve_line(&candidate).is_ok_and(|p| p == plan)
                {
                    direct = candidate;
                    name = None;
                }
            }
        }
        if let Some(key) = name.filter(|_| self.active.contains("aliases")) {
            let args = if q.args.is_empty() {
                String::new()
            } else {
                format!(" -- {}", q.args)
            };
            o.binding = Some((
                format!("@st bind {key} {prefix}{args}"),
                call(&key).len() + 4,
            ));
        }
        o.known = direct != call(&literal_prefix);
        o.saved = bytes.saturating_sub(direct.len() + 4);
        o.direct = direct;
        Some(o)
    }

    pub(crate) fn available_name(&self, stem: &str, verb: &str) -> Option<String> {
        let simple = stem
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .take(10)
            .collect::<String>()
            .to_ascii_lowercase();
        let base = if identifier(&simple) {
            simple
        } else {
            format!("{verb}file")
        };
        [
            base.clone(),
            format!("{base}{}", verb.chars().next()?),
            format!("{base}2"),
        ]
        .into_iter()
        .find(|key| {
            self.vocab.check_conflict(key).is_ok()
                && crate::GROUPS
                    .iter()
                    .all(|g| self.vocab.group(g).is_none_or(|m| !m.contains_key(key)))
                && Vocabulary::default().add("aliases", key, "status").is_ok()
        })
    }
}
