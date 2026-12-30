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
    threshold: u64,
    next: u64,
    recent: VecDeque<Candidate>,
}

impl Default for Usage {
    fn default() -> Self {
        Self {
            metrics: Metrics::default(),
            batch_bytes: None,
            threshold: 3,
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

    fn track(&mut self, group: &'static str, value: &str) {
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
            .find(|v| !v.announced && v.hits >= self.threshold && v.worth_announcing())?;
        item.announced = true;
        Some(item.hint())
    }
}

impl Session {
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
            // Do not nudge an agent into investing in a prefix when the
            // native command is already as cheap as this request.
            if tokens(size) <= tokens(bytes + marker) {
                return;
            }
        }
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
        self.usage.metrics.calls += 1;
        self.usage
            .account(&format!("display {line}"), text.len(), self.plugin);
    }

    pub(crate) fn usage_command(&mut self, words: &[&str], persistent: bool) -> Result<Plan> {
        let info = match words {
            ["stats", "reset"] if persistent => {
                self.usage.metrics = Metrics::default();
                "counter reset".into()
            }
            ["stats"] if persistent => self.usage.metrics.summary(),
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
