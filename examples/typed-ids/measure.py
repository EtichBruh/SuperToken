"""Count the two full patch inputs produced by run.ps1, with LF line endings."""
from pathlib import Path

import tiktoken


root = Path(__file__).resolve().parent
patches = list((root / "target").glob("*/expanded.patch"))
if not patches:
    raise SystemExit("Run run.ps1 first to generate an expanded patch.")
expanded = max(patches, key=lambda path: path.stat().st_mtime_ns)
print("Comparing ids.patch with", expanded)
for name in ("o200k_base", "cl100k_base"):
    encoding = tiktoken.get_encoding(name)
    compact, literal, dictionary = (
        len(encoding.encode_ordinary(path.read_text(encoding="utf-8")))
        for path in (root / "ids.patch", expanded, root / ".supertoken.toml")
    )
    print(f"{name}: {literal} -> {compact} tokens, {literal - compact} saved "
          f"({1 - compact / literal:.1%}). Full dictionary: {dictionary} tokens.")
