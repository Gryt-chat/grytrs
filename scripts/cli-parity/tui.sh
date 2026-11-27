#!/usr/bin/env bash
# Renders the same manager screens from the Go model and the Rust one and diffs the bytes,
# colour codes included. The Go half runs as a test copied into internal/app for the run.
set -uo pipefail
GO_CLI=${GO_CLI:?set GO_CLI to a packages/cli checkout}
OUT=${OUT:?set OUT to a scratch folder}
HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$OUT"
cp "$HERE/tui/zz_dump_test.go" "$GO_CLI/internal/app/"
trap 'rm -f "$GO_CLI/internal/app/zz_dump_test.go"' EXIT
(cd "$GO_CLI" && VIEW_DUMP="$OUT/go-views.txt" go test -count=1 -run TestZZDump ./internal/app >/dev/null) || exit 1
(cd "$HERE/../.." && VIEW_DUMP="$OUT/rs-views.txt" cargo test -q -p gryt-cli dump_views >/dev/null) || exit 1
diff "$OUT/go-views.txt" "$OUT/rs-views.txt" >"$OUT/views.diff" && echo "views match" || { cat -v "$OUT/views.diff" | head -60; exit 1; }
