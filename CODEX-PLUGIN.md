# SuperToken Hooks for Codex on Linux and Windows

Version 0.6 defaults to [guided mode](README.md#behavior-settings). Use [compact reads and log summaries](README.md#guided-reads-and-compact-output) for repeated checks.

Use `@st` at the start of a Codex shell request or a patch addition. The plugin bundles a Rust executable compiled with `--no-default-features`. It runs without a server, network connection or MCP client.

## Install or update on Linux

Use Bash, Git, a C compiler, Rust 1.91 or later, and the Codex CLI. From the repository root, build and test the plugin, then register the local marketplace and install the plugin.

```bash
./build-plugin.sh
codex plugin marketplace add "$PWD/codex"
codex plugin add supertoken-hooks@supertoken-local
```

Keep the checkout in place. To update, rerun the build and the last command. With cached dependencies, use `CARGO_NET_OFFLINE=true ./build-plugin.sh`.

Review the [handler](src/hook.rs) and the two `"$PLUGIN_ROOT/bin/st" hook` commands in **Settings → Hooks** or CLI `/hooks`. Trust the reviewed version if prompted. Start a new session and ask Codex to run `@st workspace`. In a regular terminal, use `./target/release/st preview raw engine` instead. To uninstall, run `codex plugin remove supertoken-hooks@supertoken-local`.

On Linux, Codex shell requests use Bash quoting. The `pwsh` vocabulary group keeps its name for compatibility. Linux uses Rust for directory listings (including dotfiles, sorted by filename) and UTF-8 reads, tails and literal searches. The built-in `{codexpy}` launcher is specific to PowerShell.

## Install or update on Windows

Download the ZIP and its matching checksum. In PowerShell, verify them before extraction.

```powershell
$zip = "SuperToken-hooks-windows-x64.zip"
if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne (Get-Content "$zip.sha256" -Raw).Split(' ')[0]) { throw 'Checksum mismatch' }
```

1. Extract the **hooks** release ZIP into a stable directory. Alternatively, with Rust and PowerShell 7 at the repository root, run `.\package-plugin.ps1`. The script tests the standard CLI and MCP-free plugin, checks the Windows launcher, and creates `target/SuperToken-hooks-windows-x64.zip`. Use `-Offline` with cached dependencies.
2. With the Codex CLI installed, register the folder containing `.agents` and `plugins`. Substitute the extracted directory for `$PWD/codex` if using the ZIP. On upgrade, refresh the files in the registered marketplace and rerun the second command.

   ```powershell
   codex plugin marketplace add "$PWD/codex"
   codex plugin add supertoken-hooks@supertoken-local
   ```

3. Review the [handler](src/hook.rs) and both commands in **Settings → Hooks** or CLI `/hooks`. The PowerShell command for **SessionStart** and **PreToolUse** is `& "$env:PLUGIN_ROOT\bin\st.exe" hook`. Trust the reviewed version. Restart if it hasn't appeared. With Node installed, `node experiments/hooks-list.mjs` checks discovery and trust from a fresh app server.
4. Ask Codex to run exactly `@st workspace` in its shell. In this repository `@st preview raw engine` should also return `raw "src/lib.rs"`. The marker only works inside a hooked tool call. Use `.\st preview raw engine` directly in a terminal.
5. If switching from MCP, disable the separate SuperToken server after testing the plugin. Existing MCP session words remain in the old process. Project and global dictionaries are shared. To uninstall the plugin use `codex plugin remove supertoken-hooks@supertoken-local`.

## Requests to try

Use `@st inter echo myString`, `@st fmt echo {myString}` or `@st $"echo {myString}"` to produce text. A patch addition such as `+@st fmt // Owner: {owner}` inserts the rendered line. Slots cannot run commands. See [interpolation](README.md#interpolate-words-into-text-and-edits).

| Codex shell input | Effect |
|---|---|
| `@st help` | List built-in controls |
| `@st batch srcdiff testdiff vocabdiff` | Review three changes in this repo |
| `@st bind rows read engine -- 1 4` | Run an operation and keep its prefix on success |
| `@st rows 20 3` | Reuse that alias with different arguments |
| `@st capture introtext rows 1 4` | Save a snapshot locally |
| `@st display introtext` | Return the saved text as shell output |
| `@st session text label checkout` | Define text for this chat and workspace |
| `@st expand Review @label` | Substitute a text word once |
| `@st project aliases lastfive log 5` | Write a reusable project alias, subject to normal file permissions |
| `@st suggest 3`, `@st suggest`, `@st accept 1 NAME` | Configure, list and accept suggestions by the ID shown |
| `@st stats`, `@st stats reset` | Estimate savings for recorded requests or reset the totals |
| `@st session clear` | Forget the plugin session in this workspace |

### Share one shell launch

Batch up to 16 independent reads in one shell call. The hook runs once and SuperToken executes the requests in order. Use this form when items take arguments.

```text
@st batch
read engine 1 4
log 3
preview raw engine
```

Keep writes, captures and dependent steps separate. Split batches that would exceed 64 KiB of output. Git and fallback cmdlets can still launch child processes.

### Literal commands and single-pass expansion

- Only a leading `@st ` after optional spaces or tabs activates shell rewriting. Bare `st`, `st.exe`, paths and embedded mentions pass through. `@@st status` prints the literal `@st status`. An inactive hook leaves PowerShell to reject the marker.
- For standard requests the hook quotes the entire request as data for a fixed executable. The sandboxed CLI performs all operations, including explicit dictionary edits. PowerShell smart apostrophes are rejected. The request is limited to 8 KiB. Inline shell operators cannot start another command.
- An alias must begin with a built-in verb. The resolver dispatches directly to that verb. It cannot call a second alias. Text substitution scans the original input once. Templates and captured text stay literal after insertion.
- Use `@st{word}` inside added lines or `@@st{word}` for a literal. For host-executed shell code only, `@st run {word} ...` inserts an explicit session text word verbatim. Use trusted code and check quoting. See [inline code and shell commands](README.md#inline-code-and-shell-commands).
- Whole-line markers in `apply_patch` expand only on added lines. Use `+@@st record Player` to add the literal marker. Expanded lines keep their indentation and addition prefix, even if a template contains patch directives. The limit is 1 MiB. Check the resulting file because an inactive hook can leave a literal marker behind.

Example input to the patch tool, including the addition prefix

```diff
*** Begin Patch
*** Add File: Inventory.rs
+@st struct Inventory
*** End Patch
```

Example expansion

```diff
*** Begin Patch
*** Add File: Inventory.rs
+#[derive(Debug, Clone, PartialEq, Eq)]
+pub struct Inventory {
+    pub id: u64,
+    pub name: String,
+}
*** End Patch
```

Try the [checkout exercise](examples/typed-ids/) for a complete example.

### State and privacy

Linux stores session data under `${TMPDIR:-/tmp}/supertoken-<uid>/` in a private directory accessible to the hook and sandboxed CLI. The OS may clear temporary files on restart. The hook and CLI must use the same temporary directory or the same explicit session directory.

The [SQLite store](src/storage.rs) lives at `%TEMP%\supertoken-sessions-v1.sqlite3` on Windows. Set `SUPERTOKEN_SESSION_DIR` to an existing absolute directory for isolation, consistently for the hook and tool. Each session is keyed by Codex session ID and canonical working directory. Work in the same directory for shell requests and patches that share captures. An OS lock protects each session and workspace. Independent sessions can execute Git and PowerShell concurrently. SQLite serializes only short saves. A separate lock protects each dictionary. When the store cannot be created, stateless reads remain available. Existing session restrictions must still be readable. The hook stores proposed edit byte counts separately, without the patch text.

Captures, session vocabulary, active groups, suggestion candidates and counters are stored **unencrypted**. Avoid secrets. State is limited to 2 MiB per session and expires after 24 hours without a successful shell request. Expired entries are removed on the next successful plugin shell transaction. Use `@st session clear` to remove the current entry immediately. The command doesn't change the global or project dictionary.

The [passive learner](README.md#passive-command-learning) recognizes native file reads, selected Git queries and the Codex Python launcher. It keeps bounded, hashed counters in the same SQLite database. `@st suggest off` disables observation and removes the counters for this session and workspace. Stats separate command input, returned bytes and proposed edit savings. See the [accounting guide](README.md#estimate-saved-tokens). `display` provides plain text. The optional MCP adapter provides an inline widget. Neither integration can rewrite final chat prose.

[Repeat the output benchmarks](examples/test-report/). Short native commands can cost less than the marker.

## Historical 0.2.1 comparison

After packaging, run `python -B experiments/plugin_bench.py codex/plugins/supertoken-hooks` with tiktoken, Git and PowerShell 7. The test replays hook events against a temporary project and compares the results with the standard CLI over MCP. It does not measure live model or desktop scheduling time.

| Windows median | 0.1.1 | 0.2.1 |
|---|---:|---:|
| Warm MCP read | 0.26 ms | 0.38 ms |
| Pre-hook through PowerShell | 172.31 ms | 175.64 ms |
| Post-hook | 173.03 ms | Removed |
| PowerShell read with hooks | 518.09 ms | 365.10 ms |

The 0.2.1 Rust hook took 5.04 ms when launched directly. A direct session-backed line read took 9.36 ms. Common UTF-8 ranges, tails and ASCII matches use Rust. Large files, directory listings and encoding or matching cases that need cmdlets retain a PowerShell fallback.

[Codex hook matchers](https://learn.chatgpt.com/docs/hooks) filter by tool name. The [command runner](https://github.com/openai/codex/blob/main/codex-rs/hooks/src/engine/command_runner.rs) launches the selected shell before the plugin sees any input. A native executable launch or a command-prefix filter in the host would help further. For now each matching shell or patch call pays for one pre-hook, even when no marker is present.

| Input tokens | Direct MCP | Direct shell | JS + MCP | JS + shell |
|---|---:|---:|---:|---:|
| `status` | 5 | 7 | 24 | 16 |
| `raw engine` | 6 | 8 | 25 | 17 |
| `read engine 1 4` | 10 | 12 | 29 | 21 |
| `batch srcdiff testdiff vocabdiff` | 11 | 13 | 30 | 22 |
| **Four calls** | **32** | **40** | **108** | **76** |

Both tested encodings give these counts. Direct columns measure compact argument JSON. JS columns include the standalone JavaScript wrappers used in the benchmark. The four JS calls save 32 input tokens before the startup hint (28 tokens in o200k_base, 27 in cl100k_base). Direct shell arguments cost eight extra tokens. These counts exclude skill metadata, tool descriptions and results. The larger savings come from reusable patch templates.
