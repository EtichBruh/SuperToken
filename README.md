# SuperToken

SuperToken gives coding agents reusable words for commands, paths and code. Define a path once in the repository, then use `@st totals` to read the latest test result or `@st inter See [suite](report) on runner.` to write a Markdown link. The Rust plugin expands the request locally.

**[Codex on Linux](CODEX-PLUGIN.md#install-or-update-on-linux)** | **[Codex on Windows](CODEX-PLUGIN.md#install-or-update-on-windows)** | **[Install for Claude Code](CLAUDE-PLUGIN.md)** | **[Windows CLI](#quick-start-on-windows)**

**New in 0.6** [Guided reads](#guided-reads-and-compact-output) surface project shortcuts, recognize compound commands and track missed savings. Use [`rx`](#parameterized-regex-reads) for parameterized searches, `fresh` for changes and `summary` for build logs.

[Passive learning](#passive-command-learning) recognizes repeated native commands and suggests a shortcut for the next call. [Inline markers](#inline-code-and-shell-commands) work inside edits and explicitly marked shell scripts.

## Estimated output tokens saved

| Example | Literal tokens | With SuperToken | Saved |
|---|---:|---:|---:|
| Read the last line of a test report | 19 | 3 | 84% |
| Read the first two lines | 20 | 4 | 80% |
| Read the whole report | 17 | 4 | 76% |
| Write a Markdown link with `inter` | 29 | 12 | 59% |
| Generate a Rust patch for four typed IDs | 890 | 50 | 94% |

[Reproduce the counts](examples/test-report/bench.py) with `python -B examples/test-report/bench.py` after building. These are `o200k_base` counts of the text the model generates, including each `@st` marker and the full patch framing. They assume an existing dictionary and exclude setup, tool wrappers, returned data and retries. The live `stats` counter uses a cheaper four-byte estimate.

**Keep short commands native.** Plain `git status` takes two tokens. `@st status` takes three and requests the different `git status -sb` format. The plugin skips status suggestions. For several independent reads, `@st batch` can save tool calls even when the words themselves save little.

### PowerShell examples

Open [the test-report example](examples/test-report/) as the workspace. Its [shared dictionary](examples/test-report/.supertoken.toml) defines `report`, `firsttwo` and `totals`. The right column shows equivalent commands for this UTF-8 file. SuperToken can read it directly in Rust.

| Agent sends in a hooked PowerShell call | Equivalent PowerShell |
|---|---|
| `@st totals` | `gc 'artifacts/windows-x64/integration/checkout/summary.txt' -Tail 1` |
| `@st firsttwo` | `gc 'artifacts/windows-x64/integration/checkout/summary.txt' -TotalCount 2` |
| `@st raw report` | `gc -Raw 'artifacts/windows-x64/integration/checkout/summary.txt'` |

`gc` is PowerShell's alias for `Get-Content`. In a regular terminal, run `.\st --root examples/test-report totals` from the repository root.

[Try the Rust checkout example](examples/typed-ids/) with `.\examples\typed-ids\run.ps1`. Four markers produce 107 lines of Rust. The replay verifies that the compiler catches a swapped customer and order without requiring a Codex account.

## How it works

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

Source builds require Rust 1.91 or later and PowerShell 7. Check a binary with `.\st --version`.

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

If the tools are missing, reopen the desktop app. The client starts the server. Starting `.\st mcp` by hand waits for protocol messages. The plugins bundle a [shared skill](skills/supertoken-hooks/SKILL.md). If you installed an earlier standalone `supertoken` skill, move its folder outside your skills directory to avoid duplicate guidance.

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

This runs `changed main player`. Only `changed main` is saved, so `delta world` works with a different path. Without `--` the entire request is saved. The default scope is the current plugin or MCP session. To persist, use `bind project delta changed main -- player` or `bind global lastfive log 5`. The CLI requires an explicit persistent scope. Choose a new name. Failed operations don't add an alias.

### Batch independent reads

In Codex, prefer `@st batch srcdiff testdiff vocabdiff` over three separate shell calls. One batch pays the shell and hook startup cost once. Keep requests separate when the next step depends on the previous result.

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

### Interpolate words into text and edits

Send these two requests separately in a hooked Codex or Claude shell.

```text
@st session text myString the checkout
@st inter echo myString
```

The second request returns `echo the checkout` as literal text. It never runs the generated command. Use the same marker on a line in a Claude Write or Edit, or prefix it with `+` in a Codex patch addition.

| Request | Rendered text |
|---|---|
| `@st inter echo myString` | `echo the checkout` |
| `@st inter myString, @myString, myString2` | `the checkout, myString, myString2` |
| `@st fmt myString = {myString}` | `myString = the checkout` |
| `@st $"echo {myString}"` | `echo the checkout` |

- **Implicit** `inter` substitutes case-sensitive whole words from active text, captures, paths and argument-free boilerplate. Letters, digits and underscores form words. Punctuation, spacing, unknown names, command aliases and built-in operations stay literal. A slash separates words, so `folder/file` can expand two paths. Escape a known word with `@word` or use `@@` for a literal at sign.
- **Explicit** `fmt` expands only braced slots and reports unknown names. Use `{{` and `}}` for literal braces. Use `{struct Player}` for a template that needs an argument. Prefer `fmt` when normal prose or code contains dictionary words you want to keep.
- Both forms expand once. In ordinary PowerShell quote the body, for example `.\st --root examples/test-report inter 'See [suite](report) on runner.'`. In a plugin the initial `@st` is required.
- Use `@st fill match engine {term}` to insert a value into one argument of a typed operation. The value cannot create another command. The existing `@term` syntax still works.
- In an added patch line use `+@st fmt // Generated for {myString}`. In Claude Write or Edit omit the patch plus sign. A captured value can go directly into an edit without returning its entire contents to the model.
- For literal searches `@st match engine "fn resolve"` removes one pair of surrounding quotes. Inner spaces are preserved, including in multiline batches. A single terminal line break on a captured search term is ignored.

### Inline code and shell commands

During an edit, `print("@st{label}")` inserts the current value of `label` directly into the source. Use `@@st{label}` to keep the literal marker. Only new lines in Codex patch additions and Claude Write/Edit are eligible. Use a whole-line marker for multiline snippets. Values are inserted verbatim, so match the quoting rules of your language.

For a trusted shell fragment, send these requests separately to the plugin.

```text
@st session text label checkout
@st run python -c "print('{label}')"
```

The hook returns `python -c "print('checkout')"` as the shell command. Use `@st run {codexpy} report.py` in PowerShell for the Codex desktop runtime with UTF-8 enabled. For repeated .NET tests, define `@st session text tests dotnet test src/Checkout.Tests/Checkout.Tests.csproj`, then use `@st run {tests} --filter Refund`.

**Only `run` requests shell execution.** `fmt` and `inter` still produce text. A `run` slot accepts an explicit `session text` definition from this workspace and chat or the fixed PowerShell `codexpy` prefix. Captures, accepted suggestions and project/global dictionaries cannot provide commands. Only insert trusted code. Substitution does no quoting. Double literal braces, including braces in Python dictionaries and PowerShell blocks. Unmarked commands follow the configured learning mode. Claude asks to review the expanded command. Codex receives the full replacement for normal tool processing. The hook never launches the script itself.

### Reuse output without sending it twice

Send `capture header read README.md 1 4` to `st`. It returns a short confirmation. Then send `expand Notes — @header` to `display`. The client gets the saved text once and may render an inline view with a copy button. Use `display` only when the user needs the result. If it's already visible, there's no need to echo it again.

Use `@@` for a literal at sign. Expansion runs once. For typed arguments try `session text term Player` followed by `fill match README.md @term`. Snippet templates such as `record Player` work without a project file. The CLI can also create a new file with `.\st write Player.cs record Player` and refuses to overwrite an existing one.

### Guided reads and compact output

SuperToken 0.6 defaults to guided mode. The startup hook lists a bounded selection of project alias and path names, with read aliases first. Inspect the definitions with `@st find WORD`. For a larger project, discover both groups in one shell request.

```text
@st batch
list aliases
list paths
```

Keep the batch header on its own line. Send at most 16 independent requests. Use separate calls for shell code, writes, captures and dependent steps. Repeated identical file reads within a batch can refer to an earlier result.

| Request | Result |
|---|---|
| `@st read engine 1 40` | Read a range normally, including previously seen lines. |
| `@st fresh read engine 21 40` | Recheck the file and omit unchanged overlap when that makes the result smaller. Changed and new lines have one-based numbers in compact responses. |
| `@st fresh raw engine` | Return the current text or an unchanged marker for a repeated result. Also works with `tail`, `match` and read aliases. |
| `@st capture intro read engine 1 10` | Keep a snapshot. A matching fresh read can point back to `@st display intro`. |
| `@st summary build.log 12` | Show a numbered excerpt from a workspace log, prioritizing diagnostics, test results and trailing lines. Defaults to 12 lines, accepts 1–100, and clips each to 480 bytes. |

`fresh` requires a plugin or MCP session. It compares recent output fingerprints, keeping up to 32 entries and 4096 line fingerprints. It always rereads the source. This is a convenience for review, not a complete diff. Use ordinary reads to check exact output or deletions. The log summary never runs a build or infers its exit status. Check the original process result and full diagnostics before reporting success.

### Parameterized regex reads

Use `@st rx` in any workspace without installing Python or defining a project alias. It reads a single workspace file. Use the existing path words, full relative paths or `./name` for a bare filename. Use `match` for literal text.

| Hook request | Output |
|---|---|
| `@st rx engine ^pub (struct\|enum)` | Numbered lines matching the expression |
| `@st rx -C2 engine fn resolve\b` | Matching lines with two adjacent lines on each side, merging overlap |
| `@st rx -o engine \b[A-Z]\w+\b` | Each matching substring |
| `@st rx -g1 engine fn\s+(\w+)` | The first capture from each match |
| `@st rx -g1 engine (?s)pub struct Session \{(.*?)\n\}` | A multiline capture between two markers |

To share a parameterized regex across projects, send each request separately. The global definition writes a text word to your user dictionary. Pass a different path at each call.

```text
@st global text rustnames fn\s+(\w+)
@st rx -g1 engine @rustnames
@st rx -g1 src/dispatch.rs @rustnames
```

Use `session text` for a temporary pattern or `project text` for a shared project pattern. A whole pattern of the form `@word` resolves a text word once. Regexes use Rust regex syntax. The default scans lines. Extraction scans the full file and supports `(?s)` for newlines and `(?m)` for line anchors. Backreferences and lookaround are unsupported. Limit inputs to 8 MiB of UTF-8, patterns to 4096 bytes and context to 20 lines per side. Results stop at 100 matches or matching lines and must fit 64 KiB. No regex request runs code or edits files.


### Behavior settings

The optional `[behavior]` table belongs in the project `.supertoken.toml` or the global dictionary. Project settings override individual global settings. These are the defaults.

```toml
[behavior]
mode = "guided"
suggest_after = 3
discover_project_aliases = true
detect_compound_commands = true
prefer_batch = true
```

- `guided` recommends a shorter known shortcut on first use and suggests batches for independent reads. Native commands continue unchanged.
- `passive` keeps delayed suggestions for standalone commands and the short startup message.
- `strict` adds a denial with a concrete shorter replacement for eligible single file reads. Mixed shell commands, pipelines, searches, Git commands and unsupported operations remain advisory or pass through. Use strict mode only for workspaces where you want this extra enforcement.
- `suggest_after` takes an integer of at least two. Session overrides from `@st suggest N` take priority. `@st suggest off` disables suggestions, strict denials, native tracking and automatic read history in that session. `@st session clear` restores the configured defaults.


### Estimate saved tokens

Use `stats` in a running session for totals or `stats reset` to start counting again. Use `.\st stats read engine 1 4` in this checkout to estimate a single request without executing it.

The CLI estimates a single operation. Plugin totals follow the chat and workspace in SQLite. MCP totals last until the server exits or the session is cleared. Version 0.3 starts a new accounting series and preserves prior Codex session vocabulary.

| Field | What it measures |
|---|---|
| Commands | Approximate typed input against a short equivalent command. Includes the plugin marker and one batch header. Longer requests show extra tokens spent. |
| Input and setup | Request input, with definitions, bindings, captures and acceptance also shown as a subset. Excludes stats, help and suggestion controls. |
| Returned | Successful result bytes, including displayed snippets. Returning an expansion earns no automatic savings credit. |
| Calls combined | Extra shell round trips avoided by batching. |
| Proposed edits | Plugin marker bytes versus expanded bytes, including indentation and patch prefixes. Excludes escaped markers and unchanged context. A proposal may still be declined. |

Estimates use four UTF-8 bytes per token with rounding. The fields measure different costs and should not be added together. They exclude transport, startup, model reasoning and retries. They do not measure a provider bill. Use `stats reset` for fresh counters or `session clear` to remove session words and statistics. Linux compares reads with Bash equivalents such as `head`, `sed`, `tail`, `cat` and `rg`. Windows uses PowerShell baselines. Shell expansions via `run` are excluded.

Plugin stats count supported reads as successful SuperToken file requests plus recognized native read attempts. Adoption is the fraction handled by SuperToken. Missed opportunities estimate the input difference for shorter direct replacements, separately from actual use and strict denials. Native calls are observed before execution, so they can include failed commands or skipped branches. Fresh output savings are measured in bytes. Use these counters for comparisons within a session.

### Passive command learning

The Codex and Claude `PreToolUse` hooks recognize supported native command shapes, even before an agent uses `@st`. They count attempts, including failed commands. Only opt-in strict mode can deny a supported native read. No second PowerShell launch or `PostToolUse` hook is needed.

For example, after three range reads of `Met.txt` with different offsets, the latest command might be

```powershell
Get-Content Met.txt | Select-Object -Skip 38 -First 29
```

The agent receives `Next use: @st bind met read Met.txt -- 39 29`. On the next useful range it can send `@st bind met read Met.txt -- 68 20`. This reads lines 68-87 and saves `met = "read Met.txt"` on success. A later `@st met 88 10` reuses it. The hook prefers a suitable existing alias and avoids occupied names. No alias is created by observation alone.

| Native input | What the hook recognizes |
|---|---|
| PowerShell | `Get-Content` ranges, raw reads, tails, simple literal searches and the fixed Codex Python prefix |
| Bash | `cat`, `head -40`, `tail -20`, their `-n` forms, `sed -n 'A,Bp'`, `tail -n +A FILE | head -N`, `head -N FILE | tail -n +A` and selected literal searches |
| Git in either shell | Repository root, staged checks and statistics, one-line log counts, and comparisons to common base branches |

The observer recognizes simple workspace-relative paths. In guided and strict modes it can inspect up to 16 supported parts of an 8 KiB command separated by semicolons, newlines or `&&`. It skips ambiguous syntax such as heredocs and command substitution and stops at directory changes. No command is replayed. Search hints use `TERM` in place of the search text. Replace it with the intended literal. SuperToken match results use line numbers and a 100-hit limit. Shell pipelines outside the supported forms, arbitrary programs and unknown launchers are ignored. A brief command or an expensive hint may never qualify.

`@st suggest N` changes the minimum number of sightings in this session (default 3). `@st suggest off` disables and clears both learning systems. `@st session clear` also removes session words and restores the default. Passive counters store up to 64 hashed patterns per host session and workspace in the session database. They expire after a day and do not store raw commands, search terms, paths or script arguments. A tip can show the current file path. Counters are best effort under database contention.

### Learning from SuperToken requests

By default `suggest` lists a prefix after three uses, even if the arguments vary. Automatic hints wait until another equally long run with a four-byte name would recover the estimated cost of the hint and acceptance. Shorter native commands can suppress a candidate entirely. To try the list sooner, send these requests separately in a plugin or MCP session in this checkout.

```text
suggest 2
read engine 1 5
read engine 20 5
suggest
```

Look for a list entry like `2x aliases "read engine" → accept 1 NAME`. Use the number shown in your session, for example `accept 1 corelines`, then try `corelines 40 5`. Acceptance creates a session word only.

- `suggest N` sets the threshold to an integer of at least two. `suggest` lists candidates. `suggest off` clears the history and stops tracking.
- Prefixes include a verb and path or Git ref for reads, searches and comparisons. Other multiword built-ins are matched in full. Existing equivalent words are skipped.
- Repeating the same literal `expand` body of at least 16 bytes without `@` can suggest a text word. Exact snippets stay unchanged. Hints appear on a subsequent Git or PowerShell result, a batch or explicit `suggest`.
- The explicit suggestion list holds up to 64 recent SuperToken candidates of at most 1 KiB each, separate from the passive counters. Neither system reads chat prose or shell history. Only explicit requests can write definitions.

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

Edit a dictionary directly to rename, update or remove an entry. Each file must be a regular file up to 1 MiB. MCP checks both files on each request. Fix invalid TOML and retry. Existing captures and session words survive reloads. Project entries override global entries of the same kind, and existing session entries take precedence. Built-in words are reserved. Cross-group collisions between project and global files disable the ambiguous word. Use `list` or `find` to see both locations. Duplicate values added in the same scope and group are rejected with the existing name. Different scopes can intentionally share a definition. Concurrent writes to a dictionary are serialized. Set `SUPERTOKEN_DICTIONARY` to select another user file or to an empty string to disable it.

Words are case-sensitive ASCII identifiers. Paths resolve from the workspace root. Use `./src` for a literal directory named `src`. Keep private information out of shared dictionaries. Use trusted workspaces only. The tool uses the host's permissions and buffers command output. Git and PowerShell child processes have a 30-second timeout. The CLI write destination is a literal path. MCP accepts up to 8 KiB per request and returns up to 64 KiB of text. Captures reject warnings and oversized output. Results may reach the model via the client.

## Development

- [Command reference](SHORTCUTS.md) · [Design goals](PLAN.md) · [Architecture](ARCHITECTURE.md) · [Native tool experiments](CODEX-NATIVE.md)
- After the first build, run `.\build.ps1 -Test -Offline` with cached dependencies. Logs are in `target/logs`. Cargo users can run `cargo test --locked` and `cargo build --release --locked`.
- Run `.\demo.ps1` once to create an isolated Git checkout. Try `.\st --root target/demo changes player` and `.\st --root target/demo showplayer`. Use `.\demo.ps1 -Name desktop-demo` as the installing Windows user before running `node experiments/desktop-smoke.mjs`. Add `--global` to check the starter pack.
- The [release workflow](.github/workflows/release.yml) packages successful pushes to branches and tags. The default branch produces regular Windows x64 releases. Other refs produce prereleases. Publishing requires repository contents write permission.
