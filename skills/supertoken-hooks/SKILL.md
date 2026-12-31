---
name: supertoken-hooks
description: Use SuperToken for repeated workspace reads, log ranges, Git queries and reusable code in Codex or Claude Code.
---

For repeated work, try `@st find WORD` or use a known shortcut. Keep short native commands. Batch independent reads with `@st batch` and one request per line.

- Read lines 39-67 with `@st read Met.txt 39 29`. Expect more ranges? Run `@st bind met read Met.txt -- 39 29` instead, then `@st met 68 20`. Only the prefix is saved in this session.
- A passive hint describes a command already attempted. Adapt the arguments on the next useful call. Check `@st suggest` for repeated SuperToken inputs.
- Reuse `@st capture NAME REQUEST` in edits with `@st fmt {NAME}`. Use `@st inter Hello word` for bare words. Put markers on whole added lines in Codex patches (+) or Claude Write/Edit. Escape `@@st` and verify the edit.
- Insert `@st{word}` inline in new code. For shell code only, `@st run {word} ...` inserts explicitly defined session text verbatim. Check quoting and trust the source. In Codex PowerShell `@st run {codexpy} file.py` uses the bundled Python.
- If hooks are inactive use native commands or the CLI. Keep private data out of dictionaries.
