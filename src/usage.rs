//! Session-local estimates. The plugin persists bounded state between calls.
use crate::{Plan, Result, Session};
use std::collections::VecDeque;

#[derive(serde::Serialize, serde::Deserialize)]
struct Candidate {
    id: u64,
    group: String,
    value: String,
    hits: u64,
    announced: bool,
}

impl Candidate {
    fn hint(&self) -> String {
        let preview: String = self.value.chars().take(48).collect();
        let more = if self.value.len() > preview.len() {
            "…"
        } else {
            ""
        };
        format!(
            "{}x {} {preview:?}{more} → accept {} NAME",
            self.hits, self.group, self.id
        )
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Usage {
    calls: u64,
    typed: u64,
    expanded: u64,
    threshold: u64,
    next: u64,
    recent: VecDeque<Candidate>,
}

impl Default for Usage {
    fn default() -> Self {
        Self {
            calls: 0,
            typed: 0,
            expanded: 0,
            threshold: 3,
            next: 1,
            recent: VecDeque::new(),
        }
    }
}

fn tokens(bytes: usize) -> u64 {
    bytes.div_ceil(4) as u64
}

fn summary(calls: u64, typed: u64, expanded: u64) -> String {
    format!(
        "{calls} request{} | ~{typed} typed / ~{expanded} expanded | ~{} tokens saved (4 bytes/token, inputs only)",
        if calls == 1 { "" } else { "s" },
        i128::from(expanded) - i128::from(typed)
    )
}

impl Usage {
    fn track(&mut self, group: &'static str, value: &str) {
        if self.threshold == 0 || value.len() > 1024 {
            return;
        }
        let mut item = if let Some(i) = self
            .recent
            .iter()
            .position(|v| v.group == group && v.value == value)
        {
            self.recent.remove(i).unwrap()
        } else {
            let id = self.next;
            self.next = self.next.saturating_add(1);
            Candidate {
                id,
                group: group.into(),
                value: value.into(),
                hits: 0,
                announced: false,
            }
        };
        item.hits = item.hits.saturating_add(1);
        while self.recent.len() >= 64 {
            self.recent.pop_front();
        }
        self.recent.push_back(item);
    }

    pub(crate) fn hint(&mut self) -> Option<String> {
        let item = self
            .recent
            .iter_mut()
            .find(|v| !v.announced && v.hits >= self.threshold)?;
        item.announced = true;
        Some(item.hint())
    }

    fn tally(&mut self, input: usize, expanded: usize) {
        self.calls = self.calls.saturating_add(1);
        self.typed = self.typed.saturating_add(tokens(input));
        self.expanded = self.expanded.saturating_add(tokens(expanded));
    }
}

impl Session {
    pub(crate) fn record(&mut self, words: &[&str], expanded: usize) {
        self.usage.tally(words.join(" ").len(), expanded);
        let words = match words {
            ["git" | "pwsh", rest @ ..] => rest,
            _ => words,
        };
        let (group, value) = match words {
            ["expand", body] if body.len() >= 16 && !body.contains('@') => {
                ("text", body.to_string())
            }
            [
                v @ ("read" | "tail" | "match" | "diff" | "stat" | "changed"),
                arg,
                ..,
            ] => ("aliases", format!("{v} {arg}")),
            [v, _, ..] if crate::OPERATIONS.iter().any(|(_, op, _)| op == v) => {
                ("aliases", words.join(" "))
            }
            _ => return,
        };
        if !self
            .vocab
            .group(group)
            .unwrap()
            .values()
            .any(|v| v == &value)
        {
            self.usage.track(group, &value);
        }
    }

    pub fn record_display(&mut self, line: &str, text: &str) {
        if let Some(body) = line.strip_prefix("expand ") {
            self.record(&["expand", body], text.len());
        } else {
            self.usage.tally(line.len(), text.len());
        }
    }

    pub(crate) fn usage_command(&mut self, words: &[&str], persistent: bool) -> Result<Plan> {
        let info = match words {
            ["stats", "reset"] if persistent => {
                self.usage.typed = 0;
                self.usage.expanded = 0;
                self.usage.calls = 0;
                "counter reset".into()
            }
            ["stats"] if persistent => {
                summary(self.usage.calls, self.usage.typed, self.usage.expanded)
            }
            ["stats", args @ ..] if !args.is_empty() => {
                let expanded = self
                    .resolve(args)?
                    .baseline()
                    .ok_or("expected an operation")?;
                summary(1, tokens(args.join(" ").len()), tokens(expanded))
            }
            _ if !persistent => {
                return Err("use stats REQUEST in the CLI, or a persistent session for totals and suggestions".into());
            }
            ["suggest", "off"] => {
                self.usage.recent.clear();
                self.usage.threshold = 0;
                "suggestions off".into()
            }
            ["suggest", n] => {
                self.usage.threshold = n
                    .parse()
                    .ok()
                    .filter(|n| *n >= 2)
                    .ok_or("suggest N requires N >= 2")?;
                format!("suggest after {n} uses")
            }
            ["suggest"] => {
                let mut lines = vec![format!("threshold {} (0 = off)", self.usage.threshold)];
                for item in self
                    .usage
                    .recent
                    .iter_mut()
                    .filter(|v| v.hits >= self.usage.threshold)
                {
                    lines.push(item.hint());
                    item.announced = true;
                }
                lines.join("\n")
            }
            ["accept", id, name] => {
                let id = id
                    .parse::<u64>()
                    .map_err(|_| "expected a suggestion number")?;
                let item = self
                    .usage
                    .recent
                    .iter()
                    .find(|v| v.id == id && v.hits >= self.usage.threshold)
                    .ok_or("unknown suggestion")?;
                let (group, value) = (item.group.clone(), item.value.clone());
                self.define("session", &group, name, &value)?;
                self.usage.recent.retain(|v| v.id != id);
                format!("saved {name} in session")
            }
            _ => return Err("stats [reset|REQUEST], suggest [N|off], accept ID NAME".into()),
        };
        Ok(Plan::Info(info))
    }
}
