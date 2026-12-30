# Catch a checkout bug with four SuperToken markers

Two integers can accidentally change places. Give customer, order, product and shipment IDs distinct Rust types so the compiler rejects `checkout(order, customer)`. Each type needs the same validation, parsing, formatting and comparison rules.

The project already defines those rules once in [`typedid`](.supertoken.toml). The agent reads the required type names with `@st batch idtypes checkout` and sends [one patch](ids.patch).

```diff
*** Begin Patch
*** Add File: ids.rs
+@st typedid CustomerId
+
+@st typedid OrderId
+
+@st typedid ProductId
+
+@st typedid ShipmentId
*** End Patch
```

The hook substitutes each name into the template before Codex applies the patch. The resulting `ids.rs` contains ordinary Rust. It has no SuperToken dependency.

## Replay locally

From the root of `experiment/codex-plugin` on Windows with PowerShell 7 and Rust installed, run

```powershell
.\examples\typed-ids\run.ps1
```

The script builds the branch executable if missing, asks its hook to expand the patch and writes a fresh copy under `examples/typed-ids/target/`. Open the printed folder to compare `expanded.patch` and `ids.rs`. This replay supplies the event directly, so it works without Codex or a model.

Expect 107 generated lines and five passing [tests](contract.rs). A second compilation deliberately swaps the arguments. The script checks for Rust error E0308 at that call and counts the rejection as a pass.

## Run it with a real agent

1. [Install and review the plugin](../../CODEX-PLUGIN.md). Open **this directory** (`examples/typed-ids`) as the Codex workspace so its dictionary is active for both shell and patch calls. Start with no `ids.rs` here. Replaying the demo above keeps this path free.
2. Send the following prompt.

   > Run exactly `@st batch idtypes checkout` in the shell. If it fails, stop. Create ids.rs with apply_patch using one `@st typedid NAME` addition per required type, separated by blank lines. Verify that the markers expanded and run `.\run.ps1 -Check`. Leave the contract and dictionary unchanged. Report the test result and what happens when the arguments are swapped.

3. Inspect `ids.rs` and the test output. If literal markers remain, check the plugin version and hook trust. The `-Check` mode compiles the file the agent actually wrote.

## What the shortcut saves

| Encoding | Literal patch | Marker patch | Tokens saved |
|---|---:|---:|---:|
| o200k_base | 890 | 50 | 840 (94.4%) |
| cl100k_base | 890 | 51 | 839 (94.3%) |

These counts cover the complete patch text with LF endings. The comparison assumes the team already uses this template and wants identical generated source. It excludes tool wrappers, model reasoning, startup context, test output and dictionary creation. Reading the entire dictionary would add 245 tokens with o200k_base. A hand-written Rust macro would have a different cost.

To reproduce the counts after replay, run `python .\examples\typed-ids\measure.py` from the repository root with `tiktoken` installed. It reads the most recent expanded patch.
