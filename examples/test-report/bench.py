"""Check the README examples and count generated text, including each @st marker."""
import json
import os
from pathlib import Path
import subprocess as sp

import tiktoken

HERE = Path(__file__).resolve().parent
ST = HERE.parents[1] / "st.exe"
ENV = dict(os.environ, SUPERTOKEN_DICTIONARY="")
REPORT = "artifacts/windows-x64/integration/checkout/summary.txt"


def execute(*args, cwd=HERE, payload=None):
    return sp.check_output(args, cwd=cwd, env=ENV, input=payload, text=True, encoding="utf-8")


def examples():
    # Compare output for this UTF-8 fixture, normalizing Windows line endings.
    for request, native in [
        ("raw report", f"gc -Raw '{REPORT}'"),
        ("firsttwo", f"gc '{REPORT}' -TotalCount 2"),
        ("totals", f"gc '{REPORT}' -Tail 1"),
    ]:
        # Write the -Raw string without PowerShell adding a display newline.
        command = f"[Console]::Write(({native}))" if request == "raw report" else native
        literal = execute("pwsh", "-NoProfile", "-NonInteractive", "-Command", command)
        assert literal == execute(ST, *request.split()), request
        yield request, native, "@st " + request

    body = "See [suite](report) on runner."
    expected = f"See [Checkout integration tests]({REPORT}) on Windows Server 2025 (x64)."
    assert execute(ST, "inter", body) == expected
    assert execute(ST, "fmt", "See [{suite}]({report}) on {runner}.") == expected
    event = dict(hook_event_name="PreToolUse", tool_name="Write", cwd=str(HERE),
                 tool_input=dict(file_path="notes.md", content="@st inter " + body))
    reply = json.loads(execute(ST, "hook", "claude", payload=json.dumps(event)))
    assert reply["hookSpecificOutput"]["updatedInput"]["content"] == expected
    yield "Markdown line", expected, "@st inter " + body

    root = HERE.parent / "typed-ids"
    patch = (root / "ids.patch").read_text(encoding="utf-8")
    event = dict(hook_event_name="PreToolUse", tool_name="apply_patch", cwd=str(root),
                 tool_input=dict(command=patch))
    reply = json.loads(execute(ST, "hook", cwd=root, payload=json.dumps(event)))
    expanded = reply["hookSpecificOutput"]["updatedInput"]["command"]
    assert expanded.count("pub struct ") == 4
    yield "Typed IDs patch", expanded, patch


if __name__ == "__main__":
    rows = list(examples())
    for name in ("o200k_base", "cl100k_base"):
        enc = tiktoken.get_encoding(name)
        print(name, " literal  marker  reduction")
        for task, literal, marker in rows:
            a = len(enc.encode_ordinary(literal))
            b = len(enc.encode_ordinary(marker))
            print(f"{task:16} {a:4} {b:4} {1 - b/a:7.1%}")
