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
    // Use range arguments only for this turn's concrete bind example.
    #[serde(skip)]
    suffix: String,
}

impl Candidate {
    // Estimate another equally long run with a four-byte alias. Explicit
    // "suggest" still lists candidates at the user's chosen threshold.
    fn worth_announcing(&self) -> bool {
        let saved = tokens(self.value.len()).saturating_sub(tokens("NAME".len()));
        let overhead = tokens(self.hint().len() + "\n[hint: ]".len())
            + tokens(format!("@st accept {} NAME", self.id).len());
        saved.saturating_mul(self.hits) > overhead
    }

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

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Metrics {
    calls: u64,
    typed: u64,
    expanded: u64,
    returned: u64,
    input: u64,
    setup: u64,
    avoided: u64,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Usage {
    #[serde(default)]
    metrics: Metrics,
    #[serde(skip)]
    batch_bytes: Option<usize>,
    pub(crate) threshold: u64,
    #[serde(default)]
    configured: bool,
    #[serde(default)]
    pub(crate) reads: u64,
    #[serde(default)]
    pub(crate) suggested_paths: VecDeque<i64>,
    #[serde(default)]
    pub(crate) history: crate::compact::History,
    // Captures, imported dictionaries and accepted suggestions cannot supply shell code.
    #[serde(default)]
    pub(crate) declared: std::collections::BTreeSet<String>,
    next: u64,
    recent: VecDeque<Candidate>,
}

impl Default for Usage {
    fn default() -> Self {
        Self {
            metrics: Metrics::default(),
            batch_bytes: None,
            threshold: 3,
            configured: false,
            reads: 0,
            suggested_paths: VecDeque::new(),
            history: Default::default(),
            declared: Default::default(),
            next: 1,
            recent: VecDeque::new(),
        }
    }
}

fn tokens(bytes: usize) -> u64 {
    bytes.div_ceil(4) as u64
}

impl Metrics {
    fn summary(&self) -> String {
        let delta = if self.typed > self.expanded {
            format!("~{} extra input tokens", self.typed - self.expanded)
        } else {
            format!("~{} input tokens saved", self.expanded - self.typed)
        };
        format!(
            "{} requests | commands ~{} typed / ~{} literal | {delta} (4 bytes/token)\nInput ~{} incl. setup ~{} | returned {} bytes | {} calls combined",
            self.calls,
            self.typed,
            self.expanded,
            self.input,
            self.setup,
            self.returned,
            self.avoided
        )
    }
}

impl Usage {
    pub fn configure(&mut self, behavior: &crate::behavior::Behavior) {
        if !self.configured && self.threshold != 0 {
            self.threshold = behavior.suggest_after.unwrap_or(3);
        }
    }

    pub(crate) fn account(&mut self, line: &str, returned: usize, plugin: bool) {
        let size = tokens(line.len() + if plugin { 4 } else { 0 });
        self.metrics.input += size;
        self.metrics.returned += returned as u64;
        if matches!(
            line.split_whitespace().next(),
            Some("session" | "project" | "global" | "capture" | "bind" | "accept")
        ) {
            self.metrics.setup += size;
        }
        self.batch_bytes = None;
    }

    pub(crate) fn end_batch(&mut self) {
        self.batch_bytes = None;
    }
    pub(crate) fn batch(&mut self, n: usize) {
        self.metrics.avoided += (n - 1) as u64;
        self.batch_bytes = Some(0);
    }

    fn track(&mut self, group: &'static str, value: &str, suffix: String) {
        if self.threshold == 0 || value.len() > 1024 || tokens(value.len()) <= 2 {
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
                suffix: String::new(),
            }
        };
        item.suffix = suffix;
        item.hits = item.hits.saturating_add(1);
        while self.recent.len() >= 64 {
            self.recent.pop_front();
        }
        self.recent.push_back(item);
    }
}

impl Session {
    pub(crate) fn hint(&mut self) -> Option<String> {
        let item = self
            .usage
            .recent
            .iter_mut()
            .find(|v| !v.announced && v.hits >= self.usage.threshold && v.worth_announcing())?;
        item.announced = true;
        if item.group != "aliases" || !self.active.contains("aliases") {
            return Some(item.hint());
        }
        let prefix = item.value.clone();
        let suffix = item.suffix.clone();
        // Keep explicit "suggest" and "accept" available for saved candidates.
        let (verb, target) = prefix.split_once(' ')?;
        if !matches!(
            verb,
            "read" | "tail" | "raw" | "match" | "changed" | "stat" | "diff" | "work" | "staged"
        ) || !target
            .chars()
            .all(|c| c.is_alphanumeric() || "_./-\\".contains(c))
            || !suffix
                .chars()
                .all(|c| c.is_alphanumeric() || " _./-\\".contains(c))
        {
            return Some(item.hint());
        }
        let stem = std::path::Path::new(target).file_stem()?.to_str()?;
        let name = self.available_name(stem, verb)?;
        let marker = if self.plugin { "@st " } else { "" };
        Some(format!("Next use: {marker}bind {name} {prefix}{suffix}"))
    }

