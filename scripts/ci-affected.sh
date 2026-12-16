#!/usr/bin/env bash
# Prints the packages a change since $1 touches, plus everything that depends on them, or "all" when a file outside crates/ changed.
set -euo pipefail
files=$(git diff --name-only "$1" HEAD)
if grep -qvE '^crates/' <<<"$files"; then echo all; exit 0; fi
meta=$(cargo metadata --format-version 1 --no-deps --offline)
dirs=$(jq -r '(.workspace_root + "/") as $root | .packages[] | "\(.name) \(.manifest_path | ltrimstr($root) | rtrimstr("/Cargo.toml"))"' <<<"$meta")
edges=$(jq -r '.packages[] as $p | $p.dependencies[] | select(.path) | "\($p.name) \(.name)"' <<<"$meta")
affected=$(while read -r name dir; do grep -q "^$dir/" <<<"$files" && echo "$name"; done <<<"$dirs" || true)
while :; do
  more=$(while read -r from to; do grep -qx "$to" <<<"$affected" && ! grep -qx "$from" <<<"$affected" && echo "$from"; done <<<"$edges" | sort -u || true)
  [[ -z "$more" ]] && break
  affected=$(printf '%s\n%s\n' "$affected" "$more" | sed '/^$/d')
done
echo $affected
