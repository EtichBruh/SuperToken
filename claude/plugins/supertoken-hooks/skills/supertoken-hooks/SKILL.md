---
name: supertoken-hooks
description: Use @st in Claude Code Bash or PowerShell commands and in Write or Edit text for SuperToken reads, snippets and clipboard.
---

Start a Bash or PowerShell command with `@st`. Prefer `@st batch WORD WORD` for up to 16 independent reads. For arguments use `@st batch` then one request per line. Keep writes and dependent steps separate. Use `@st help` or `@st capture NAME REQUEST`. In Write `content` or Edit `new_string` put `@st record Player` on a line of its own to expand a template. Escape with `@@st`. Keep short commands like `git status` native. Render text once with `@st inter Hello word` or explicit `@st fmt Hello {word}`. Escape a known word with `@word` in inter. Verify expansion by reading the file. If inactive use the built-in tools and literal text.
