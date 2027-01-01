# SuperToken Hooks for Claude Code on Windows

Version 0.6 defaults to [guided mode](README.md#behavior-settings). Use [compact reads and log summaries](README.md#guided-reads-and-compact-output) for repeated checks.

Require Claude Code 2.1.139 or later for [exec-form hook arguments](https://code.claude.com/docs/en/hooks#exec-form-and-shell-form). Use `@st` at the start of a Bash or PowerShell command, or on a line of its own in Write and Edit text. The plugin bundles the same Rust executable as the [Codex plugin](CODEX-PLUGIN.md). It runs without a server, network connection or MCP client. Both plugins can be installed on one machine.

## Install or update

Download the ZIP and its matching checksum. In PowerShell, verify them before extraction.

```powershell
$zip = "SuperToken-claude-hooks-windows-x64.zip"
if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne (Get-Content "$zip.sha256" -Raw).Split(' ')[0]) { throw 'Checksum mismatch' }
```

1. Extract the **claude-hooks** release ZIP into a stable directory. Alternatively, with Rust and PowerShell 7 at the repository root, run `.\package-plugin.ps1`. The executable isn't committed, so installing straight from the GitHub repository won't work.
2. Register the folder containing `.claude-plugin` and `plugins`. Substitute the extracted directory for `$PWD/claude` if using the ZIP.

   ```powershell
   claude plugin marketplace add "$PWD/claude"
   claude plugin install supertoken-hooks@supertoken-local
   ```

3. Review the [handler](src/hook.rs) and the [hook commands](claude/plugins/supertoken-hooks/hooks/hooks.json), then start a new session. To try it for one session without installing, run `claude --plugin-dir claude/plugins/supertoken-hooks`.
4. Ask Claude to run exactly `@st workspace` in its shell.
5. To uninstall use `claude plugin uninstall supertoken-hooks@supertoken-local`.

The requests, batches and session commands are the same as [in Codex](CODEX-PLUGIN.md#requests-to-try).

## Templates in edits

Use `@st inter Hello name`, `@st fmt Hello {name}` or `@st $"Hello {name}"` on its own line. Values render once. Use `{{` or `}}` for literal braces. See the [request guide](README.md#interpolate-words-into-text-and-edits).

A whole line `@st TEMPLATE NAME` in Write `content` or Edit `new_string` expands before the file changes. Indentation and line endings are kept.

```text
@st struct Inventory
```

- Use `@@st` for a literal line, for example when documenting SuperToken. An unknown template denies the edit.
- Each occurrence of a marker in Edit `old_string` preserves one matching line in `new_string`. Extra occurrences expand.
- NotebookEdit isn't covered. The limit is 1 MiB.

Use `@st{word}` inside a new line or `@@st{word}` to keep a literal marker. The [passive learner](README.md#passive-command-learning) suggests `bind` for repeated native reads. For an explicitly requested shell rewrite use [`@st run`](README.md#inline-code-and-shell-commands). Only trusted session text should be used as shell code.

## Permissions

| Call | Decision |
|---|---|
| `@st` reads, session words and `@@st` | Allowed without a prompt |
| `@st project`, `@st global`, `@st bind project` and `@st bind global` | Asks, because they save a dictionary file |
| `@st run {word} ...` | Asks with the expanded shell command, preserving the other input fields |
| Expanded Write or Edit | Asks and shows the expanded text, even if edits are normally accepted automatically |
| Malformed requests | Denied with the reason |
| Everything else | Unchanged |

**Read deny rules don't cover `@st`.** Claude Code still applies deny and ask rules to the rewritten command, but it sees `st.exe`, not the file being read. A rule such as `Read(.env)` won't stop `@st raw .env`. To turn off shell requests add the deny rules `Bash(*st.exe*)` and `PowerShell(*st.exe*)`. Reads are limited to the workspace.

Unattended `claude -p` runs can't answer a prompt, so requests that ask are denied there.

**In auto mode, send `@st` calls on their own.** The hook changes the command after auto mode has reviewed it, so another call in the same response that needs review can be refused with "another call in this response was changed". Repeat the refused call by itself. Use `@st batch` to combine reads.

## What it saves

Templates save the most. In the [typed ID example](examples/typed-ids/), four marker lines (91 characters) become a 2,511-character Rust file. Short commands save little: `@st changed main` is 16 characters against 32 for `git diff --name-only main...HEAD`, and `@st raw FILE` is longer than `cat FILE`. Command output costs the same either way, and the plugin adds a short intro and skill listing to each session.

## Differences from the Codex plugin

| | Codex | Claude Code |
|---|---|---|
| Hook command | `st.exe hook` | `st.exe hook claude`, started without a shell |
| `Bash` tool syntax | PowerShell | Bash |
| Template edits | Added lines in `apply_patch` | Whole lines in Write and Edit |
| Passive counters | SQLite, Codex session and workspace | SQLite, separate Claude session and workspace |

Session state uses the same [SQLite store and limits](CODEX-PLUGIN.md#state-and-privacy), keyed by a Claude-prefixed session ID and working directory. Recreate any pre-0.3 Claude session words. Shared dictionary files are unchanged. It is **unencrypted**, so avoid secrets. The hook runs once for each Bash, PowerShell, Write and Edit call, even when no marker is present.
