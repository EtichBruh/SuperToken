# SuperToken Hooks for Codex on Windows

This experiment uses three [Codex lifecycle hooks](https://learn.chatgpt.com/docs/hooks) and a small skill. It doesn't register another MCP server. The plugin works alongside the existing MCP integration. Keep MCP for persistent session words, captures, display, statistics and complex batches. Use the hooks for short PowerShell requests and explicit template lines in patches.

## Install from this branch

1. Open a PowerShell 7 terminal at the root of `experiment/codex-plugin`. With Rust, Git and Codex CLI installed, build the local marketplace.

   ```powershell
   .\package-plugin.ps1
   ```

   The script runs the tests, puts `st.exe` under `codex/plugins/supertoken-hooks/bin`, checks that PowerShell can launch the hook and creates `target/SuperToken-hooks-windows-x64.zip`. Use `-Offline` if Cargo has cached the dependencies.

2. Add the marketplace and install the plugin. Keep the marketplace folder available. To install from an archive, extract it into a stable directory and use that directory in place of `$PWD/codex`.

   ```powershell
   codex plugin marketplace add "$PWD/codex"
   codex plugin add supertoken-hooks@supertoken-local
   ```

3. Review the hook commands and [Rust handler](src/hook.rs). In ChatGPT Desktop open **Settings → Hooks** or **Review hooks**. In the interactive CLI use `/hooks`. Trust the three entries only after review. Installing a plugin doesn't automatically activate its hooks. Restart the client if the entries haven't appeared and start a fresh local Codex chat. With Node installed, run `node experiments/hooks-list.mjs` to check discovery and trust in a fresh CLI app server.

4. In a trusted SuperToken checkout, ask the agent to execute exactly `st preview raw engine` using the shell. Expect `raw "src/lib.rs"`. This checks Codex dispatch only when `st` isn't already on PATH. Running `.\st preview raw engine` directly tests the binary alone. Check expansion before using markers in patches. An inactive hook leaves a patch marker as literal source code.

5. To uninstall, run `codex plugin remove supertoken-hooks@supertoken-local`. The separate MCP installation and its dictionaries are independent.

### Upgrading from 0.1.0

The original Windows launcher used `cmd.exe` syntax. Codex Desktop running PowerShell rejected it before SuperToken could read the event, even when trusted. Rebuild and update the files in the registered marketplace, then rerun `codex plugin add supertoken-hooks@supertoken-local`. All three 0.1.1 entries should show this PowerShell command.

```powershell
& "$env:PLUGIN_ROOT\bin\st.exe" hook
```

If `node experiments/hooks-list.mjs` reports `modified`, review the updated commands in Settings → Hooks. If the desktop still shows the old version, restart it and open a fresh chat. Check that the project contains the `engine` path binding before running step 4.

## What changes during a call

- **SessionStart** tells the agent about the two short forms. The startup hint uses 24 tokens in o200k_base.
- **PreToolUse on Bash** recognizes a whole command beginning with `st `. For example, `st batch srcdiff testdiff vocabdiff` becomes an invocation of the absolute, installed executable with quoted arguments. Its Rust resolver runs the typed operations against the workspace. The hook never pastes dictionary text into shell syntax. Use simple arguments or path words. Operators, pipelines, multiline commands, arbitrary executable text and writes through the hook are unsupported. Use `.\st` for ordinary CLI commands. Do not rely on this plugin as a security boundary.
- **PreToolUse on apply_patch** handles added lines with a standalone `@st` marker. Use snippets, text or boilerplate, never commands. Every generated line remains an addition. Indentation is inherited and expansion runs once. Errors such as an unknown template deny the marked call when the hook is active. The expanded patch is limited to 1 MiB.
- **PostToolUse on Bash** suggests a shortcut on the third observation of a recognized Git query per session and category. It recognizes specific forms of status, cached diff, cached stats/check, tracked files, recent log and main diff stats. See `observe` in the handler for exact spellings. It only persists a saturating byte counter per session/category in `PLUGIN_DATA/counts`. It doesn't log raw inputs or results, generate executable aliases, or infer arbitrary shell patterns. Hook counters are separate from MCP's live stats.
- The plugin doesn't intercept chat prose. Trust and normal Codex tool permissions still apply. The session, pre and post handlers get separate processes. Only use project dictionaries you trust and review generated patches as code.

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

## Local comparison

Run `python -B experiments/plugin_bench.py codex/plugins/supertoken-hooks` after packaging. Requires tiktoken, PowerShell 7 and Git. The script starts the configured Windows commands directly with synthetic hook events. It uses a temporary repository and counters directory. It compares PowerShell results and expanded patches with the same executable over MCP. This tests handlers independently from Codex dispatch and hook trust.

Measured on Windows with the installed plugin. Both o200k_base and cl100k_base gave the following input counts. The direct columns count compact argument JSON. The JavaScript columns count complete, standalone example wrappers that return only the useful text. Choose one pair of columns for the relevant host. Tool definitions, skill descriptions, session hints, model output and other host overhead are excluded.

| Request | Direct MCP | Direct shell | JS + MCP | JS + shell |
|---|---:|---:|---:|---:|
| `status` | 5 | 6 | 24 | 15 |
| `raw engine` | 6 | 7 | 25 | 16 |
| `read engine 1 4` | 10 | 11 | 29 | 20 |
| `batch srcdiff testdiff vocabdiff` | 11 | 12 | 30 | 21 |
| **Four calls** | **32** | **36** | **108** | **72** |

The four JS calls save 36 input tokens. After the 24-token startup hint that leaves 12 before accounting for other metadata. Direct MCP uses four fewer input tokens across these calls. Actual savings depend on the host and whether it already has a reusable tool wrapper.

For patches, the counts below include the complete add-file patch with identical header and footer. The last column also counts one example JS MCP request to retrieve the template. The host still needs the literal patch for that comparison. These o200k_base numbers exclude the returned snippet.

| Template | Marker | Literal | JS MCP lookup + literal |
|---|---:|---:|---:|
| C# record | 20 | 25 | 50 |
| Rust struct | 20 | 48 | 73 |
| Rust test | 22 | 41 | 68 |
| Tiny project class | 20 | 18 | 43 |

The bigger templates benefit most. Local medians on the tiny file fixture with the 0.1.1 PowerShell launcher were 0.26 ms for a warm MCP read, 172.31 ms for the pre-hook and 173.03 ms for a pass-through post-hook. A new PowerShell process plus both hooks took 518.09 ms. The benchmark excludes model time and desktop scheduling. Pre/post handlers also run for ordinary commands matching their tool type.

The installation check uses `hooks/list`. A response of `untrusted` means Codex discovered the handler but will skip it. The standalone benchmark is not proof of automatic rewriting in a particular desktop chat.
