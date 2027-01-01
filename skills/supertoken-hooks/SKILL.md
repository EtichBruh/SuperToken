---
name: supertoken-hooks
description: Use SuperToken for workspace reads, repeated log ranges, Git queries and reusable code in Codex or Claude Code.
---

Prefer SuperToken for supported reads when the hooks are active. Look for an existing alias or path word in the startup guidance. Use `@st find WORD` to check a candidate. For substantial unfamiliar projects, discover both groups in a single shell request.

```text
@st batch
list aliases
list paths
```

- Batch up to 16 independent requests. Put `@st batch` alone on line one, followed by one request per line. Never add a heredoc or native shell code to the batch. Keep dependent steps separate.
- Prefer narrow ranges and literal searches. For lines 39–67 use `@st read Met.txt 39 29`. For repeated reads first use `@st bind met read Met.txt -- 39 29`, then `@st met 68 20`. Keep one-offs in session scope.
- For a single-file regex query use `@st rx PATH PATTERN` before writing Python. Use `-C2` for context, `-o` for matches or `-g1` for the first capture before PATH. Example: `@st rx -g1 engine fn\s+(\w+)`. Reuse a pattern with `@st session text names fn\s+(\w+)`, then `@st rx -g1 PATH @names`. Use global text only for requested personal defaults.
- For changes only use `@st fresh met 68 20`. For an existing build/test log use `@st summary LOG`. Verify the original exit status and read full diagnostics when needed.
- A guided hint applies to future calls. Never repeat a completed operation just to use a hint. In strict mode use the suggested replacement for a denied read. Check `@st suggest` during long tasks and `@st stats` at completion.
- Save a trusted result with `@st capture NAME REQUEST`. Reference it with `@st fmt {NAME}` or `@st display NAME`. Use `@st inter Hello word` for bare words. Put markers on whole added lines in Codex patches (+) or Claude Write/Edit. Insert `@st{word}` inline. Escape `@@st` and verify the edit.
- Only `@st run {word} ...` inserts explicit session text as shell code. Check quoting and trust the source. Keep private data out of dictionaries.
- Use native commands for short operations, multi-file searches, builds, tests and unsupported cases. When hooks are inactive use the CLI or native tools.
