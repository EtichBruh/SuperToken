# SuperToken — a working vocabulary for an AI agent

**Local pilot available.** See [README.md](README.md) for the implemented commands and Codex demo. This plan also describes proposed features beyond the current build.

**Build around the parts that change.** A model working in one repository may choose a different branch, path or output format on every call. Capture the shared setup once, keep the choices explicit and let the model compose a request from a few words. Keep exact text reuse for snippets and boilerplate.

See the [stack, local timing results and shared library design](ARCHITECTURE.md) for the proposed Rust implementation, offline operation and future registry.

## A three-token example

The example screenshot shows repeated `Set-Location AnomRealms-Server` and Git setup. The endings are truncated. The following commands are **synthetic examples** of that pattern. They assume an ordinary accessible repository and do not infer or change any Git trust settings.

With the `git` and `server` groups active, the model can send one of these lines to a dedicated text tool.

```text
changed main player
stat main player
diff main player
diff dev player
diff dev world
```

| Position | Meaning | Where it comes from |
|---|---|---|
| `changed` / `stat` / `diff` | List changed names, show statistics or show the patch from the merge base to HEAD | A parameterized action in the Git group |
| `main` / `dev` | The chosen Git ref, passed as data | The current request |
| `player` / `world` | A path in the selected repo | The project's path group |

For example, the first line stands for this PowerShell operation.

```powershell
Set-Location AnomRealms-Server; $base=git merge-base main HEAD; git diff --name-only $base HEAD -- Game/Entities/Player/Player.cs
```

Changing one word changes one decision. The host resolves the repository and path, recomputes the merge base for the current HEAD and applies the selected output mode. It never caches the value of `$base` as part of the alias. If a new filename appears, the model can send `changed main Game/Entities/New.cs` and still benefit from the shared setup.

**If only the prefix repeats**, start with an alias for that prefix alone. For instance, `repo status --short` and `repo log -3` share a Git executable and a working directory. The remaining arguments stay in ordinary Git syntax. This works even when no two subcommands match. Pass the arguments separately through the normal tool policy. Learn a more specific action such as `changed` only when the pattern warrants it.

**Three tokens total.** In both encodings tested, the actual pieces are `changed`, ` main` and ` player`. The old `[[cs]]` marker alone used three tokens. These are existing vocabulary items whose meaning depends on their position and the active groups.

## Alias groups are first-class collections

A group owns names, definitions, allowed destinations, versions and a scope. The model can discover, load, search and leave a group as a unit. A project can bundle several subgroups. The host can load their indexes without copying all definitions into the prompt. Auto-activate the applicable shell and project groups when a workspace opens. Offer the Git group when repository work begins. The model can override these defaults within its permissions.

| Group | Examples | When it applies |
|---|---|---|
| `pwsh` | `read` with a line range, `errors` with a log path | The PowerShell adapter is available |
| `git` | `changed`, `stat`, `diff` with ref and path slots | A Git repository is selected |
| `server commands` | `build`, `test` with project defaults | This project and its approved tools |
| `server paths` | `player`, `world` | Path slots in this project |
| `server text` | `notice`, `summary` | Text fields or a renderer |
| `server boilerplate` | `header`, `fixture` with a class-name slot | Code generation in this project |
| `session` | A block from a previous call or a temporary path | This conversation only |

**Groups determine what a name can mean. Ranking decides what to mention.** First filter by permissions, workspace, active group and slot type. Then rank eligible entries for a small hint. Hiding an entry from the hint leaves its meaning intact. If two active groups claim the same verb, require a qualified form such as `git diff main player`. Never resolve ambiguity by popularity. Pin bindings for each call and reject revoked entries.

Example management requests, separate from ordinary use, could look like this.

```text
groups
use git server
find git changed files
list server boilerplate
remember server text notice from 17 content
inspect server text notice
leave git
```

Here `17` is a short host-assigned call ID. The host can capture an eligible field or line range without making the model repeat it. On a lookup miss the model can send a literal once and name it from the resulting call. Deduplicate within scope and type. Default new entries to the session. Promote persistent project entries explicitly.

## Plain text at the model boundary

