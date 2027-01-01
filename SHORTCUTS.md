# Local SuperToken shortcuts

Run `.\st` from this folder, or `..\st --root ..` from `src`. The executable is local. No shell profile changes are needed. In the demo use `.\st --root target/demo` before the request. An optional group prefix, such as `pwsh read` or `git changed`, makes the group explicit.

| Request | Expansion and purpose |
|---|---|
| `groups`, `list [group]`, `find words` | Show group state, list available names or filter the catalog |
| `preview REQUEST` | Inspect a resolved request without dispatch |
| `stats REQUEST` | Estimate input tokens saved without running the request |
| `stats`, `stats reset` | Show or reset session estimates |
| `suggest`, `suggest N`, `suggest off` | List repeated inputs, set threshold (default 3) or clear and disable tracking |
| `accept ID NAME` | Save a suggested alias or text word in this session |
| `bind [SCOPE] NAME VERB ... [-- ARGS]` | Run and save the prefix on success. MCP defaults to session. The CLI needs project or global. |
| `batch srcdiff testdiff vocabdiff` | Up to 16 reads. For multiword items use one line each after a standalone `batch` in MCP, or quote each CLI item. |
| `files [path]` | Sorted immediate children including hidden entries |
| `rx [-g1\|-o\|-C2] PATH PATTERN` | Numbered regex lines, capture group, whole matches or context. Reuse a pattern with `@word` |
| `fresh READ_REQUEST` | Recheck a file and omit unchanged results in a persistent session |
| `summary LOG [count]` | Compact diagnostics and result lines from a saved log |
| `read path [start] [count]` | Get-Content slice from line 1 by default, up to 40 lines by default |
| `raw path` | Read a whole UTF-8 file directly, skipping its BOM and preserving line endings. Use a single call for exact output. |
| `tail path [count]` | Get-Content -Tail, default 20 lines |
| `match path phrase` | Select-String literal search with line numbers, first 100 matches |
| `status`, `log [count]` | git status --short --branch and git log --oneline, default 10 commits |
| `changed ref [path]`, `stat ref [path]`, `diff ref [path]` | git diff ref...HEAD with --name-only, --stat or patch output |
| `work [path]`, `staged [path]` | git diff against the index or git diff --cached |
| `inspect root`, `inspect remotes`, `inspect files` | Git checkout root, remote names or tracked paths |
| `inspect check [path]`, `inspect stat [path]` | Check staged whitespace or summarize staged changes |
| `inspect ignored PATH...`, `inspect grep TEXT` | Explain ignored paths or list staged filenames containing literal text, ignoring case |
| `record Name`, `struct Name`, `rstest name` | Render a C# record, Rust struct or Rust test |
| `write FILE WORD [NAME]` | CLI only, create a new file from a snippet |
| `expand TEXT` | Insert text entries with @word, escape with @@ |
| `fill VERB ARGS` | Expand @word inside individual argument slots, then validate |
| `workspace` | Check the root the process was started in |
| MCP tool `display` | Present a snippet or expanded text inline when supported |
| `use GROUP`, `leave GROUP` | Enable or disable groups in the current MCP process |
| `project GROUP WORD VALUE`, `global GROUP WORD VALUE` | Add to the project or user TOML dictionary. Changes load on the next request. |
| `session GROUP WORD VALUE`, `capture WORD REQUEST` | Define a session word or snapshot output into the MCP text group |

The [optional global dictionary](packs/global.toml) adds `last`, `recent`, `tracked`, `reporoot`, `remotes`, `ignored PATH...`, `indexcheck`, `indexstat`, `indexfind TEXT`, `mainfiles`, `mainstat`, `maindiff`, `readme`, `instructions` and `releaseflow`. Use `list text` for command snippets. For example, `verifyrust` prints the offline build command. See [installation](README.md#global-and-project-dictionaries).

### Working on SuperToken

Run `list paths` for filenames or `read vocab 1 80` for the shared dictionary. These shortcuts work without a global pack.

| Request | Purpose |
|---|---|
| `corefn refresh`, `serverfn display`, `actionfn run`, `dispatchfn bind` | Locate Rust functions. Omit the name to list matches. |
| `coregrep Vocabulary`, `servergrep capture` | Search the resolver or MCP server for literal text. |
| `cases scoped`, `mcpcalls` | Find local test functions or MCP test calls. |
| `srcdiff`, `testdiff`, `vocabdiff` | Review unstaged source, test or dictionary changes. |
| `stagedsrc`, `stagedtests`, `indexstat`, `indexcheck` | Review staged patches, summarize changes or check whitespace. |
| `clicase notice_roundtrip`, `module NAME` | Render a test using the helpers in `tests/local.rs` or a Rust module. |
| `guide 1 10`, `intro`, `recent`, `about` | Read this guide, the plan opening, five commits or the project description. |

In the demo, `changes` binds `changed main`, `showplayer` binds `read player`, and `interface NAME` renders a C# interface.

Rebuild and test with `.\build.ps1 -Test -Offline` using the warmed cache. From a fresh shell in this folder, read the latest test log with

```powershell
$log = Get-ChildItem target/logs/test-*.log | Sort-Object LastWriteTime -Descending | Select-Object -First 1
Get-Content -LiteralPath $log.FullName
```

Build logs use the same path with `build-*.log`. Individual SuperToken calls print their results directly and do not persist file contents to a log.
