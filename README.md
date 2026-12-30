# SuperToken

**[Install SuperToken Hooks for Codex on Windows](CODEX-PLUGIN.md)** to use `@st` in shell calls and patches, or **[install it for Claude Code](CLAUDE-PLUGIN.md)** to use `@st` in Bash, PowerShell, Write and Edit. The plugin includes a session clipboard, suggestions and batches. It runs locally without an MCP server. The standard CLI and optional MCP setup below remain available separately.

**[Try the checkout example](examples/typed-ids/)**. Four markers expand into 107 lines of Rust. Run `.\examples\typed-ids\run.ps1` to see the patch and verify that the compiler catches a swapped customer and order. The replay works without a Codex account.

SuperToken is a local Rust tool that gives coding agents reusable words for Git queries, PowerShell reads and code snippets. Its goal is to spend fewer tokens repeating commands and fewer tool calls waiting for results.

Suppose an agent keeps checking which player files changed since `main`. Give the path a name and bind the part of the command that stays the same.

| What the agent sends | What SuperToken does |
|---|---|
| `project paths player Game/Entities/Player/Player.cs` | Adds a path to the project's dictionary. |
| `bind project changes changed main -- player` | Runs the equivalent of `git diff --name-only main...HEAD -- Game/Entities/Player/Player.cs` and saves `changes = "changed main"` on success. |
| `changes player` | Runs the same query against the current checkout. |
| `changes` | Runs it across the whole checkout. |

The dictionary lives in the repository so a teammate can use the same words after pulling it. Short names are ordinary text. They don't change the model's tokenizer. The model still pays for the output it reads, and full patches can cost more than the commands that requested them.

## Quick start on Windows

### 1. Get the executable

Open PowerShell 7. Choose **one** option.

