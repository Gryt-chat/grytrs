#!/usr/bin/env bash
# gryt update against the real releases API: both binaries built as 0.0.1, each updating a
# copy of itself. Same output and exit code, and both copies replaced by the same bytes.
set -uo pipefail
GO_CLI=${GO_CLI:?set GO_CLI to a packages/cli checkout}
OUT=${OUT:?set OUT to a scratch folder}
RS_SRC=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$OUT/update" && cd "$OUT/update" || exit 1
(cd "$GO_CLI" && go build -ldflags "-X main.version=0.0.1" -o "$OUT/update/go" ./cmd/gryt) || exit 1
(cd "$RS_SRC" && GRYT_VERSION=0.0.1 cargo build -q -p gryt-cli) || exit 1
cp "${CARGO_TARGET_DIR:-$RS_SRC/target}/debug/gryt" rs
fail=0
for args in "update --check" "update check" "update"; do
  for impl in go rs; do
    ./$impl $args >"$impl.out" 2>"$impl.err"; echo $? >"$impl.code"
  done
  for part in out err code; do diff -u "go.$part" "rs.$part" || fail=1; done
  echo "$args: $(head -1 rs.out)"
done
[ "$(shasum -a 256 <go)" = "$(shasum -a 256 <rs)" ] || { echo "the two updates wrote different binaries"; fail=1; }
exit $fail
