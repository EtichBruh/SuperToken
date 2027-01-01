//! Shared, user and project vocabulary with optional session-local additions.
mod actions;
mod behavior;
mod compact;
mod dispatch;
mod learning;
mod search;
pub use learning::{Advice, Shell};
mod storage;
mod usage;
pub use actions::{Output, Plan, run, write_new};

use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

pub type Result<T> = std::result::Result<T, String>;
type Words = BTreeMap<String, String>;

const OPERATIONS: &[(&str, &str, &str)] = &[
    ("pwsh", "rx", "[-o|-gN|-CN] path regex or @textword"),
    (
        "git",
        "status",
        "                    short branch and working tree status",
    ),
    (
        "git",
        "log",
        "[count]              one-line commits, default 10",
    ),
    (
        "git",
        "changed",
        "ref [path]           changed names, merge base to HEAD",
    ),
    (
        "git",
        "stat",
        "ref [path]           diff statistics, merge base to HEAD",
    ),
    (
        "git",
        "diff",
        "ref [path]           patch, merge base to HEAD",
    ),
    (
        "pwsh",
        "summary",
        "log [count]        compact log diagnostics and results",
    ),
    ("git", "work", "[path]               unstaged patch"),
    ("git", "staged", "[path]               staged patch"),
    (
        "git",
        "inspect",
        "root | remotes | files | check | stat | ignored PATH... | grep TEXT",
    ),
    (
        "pwsh",
        "files",
        "[path]               list immediate children",
    ),
    (
        "pwsh",
        "raw",
        "path                 full UTF-8 text, original line endings",
    ),
    (
        "pwsh",
        "read",
        "path [start] [count] lines, one-based, default 40",
    ),
    (
        "pwsh",
        "tail",
        "path [count]         last lines, default 20",
    ),
    (
        "pwsh",
        "match",
        "path phrase          literal text search, up to 100 matches",
    ),
];

const GROUPS: [&str; 6] = ["git", "pwsh", "paths", "aliases", "text", "boilerplate"];
const CONTROLS: &[&str] = &[
    "batch",
    "fresh",
    "stats",
    "suggest",
    "accept",
    "bind",
    "groups",
    "list",
    "find",
    "use",
    "leave",
    "session",
    "project",
    "global",
    "capture",
    "expand",
    "help",
    "preview",
    "write",
    "mcp",
    "hook",
    "display",
    "plugin",
    "workspace",
    "fill",
    "run",
    "codexpy",
    "inter",
    "fmt",
    "version",
];
pub const HELP: &str = "st [--root DIR] [preview] WORD [ARGS...]
workspace | groups | list [group] | find QUERY | preview REQUEST
Dictionary: ~/.supertoken/dictionary.toml, then .supertoken.toml in the root
stats REQUEST estimates a call. Session: stats [reset] | suggest [N|off] | accept ID NAME
Optional group prefix, e.g. git changed main or pwsh read ./file 1 5.
CLI only: write FILE TEMPLATE [NAME] (create new)
Define: project|global|session GROUP WORD VALUE (session requires plugin or MCP)
bind [SCOPE] NAME VERB ... [-- ARGS] (default session, CLI needs project or global)
batch WORD WORD (CLI: quote each multiword request, plugin/MCP: batch then one per line)
rx [-o|-gN|-CN] PATH PATTERN (or @textword)\nfresh READ_REQUEST (persistent) | summary LOG [lines] (default 12)
Session: use GROUP... | leave GROUP... | capture WORD REQUEST
Plugin: @st display WORD | @st session clear | @st run {sessionText} ARGS (host shell)
Implicit: inter echo word (whole words, @word stays literal, @@ prints @).
Explicit: fmt echo {word} or fmt {struct Player}. Escape braces as {{ and }}.
Legacy: expand TEXT with @word references and @@ for a literal at sign. Quote '@word' in PowerShell.
Arguments: fill VERB ARGS expands text inside slots, e.g. fill match engine @term
Run list for all available requests. Use ./name for a literal path.";

#[derive(Default, Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
struct Vocabulary {
    #[serde(skip_serializing)]
    behavior: behavior::Behavior,
    paths: Words,
    aliases: Words,
    text: Words,
    boilerplate: Words,
    #[serde(skip)]
    conflicts: Words,
}

