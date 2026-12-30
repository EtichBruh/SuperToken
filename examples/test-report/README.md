# Turn a test report into a Markdown link

This folder is a standalone workspace with a sample report and a shared [.supertoken.toml](.supertoken.toml). From the repository root or extracted CLI archive run these commands in PowerShell.

```powershell
.\st --root examples/test-report totals
.\st --root examples/test-report inter 'See [suite](report) on runner.'
```

The first command reads the last line of the report. The second prints Markdown. Neither command modifies files.

```text
3 passed, 0 failed
See [Checkout integration tests](artifacts/windows-x64/integration/checkout/summary.txt) on Windows Server 2025 (x64).
```

## Try it in a plugin

Open this folder as the workspace. Run `@st totals` to verify the result. Add a line to a Markdown file with this Codex patch addition.

```diff
+@st inter See [suite](report) on runner.
```

In Claude Write or Edit, omit the leading `+`. For a sentence that also needs the literal word `suite`, use `@st inter The @suite is suite.` or `@st fmt The suite is {suite}.`

## Repeat the counts

With Python 3 and `tiktoken` installed, run `python -B examples/test-report/bench.py` from the repository root. The script uses the local CLI and PowerShell 7, verifies the example outputs and compares token counts for two encodings. It makes no model calls. The tokenizer may download its vocabulary on first use.
