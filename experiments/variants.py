"""Offline token counts for near-duplicate calls. No command execution or model calls."""

import json
from itertools import product

import tiktoken


# Synthetic examples inspired by a repeated PowerShell prefix. The original
# command endings weren't visible. These are sample names, paths and flags.
ROOT = "AnomRealms-Server"
GIT = {"changed": "--name-only", "stat": "--stat", "diff": ""}
SERVER = {
    "player": "Game/Entities/Player/Player.cs",
    "world": "Game/Entities/World/World.cs",
}
REFS = ("main", "dev")
HINT = (
    "server git active. From merge base to HEAD, use verb ref path. "
    "changed lists names, stat shows stats, diff shows patch. "
    "player and world select their server source files."
)


def expand(line):
    """Render an example for comparison only. The groups are preselected."""
    verb, ref, target = line.split()
    if ref not in REFS:
        raise ValueError(f"Unknown sample ref: {ref}")
    option = GIT[verb]
    return (
        f"Set-Location {ROOT}; $base=git merge-base {ref} HEAD; "
        f"git diff {option + ' ' if option else ''}$base HEAD -- {SERVER[target]}"
    )


def examples():
    # Build full commands and compact Git equivalents independently of the decoder.
    for (verb, option), ref, (target, path) in product(GIT.items(), REFS, SERVER.items()):
        args = ["git", "diff"]
        if option:
            args.append(option)
        full = (
            f"Set-Location {ROOT}; $base=git merge-base {ref} HEAD; "
            + " ".join([*args, "$base", "HEAD", "--", path])
        )
        git = " ".join([*args, f"{ref}...HEAD", "--", path])
        short = f"{verb} {ref} {target}"
        assert expand(short) == full
        yield {
            "PowerShell": full,
            "Git in repo": git,
            "verb ref literal-path": f"{verb} {ref} {path}",
            "verb ref path-alias": short,
            "MCP argument object": json.dumps({"line": short}, separators=(",", ":")),
            "with st prefix": "st " + short,
        }


def measure(rows, encoding):
    tokenizer = tiktoken.get_encoding(encoding)

    def count(s):
        return len(tokenizer.encode_ordinary(s))

    print(f"\n{encoding} | {len(rows)} distinct calls | hint {count(HINT)} input tokens")
    print(f"{'command text':<24} {'first':>6} {'total':>6}")
    for key in rows[0]:
        print(f"{key:<24} {count(rows[0][key]):>6} {sum(count(r[key]) for r in rows):>6}")
    git = sum(count(row["Git in repo"]) for row in rows)
    short = sum(count(row["verb ref path-alias"]) for row in rows)
    print(f"Output tokens saved vs Git: {git - short}")
    print(f"Hint input tokens if included on every call: {len(rows) * count(HINT)}")


if __name__ == "__main__":
    rows = list(examples())
    assert len({row["PowerShell"] for row in rows}) == len(rows)
    for key, value in rows[0].items():
        print(f"{key:<24} {value}")
    for encoding in ("o200k_base", "cl100k_base"):
        measure(rows, encoding)