impl Vocabulary {
    fn source(config: &Path) -> Result<String> {
        let label = config.display();
        match fs::symlink_metadata(config) {
            Ok(meta) if meta.is_file() && meta.len() <= 1024 * 1024 => {
                fs::read_to_string(config).map_err(|e| format!("{label}: {e}"))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
            Err(e) => Err(format!("{label}: {e}")),
            _ => Err(format!("expected a regular file up to 1 MiB: {label}")),
        }
    }

    fn remove_word(&mut self, word: &str) {
        self.paths.remove(word);
        self.aliases.remove(word);
        self.text.remove(word);
        self.boilerplate.remove(word);
    }

    fn check_conflict(&self, word: &str) -> Result<()> {
        if let Some(reason) = self.conflicts.get(word) {
            return Err(reason.clone());
        }
        Ok(())
    }

    fn remove_shadowed(&mut self, higher: &Self) {
        self.aliases.retain(|k, _| !higher.aliases.contains_key(k));
        self.paths.retain(|k, _| !higher.paths.contains_key(k));
        self.text.retain(|k, _| !higher.text.contains_key(k));
        self.boilerplate
            .retain(|k, _| !higher.boilerplate.contains_key(k));
    }

    fn merge(&mut self, entries: &Self) -> Result<()> {
        self.behavior.merge(&entries.behavior)?;
        for group in GROUPS {
            if let Some(words) = entries.group(group) {
                for (word, value) in words {
                    self.add(group, word, value)?;
                }
            }
        }
        Ok(())
    }

    fn group(&self, name: &str) -> Option<&Words> {
        match name {
            "paths" => Some(&self.paths),
            "aliases" => Some(&self.aliases),
            "text" => Some(&self.text),
            "boilerplate" => Some(&self.boilerplate),
            _ => None,
        }
    }

    fn add(&mut self, group: &str, key: &str, value: &str) -> Result<()> {
        if !identifier(key)
            || CONTROLS.contains(&key)
            || GROUPS.contains(&key)
            || OPERATIONS.iter().any(|(_, op, _)| *op == key)
            || GROUPS
                .iter()
                .any(|g| self.group(g).is_some_and(|m| m.contains_key(key)))
        {
            return Err(format!("invalid or duplicate word {key:?}"));
        }
        let target = match group {
            "paths" => {
                actions::relative(value)?;
                &mut self.paths
            }
            "aliases" => {
                let op = value.split_whitespace().next().unwrap_or("");
                if !OPERATIONS.iter().any(|(_, name, _)| *name == op) {
                    return Err(format!("{key} must start with a built-in verb"));
                }
                &mut self.aliases
            }
            "text" => &mut self.text,
            "boilerplate" => &mut self.boilerplate,
            _ => return Err("choose paths, aliases, text or boilerplate".into()),
        };
        target.insert(key.into(), value.into());
        Ok(())
    }
}

fn identifier(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

pub struct Session {
    root: PathBuf,
    dictionary: Option<PathBuf>,
    sources: [String; 2],
    memory: Vocabulary,
    usage: usage::Usage,
    vocab: Vocabulary,
    active: BTreeSet<String>,
    plugin: bool,
}

impl Session {
    pub fn open(root: &Path) -> Result<Self> {
        let dictionary = match std::env::var_os("SUPERTOKEN_DICTIONARY") {
            Some(p) if p.is_empty() => None,
            Some(p) => Some(PathBuf::from(p)),
            None => std::env::home_dir().map(|p| p.join(".supertoken/dictionary.toml")),
        };
        Self::open_with_dictionary(root, dictionary.as_deref())
    }

    pub fn open_with_dictionary(root: &Path, dictionary: Option<&Path>) -> Result<Self> {
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        if !root.is_dir() {
            return Err("root must be a directory".into());
        }
        let mut session = Self {
            root,
            dictionary: dictionary.map(Path::to_owned),
            sources: Default::default(),
            memory: Vocabulary::default(),
            usage: usage::Usage::default(),
            vocab: Vocabulary::default(),
            plugin: false,
            active: GROUPS.into_iter().map(String::from).collect(),
        };
        session.sources = session.read_sources()?;
        session.vocab = session.combine(&session.sources)?;
        session.usage.configure(&session.vocab.behavior);
        Ok(session)
    }

    fn read_sources(&self) -> Result<[String; 2]> {
        let project = Vocabulary::source(&self.root.join(".supertoken.toml"))?;
        let global = self
            .dictionary
            .as_deref()
            .map(Vocabulary::source)
            .transpose()?
            .unwrap_or_default();
        Ok([project, global])
    }

    pub fn refresh(&mut self) -> Result<()> {
        let sources = self.read_sources()?;
        if sources != self.sources {
            self.vocab = self.combine(&sources)?;
            self.usage.configure(&self.vocab.behavior);
            self.sources = sources;
        }
        Ok(())
    }

    fn combine(&self, sources: &[String; 2]) -> Result<Vocabulary> {
        let standard: Vocabulary = toml::from_str(include_str!("../packs/standard.toml"))
            .map_err(|e| format!("standard vocabulary: {e}"))?;
        let mut vocab = Vocabulary::default();
        let config = self.root.join(".supertoken.toml");
        let mut project: Vocabulary =
            toml::from_str(&sources[0]).map_err(|e| format!("{}: {e}", config.display()))?;
        if let Some(file) = &self.dictionary {
            let user: Vocabulary =
                toml::from_str(&sources[1]).map_err(|e| format!("{}: {e}", file.display()))?;
            vocab
                .merge(&user)
                .map_err(|e| format!("{}: {e}", file.display()))?;
            // Reject invalid entries within one file. Quarantine cross-file
            // conflicts so unrelated commands and diagnostics remain available.
            Vocabulary::default()
                .merge(&project)
                .map_err(|e| format!("{}: {e}", config.display()))?;
            for group in GROUPS {
                if let Some(words) = project.group(group) {
                    for key in words.keys() {
                        if let Some(other) = GROUPS.iter().find(|g| {
                            **g != group && user.group(g).is_some_and(|v| v.contains_key(key))
                        }) {
                            vocab.conflicts.insert(key.clone(),format!(
                                "word {key} conflicts: {} [{group}] and {} [{other}]. Rename one entry.",
                                config.display(),
                                file.display()
                            ));
                        }
                    }
                }
            }
            for key in vocab.conflicts.keys().cloned().collect::<Vec<_>>() {
                vocab.remove_word(&key);
                project.remove_word(&key);
            }
            vocab.remove_shadowed(&project);
        }
        vocab
            .merge(&project)
            .map_err(|e| format!("{}: {e}", config.display()))?;
        vocab
            .merge(&standard)
            .map_err(|e| format!("reserved standard vocabulary: {e}"))?;
        vocab.remove_shadowed(&self.memory);
        vocab
            .merge(&self.memory)
            .map_err(|e| format!("session conflict: {e}"))?;
        Ok(vocab)
    }

    fn define(&mut self, scope: &str, group: &str, key: &str, value: &str) -> Result<()> {
        self.enabled(group)?;
        self.vocab.check_conflict(key)?;
        // Compare within the target scope only: a portable project definition
        // must not depend on a user's private or session vocabulary.
        let check_duplicate = |v: &Vocabulary| -> Result<()> {
            if let Some((existing, _)) = v.group(group).and_then(|words| {
                words
                    .iter()
                    .find(|(name, v)| name.as_str() != key && v.as_str() == value)
            }) {
                return Err(format!(
                    "identical {group} value in {scope}, reuse {existing}"
                ));
            }
            Ok(())
        };
        if scope == "session" {
            check_duplicate(&self.memory)?;
            self.vocab.add(group, key, value)?;
            return self.memory.add(group, key, value);
        }
        Vocabulary::default().add(group, key, value)?;
        let (index, path) = if scope == "project" {
            (0, self.root.join(".supertoken.toml"))
        } else {
            (
                1,
                self.dictionary
                    .clone()
                    .ok_or("global dictionary disabled")?,
            )
        };
        let _lock = storage::guard(&std::env::temp_dir(), ("dictionary", &path))?;
        self.refresh()?;
        check_duplicate(&toml::from_str(&self.sources[index]).map_err(|e| e.to_string())?)?;
        let mut sources = self.sources.clone();
        let mut doc = sources[index]
            .parse::<toml_edit::DocumentMut>()
            .map_err(|e| e.to_string())?;
        if !doc.contains_key(group) {
            doc[group] = toml_edit::Item::Table(toml_edit::Table::new());
        }
        let table = doc[group].as_table_like_mut().ok_or("expected a table")?;
        if table.contains_key(key) {
            return Err(format!("{key} already exists in {scope}"));
        }
        // A single quoted TOML basic string keeps data line endings independent
        // of the document's own line endings.
        let literal = serde_json::to_string(value)
            .map_err(|e| e.to_string())?
            .replace('\u{7f}', "\\u007F");
        table.insert(
            key,
            toml_edit::Item::Value(
                literal
                    .parse::<toml_edit::Value>()
                    .map_err(|e| e.to_string())?,
            ),
        );
        let rendered = doc.to_string();
        sources[index] = if sources[index].contains("\r\n") {
            rendered.replace("\r\n", "\n").replace('\n', "\r\n")
        } else {
            rendered
        };
        if sources[index].len() > 1024 * 1024 {
            return Err("dictionary exceeds 1 MiB".into());
        }
        let vocab = self.combine(&sources)?;
        vocab.check_conflict(key)?;
        self.save(&path, &sources[index])?;
        self.sources = sources;
        self.vocab = vocab;
        Ok(())
    }

    fn save(&self, path: &Path, contents: &str) -> Result<()> {
        use std::io::Write;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let parent = path.parent().ok_or("missing dictionary directory")?;
        let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        if let Ok(meta) = fs::metadata(path) {
            tmp.as_file()
                .set_permissions(meta.permissions())
                .map_err(|e| e.to_string())?;
        }
        tmp.write_all(contents.as_bytes())
            .map_err(|e| e.to_string())?;
        tmp.as_file().sync_all().map_err(|e| e.to_string())?;
        if self.read_sources()? != self.sources {
            return Err("dictionary changed, retry".into());
        }
        tmp.persist(path).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Only expand explicitly marked text. Insertions are never parsed again.
    fn expand(&self, mut input: &str) -> Result<String> {
        self.enabled("text")?;
        let mut out = String::new();
        while let Some((literal, rest)) = input.split_once('@') {
            out.push_str(literal);
            if let Some(tail) = rest.strip_prefix('@') {
                out.push('@');
                input = tail;
                continue;
            }
            let end = rest
                .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .unwrap_or(rest.len());
            let (word, tail) = rest.split_at(end);
            self.vocab.check_conflict(word)?;
            let value = self
                .vocab
                .text
                .get(word)
                .ok_or_else(|| format!("unknown text @{word}. Use @@ for a literal @"))?;
            if out.len() + value.len() + tail.len() > 1024 * 1024 {
                return Err("expansion exceeds 1 MiB".into());
            }
            out.push_str(value);
            input = tail;
        }
        out.push_str(input);
        Ok(out)
    }

    fn enabled(&self, group: &str) -> Result<()> {
        if self.active.contains(group) {
            Ok(())
        } else {
            Err(format!("inactive group {group}"))
        }
    }

    fn catalog(&self, group: Option<&str>, search: &str) -> Result<String> {
        if let Some(g) = group {
            self.enabled(g)?;
        }
        let mut rows: Vec<_> = self.vocab.conflicts.values().cloned().collect();
        for g in GROUPS {
            if group.is_some_and(|x| x != g) || !self.active.contains(g) {
                continue;
            }
            for &(owner, word, usage) in OPERATIONS {
                if g == owner {
                    rows.push(format!("{g} {word} {usage}"));
                }
            }
            if let Some(words) = self.vocab.group(g) {
                for (key, value) in words {
                    let hint = match g {
                        "boilerplate" if value.contains("{{name}}") => "NAME",
                        "boilerplate" | "text" => "",
                        _ => value.as_str(),
                    };
                    rows.push(format!("{g} {key} {hint}").trim_end().to_owned());
                }
            }
        }
        let terms = search.to_lowercase();
        rows.retain(|line| {
            terms
                .split_whitespace()
                .all(|t| line.to_lowercase().contains(t))
        });
        Ok(if rows.is_empty() {
            "No matches".into()
        } else {
            rows.join("\n")
        })
    }

    pub fn request(&mut self, words: &[&str], persistent: bool) -> Result<Plan> {
        let result = match words {
            [] | ["help" | "--help" | "-h"] => HELP.into(),
            ["workspace"] => self.root.display().to_string(),
            ["groups"] => GROUPS
                .iter()
                .map(|g| {
                    format!(
                        "{g} {}",
                        if self.active.contains(*g) {
                            "on"
                        } else {
                            "off"
                        }
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
            ["list"] => self.catalog(None, "")?,
            ["list", group] => self.catalog(Some(group), "")?,
            ["find", terms @ ..] if !terms.is_empty() => self.catalog(None, &terms.join(" "))?,
            ["preview", rest @ ..] => self.resolve(rest)?.preview(),
            ["use" | "leave" | "session" | "capture", ..] if !persistent => {
                return Err(
                    "session change requires plugin or MCP. Use project or global from the CLI"
                        .into(),
                );
            }
            [verb @ ("use" | "leave"), groups @ ..] if !groups.is_empty() => {
                if groups.iter().any(|g| !GROUPS.contains(g)) {
                    return Err("unknown group".into());
                }
                for g in groups {
                    if *verb == "use" {
                        self.active.insert(g.to_string());
                    } else {
                        self.active.remove(*g);
                    }
                }
                format!("{verb} {}", groups.join(" "))
            }
            [
                scope @ ("session" | "project" | "global"),
                group,
                key,
                rest @ ..,
            ] if !rest.is_empty() => {
                self.define(scope, group, key, &rest.join(" "))?;
                if (*scope, *group) == ("session", "text") {
                    self.usage.declared.insert(key.to_string());
                }
                format!("saved {group} {key} in {scope}")
            }
            _ => return self.resolve(words),
        };
        Ok(Plan::Info(result))
    }

    // A bare word can only supply data. A parameterized template needs fmt.
    fn implicit_value(&self, word: &str) -> Option<&str> {
        for group in ["text", "paths", "boilerplate"] {
            if self.active.contains(group)
                && let Some(value) = self.vocab.group(group)?.get(word)
                && (group != "boilerplate" || !value.contains("{{name}}"))
            {
                return Some(value);
            }
        }
        None
    }

    fn inter(&self, mut source: &str) -> Result<String> {
        let mut out = String::new();
        // Advance through the source only. Never scan an inserted value.
        while !source.is_empty() {
            let body = source.strip_prefix('@').unwrap_or(source);
            let end = body
                .find(|c: char| !c.is_alphanumeric() && c != '_')
                .unwrap_or(body.len());
            let (word, tail) = body.split_at(end);
            let (piece, rest) = if let Some(after) = source.strip_prefix("@@") {
                ("@", after)
            } else if word.is_empty() {
                source.split_at(source.chars().next().unwrap().len_utf8())
            } else if body.len() != source.len() {
                // Keep unknown @mentions intact. Only a known word needs escaping.
                let literal = if self.implicit_value(word).is_some() {
                    word
                } else {
                    &source[..end + 1]
                };
                (literal, tail)
            } else {
                self.vocab.check_conflict(word)?;
                (self.implicit_value(word).unwrap_or(word), tail)
            };
            if out.len() + piece.len() > 1024 * 1024 {
                return Err("expansion exceeds 1 MiB".into());
            }
            out.push_str(piece);
            source = rest;
        }
        Ok(out)
    }

    /// Explicit slots. Never feed an insertion back into the parser.
    fn interpolate(&self, source: &str) -> Result<String> {
        Self::render(source, |field| {
            let args: Vec<_> = field.split_whitespace().collect();
            let Some(word) = args.first() else {
                return Err("empty fmt slot".into());
            };
            self.vocab.check_conflict(word)?;
            if !["text", "paths", "boilerplate"]
                .iter()
                .any(|g| self.vocab.group(g).unwrap().contains_key(*word))
            {
                return Err(format!("unknown or non-snippet fmt slot: {field}"));
            }
            let Plan::Snippet(value) = self.operation(&args)? else {
                return Err("fmt requires a snippet".into());
            };
            Ok(value)
        })
    }

    /// The hook returns the entire command to the host. This never dispatches
    /// through the CLI, MCP, a batch or a writable project dictionary.
    pub fn render_command(&self, source: &str, shell: Shell) -> Result<String> {
        self.enabled("text")?;
        let mut used = false;
        let command = Self::render(source, |field| {
            used = true;
            if field == "codexpy" && shell == Shell::PowerShell {
                return Ok(learning::CODEX_PY.into());
            }
            if self.usage.declared.contains(field)
                && let Some(value) = self.memory.text.get(field)
            {
                return Ok(value.clone());
            }
            Err(
                "run requires an explicit session text word. Escape literal braces as {{ or }}"
                    .into(),
            )
        })?;
        if !used
            || command.trim().is_empty()
            || command.contains('\0')
            || command.trim_start().starts_with("@st ")
        {
            return Err("run requires a shell command with a slot, without nested requests".into());
        }
        Ok(command)
    }

    fn render(mut source: &str, mut lookup: impl FnMut(&str) -> Result<String>) -> Result<String> {
        let mut out = String::new();
        while let Some(at) = source.find(['{', '}']) {
            out.push_str(&source[..at]);
            source = &source[at..];
            if source.starts_with("{{") || source.starts_with("}}") {
                out.push_str(&source[..1]);
                source = &source[2..];
                continue;
            }
            let (field, tail) = source
                .strip_prefix('{')
                .and_then(|s| s.split_once('}'))
                .ok_or("unmatched brace in fmt. Escape literal braces with {{ or }}")?;
            let value = lookup(field)?;
            if out.len() + value.len() + tail.len() > 1024 * 1024 {
                return Err("expansion exceeds 1 MiB".into());
            }
            out.push_str(&value);
            source = tail;
        }
        out.push_str(source);
        if out.len() > 1024 * 1024 {
            return Err("expansion exceeds 1 MiB".into());
        }
        Ok(out)
    }

    pub fn resolve(&self, words: &[&str]) -> Result<Plan> {
        if let ["inter", rest @ ..] = words {
            return self.inter(&rest.join(" ")).map(Plan::Snippet);
        }
        if let ["fmt", rest @ ..] = words {
            return self.interpolate(&rest.join(" ")).map(Plan::Snippet);
        }
        if let ["expand", rest @ ..] = words {
            return self.expand(&rest.join(" ")).map(Plan::Snippet);
        }
        if let ["fill", verb, args @ ..] = words {
            // Split before expanding. No insertion can introduce another verb or slot.
            if GROUPS.contains(verb) {
                return Err("fill needs an unqualified verb".into());
            }
            let mut fields = vec![verb.to_string()];
            let mut available = 1024 * 1024usize;
            for arg in args {
                let value = if arg.contains(['{', '}']) {
                    self.interpolate(arg)?
                } else {
                    self.expand(arg)?
                };
                available = available
                    .checked_sub(value.len())
                    .ok_or("arguments exceed 1 MiB")?;
                fields.push(value);
            }
            return self.operation(&fields.iter().map(String::as_str).collect::<Vec<_>>());
        }
        self.operation(words)
    }

    fn operation(&self, words: &[&str]) -> Result<Plan> {
        let (prefix, words) = match words {
            [g, rest @ ..] if GROUPS.contains(g) => (Some(*g), rest),
            _ => (None, words),
        };
        let Some((&word, args)) = words.split_first() else {
            return Err("missing word".into());
        };
        self.vocab.check_conflict(word)?;
        let group = OPERATIONS
            .iter()
            .find(|(_, verb, _)| *verb == word)
            .map(|row| row.0)
            .or_else(|| {
                GROUPS
                    .into_iter()
                    .find(|g| self.vocab.group(g).is_some_and(|v| v.contains_key(word)))
            })
            .ok_or_else(|| format!("unknown word {word:?}. Try list or find"))?;
        if prefix.is_some_and(|g| g != group) {
            return Err(format!("{word} belongs to {group}"));
        }
        self.enabled(group)?;
        match group {
            "paths" | "text" | "boilerplate" => {
                let value = &self.vocab.group(group).unwrap()[word];
                if group == "boilerplate" && value.contains("{{name}}") {
                    match args {
                        [name] if identifier(name) => {
                            Ok(Plan::Snippet(value.replace("{{name}}", name)))
                        }
                        _ => Err(format!("{word} needs one identifier")),
                    }
                } else if args.is_empty() {
                    Ok(Plan::Snippet(value.clone()))
                } else {
                    Err(format!("{word} takes no arguments"))
                }
            }
            "aliases" => {
                let mut expanded =
                    dispatch::parse_request(&self.vocab.aliases[word], &Vocabulary::default());
                expanded.extend_from_slice(args);
                // Aliases terminate at a built-in even if a future loader skips validation.
                let (verb, rest) = expanded.split_first().ok_or("empty alias")?;
                let (group, _, _) = OPERATIONS
                    .iter()
                    .find(|(_, op, _)| op == verb)
                    .ok_or("alias requires a built-in verb")?;
                self.enabled(group)?;
                actions::operation(self, verb, rest)
            }
            _ => actions::operation(self, word, args),
        }
    }
}
