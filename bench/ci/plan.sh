#!/usr/bin/env bash
# The bench workflow's plan job (docs/design/22-ci-bench.md): suites, rounds, clips and the clip
# groups that become job matrices, written to $GITHUB_OUTPUT. Push runs take the dispatch
# defaults; SMOKE=true means one round and one clip per group (smoke in bench/ci/clips.json), to check the workflow itself.
set -euo pipefail
suites=${IN_SUITES:-hull-1t,hull-wasm,mt}
rounds=${IN_ROUNDS:-5}
clips=$(python3 bench/ci/clips.py ids)
if [ "$SMOKE" = true ]; then rounds=1; clips=$(python3 bench/ci/clips.py smoke-ids); fi
case "$rounds" in ''|*[!0-9]*) echo "rounds must be a number" >&2; exit 1 ;; esac
{
  echo "suites=$suites"; echo "rounds=$rounds"; echo "clips=$clips"
  echo "groups=$(python3 bench/ci/clips.py groups "$clips")"
  echo "wasm_groups=$(python3 bench/ci/clips.py wasm-groups "$clips")"
} | tee -a "$GITHUB_OUTPUT"
