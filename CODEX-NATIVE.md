# Native SuperToken input in Codex

**Recommendation.** Prototype one opt-in free-form tool in a separate build of the open-source Codex CLI. Keep the existing SuperToken MCP process. Let Codex write the one-field JSON object after it receives the model's plain-text tool input. This preserves project bindings, session aliases and the clipboard without teaching a second host how to execute SuperTokens.

## What the model would write

With the `st` tool selected, the entire argument is one line.

```text
changed main player
```

| Boundary | Data |
|---|---|
| Model → custom tool | `changed main player` |
| Codex → existing MCP server | `{"line":"changed main player"}` inside the normal MCP request |
| Local result in this demo | `Player.cs` |
| Codex → model | A custom tool result tied to the original call ID |

The transport and the model-facing syntax are independent. The host can serialize data mechanically. Tool names, routing, tool descriptions and results can still consume tokens. Typing a line in assistant prose should never cause execution.

## What is available in this installation

I ran `codex app-server generate-json-schema --experimental` with `codex-cli 0.180.0-alpha.5.1`. Its generated `v2/ThreadStartParams.json` admits `function` and `namespace` dynamic tools. A namespace member must be a function. Its `v2/RawResponseItemCompletedNotification.json` already contains both `custom_tool_call` and `custom_tool_call_output`. Recognizing those response items does not provide a way to register a new custom tool.

- [App Server dynamic tools](https://learn.chatgpt.com/docs/app-server) are experimental. The [public dynamic-tool types](https://github.com/openai/codex/blob/main/codex-rs/protocol/src/dynamic_tools.rs) and [handler](https://github.com/openai/codex/blob/main/codex-rs/core/src/tools/handlers/dynamic.rs) also describe function tools. Changing a parameter schema leaves the tool kind unchanged. [Issue 24705](https://github.com/openai/codex/issues/24705) tracks a related extension request.
- [Codex plugins](https://learn.chatgpt.com/docs/plugins) can supply skills and MCP tools. A [pre-tool hook](https://learn.chatgpt.com/docs/hooks) sees a call after generation. Neither route gave me a documented switch for advertising this custom grammar in the installed desktop client.
- In an agent built directly on the [Responses API](https://developers.openai.com/api/docs/guides/function-calling#custom-tools), a custom tool can receive text today. This gives a way to measure model behavior independently. It uses a separate agent loop.
- The [open-source CLI](https://github.com/openai/codex) already has an internal free-form tool path. A separate local build is the most direct route to testing inside Codex. A CLI build won't automatically replace the desktop app's bundled runtime. Desktop support would require the relevant feature in the backend that the app actually runs.

The public code links below point to upstream main. Pin a revision and verify the corresponding files before implementing a fork. The local schema check is specific to the installed CLI.

## Narrowest proposed change

1. **Opt in by exact configured tool identity.** Select the trusted local SuperToken server and its `st` tool. Check for the expected one-string `line` contract. Use ordinary MCP for every other tool. Leave encrypted or incompatible calls untouched. Decide the representation once per turn.
2. **Advertise one free-form input.** Follow the [apply_patch declaration](https://github.com/openai/codex/blob/main/codex-rs/core/src/tools/handlers/apply_patch_spec.rs). The [tool types](https://github.com/openai/codex/blob/main/codex-rs/tools/src/responses_api.rs) support a custom member of a namespace. Test replacing just that member in [the MCP tool declaration](https://github.com/openai/codex/blob/main/codex-rs/core/src/tools/handlers/mcp.rs) while retaining the namespace and tool identity. Start with a short static description and a single-line grammar. Project words stay dynamic. An illustrative Lark rule follows.

   ```text
   start: LINE
   LINE: /[^\r\n]+/
   ```

3. **Adapt before ordinary dispatch.** The [router](https://github.com/openai/codex/blob/main/codex-rs/core/src/tools/router.rs) recognizes a completed custom tool call and creates a custom payload. Validate the selected identity, the 8 KiB input bound and the single-line constraint. Preserve the original call kind and ID. Serialize the line with a JSON library into a separate invocation payload before the existing function-only MCP checks. Reuse normal authorization, hooks, sandbox policy, cancellation and result limits. Never forward a raw command to a shell. Never dispatch streamed fragments.
4. **Return the right kind.** [The MCP output implementation](https://github.com/openai/codex/blob/main/codex-rs/core/src/tools/context.rs) currently emits a function output. At the response boundary, use the saved kind to return a custom output for both success and failure. Retain the original ID, the existing result formatting and error state. Preserve the original custom call in history. Standard calls must continue returning ordinary function outputs.
5. **Check actual exposure.** [Codex tool planning](https://github.com/openai/codex/blob/main/codex-rs/core/src/tools/spec_plan.rs) considers the active model, Code Mode and tool visibility. Verify the outgoing declaration in a fixture and that the model can call `st` directly. A required JavaScript wrapper still costs tokens. Fall back to the existing tool where direct custom tools are unsupported. Never replay a completed action on fallback.

A broader upstream alternative is a generic text-input adapter for approved single-string MCP tools. A separate app-server change could add a custom variant to dynamic tool registration. Both require more compatibility work than the single-tool experiment.

## Reproducible checks

From the workspace root with the CLI on PATH and the [demo](README.md) already built, run the following in PowerShell 7.

```powershell
.\experiments\codex-native.ps1
```

[The replay](experiments/codex-native.ps1) reads the installed CLI's generated schemas and checks required fields. It simulates completed custom calls, invokes the actual `st.exe` MCP server over stdio, and matches each result to its call ID. Eight cases cover a Git comparison, a PowerShell read, capture and expansion, escaping, a C# interface, group deactivation and an expected error. This validates the translation and local execution. It does not install a tool in Codex, call a model, compile Codex, exercise its permission pipeline or prove a provider accepts the grammar.

[The argument benchmark](experiments/variants.py) measured the following with both `o200k_base` and `cl100k_base`.

| Argument form | First call | 12 distinct calls |
|---|---:|---:|
| Compact JSON with a single line field | 7 | 84 |
| Raw input | 3 | 36 |
| Difference | 4 | 48 |

**Decision point.** The gain over current MCP is four argument tokens per sample call. The bigger savings from compressing long commands are already present in SuperToken. Before maintaining a fork, compare the ordinary and custom declarations on paired tasks. Check actual generation counts, input overhead, cache hits, wrong calls, retries, tool routing and total latency. Require identical outcomes and permission behavior. If custom tools cannot be exposed directly for the intended model, stick with the current MCP integration for that model.
