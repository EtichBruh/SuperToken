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
        return match words.as_slice() {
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

impl Session {
    /// Hints are advisory. A malformed dictionary, contention or missing store
    /// should never block a native command or turn it into a plugin request.
    pub fn observe(root: &Path, sid: &str, shell: Shell, cmd: &str) -> Option<String> {
        if !root.is_absolute() || !Self::valid_session(sid) {
            return None;
        }
        if shell == Shell::PowerShell
            && cmd
                .trim_start()
                .strip_prefix(CODEX_PY)
                .is_some_and(|tail| tail.starts_with(' '))
        {
            let mut session = Self::open(root).ok()?;
            let observation = session.count_pattern(sid, "launcher:codexpy").ok()??;
            return (session.active.contains("text") && observation.claim())
                .then(|| "Reuse the Python prefix: @st run {codexpy} SCRIPT.py".into());
        }
        let query = recognize(shell, cmd)?;
        let mut session = Self::open(root).ok()?;
        let observation = session.count_pattern(sid, &query.prefix).ok()??;
        let hint = session.recommend(query, cmd.trim().len(), observation.hits)?;
        observation.claim().then_some(hint)
    }

    fn recommend(&self, q: Query, bytes: usize, hits: usize) -> Option<String> {
        let mut prefix = q.prefix;
        let mut name = None;
        let literal_prefix = prefix.clone();
        if let Some(file) = q.file {
            let full = actions::checked_file(self.root(), &file).ok()?;
            if !full.is_file() || full.metadata().ok()?.len() > 8 * 1024 * 1024 {
                return None;
            }
            let verb = prefix.split_once(' ')?.0;
            let stem = Path::new(&file).file_stem()?.to_str()?;
            name = self.available_name(stem, verb);
            if verb == "raw" && full.metadata().ok()?.len() > 65536 {
                return None;
            }
            let path_word = self
                .vocab
                .paths
                .iter()
                .filter(|(_, v)| {
                    v.replace('\\', "/").trim_start_matches("./") == file
                        && self.active.contains("paths")
                })
                .min_by_key(|(k, _)| k.len());
            if let Some((key, _)) = path_word
                && key.len() < file.len()
            {
                prefix = format!("{verb} {key}");
            }
        }
        let call = |prefix: &str| {
            if q.args.is_empty() {
                prefix.to_string()
            } else {
                format!("{prefix} {}", q.args)
            }
        };
        let plan = self.resolve_line(&call(&prefix)).ok()?;
        let mut direct = call(&prefix);
        if self.active.contains("aliases") {
            for (key, value) in &self.vocab.aliases {
                let candidate = if value == &prefix || value == &literal_prefix {
                    call(key)
                } else {
                    key.clone()
                };
                if value.split_whitespace().next() == prefix.split_whitespace().next()
                    && self.resolve_line(&candidate).is_ok_and(|p| p == plan)
                {
                    if candidate.len() < direct.len() {
                        direct = candidate;
                    }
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
            let bind = format!("@st bind {key} {prefix}{args}");
            let hint = format!("Next use: {bind}");
            let repeat = call(&key).len() + 4;
            // Another run of the same length should cover the setup hint.
            if repeat < direct.len()
                && bytes.saturating_sub(repeat).saturating_mul(hits)
                    > hint.len() + bind.len().saturating_sub(repeat)
            {
                return Some(hint);
            }
        }
        (bytes >= direct.len() + 4 + 8).then(|| format!("Shortcut: @st {direct}"))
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
