#!/usr/bin/env bash
# The presets whose streams this change declares it changes, each declaration proven.
# Usage: declared-changes.sh <merge base> <head>
#        declared-changes.sh <previous tip> <merged commit> merged
# (in a checkout with both, for "merged" a full one; GH_TOKEN and GITHUB_REPOSITORY set). Prints the
# presets on one line.
# A declaration is a file under stream-changes/ ADDED by this change (files already on the
# base are history and grant nothing; edits and renames grant nothing), with the lines
#   presets: <preset> ...
#   quality-run: <id of the quality-gate run that measured the change>
#   measured: <the SHA that run measured>
# It holds only if every preset is ultrafast or superfast; the run is a bench-ab.yml run that concluded
# success with that SHA as AFTER, AB_SAME_STREAMS "false" and every declared preset in
# AB_GATE_PRESETS, and its gate-verdict job concluded success; what the gate ran (GATE_FILES and
# bench-ab.yml's gate jobs) is byte-equal at the run's commit and at the merge base; and the
# codec sources (crates/ and bench/drivers/) are the same at that SHA and at the head. For a merged
# change, whose branch may have been behind the previous tip, they must instead be what merging that
# SHA into the previous tip gives: the measured change and nothing else.
set -euo pipefail
base=$1 head=$2 mode=${3:-change}
case "$mode" in change | merged) ;; *) echo "::error::unknown mode '$mode'" >&2; exit 1 ;; esac
allowed=" ultrafast superfast "
GATE_FILES=(bench/ci/gate.py bench/ci/bdrate.py bench/ci/common.py bench/ci/clips.py bench/ci/clips.json bench/wp9.py
  .github/actions/bench-setup/action.yml)
# bench-ab.yml's gate and gate-verdict jobs at a commit (empty if the file has no such jobs).
gate_jobs() { git show "$1:.github/workflows/bench-ab.yml" 2>/dev/null | awk '/^  [A-Za-z0-9_-]+:/ { p = ($1 == "gate:" || $1 == "gate-verdict:") } p'; }
setting() { git show "$1:.github/workflows/bench-ab.yml" | sed -n "s/^  $2: *//p" | head -1 | tr -d '"'; }
presets=""
fail=0
# A merge needs the measured commit's history; comparing its files does not.
depth=(--depth 1)
[ "$mode" = change ] || depth=(--no-tags)
field() { sed -n "s/^$1:[[:space:]]*//p" "$2" | head -1; }
while IFS= read -r f; do
  case "$f" in "" | stream-changes/README.md) continue ;; esac
  bad=0
  d=$(mktemp)
  git show "$head:$f" > "$d"
  ps=$(field presets "$d") run=$(field quality-run "$d") sha=$(field measured "$d")
  for p in $ps; do
    case "$allowed" in *" $p "*) ;; *) echo "::error::$f: preset '$p' may not change streams; only$allowed may" >&2; bad=1 fail=1 ;; esac
  done
  if [ -z "$ps" ] || ! [[ "$run" =~ ^[0-9]+$ ]] || ! [[ "$sha" =~ ^[0-9a-f]{40}$ ]]; then
    echo "::error::$f needs 'presets:', 'quality-run:' (a run id) and 'measured:' (a full SHA)" >&2
    bad=1 fail=1
    continue
  fi
  [ "$bad" = 0 ] || continue
  # The run: a green bench-ab run (only it carries the quality gate) whose AFTER is the measured
  # SHA, read from the workflow at the run's commit.
  info=$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/$run" --jq '"\(.conclusion) \(.head_sha) \(.path)"') || info=""
  if [ -z "$info" ]; then
    echo "::error::$f: run $run cannot be read: GitHub has deleted it (runs go after the retention period) or did not answer; if it is gone, measure again and name the new run" >&2
    bad=1 fail=1
    continue
  fi
  read -r conclusion run_sha wf <<< "$info"
  if [ "$wf" != .github/workflows/bench-ab.yml ]; then
    echo "::error::$f: run $run is a run of ${wf:-nothing}; only a bench-ab.yml run carries the quality gate" >&2
    bad=1 fail=1
    continue
  fi
  git cat-file -e "$run_sha^{commit}" 2>/dev/null || git fetch -q --depth 1 origin "$run_sha" 2>/dev/null || true
  measured=$(setting "$run_sha" AFTER 2>/dev/null || true)
  if [ "$conclusion" != success ] || [ "$measured" != "$sha" ]; then
    echo "::error::$f: run $run concluded '$conclusion' measuring '${measured:-nothing}'; it must have concluded success measuring $sha" >&2
    bad=1 fail=1
    continue
  fi
  verdict=$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/$run/jobs?per_page=100" --jq '[.jobs[] | select(.name == "gate-verdict") | .conclusion] | join(" ")') || verdict=""
  if [ "$verdict" != success ]; then
    echo "::error::$f: run $run has no successful gate-verdict job (found '${verdict:-none}'): it did not pass the quality gate" >&2
    bad=1 fail=1
    continue
  fi
  gated=" $(setting "$run_sha" AB_GATE_PRESETS) "
  if [ "$(setting "$run_sha" AB_SAME_STREAMS)" != false ]; then
    echo "::error::$f: run $run did not measure a stream change (AB_SAME_STREAMS is not \"false\")" >&2
    bad=1 fail=1
    continue
  fi
  for p in $ps; do
    case "$gated" in *" $p "*) ;; *) echo "::error::$f: run $run gated${gated% } only, not $p" >&2; bad=1 fail=1 ;; esac
  done
  [ "$bad" = 0 ] || continue
  changed=$(git diff --name-only "$base" "$run_sha" -- "${GATE_FILES[@]}")
  if [ -n "$changed" ] || [ -z "$(gate_jobs "$base")" ] || [ "$(gate_jobs "$base")" != "$(gate_jobs "$run_sha")" ]; then
    echo "::error::$f: the gate that run $run ran is not the merge base's (bench-ab.yml's gate jobs or: ${changed:-none})" >&2
    bad=1 fail=1
    continue
  fi
  # A squash merge leaves the measured commit off the base branch; fetch it by SHA.
  git cat-file -e "$sha^{commit}" 2>/dev/null || git fetch -q "${depth[@]}" origin "$sha" 2>/dev/null || true
  if ! git cat-file -e "$sha^{commit}" 2>/dev/null; then
    echo "::error::$f: the measured commit $sha cannot be fetched" >&2
    bad=1 fail=1
    continue
  fi
  want=$sha
  if [ "$mode" = merged ]; then
    # Exit status 1 is a conflict somewhere: in the codec sources it leaves markers no head equals.
    status=0
    want=$(git merge-tree --write-tree --name-only "$base" "$sha" | head -1) || status=$?
    if [ "$status" -gt 1 ] || ! git cat-file -e "$want^{tree}" 2>/dev/null; then
      echo "::error::$f: the measured commit $sha cannot be merged into $base" >&2
      bad=1 fail=1
      continue
    fi
  fi
  if ! git diff --quiet "$want" "$head" -- crates bench/drivers; then
    echo "::error::$f: the codec sources changed after the measured commit $sha:" >&2
    git diff --name-only "$want" "$head" -- crates bench/drivers | head -10 >&2 || true
    bad=1 fail=1
    continue
  fi
  echo "$f: $ps, proven by run $run on $sha" >&2
  presets="$presets $ps"
done < <(git diff -M --diff-filter=A --name-only "$base...$head" -- stream-changes/)
[ "$fail" = 0 ] || exit 1
tr -s ' ' '\n' <<< "$presets" | sed '/^$/d' | sort -u | paste -sd ' ' -
