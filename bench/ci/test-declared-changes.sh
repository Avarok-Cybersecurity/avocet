#!/usr/bin/env bash
# Controls of bench/ci/declared-changes.sh: one declaration it must accept, and one per rule it
# must reject, each by that rule's own error and no other.
# Usage: test-declared-changes.sh   (in a full clone)
# The runs are real: bench-ab run 52000169485 (commit 43a0abd) passed the gate on ultrafast with
# AFTER 3e6a20d; bench.yml run 51824141567 measured fac0610; bench-ab run 51858688976 (commit
# 2934169) predates the gate. GitHub deletes runs after the retention period (90 days here), so
# their API answers are recorded in declared-changes-runs.json and a stand-in `gh` serves them; the
# commits are kept by the tags fixture/declared-changes/*. To pin another run: tag its commit and
# its AFTER there, and add to the file, under its id, "run" (conclusion, head_sha and path of
# `gh api repos/<repo>/actions/runs/<id>`) and "jobs" (name and conclusion of each of its jobs,
# from the same path with /jobs).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
GATED_RUN=52000169485 GATED_COMMIT=43a0abda62b4ebf9d596a11a89b2a7a6f5f905d6
GATED_AFTER=3e6a20d68de5f0ba1d0318a50cbd9b00b308c425
BENCH_RUN=51824141567 BENCH_SHA=fac06104e5400288172d5fb2be11f3d540d6f9ac
OLD_RUN=51858688976 OLD_COMMIT=2934169aa9d90d5d38a50b09957fc520f71f5f0a
git fetch -q origin "$GATED_COMMIT" "$GATED_AFTER" "$OLD_COMMIT" "$BENCH_SHA"
OLD_AFTER=$(git show "$OLD_COMMIT:.github/workflows/bench-ab.yml" | sed -n 's/^  AFTER: *//p')
git fetch -q origin "$OLD_AFTER"
tmp=$(mktemp -d)
trap 'git worktree remove --force "$tmp/w" >/dev/null 2>&1 || true; rm -rf "$tmp"' EXIT
export GITHUB_REPOSITORY=recorded/runs RUNS="$here/declared-changes-runs.json"
mkdir "$tmp/bin"
cat > "$tmp/bin/gh" << 'STUB'
#!/usr/bin/env bash
# gh api repos/<owner>/<repo>/actions/runs/<id>[/jobs?...] --jq <filter>
set -euo pipefail
[ "$1" = api ] && [ "$3" = --jq ] || { echo "stand-in gh: unexpected call: $*" >&2; exit 1; }
path=${2#*/actions/runs/}
part=run
case "$path" in */jobs*) part=jobs ;; esac
jq -e --arg id "${path%%/*}" 'has($id)' "$RUNS" > /dev/null || { echo "stand-in gh: no recorded run ${path%%/*}" >&2; exit 1; }
jq -er --arg id "${path%%/*}" --arg part "$part" '.[$id][$part]' "$RUNS" | jq -r "$4"
STUB
chmod +x "$tmp/bin/gh"
PATH="$tmp/bin:$PATH"
commit() { git -C "$tmp/w" -c user.name=control -c user.email=control@invalid -c commit.gpgsign=false commit --allow-empty -qm "$1"; git -C "$tmp/w" rev-parse HEAD; }

# A base, and a head on it with the measured commit's codec sources and one declaration.
case_of() { # <base> <presets> <run> <measured>
  git worktree remove --force "$tmp/w" >/dev/null 2>&1 || true
  git worktree add -q --detach "$tmp/w" "$1"
  git -C "$tmp/w" checkout -q "$4" -- crates bench/drivers
  mkdir -p "$tmp/w/stream-changes"
  printf 'presets: %s\nquality-run: %s\nmeasured: %s\n' "$2" "$3" "$4" > "$tmp/w/stream-changes/control.md"
  git -C "$tmp/w" add -A crates bench/drivers stream-changes/control.md
  commit control
}

edited_base() {
  git worktree remove --force "$tmp/w" >/dev/null 2>&1 || true
  git worktree add -q --detach "$tmp/w" "$GATED_COMMIT"
  echo "# edited" >> "$tmp/w/bench/ci/gate.py"
  git -C "$tmp/w" add bench/ci/gate.py
  commit "edited gate"
}