**Download** the Windows x64 ZIP and matching checksum from [Releases](https://github.com/EtichBruh/SuperToken/releases/latest). Open the folder containing both downloads and run these commands.

```powershell
$zip = 'SuperToken-windows-x64.zip'
$expected = (Get-Content "$zip.sha256" -Raw).Split(' ')[0]
if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $expected) { throw 'Checksum mismatch' }
Expand-Archive $zip -DestinationPath SuperToken
Set-Location SuperToken
```

**Or build from source** with Git and [stable Rust](https://rustup.rs/). Use this route for unreleased changes.

```powershell
git clone https://github.com/EtichBruh/SuperToken.git
Set-Location SuperToken
.\build.ps1 -Test
```

### 2. Try a command

Stay in the extracted folder or source checkout. These examples need no Codex account or dictionary.

```powershell
.\st struct Player
.\st read README.md 1 4
.\st batch 'find changed' 'list boilerplate'
```

You should see a Rust struct, four lines from this README and two labeled results. Directory listings and unusual encodings use `pwsh`, or Windows PowerShell if it is absent. Git requests require Git and a repository at the workspace root.

### 3. Use your own project

The current directory is the default workspace. Point `--root` at a trusted checkout to use a different one. Replace the example path.

```powershell
$repo = 'C:\path\to\your\project'
.\st --root $repo status
.\st --root $repo bind project history5 log 5
.\st --root $repo history5
```

The second command prints up to five commits and adds `history5` to `.supertoken.toml` in that checkout. Inspect the change and commit the file to share it. Skip the last two commands if you only want to check status.

**You can stop here for CLI use.** A coding agent with shell access can invoke the same executable directly.

### 4. Optional MCP server for other clients or inline display

For [Codex](CODEX-PLUGIN.md) or [Claude Code](CLAUDE-PLUGIN.md) on Windows, use the plugin and skip this section unless you need the MCP display widget.

With the Codex CLI installed, run these commands from the same folder as `st.exe`. This first-time setup copies the executable to a stable location and [registers a local MCP server](https://developers.openai.com/codex/mcp/).

```powershell
$bin = Join-Path $env:LOCALAPPDATA 'SuperToken/bin'
New-Item -ItemType Directory -Force -Path $bin | Out-Null
Copy-Item .\st.exe -Destination $bin
codex mcp add supertoken -- (Join-Path $bin 'st.exe') mcp
codex mcp get supertoken
```

Open a fresh local chat in a project and try this prompt.

> Use SuperToken's st tool to run `workspace`. If the root is correct, send `batch status log` in one call.

If the tools are missing, reopen the desktop app. The client starts the server. Starting `.\st mcp` by hand waits for protocol messages. For automatic usage guidance, copy the [supertoken skill](skills/supertoken/SKILL.md) to `~/.codex/skills/supertoken/SKILL.md`.

**Updates** require stopping the old server, replacing the installed executable and reopening the client. Dictionary edits load on the next request. To unregister the server run `codex mcp remove supertoken`.

## How requests work

1. **Look up the word.** Use `find change`, `list aliases` or `list paths` to discover what's available. Use `preview changes player` to see the resolved operation without running Git.
2. **Resolve arguments.** An alias supplies a built-in verb and optional initial arguments. Remaining words supply paths, counts or search text. The resolver validates these values and checks enabled groups.
3. **Run locally.** Git receives arguments directly. Rust handles common UTF-8 reads and ASCII searches. PowerShell receives values separately from fixed fallback scripts. Snippets render as text. Arbitrary shell commands stored in the dictionary remain literal text.
4. **Return the result.** A query reads current data each time. Use `capture` to save a snapshot in a plugin or MCP session.

SuperToken expands explicit requests once. In a Codex or Claude Code shell call, prefix the examples below with `@st `. In MCP, send the same request as the `line` field. Neither adapter rewrites the assistant's final message.

### Read a file for editing

Use `raw engine` in this checkout or `raw src/lib.rs` to read the entire UTF-8 file in Rust. It skips an initial UTF-8 BOM and preserves spaces, line endings and the presence or absence of a final newline. The CLI writes the text directly. MCP rejects raw reads larger than 64 KiB so a partial file cannot be mistaken for the original. Use `read engine 1 40` for line ranges. Use a single raw call when exact whitespace matters because batches add labels and separators.

### Define and run in one call

```text
bind delta changed main -- player
```

This runs `changed main player`. Only `changed main` is saved, so `delta world` works with a different path. Without `--` the entire request is saved. The default scope is the current MCP session. To persist, use `bind project delta changed main -- player` or `bind global lastfive log 5`. The CLI requires an explicit persistent scope. Choose a new name. Failed operations don't add an alias.

### Batch independent reads

In Codex, prefer `@st batch srcdiff testdiff vocabdiff` over three separate shell calls. One batch pays the PowerShell and hook startup cost once. Keep requests separate when the next step depends on the previous result.

In this source checkout, ask for all three unstaged diffs with one tool call.

```text
batch srcdiff testdiff vocabdiff
```

For requests with arguments, send a single multiline value to `st`.

```text
batch
status
log 3
read README.md 1 5
```

The CLI equivalent is `.\st batch status 'log 3' 'read README.md 1 5'`. Each quoted item is split into words, so use a path binding for filenames with spaces.

A batch validates up to 16 read-only requests, then runs them in order. A malformed item rejects the batch before execution. Runtime failures include an exit code and the other items still run. Empty results are labeled. Identical bodies appear once, so `[2 work] = [1]` refers to item 1. Split a batch if its combined output exceeds 64 KiB. Definitions, captures, nested batches and file writes must be separate calls.

### Reuse output without sending it twice

Send `capture header read README.md 1 4` to `st`. It returns a short confirmation. Then send `expand Notes — @header` to `display`. The client gets the saved text once and may render an inline view with a copy button. Use `display` only when the user needs the result. If it's already visible, there's no need to echo it again.

Use `@@` for a literal at sign. Expansion runs once. For typed arguments try `session text term Player` followed by `fill match README.md @term`. Snippet templates such as `record Player` work without a project file. The CLI can also create a new file with `.\st write Player.cs record Player` and refuses to overwrite an existing one.

### Estimate saved tokens

Use `stats` in a running session for totals or `stats reset` to start counting again. Use `.\st stats read engine 1 4` in this checkout to estimate a single request without executing it.

The estimate compares the short request with a representative Git command, PowerShell command or expanded snippet. It rounds each side up at four UTF-8 bytes per token. This is a rough input estimate, especially for code and non-English text. Negative savings mean the shortcut was longer. Counts include successful operations, display results and individual batch items. Setup, binding, capture, tool descriptions, wrappers, hints and returned command output are excluded. A new process starts at zero. Use actual provider usage for cost accounting.

### Learn from repetition

SuperToken suggests an alias after three uses of a command prefix, even if the arguments vary. To try it faster, send these requests separately to `st` in this checkout.

```text
suggest 2
read engine 1 5
read engine 20 5
suggest
```

Look for a hint like `2x aliases "read engine" → accept 1 NAME`. Use the number shown in your session, for example `accept 1 corelines`, then try `corelines 40 5`. Acceptance creates a session word only.

- `suggest N` sets the threshold to an integer of at least two. `suggest` lists candidates. `suggest off` clears the history and stops tracking.
- Prefixes include a verb and path or Git ref for reads, searches and comparisons. Other multiword built-ins are matched in full. Existing equivalent words are skipped.
- Repeating the same literal `expand` body of at least 16 bytes without `@` can suggest a text word. Exact snippets stay unchanged. Hints appear on a subsequent Git or PowerShell result, a batch or explicit `suggest`.
- Tracking holds up to 64 recent candidates of at most 1 KiB each in this process. It cannot observe ordinary chat messages, other tools or shell history. It never writes suggestions to a dictionary on disk.

## Global and project dictionaries

| Scope | Storage | Example |
|---|---|---|
| `project` | `.supertoken.toml` in the workspace root | `project paths player Game/Player.cs` |
| `global` | `~/.supertoken/dictionary.toml` | `global aliases shortlog log 3` |
| `session` | Plugin SQLite state by chat and workspace, or the running MCP server's memory | `session text term Player` |

The four editable groups are `paths`, `aliases`, `text` and `boilerplate`. See the [project dictionary](.supertoken.toml) and [starter pack](packs/global.toml). To install the optional starter pack once, run this from the extracted ZIP or checkout. It refuses to overwrite your existing file.

```powershell
New-Item -ItemType Directory -Force "$HOME/.supertoken" | Out-Null
[IO.File]::Copy((Resolve-Path .\packs\global.toml).Path, "$HOME/.supertoken/dictionary.toml", $false)
```

Edit a dictionary directly to rename, update or remove an entry. Each file must be a regular file up to 1 MiB. MCP checks both files on each request. Fix invalid TOML and retry. Existing captures and session words survive reloads. Project entries override global entries of the same kind, and existing session entries take precedence. Built-in words are reserved. Cross-group name collisions are errors. Set `SUPERTOKEN_DICTIONARY` to select another user file or to an empty string to disable it.

Words are case-sensitive ASCII identifiers. Paths resolve from the workspace root. Use `./src` for a literal directory named `src`. Keep private information out of shared dictionaries. Use trusted workspaces only. The tool uses the host's permissions and buffers command output. MCP accepts up to 8 KiB per request and returns up to 64 KiB of text. Captures reject warnings and oversized output. Results may reach the model via the client.

## Development

- [Command reference](SHORTCUTS.md) · [Design goals](PLAN.md) · [Architecture](ARCHITECTURE.md) · [Native tool experiments](CODEX-NATIVE.md)
- After the first build, run `.\build.ps1 -Test -Offline` with cached dependencies. Logs are in `target/logs`. Cargo users can run `cargo test --locked` and `cargo build --release --locked`.
- Run `.\demo.ps1` once to create an isolated Git checkout. Try `.\st --root target/demo changes player` and `.\st --root target/demo showplayer`. Use `.\demo.ps1 -Name desktop-demo` as the installing Windows user before running `node experiments/desktop-smoke.mjs`. Add `--global` to check the starter pack.
- The [release workflow](.github/workflows/release.yml) packages successful pushes to branches and tags. The default branch produces regular Windows x64 releases. Other refs produce prereleases. Publishing requires repository contents write permission.
