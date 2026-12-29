//! Shared, user and project vocabulary with optional session-local additions.
mod actions;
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
    "groups",
    "list",
    "find",
    "use",
    "leave",
    "remember",
    "capture",
    "expand",
    "help",
    "preview",
    "write",
    "mcp",
    "workspace",
    "fill",
];
const HELP: &str = "st [--root DIR] [preview] WORD [ARGS...]
workspace | groups | list [group] | find QUERY | preview REQUEST
Dictionary: ~/.supertoken/dictionary.toml, then .supertoken.toml in the root
Optional group prefix, e.g. git changed main or pwsh read ./file 1 5.
CLI only: write FILE TEMPLATE [NAME] (create new) | mcp (stdio)
MCP session: use GROUP... | leave GROUP... | remember GROUP WORD VALUE
MCP clipboard: capture WORD REQUEST (save exact output in the text group)
Inline text: expand TEXT with @word references and @@ for a literal at sign
Arguments: fill VERB ARGS expands text inside slots, e.g. fill match engine @term
Run list for all available requests. Use ./name for a literal path.";

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Vocabulary {
    paths: Words,
    aliases: Words,
    text: Words,
    boilerplate: Words,
}

impl Vocabulary {
    fn load(config: &Path) -> Result<Self> {
        let label = config.display();
        match fs::symlink_metadata(config) {
            Ok(meta) if meta.is_file() && meta.len() <= 1024 * 1024 => {
                let source = fs::read_to_string(config).map_err(|e| format!("{label}: {e}"))?;
                toml::from_str(&source).map_err(|e| format!("{label}: {e}"))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("{label}: {e}")),
            _ => Err(format!("expected a regular file up to 1 MiB: {label}")),
        }
    }

    fn merge(&mut self, entries: &Self) -> Result<()> {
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
    vocab: Vocabulary,
    active: BTreeSet<String>,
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
        let standard: Vocabulary = toml::from_str(include_str!("../packs/standard.toml"))
            .map_err(|e| format!("standard vocabulary: {e}"))?;
        let mut vocab = Vocabulary::default();
        let config = root.join(".supertoken.toml");
        let project = Vocabulary::load(&config)?;
        if let Some(file) = dictionary {
            vocab
                .merge(&Vocabulary::load(file)?)
                .map_err(|e| format!("{}: {e}", file.display()))?;
            // Only a project word of the same kind can replace a user word.
            vocab
                .aliases
                .retain(|k, _| !project.aliases.contains_key(k));
            vocab.paths.retain(|k, _| !project.paths.contains_key(k));
            vocab.text.retain(|k, _| !project.text.contains_key(k));
            vocab
                .boilerplate
                .retain(|k, _| !project.boilerplate.contains_key(k));
        }
        vocab
            .merge(&project)
            .map_err(|e| format!("{}: {e}", config.display()))?;
        vocab
            .merge(&standard)
            .map_err(|e| format!("reserved standard vocabulary: {e}"))?;
        Ok(Self {
            root,
            vocab,
            active: GROUPS.into_iter().map(String::from).collect(),
        })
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
        let mut rows = vec![];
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
            ["use" | "leave" | "remember" | "capture", ..] if !persistent => {
                return Err(
                    "session change requires MCP. For CLI persistence edit .supertoken.toml".into(),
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
            ["remember", group, key, rest @ ..] if !rest.is_empty() => {
                self.enabled(group)?;
                self.vocab.add(group, key, &rest.join(" "))?;
                format!("saved {group} {key} in session")
            }
            _ => return self.resolve(words),
        };
        Ok(Plan::Info(result))
    }

    pub fn resolve(&self, words: &[&str]) -> Result<Plan> {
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
                let value = self.expand(arg)?;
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
                let mut expanded: Vec<_> = self.vocab.aliases[word].split_whitespace().collect();
                expanded.extend_from_slice(args);
                self.resolve(&expanded)
            }
            _ => actions::operation(self, word, args),
        }
    }
}
