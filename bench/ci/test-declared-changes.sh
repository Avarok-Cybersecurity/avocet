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

# The codec sources of the measured commit merged into the base.
merged() { git merge-tree --write-tree --no-messages "$1" "$2" | head -1 || true; }

# A base, and a head on it with the measured commit merged in and one declaration.
case_of() { # <base> <presets> <run> <measured>
  git worktree remove --force "$tmp/w" >/dev/null 2>&1 || true
  git worktree add -q --detach "$tmp/w" "$1"
  git -C "$tmp/w" checkout -q "$(merged "$1" "$4")" -- crates bench/drivers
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
expect() { # <name> <base> <head> <"ok: presets" | error text>
  local out code=0
  out=$("$here/declared-changes.sh" "$2" "$3" 2>&1) || code=$?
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
head=$(case_of "$GATED_COMMIT" faster "$GATED_RUN" "$GATED_AFTER")
expect "a preset other than ultrafast, superfast and veryfast" "$GATED_COMMIT" "$head" "preset 'faster' may not change streams"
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

# The codec sources. The base has moved since the measured commit left it: pmb.rs is not the same at
# GATED_COMMIT and at the commit where the two part.
pmb=crates/avocet-core/src/analysis/pmb.rs presets_rs=crates/avocet-core/src/params/presets.rs
with() { # <base> <file> <commit>: the accepted head on that base, with that file as in the commit
  case_of "$1" ultrafast "$GATED_RUN" "$GATED_AFTER" > /dev/null
  git -C "$tmp/w" checkout -q "$3" -- "$2"
  commit altered
}
on_base() { # <file> <sed script>: GATED_COMMIT with that file edited, or made if it has none
  git worktree remove --force "$tmp/w" >/dev/null 2>&1 || true
  git worktree add -q --detach "$tmp/w" "$GATED_COMMIT"
  [ -e "$tmp/w/$1" ] || echo new > "$tmp/w/$1"
  sed "$2" "$tmp/w/$1" > "$tmp/new"
  cp "$tmp/new" "$tmp/w/$1"
  git -C "$tmp/w" add "$1"
  commit moved
}
not="the codec sources are not the measured commit"
expect "what the base had gained is lost" "$GATED_COMMIT" "$(with "$GATED_COMMIT" "$pmb" "$GATED_AFTER")" "$not"
expect "part of the measured change is missing" "$GATED_COMMIT" "$(with "$GATED_COMMIT" "$presets_rs" "$GATED_COMMIT")" "$not"
expect "a codec file that was not measured" "$GATED_COMMIT" "$(with "$GATED_COMMIT" "$presets_rs" "$OLD_AFTER")" "$not"
base=$(on_base "$pmb" '1s,^,// moved again: ,')
expect "the base gained a codec change since, taken in whole" "$base" "$(case_of "$base" ultrafast "$GATED_RUN" "$GATED_AFTER")" "ok: ultrafast"
base=$(on_base "$presets_rs" 's/Preset::Superfast, CABAC, 1,/Preset::Superfast, CABAC, 2,/')
git merge-tree --write-tree --no-messages "$base" "$GATED_AFTER" > /dev/null && { echo "FAIL: the conflict's fixture merges cleanly"; fails=1; }
expect "a conflict resolved to the measured file" "$base" "$(with "$base" "$presets_rs" "$GATED_AFTER")" "$not"
base=$(on_base stream-changes/other.md 's/new/presets: superfast/')
expect "another stream change declared since" "$base" "$(case_of "$base" ultrafast "$GATED_RUN" "$GATED_AFTER")" "streams changed on the base after"
base=$(on_base stream-changes/README.md '1s/$/ (edited)/')
expect "only the declarations' README changed since" "$base" "$(case_of "$base" ultrafast "$GATED_RUN" "$GATED_AFTER")" "ok: ultrafast"

# The kind of verdict. No recorded run has AB_GATE_KIND, so these are GATED_COMMIT with it set, served
# as runs of their own; each is also the base, whose gate then is the run's.
run_of() { # <id> <kind> <BEFORE>: a run that held ultrafast to that verdict, compared with that commit
  git worktree remove --force "$tmp/w" >/dev/null 2>&1 || true
  git worktree add -q --detach "$tmp/w" "$GATED_COMMIT"
  sed -i.bak -e "s/^  AB_GATE_PRESETS:.*/&\\n  AB_GATE_KIND: \"$2\"/" -e "s/^  BEFORE:.*/  BEFORE: $3/" "$tmp/w/.github/workflows/bench-ab.yml"
  git -C "$tmp/w" add .github/workflows/bench-ab.yml
  local made
  made=$(commit "run $1")
  jq --arg id "$1" --arg sha "$made" --arg from "$GATED_RUN" '.[$id] = .[$from] | .[$id].run.head_sha = $sha' "$RUNS" > "$tmp/runs.json"
  mv "$tmp/runs.json" "$tmp/kinds.json"
  RUNS="$tmp/kinds.json"
  echo "$made" > "$tmp/made"
}
kind_case() { # <base> <run id> [<kind>]
  case_of "$1" ultrafast "$2" "$GATED_AFTER" > /dev/null
  [ $# = 2 ] || echo "kind: $3" >> "$tmp/w/stream-changes/control.md"
  git -C "$tmp/w" add stream-changes/control.md
  commit "kind"
}
run_of 1001 improvement "$(git merge-base "$GATED_COMMIT" "$GATED_AFTER")"
base=$(cat "$tmp/made")
expect "an improvement run declared as one" "$base" "$(kind_case "$base" 1001 improvement)" "ok: ultrafast"
expect "an improvement run declared without a kind" "$base" "$(kind_case "$base" 1001)" "declared as trade, but run 1001 held it to the verdict 'improvement'"
expect "an unknown kind" "$base" "$(kind_case "$base" 1001 better)" "kind 'better' is neither trade nor improvement"
expect "a run from before the kinds declared as an improvement" "$GATED_COMMIT" "$(kind_case "$GATED_COMMIT" "$GATED_RUN" improvement)" \
  "declared as improvement, but run $GATED_RUN held it to the verdict 'trade'"
retimed() { # <base> <file> <sed expression>: the base with that file edited
  git worktree remove --force "$tmp/w" >/dev/null 2>&1 || true
  git worktree add -q --detach "$tmp/w" "$1"
  sed -i.bak "$3" "$tmp/w/$2"
  git -C "$tmp/w" add "$2"
  commit retimed
}
for edit in 'bench/ci/ab.py 1s/$/ /' '.github/workflows/bench-ab.yml s/--rounds/--rounds  /'; do
  moved=$(retimed "$base" "${edit%% *}" "${edit#* }")
  expect "an improvement timed by another ${edit%% *}" "$moved" "$(kind_case "$moved" 1001 improvement)" "is not the merge base's"
done
run_of 1002 improvement "$GATED_COMMIT"
base=$(cat "$tmp/made")
expect "an improvement over another build than it was made on" "$base" "$(kind_case "$base" 1002 improvement)" "but the measured change was built on"
exit $fails