fails=0
expect() { # <name> <base> <head> <"ok: presets" | error text> [merged]
  local out code=0
  out=$("$here/declared-changes.sh" "$2" "$3" "${@:5}" 2>&1) || code=$?
  local errors
  errors=$(grep -c '::error::' <<< "$out" || true)
  case "$4" in
    ok:*) if [ "$code" = 0 ] && [ "$(tail -1 <<< "$out")" = "${4#ok: }" ]; then echo "pass: $1"; return; fi ;;
    *) if [ "$code" != 0 ] && [ "$errors" = 1 ] && grep -qF -- "$4" <<< "$out"; then echo "pass: $1"; return; fi ;;
  esac
  echo "FAIL: $1 (exit $code, $errors errors, wanted '$4'):"; echo "$out"; fails=1
}

head=$(case_of "$GATED_COMMIT" ultrafast "$GATED_RUN" "$GATED_AFTER")
expect "a run gated on the declared preset is accepted" "$GATED_COMMIT" "$head" "ok: ultrafast"
head=$(case_of "$GATED_COMMIT" veryfast "$GATED_RUN" "$GATED_AFTER")
expect "a preset other than ultrafast and superfast" "$GATED_COMMIT" "$head" "preset 'veryfast' may not change streams"
head=$(case_of "$GATED_COMMIT" ultrafast "$BENCH_RUN" "$BENCH_SHA")
expect "a bench.yml run" "$GATED_COMMIT" "$head" "only a bench-ab.yml run carries the quality gate"
head=$(case_of "$GATED_COMMIT" ultrafast "$OLD_RUN" "$OLD_AFTER")
expect "a bench-ab run from before the gate" "$GATED_COMMIT" "$head" "has no successful gate-verdict job"
head=$(case_of "$GATED_COMMIT" superfast "$GATED_RUN" "$GATED_AFTER")
expect "a run gated on another preset" "$GATED_COMMIT" "$head" "gated ultrafast only, not superfast"
head=$(case_of "$GATED_COMMIT" ultrafast 1 "$GATED_AFTER")
expect "a run GitHub no longer has" "$GATED_COMMIT" "$head" "run 1 cannot be read"
base=$(edited_base)
head=$(case_of "$base" ultrafast "$GATED_RUN" "$GATED_AFTER")
expect "a gate that is not the merge base's" "$base" "$head" "is not the merge base's"

# After the merge. The base has moved since the measured commit left it: pmb.rs differs between their
# merge base and GATED_COMMIT.
squash() { # [<file> <commit>]: the measured change merged into the base, that file then taken from the commit
  case_of "$GATED_COMMIT" ultrafast "$GATED_RUN" "$GATED_AFTER" > /dev/null
  git -C "$tmp/w" checkout -q "$(git merge-tree --write-tree "$GATED_COMMIT" "$GATED_AFTER" | head -1)" -- crates bench/drivers
  [ $# = 0 ] || git -C "$tmp/w" checkout -q "$2" -- "$1"
  commit squash
}
pmb=crates/avocet-core/src/analysis/pmb.rs presets_rs=crates/avocet-core/src/params/presets.rs
head=$(squash)
expect "merged behind the tip, the measured change alone" "$GATED_COMMIT" "$head" "ok: ultrafast" merged
expect "the same commit judged as a change" "$GATED_COMMIT" "$head" "the codec sources changed after"
head=$(squash "$pmb" "$GATED_AFTER")
expect "merged, undoing what main had gained" "$GATED_COMMIT" "$head" "the codec sources changed after" merged
head=$(squash "$presets_rs" "$GATED_COMMIT")
expect "merged, part of the measured change missing" "$GATED_COMMIT" "$head" "the codec sources changed after" merged
head=$(squash "$presets_rs" "$OLD_AFTER")
expect "merged, a codec file that was not measured" "$GATED_COMMIT" "$head" "the codec sources changed after" merged
expect "an unknown mode" "$GATED_COMMIT" "$head" "unknown mode" squashed
exit $fails
