# SuperToken stack and library design

The [local Rust pilot](README.md) implements CLI and MCP adapters, fixed Git and PowerShell operations, local TOML bindings, templates and an in-memory clipboard. The packaged registry, ranking and automatic discovery below remain proposals.

**Use a Rust library for resolution and one local process per agent session.** Keep installed definitions in memory. Put the registry on the install and update path. An offline machine with the same pinned libraries, bindings and inputs can produce the same action plan.

## Stack

| Component | Choice | Responsibility |
|---|---|---|
| Resolver | Rust, standard library, typed enums and read-only maps | Parse the short request, bind slots, expand text or return a typed action plan. No network, disk, model or subprocess work during resolution. |
| Local host | One Rust binary with CLI and persistent standard I/O modes | Host group state and dry-run previews. Embed the library directly where possible. Keep the CLI for setup, inspection and debugging. |
| Agent adapters | Free-form text tool where supported, [official Rust MCP SDK](https://github.com/modelcontextprotocol/rust-sdk) over [stdio](https://modelcontextprotocol.io/specification/latest/basic/transports) for MCP clients | Expose a compact request such as `changed main player`. An MCP client may require one string field in a JSON envelope. The vocabulary stays plain text. |
| Local storage | Versioned TOML files decoded with Serde, optional [SQLite](https://www.sqlite.org/whentouse.html) via [rusqlite](https://docs.rs/rusqlite/latest/rusqlite/) | Commit approved project definitions and a lockfile. Persist private aliases and usage counters locally when needed. Session aliases expire by default. |
| Discovery | Deterministic matching and ranking in Rust, Python for offline token experiments | Suggest candidates from earlier calls. An optional local model can propose names in the background. Suggestions cannot change active bindings. |
| Distribution | Bundled packs, then a static index and immutable downloads | Add a Rust [Axum](https://github.com/tokio-rs/axum) service, PostgreSQL and object storage only when publisher accounts, reviews or search need them. |

## Local timing experiment

[Source](experiments/resolve.rs) · Windows x64, Rust 1.101.0, optimized build. These are ranges of medians from three runs of the final benchmark.

| Operation | Measured time |
|---|---:|
| Resolve a request into an owned Git plan, 2 path aliases | 1.29–1.30 µs |
| Same resolver, 10,000 path aliases | 1.40–1.42 µs |
| Warm request and reply over local pipes | 14.8–14.9 µs |
| Start helper, send request, read reply and exit | 4.94–5.16 ms |

The resolver tests use 200 batches of 1,200 requests per size and report the median batch mean. The transport tests use two aliases, 1,188 measured warm calls and 60 separate process launches per run. All 12 command variants passed, as did six malformed or unknown requests and two disabled-group cases. The benchmark starts copies of itself and checks dry-run plans. It excludes MCP framing, policy checks, Git execution and LLM time. It does not compare languages.

To reproduce from the workspace in PowerShell with Rust installed, run the following.

```powershell
$bench = Join-Path $env:TEMP 'supertoken-resolve-bench.exe'
& "$HOME\.cargo\bin\rustc.exe" --edition 2021 -O -D warnings experiments/resolve.rs -o $bench
if ($LASTEXITCODE -eq 0) { & $bench }
```

The measured difference favors a persistent helper. A host that starts an executable for every hook still pays startup costs. Benchmark the actual host adapter separately.

## What stays deterministic

```text
model words + engine version + locked packs + active group snapshot + workspace bindings
    → one typed action plan, exact text, or a specific error
    → local permission checks
    → execution or rendering
```

Resolve against one immutable snapshot per request. Reject ambiguous, inactive or unknown bindings. Build a replacement snapshot only after validation and switch between requests. Use stable ordering for ties in suggestions. Never let a ranker, registry update or popularity score redefine a word during a session.

For `changed main player`, a plan contains a workspace root, the Git executable and separate arguments for `diff`, `--name-only`, `main...HEAD`, `--` and the bound path. The local adapter validates the actual executable, options, path and permissions before dispatch. The plan is reproducible. Git's results can change when HEAD changes.

## Shared libraries as low-level skills

**Standardize operations and their tests first.** A skill might decide when to review a branch. A SuperToken operation specifies exactly how to list files changed from a merge base to HEAD, including what happens on invalid input. A skill can compose several such operations.

Keep three layers independent.

| Layer | Example | Maintainer |
|---|---|---|
| Canonical operation | `git.changed_paths` with a ref and repository-relative path | Shared Git pack, versioned contract and fixtures |
| Short spelling | `changed` by default, optional measured alternatives for a particular model | Vocabulary profile selected and pinned locally |
| Project binding | `player` means `Game/Entities/Player/Player.cs` | Local project or session |

The shared default spelling gives agents a consistent vocabulary across projects. An alternate spelling still maps to the same operation. Publish neither private paths nor observed commands with a general-purpose library.

### Example pack manifest

This proposed TOML lives on disk. The model only emits the short request.

```toml
schema = 1
package = "standard/git"
version = "1.0.0"

[[operation]]
id = "git.changed_paths"
word = "changed"
slots = ["ref", "repo_path"]
handler = "git.diff_names_from_merge_base"
permission = "repo.read"

[[test]]
request = "changed main src/App.cs"
expected_args = ["diff", "--name-only", "main...HEAD", "--", "src/App.cs"]
```

Packages are declarative data. A handler names a reviewed local implementation. A pack cannot install executable code, grant a permission, register arbitrary shell scripts or change repository trust settings. Support literals and bounded templates for text packs. Evaluate sample requests against expected plans without running them.

### How consensus and distribution work

1. **Ship a starter vocabulary.** Begin with Git, PowerShell and text packs. Keep user, project and experimental definitions in their own namespaces. New words enter a community namespace first.
2. **Publish a contract.** Require typed slots, precise semantics, examples, expected plans, error cases and compatibility information. Run conformance tests on supported hosts. Treat a changed meaning as a breaking change under [semantic versioning](https://semver.org/).
3. **Promote using evidence.** Test candidate spellings on unseen tasks across models and tokenizers. Publish correct selection, ambiguity, retries and total token cost including hints. Require maintainer review before a word joins the standard pack. Popularity can guide discovery but cannot resolve a collision.
4. **Install explicitly.** Verify package metadata and content before enabling it. For remote distribution use an established signed update system such as [TUF](https://theupdateframework.io/docs/security/). Record exact package versions, content digests, spelling profile and engine compatibility in `supertoken.lock`. Keep verified copies locally. Update deliberately, show a changed-operation preview and retain a way to restore an earlier approved set.
5. **Stay offline by default.** Contact the registry only for requested searches, installs or updates. Support importing the same verified packs from disk. No per-request network calls or automatic uploads. Offline clients cannot learn about new revocations until their next trusted metadata refresh.

## Build order

1. Extract the tested resolver into a Rust crate. Add a manifest loader, group selection, collision checks and deterministic snapshot tests. Start with a bundled Git pack and local project paths.
2. Add a persistent local adapter and a preview command. Measure startup, complete tool latency and model selection accuracy with one real client. Keep a working offline test throughout.
3. Add local persistence and background suggestions after showing that learned aliases reduce whole-task cost.
4. Publish versioned, tested packs via a static index. Introduce a multi-user registry only once there are independent publishers and real review or discovery needs.