    pub(crate) fn record(&mut self, words: &[&str], expanded: Option<usize>) {
        let metrics = &mut self.usage.metrics;
        metrics.calls += 1;
        if let Some(size) = expanded {
            let bytes = words.join(" ").len();
            let marker = if self.plugin { 4 } else { 0 };
            // Count the batch header once and round the combined request once.
            metrics.typed += if let Some(total) = &mut self.usage.batch_bytes {
                let previous = tokens(*total);
                *total += bytes
                    + if *total == 0 {
                        marker + "batch ".len()
                    } else {
                        1
                    };
                tokens(*total) - previous
            } else {
                tokens(bytes + marker)
            };
            metrics.expanded += tokens(size);
            // A short alias can still beat head/tail when the long-form
            // SuperToken request itself costs as much as the native command.
            let repeated = match words {
                ["read" | "tail" | "match", _, args @ ..] => {
                    4 + args.iter().map(|arg| arg.len() + 1).sum::<usize>()
                }
                _ => bytes,
            };
            if tokens(size) <= tokens(repeated + marker) {
                return;
            }
        }
        let words = match words {
            ["git" | "pwsh", rest @ ..] => rest,
            _ => words,
        };
        let (group, value) = match words {
            // Search patterns can contain private code. Never learn them.
            ["rx" | "summary", ..] => return,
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
            let suffix = match words {
                ["read" | "tail", _, args @ ..] if !args.is_empty() => {
                    format!(" -- {}", args.join(" "))
                }
                ["match", _, ..] => " -- TERM".to_string(),
                ["diff" | "stat" | "changed", _, path] => format!(" -- {path}"),
                _ => String::new(),
            };
            self.usage.track(group, &value, suffix);
        }
    }

    pub fn record_display(&mut self, line: &str, text: &str) {
        self.usage.metrics.calls += 1;
        self.usage
            .account(&format!("display {line}"), text.len(), self.plugin);
    }

    pub(crate) fn usage_command(&mut self, words: &[&str], persistent: bool) -> Result<Plan> {
        let info = match words {
            ["stats", "reset"] if persistent => {
                self.usage.metrics = Metrics::default();
                self.usage.reads = 0;
                self.usage.history.saved = 0;
                "counter reset".into()
            }
            ["stats"] if persistent => format!(
                "{}\nFresh output saved {} bytes",
                self.usage.metrics.summary(),
                self.usage.history.saved
            ),
            ["stats", args @ ..] if !args.is_empty() => {
                let size = self.resolve(args)?.baseline();
                let input = tokens(args.join(" ").len() + if self.plugin { 4 } else { 0 });
                Metrics {
                    calls: 1,
                    typed: if size.is_some() { input } else { 0 },
                    expanded: size.map(tokens).unwrap_or_default(),
                    input,
                    ..Default::default()
                }
                .summary()
            }
            _ if !persistent => {
                return Err("use stats REQUEST in the CLI, or a persistent session for totals and suggestions".into());
            }
            ["suggest", "off"] => {
                self.usage.recent.clear();
                self.usage.suggested_paths.clear();
                self.usage.history = Default::default();
                self.usage.threshold = 0;
                self.usage.configured = true;
                "suggestions off".into()
            }
            ["suggest", n] => {
                self.usage.threshold = n
                    .parse()
                    .ok()
                    .filter(|n| *n >= 2)
                    .ok_or("suggest N requires N >= 2")?;
                self.usage.configured = true;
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
