//! Preferences are data, never prompt text or shell source.
use crate::{Session, Vocabulary};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Mode {
    Passive,
    #[default]
    Guided,
    Strict,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Behavior {
    pub mode: Option<Mode>,
    pub suggest_after: Option<u64>,
    pub discover_project_aliases: Option<bool>,
    pub detect_compound_commands: Option<bool>,
    pub prefer_batch: Option<bool>,
}

impl Behavior {
    pub fn guided(&self) -> bool {
        self.mode.unwrap_or_default() != Mode::Passive
    }

    pub fn batches(&self) -> bool {
        self.prefer_batch.unwrap_or(true)
    }

    pub fn merge(&mut self, other: &Self) -> crate::Result<()> {
        if other.suggest_after.is_some_and(|n| n < 2) {
            return Err("behavior.suggest_after must be at least 2".into());
        }
        self.mode = other.mode.or(self.mode);
        self.suggest_after = other.suggest_after.or(self.suggest_after);
        self.discover_project_aliases = other
            .discover_project_aliases
            .or(self.discover_project_aliases);
        self.detect_compound_commands = other
            .detect_compound_commands
            .or(self.detect_compound_commands);
        self.prefer_batch = other.prefer_batch.or(self.prefer_batch);
        Ok(())
    }
}

impl Session {
    // Surface only validated project identifiers. Never inject dictionary values,
    // free-form text, private captures, or global definitions into the prompt.
    pub fn guidance(root: &Path, fallback: &str) -> String {
        let Ok(session) = Self::open(root) else {
            return fallback.into();
        };
        let behavior = &session.vocab.behavior;
        if !behavior.guided() {
            return fallback.into();
        }
        let mut intro = format!(
            "{fallback} Prefer @st shortcuts. Try @st rx [-g1|-C2] PATH REGEX, @st fresh read PATH START COUNT, @st summary LOG."
        );
        if behavior.batches() {
            intro.push_str(" Put @st batch alone first, one independent read per line.");
        }
        if behavior.discover_project_aliases.unwrap_or(true)
            && let Ok(project) = toml::from_str::<Vocabulary>(&session.sources[0])
        {
            for (group, words) in [("aliases", project.aliases), ("paths", project.paths)] {
                let mut keys: Vec<_> = words
                    .keys()
                    .filter(|k| {
                        k.len() <= 28 && session.vocab.group(group).unwrap().contains_key(*k)
                    })
                    .collect();
                if group == "aliases" {
                    keys.sort_by_key(|k| !words[*k].starts_with("read "));
                }
                let mut list = String::new();
                for key in keys {
                    if list.len() + key.len() > if group == "aliases" { 84 } else { 64 } {
                        break;
                    }
                    list.push(' ');
                    list.push_str(key);
                }
                if !list.is_empty() {
                    intro.push_str(&format!(" {group}{list}."));
                }
            }
        }
        intro
    }
}
