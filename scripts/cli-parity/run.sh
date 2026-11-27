#!/usr/bin/env bash
# Runs the Go gryt and the Rust one with the same arguments, each on its own copy of the
# same config folder, and diffs stdout, stderr, the exit code, the docker calls (fake/docker
# logs them) and the folder afterwards. A case's fourth field is exported before the run.
set -uo pipefail
GO_CLI=${GO_CLI:?set GO_CLI to a packages/cli checkout}
RS_BIN=${RS_BIN:?set RS_BIN to the Rust gryt binary}
OUT=${OUT:?set OUT to a scratch folder}
HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$OUT"
(cd "$GO_CLI" && go build -o "$OUT/gryt-go" ./cmd/gryt) || exit 1
source "$HERE/cases.sh"

fail=0
for c in "${CASES[@]}"; do
  IFS='|' read -r name setup args env <<<"$c"
  base=$OUT/cases/$name
  chmod -R u+w "$base" 2>/dev/null; rm -rf "$base" && mkdir -p "$base/fixture"
  [ "$setup" = - ] || (cd "$base/fixture" && eval "$setup") || { echo "setup failed: $name"; fail=1; continue; }
  for impl in go rs; do
    dir=$base/$impl
    cp -R "$base/fixture" "$dir"
    bin=$OUT/gryt-go; [ "$impl" = rs ] && bin=$RS_BIN
    rm -f "$base/$impl.docker.up"; : >"$base/$impl.docker"
    (export PATH="$HERE/fake:$PATH" FAKE_DOCKER_LOG="$base/$impl.docker"; eval "export ${env:-_=}"; eval "set -- $args"
      GRYT_CONFIG_DIR=$dir "$bin" "$@" >"$base/$impl.stdout" 2>"$base/$impl.stderr" < <(printf '%b' "${FAKE_STDIN:-}"); echo $? >"$base/$impl.code")
    perl -pi -e "s|\Q$dir\E|<cfg>|g" "$base/$impl.stdout" "$base/$impl.stderr" "$base/$impl.docker"
    python3 -I "$HERE/dump.py" "$dir" >"$base/$impl.tree"
  done
  ok=1
  for part in stdout stderr code docker tree; do
    diff -u "$base/go.$part" "$base/rs.$part" >"$base/$part.diff" || ok=0
  done
  if [ $ok = 1 ]; then echo "ok   $name"; else echo "DIFF $name"; cat "$base"/*.diff; fail=1; fi
done
exit $fail