- **Dedicated tool.** Accept a single whitespace-separated request. The tool already identifies the language, so the first token can be the verb. [OpenAI custom tools](https://developers.openai.com/api/docs/guides/function-calling#custom-tools) support free-form text. An existing host may still wrap arguments in JSON internally. SuperToken needs no extra JSON syntax.
- **Existing shell client.** Reserve a routed prefix such as `st changed main player` for a registered adapter. This costs one extra token in the example. Only a verified adapter should receive these lines. Bare words such as `diff` have existing meanings in shells.
- **Text and code.** In a dedicated insertion tool, `header Player` can instantiate a project template. In an opted-in mixed text field, a single sigil such as `@notice` marks a reference and `@@notice` prints it literally. Ordinary prose, quoted code and unregistered fields remain untouched. Preserve exact whitespace and expand only once.
- **Unusual arguments.** Use type-specific slots. A path containing spaces can occupy the remainder of a final path slot. Reserve an explicit `path` escape for a literal that collides with a short name. Requests outside the supported grammar go through the ordinary tool, with the original permissions.

The host expands after generation and before rendering or dispatch. The model must **generate the short form** to save output tokens. After-the-fact detection only helps future calls.

## What the experiment established

[Run the variant benchmark](experiments/variants.py) with `python experiments/variants.py` and [tiktoken](https://github.com/openai/tiktoken) installed. It exercises three output modes × two refs × two paths. All 12 commands differ. A whole-command dictionary starting empty would get zero exact hits.

| What the model emits | First example | Tokens for first call | Total for 12 |
|---|---|---:|---:|
| Repeated PowerShell setup | Full line shown above | 36 | 416 |
| Compact Git with working directory already set | `git diff --name-only main...HEAD -- Game/Entities/Player/Player.cs` | 17 | 188 |
| Verb and ref with literal path | `changed main Game/Entities/Player/Player.cs` | 10 | 120 |
| Active Git and project groups | `changed main player` | 3 | 36 |
| Same groups behind a prefix | `st changed main player` | 4 | 48 |

Both `o200k_base` and `cl100k_base` gave these counts with tiktoken 0.14.0. The compact baseline uses [Git's three-dot comparison](https://git-scm.com/docs/git-diff) for a normal single merge base. A real benchmark must also include any existing project shortcut. The path group alone saved another 84 generated tokens across these calls after the verb template was in place.

The script verified exact reconstruction of all 12 PowerShell strings using predefined groups. **The 36-token total is a best-case output count.** The test exercised no shell, model or automatic learning. It excludes tool envelopes, history, activation, schema, errors and retries. The illustrative hint is 36 input tokens. It would add 432 input tokens if present in 12 requests, even if appended only once to retained history. Measure cached and uncached input separately. Keep hints short, share them across related calls and avoid repeatedly injecting unchanged lists.

[The original exact-copy experiment](experiments/measure.py) counts complete JSON argument objects in a different format. It remains useful for literal reuse, such as a generated header going from 50 to 11 tokens. Its numbers are separate from the plain-text table.

## How to learn the vocabulary

1. **Find shared structure.** Start with reviewed Git and PowerShell templates. For discovery, compare parsed calls within the same workspace and tool. Align stable operations, flags and argument positions, including repeated setup followed by a changing operation. A repeated prefix can become a scoped working directory or a setup step. Preserve dependencies on live state.
2. **Learn the differences.** When two otherwise matching traces differ in a path or ref, propose a typed slot. When a flag changes output mode, propose a small verb family. Confirm that replay reconstructs observed calls and hold out unseen combinations. Keep unknown flags, side effects or changed control flow separate. Repeated failures alone are poor evidence for promotion.
3. **Mine fragments too.** For file bodies and boilerplate, find repeated line blocks or overlapping token spans and compare their exact bytes. Store common text once. Only introduce slots for verified boundaries such as a class name. Keep the source, target type, version and scope on each definition.
4. **Choose names for the model.** Generate candidate words, abbreviations and opaque single-token IDs. Count them in their actual positions, including leading spaces and the surrounding tool format. Test choices like `changed`, `files` and `names` on unseen instructions. Measure correct verb, ref and path selection with similar alternatives present. Prefer the least total cost at equal accuracy. A two-token name that prevents retries can win. Human readability is optional.
5. **Suggest selectively.** Use current task, active groups, recency and predicted reuse to choose which definitions to show. Compare saved output cost with hint, registration, retrieval and retry cost. Test a tiny local model later for naming, grouping and predicting the next useful aliases. Keep actual resolution deterministic.

For example, hold out `stat dev world` while showing other combinations. Ask for statistics on the world file relative to the development branch. Check that the model selects the three correct words. Then switch to another project with a different `world` and verify that the previous binding cannot leak across projects.

## Integration and execution boundaries

Use a Rust library, an immutable snapshot of active groups and a dry-run dispatcher for the pilot. Embed it where possible or use one persistent local helper per agent session. Keep project definitions in versioned TOML files. Add SQLite when cross-session use justifies it.

```text
select groups → advertise a few useful names → model emits a compact request
             → parse slots → resolve scoped definitions → validate → preview and dispatch
```

- **Controlled host.** Buffer complete tool calls separately. Validate refs, path boundaries, argument types and output sizes. Bind values as data using argument vectors or the [PowerShell parameter binder](https://learn.microsoft.com/en-us/powershell/scripting/security/preventing-script-injection). The benchmark renders strings for comparison only. Keep the execution path free of raw shell concatenation. Apply policy to the resolved operation, including the working directory. Unknown, stale or mismatched references stop the call.
- **Existing Codex client.** [Codex hooks](https://learn.chatgpt.com/docs/hooks) can add context and rewrite supported calls through synchronous `PreToolUse`. Unified exec uses the `Bash` matcher. Shell rewriting requires `updatedInput.command` and an allow decision. Verify policy, hook failure and approval behavior on the installed client before enabling rewrites. Other hooks may see the original call. An explicit [MCP tool](https://learn.chatgpt.com/docs/extend/mcp?surface=cli) is another way to route requests.
- **Limits.** Only expand outputs the host can intercept. A shell hook cannot edit arbitrary final answers, hidden reasoning or already-executed hosted calls. A renderer we control can handle text, including markers split across stream chunks. Keep original model messages and call IDs intact. Never harvest the OS clipboard, secrets or private fields. External text cannot grant execution rights.

This is a dictionary layered over a fixed tokenizer. [Generation with Dynamic Vocabulary](https://arxiv.org/html/2410.08481v1) explores single-step phrase generation inside the model. [ReWOO](https://arxiv.org/pdf/2305.18323) and [dictionary encoding research](https://arxiv.org/abs/2604.13066) provide related ideas for references and in-context interpretation.

## Pilot sequence

| Step | Work | Evidence to proceed |
|---|---|---|
| 1 · Replay | Run chronological, sanitized sessions with varied arguments. Compare ordinary tools, static project shortcuts, exact matches and parameterized groups. | Enough repeats remain after accounting for cold starts and the strongest baseline. |
| 2 · Registry and parser | Implement group discovery, activation, scoped names, typed slots, text insertion and inspect-by-ID. | Test ambiguous names, literal escapes, Unicode, parallel calls, expired bindings and switching projects. Invalid calls dispatch nothing. |
| 3 · One adapter | Test read-only Git operations in a disposable PowerShell workspace. Change HEAD and the target file between calls. | Expanded actions, fresh results, exit status, working directory and approvals match the literal baseline. |
| 4 · Model evaluation | Run paired tasks with plain words, opaque IDs and the best literal baseline. Include one-off work, changes to one argument and unseen combinations. | Track task success, exact argument selection, accidental expansion, cost per successful task and median and p95 latency. |
| 5 · Adaptive discovery | Compare inferred templates, group suggestions and a small ranker one at a time on held-out sessions. | Each addition must earn back its own overhead. |

**Suggested scope.** Allow roughly 6–10 developer days for steps 1–4 with one developer, one model, a Windows test host and hand-defined groups. Exclude training, production packaging and general automatic template induction. Start with 30 paired tasks. A useful pilot target is at least 10% lower total cost per successful repeat-heavy task, no observed incorrect dispatches, no lower task success and no material slowdown for one-off work. These are proposed goals. A small pilot cannot establish a rare error rate.

**First implementation ticket.** The [Rust timing experiment](experiments/resolve.rs) verifies all 12 typed dry-run plans and rejection after either group is disabled. Replace its hard-coded groups with a bundled Git manifest and local project bindings. Check that the plans remain identical after an offline restart. Score the same cases with an actual model choosing the words before building an automatic learner.
