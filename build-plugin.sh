#!/usr/bin/env bash
# Stage the native Linux Codex plugin in this checkout's local marketplace.
set -euo pipefail
cd -- "$(dirname -- "$0")"

flags=(--release --locked --no-default-features --target-dir target)
cargo build "${flags[@]}"
cargo test "${flags[@]}"

plugin=codex/plugins/supertoken-hooks
install -Dm755 target/release/st "$plugin/bin/st"
install -Dm644 skills/supertoken-hooks/SKILL.md "$plugin/skills/supertoken-hooks/SKILL.md"
printf 'Local Codex marketplace ready at %s/codex\n' "$PWD"
