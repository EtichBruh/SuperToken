# SuperToken

Local Rust tool for short, composable requests in PowerShell and Codex. The same resolver drives the CLI and an optional persistent MCP process. Git and PowerShell requests read the workspace. The CLI can also create a new file from a snippet.

## Try it now

For Windows x64, download `SuperToken-windows-x64.zip` and its `.sha256` file from GitHub Releases. Compare `(Get-FileHash .\SuperToken-windows-x64.zip).Hash` with the checksum, then extract the ZIP. Run `.\st.exe list` in the extracted folder or `.\st.exe --root C:\path\to\project status` for a checkout. The project examples below use the source checkout and demo.

The [release workflow](.github/workflows/release.yml) tests and packages each branch or tag push except deletions. The default branch produces regular releases. Other refs produce prereleases. Each successful run uses a separate `build-<run-id>-<attempt>` tag at the pushed commit. The publishing job needs permission to write repository contents.

First [build the tool and demo](#build-a-fresh-checkout). Then try these commands in PowerShell 7 from the project root.

```powershell
.\st list
.\st read engine 1 10
.\st match engine "pub fn resolve"
.\st record Player
.\st --root target/demo changed main player
.\st --root target/demo diff dev player
```

**Try this prompt in a Codex chat opened in this folder.**

> Use SuperToken via PowerShell. Discover the aliases under target/demo, compare the player against main and dev, read its definition, and render an IPlayer interface. Show the short calls you chose and what changed. Leave the files alone.

The [demo script](demo.ps1) creates an isolated Git checkout under `target/demo` with branches `main`, `dev` and `topic`. The current branch adds a player level. The world file exists on dev but not main. Compare `changed main world` with `changed dev world` to see why the branch matters.

## Build a fresh checkout

Requirements are a current stable Rust toolchain with Cargo, Git and PowerShell 7 (`pwsh` on PATH). The first build fetches pinned crates. The runtime has no registry or model dependency.

```powershell
.\build.ps1 -Test
.\demo.ps1
```

Use `.\build.ps1 -Test -Offline` once the crates are cached. Cargo users can run `cargo test --locked` and `cargo build --release --locked` directly. The PowerShell script also copies the binary to the project root and saves logs in `target/logs`. Stop any running MCP copy before replacing the binary on Windows. The demo refuses to replace a directory. Use `.\demo.ps1 -Name demo2` for another checkout.

## How to use it

The working directory is the workspace unless you pass `--root DIR` before the request. Point it at a trusted checkout. You can also invoke this executable by absolute path in another project's root. Use `list aliases` and `list paths` after switching projects. See [SHORTCUTS.md](SHORTCUTS.md) for all operations.

```powershell
.\st --root target/demo list aliases
.\st --root target/demo preview changes player
.\st --root target/demo changes player
.\st --root target/demo stat main world
.\st --root target/demo showplayer
.\st --root target/demo interface IPlayer
```

Here `changes` expands to `changed main` and `player` supplies the path. Git runs again on each call. The three-dot comparison covers committed changes from the merge base to HEAD. Use `work` and `staged` for uncommitted changes. A successful empty diff has no CLI output.

### Global and project dictionaries

The CLI and MCP server both load `~/.supertoken/dictionary.toml` for the current user. To install the [starter dictionary](packs/global.toml) once, run this from the checkout or extracted ZIP.

```powershell
New-Item -ItemType Directory -Force "$HOME/.supertoken" | Out-Null
[IO.File]::Copy((Resolve-Path .\packs\global.toml).Path, "$HOME/.supertoken/dictionary.toml", $false)
.\st list aliases
```

The copy refuses to overwrite an existing dictionary. Merge new entries by hand if needed. Try `last`, `indexstat`, `indexcheck`, `tracked` or `readme 1 5`. Entries under `[text]` such as `stagefiles` return literal command text for review. Keep private data out of shared dictionaries.

Add words from the CLI or MCP using the scope as the command. Omit `.\st` in MCP.

```powershell
.\st project aliases changes changed main
.\st global aliases shortlog log 3
```

For temporary words use `session text term Level` in MCP. The four groups are `aliases`, `paths`, `text` and `boilerplate`. Commands add new words. Edit the corresponding file to change or remove an existing word. Quote a CLI value containing repeated spaces. MCP keeps the value after the third word, including line breaks.

Project entries override global entries of the same name and group. Existing session words keep precedence when a matching entry appears on disk. Built-in names stay reserved and collisions across groups are errors. Paths resolve in the active workspace. Set `SUPERTOKEN_DICTIONARY` to an alternate file or an empty string to disable the user layer. Each file must be a regular file up to 1 MiB. MCP checks both files on every request and reloads changes automatically. Invalid edits return an error until corrected.

Create `.supertoken.toml` in the selected root, or see [this project's configuration](.supertoken.toml). All sections are optional.

```toml
[paths]
player = "Game/Entities/Player/Player.cs"

[aliases]
changes = "changed main"
showplayer = "read player"

[text]
notice = "Generated from the service contract."

[boilerplate]
interface = "public interface {{name}} {}\n"
```

Words are case-sensitive ASCII identifiers. They must be unique across groups. An alias starts with a built-in verb and may bind some initial arguments. Use path words for spaces and `./src` to reference a literal directory named `src`. The CLI accepts quoted filenames. Paths stay relative to the root. Alias definitions cannot introduce arbitrary executable commands.

- `.\st record Player` renders a bundled C# record. `.\st struct Player` renders a Rust struct.
- `.\st write Player.cs record Player` creates a UTF-8 file in an existing directory and refuses to overwrite anything.
- `.\st expand 'Project description — @about'` inserts local text. Type `@@` for a literal at sign. Expansion runs once and only on explicit request. Snippet output preserves its own line endings.
- CLI configuration is read on each invocation. MCP keeps session words, captures and group settings across file edits.

### ChatGPT desktop and Codex

For the proposed plain-text tool and the offline replay, see [Native SuperToken input in Codex](CODEX-NATIVE.md).

The ChatGPT desktop app and CLI on the same host share [Codex MCP configuration](https://learn.chatgpt.com/docs/extend/mcp). For a first installation on Windows, run these commands after building.

```powershell
$bin = Join-Path $env:LOCALAPPDATA 'SuperToken/bin'
New-Item -ItemType Directory -Force -Path $bin | Out-Null
Copy-Item -LiteralPath .\st.exe -Destination $bin
codex mcp add supertoken -- (Join-Path $bin 'st.exe') mcp
codex mcp get supertoken
```

Open a fresh local chat and ask the `st` tool for `workspace` to confirm its root. If discovery is stale, reopen the desktop app. Rebuilding the checkout does not update the installed copy automatically. Unregister with `codex mcp remove supertoken`.

For optional usage guidance, copy [skills/supertoken](skills/supertoken/SKILL.md) into your Codex skills directory as `supertoken/SKILL.md`. The default location is `~/.codex/skills`.

The client starts the executable. Running `st mcp` directly waits for protocol messages. Both tools take a string field called `line`. Use `st` for operations. Use `display` to show the expanded text or snippet as a result. For example, ask a new Codex chat in this workspace to run the following.

> Use SuperToken's st tool with `capture excerpt read engine 1 4`, then use its display tool with `expand Source excerpt — @excerpt`. Don't repeat the code if the client shows the result.

`display` accepts snippets, captured names and explicit expansions. It cannot run commands. It returns plain text and advertises a [local inline MCP Apps view](https://developers.openai.com/plugins/build/chatgpt-ui) with a copy button. Rendering depends on the client. A tool result is separate from the assistant's final message. The server cannot rewrite that message or unrelated tools.

For another test, use the desktop-owned fixture under `target/desktop-demo` as the workspace. On a new machine create it with `.\demo.ps1 -Name desktop-demo`. Send these requests to `st` separately, in order.

```text
list paths
session aliases names changed main
names player
capture header read player 1 1
expand Reuse this definition — @header
leave paths
names player
use paths
names player
```

The call after `leave paths` should fail. `capture` stores a successful request's output without returning the full body to the model. `session` defines a path, alias, text or boilerplate entry by value. Session changes live only for that server process. Use a separate process per workspace. MCP writes only dictionary entries via `project` and `global`. Requests are limited to 8 KiB and displayed output to 64 KiB. Capture rejects larger values or warnings. The `expand` command accepts multiline content and preserves spacing. To insert text in a typed argument use `session text term Level` followed by `fill match player @term`. Each expanded value stays in its original argument slot.

Run `node experiments/desktop-smoke.mjs` as the installing Windows user to verify both registered tools in two ephemeral Codex app-server threads. Add `--global` to test the starter dictionary in both checkouts. This calls tools directly and never starts a model turn.

### Scope

Use the host's normal permissions and inspect unfamiliar bindings with `preview`. SuperToken has no independent sandbox. It runs the installed Git and PowerShell against trusted local files. Tool results can include private content and can reach the model via the calling client. Only use it with data appropriate for that client. Git and PowerShell stdout and stderr are buffered before returning results.

This build uses explicit requests. Automatic repetition mining, global output interception, remote libraries and cost measurements on live model sessions remain future work. [PLAN.md](PLAN.md) and [ARCHITECTURE.md](ARCHITECTURE.md) describe the broader design.
