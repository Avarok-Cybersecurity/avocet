#!/usr/bin/env bash
# The presets whose streams this change declares it changes, each declaration proven.
# Usage: declared-changes.sh <merge base> <head>   (in a checkout with both; GH_TOKEN and
# GITHUB_REPOSITORY set). Prints the presets on one line.
# A declaration is a file under stream-changes/ ADDED by this change (files already on the
# base are history and grant nothing; edits and renames grant nothing), with the lines
#   presets: <preset> ...
#   quality-run: <id of the quality-gate run that measured the change>
#   measured: <the SHA that run measured>
# It holds only if that run (bench.yml, or bench-ab.yml with that SHA as AFTER) concluded
# success on that SHA, and the codec sources (crates/ and bench/drivers/) are the same at that
# SHA and at the head.
set -euo pipefail
base=$1 head=$2
known=" ultrafast superfast veryfast faster fast medium slow slower veryslow placebo "
presets=""
fail=0
field() { sed -n "s/^$1:[[:space:]]*//p" "$2" | head -1; }
while IFS= read -r f; do
  case "$f" in "" | stream-changes/README.md) continue ;; esac
  d=$(mktemp)
  git show "$head:$f" > "$d"
  ps=$(field presets "$d") run=$(field quality-run "$d") sha=$(field measured "$d")
  for p in $ps; do
    case "$known" in *" $p "*) ;; *) echo "::error::$f: unknown preset '$p'" >&2; fail=1 ;; esac
  done
  if [ -z "$ps" ] || ! [[ "$run" =~ ^[0-9]+$ ]] || ! [[ "$sha" =~ ^[0-9a-f]{40}$ ]]; then
    echo "::error::$f needs 'presets:', 'quality-run:' (a run id) and 'measured:' (a full SHA)" >&2
    fail=1
    continue
  fi
  # The run: green, of a quality-gate workflow, on the measured SHA (bench-ab measures the
  # AFTER its branch names, so for it the SHA is read from the workflow at the run's commit).
  info=$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/$run" --jq '"\(.conclusion) \(.head_sha) \(.path)"') || info="missing - -"
  read -r conclusion run_sha wf <<< "$info"
  case "$wf" in
    .github/workflows/bench.yml) measured=$run_sha ;;
    .github/workflows/bench-ab.yml)
      measured=$(gh api "repos/$GITHUB_REPOSITORY/contents/$wf?ref=$run_sha" --jq .content | base64 -d | sed -n 's/^  AFTER: *//p') ;;
    *) measured="" ;;
  esac
  if [ "$conclusion" != success ] || [ "$measured" != "$sha" ]; then
    echo "::error::$f: run $run ($wf) concluded '$conclusion' measuring '${measured:-nothing}'; it must be a bench or bench-ab run that concluded success measuring $sha" >&2
    fail=1
    continue
  fi
  # A squash merge leaves the measured commit off the base branch; fetch it by SHA.
  git cat-file -e "$sha^{commit}" 2>/dev/null || git fetch -q --depth 1 origin "$sha" 2>/dev/null || true
  if ! git cat-file -e "$sha^{commit}" 2>/dev/null; then
    echo "::error::$f: the measured commit $sha cannot be fetched" >&2
    fail=1
    continue
  fi
  if ! git diff --quiet "$sha" "$head" -- crates bench/drivers; then
    echo "::error::$f: the codec sources changed after the measured commit $sha:" >&2
    git diff --name-only "$sha" "$head" -- crates bench/drivers | head -10 >&2 || true
    fail=1
    continue
  fi
  echo "$f: $ps, proven by run $run on $sha" >&2
  presets="$presets $ps"
done < <(git diff -M --diff-filter=A --name-only "$base...$head" -- stream-changes/)
[ "$fail" = 0 ] || exit 1
tr -s ' ' '\n' <<< "$presets" | sed '/^$/d' | sort -u | paste -sd ' ' -
