---
name: supertoken-hooks
description: Use @st in Codex PowerShell and patches for SuperToken reads, snippets and clipboard.
---

Prefer `@st batch WORD WORD` for up to 16 independent reads per PowerShell launch. For arguments use `@st batch` then one request per line. Keep writes and dependent steps separate. Use `@st help` or `@st capture NAME REQUEST`. In apply_patch add a whole line `+@st record Player`. Escape with `@@st`. Keep short commands like `git status` native. Render text once with `@st inter Hello word` or explicit `@st fmt Hello {word}`. Escape a known word with `@word` in inter. Verify expansion. If inactive use the CLI and literal patches.
