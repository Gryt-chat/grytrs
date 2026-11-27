#!/usr/bin/env bash
# Renders the same manager screens from the Go model and the Rust one and diffs the bytes,
# colour codes included, then drives both managers in a pty and diffs their docker calls.
set -uo pipefail
GO_CLI=${GO_CLI:?set GO_CLI to a packages/cli checkout}
OUT=${OUT:?set OUT to a scratch folder}
HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$OUT/parity" "$OUT/views-root"
export VIEW_ROOT=$OUT/views-root
cp "$HERE/tui/zz_dump_test.go" "$GO_CLI/internal/app/"
trap 'rm -f "$GO_CLI/internal/app/zz_dump_test.go"' EXIT
(cd "$GO_CLI" && go build -o "$OUT/parity/gryt-go" ./cmd/gryt && VIEW_DUMP="$OUT/go-views.txt" go test -count=1 -run TestZZDump ./internal/app >/dev/null) || exit 1
(cd "$HERE/../.." && VIEW_DUMP="$OUT/rs-views.txt" cargo test -q -p gryt-cli dump_views >/dev/null) || exit 1
perl -pi -e "s{views-root/[gr]\\d+}{views-root/N}g" "$OUT/go-views.txt" "$OUT/rs-views.txt"
diff "$OUT/go-views.txt" "$OUT/rs-views.txt" >"$OUT/views.diff" && echo "views match" || { cat -v "$OUT/views.diff" | head -60; exit 1; }

# The keys: both managers on a fresh server, the same keypresses, the same docker calls.
for impl in go rs; do
  bin=$OUT/parity/gryt-go; [ "$impl" = rs ] && bin=${RS_BIN:?set RS_BIN to the Rust gryt binary}
  cfg=$OUT/tui-$impl; rm -rf "$cfg"; mkdir -p "$cfg"; : >"$cfg.log"
  GRYT_CONFIG_DIR=$cfg "$bin" create --name Smoke --port 5274 --yes >/dev/null
  python3 -I "$HERE/tui-keys.py" "$bin" "$cfg" "$cfg.log" || { echo "$impl manager exited non-zero"; exit 1; }
  perl -pi -e "s|\Q$cfg\E|<cfg>|g" "$cfg.log"
done
# The status poll runs on a timer, so how many polls land in the run is left out.
diff <(grep -v "State.Running" "$OUT/tui-go.log") <(grep -v "State.Running" "$OUT/tui-rs.log") && echo "docker calls match"

# The wizard: make a server with n, then save it again through e; the files must match.
keys='[(b"", 1.5), (b"n", 0.5), (b"Wiz", 0.3)] + [(b"\r", 0.3)] * 7 + [(b"", 1.5), (b"e", 0.5)] + [(b"\r", 0.3)] * 7 + [(b"", 1.5), (b"q", 1.0)]'
for impl in go rs; do
  bin=$OUT/parity/gryt-go; [ "$impl" = rs ] && bin=$RS_BIN
  cfg=$OUT/wizard-$impl; rm -rf "$cfg"; mkdir -p "$cfg"
  python3 -I "$HERE/tui-keys.py" "$bin" "$cfg" "$cfg.log" "$keys" || { echo "$impl manager exited non-zero"; exit 1; }
  python3 -I "$HERE/dump.py" "$cfg" >"$cfg.tree"
done
diff "$OUT/wizard-go.tree" "$OUT/wizard-rs.tree" && echo "wizard files match"
