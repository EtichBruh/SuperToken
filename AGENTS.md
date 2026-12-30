# Using SuperToken in this workspace

With trusted Codex or Claude Code hooks batch independent reads to share PowerShell startup, e.g. `@st batch srcdiff testdiff vocabdiff`. For arguments, put `@st batch` alone on the first line and one request per line below. Bare `st` is never intercepted. Use `@@st` to quote a literal patch marker.

Use SuperToken during development. Try `corefn resolve`, `serverfn st`, `cases`, `srcdiff`, `testdiff` and `vocabdiff`. Add reusable, project-specific shortcuts with `project` as patterns recur. Keep one-offs in `session` and private data out of Git.

When testing SuperToken, use the local Rust CLI from PowerShell. Start with `.\st list` or `.\st find WORD`. Use `.\st raw engine` for whole UTF-8 files, `.\st read engine 1 10` for ranges and `.\st batch srcdiff testdiff vocabdiff` for review. Use the usual shell tools for operations outside its vocabulary.

For the isolated Git demo run `.\st --root target/demo list aliases` then `.\st --root target/demo changed main player`. Use `.\demo.ps1` to create the demo if absent. Leave the demo unchanged unless a task requires edits.

If st.exe is missing or Rust sources changed, rebuild with `.\build.ps1 -Test`. See SHORTCUTS.md for usage, test logs and optional session commands. Do not silently change Codex or Claude Code settings or the user's PowerShell profile.
