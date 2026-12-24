#!/usr/bin/env bash
# First publish of a brand-new package from CI, then trusted publishing (OIDC) for every release
# after it. Copy to .github/scripts/registry-bootstrap.sh; release.yml calls it.
#
#   probe crates <crate>...            -> GITHUB_OUTPUT bootstrap=true|false   (no secret)
#   probe npm <package>                -> GITHUB_OUTPUT bootstrap=true|false   (no secret)
#   bootstrap-crates <crate>...        publish missing versions in the given (dependency) order,
#                                      then create + verify one trusted-publishing config per crate
#   bootstrap-npm <package> <tarball>  publish the tested tarball, wait until it is `latest`
#
# Pure decisions are the functions above the I/O line; tests source this file and replace only
# `http_get` (the single network read). Tokens arrive in environment variables, never as
# arguments, and are passed to curl on stdin so they never appear in a process list.
set -euo pipefail

readonly CRATES_API=https://crates.io/api/v1
readonly NPM_REGISTRY=https://registry.npmjs.org
readonly USER_AGENT="registry-bootstrap (github actions; ${GITHUB_REPOSITORY:-local})"
readonly NPM_POLL_ATTEMPTS=40
readonly NPM_POLL_SECONDS=15

die() { printf '::error::%s\n' "$*" >&2; exit 1; }

# ---- pure decisions ------------------------------------------------------------------------

# HTTP status of a "does this package exist" read -> present | missing. Anything else (429, 5xx,
# a network failure reported as 000) is NOT evidence of absence: refuse rather than guess.
classify_status() {
  case "$1" in
    200) echo present ;;
    404) echo missing ;;
    *) return 1 ;;
  esac
}

# Statuses of every package -> bootstrap (at least one missing) | skip (all present).
plan() {
  [ "$#" -gt 0 ] || return 1
  local s verdict=skip
  for s in "$@"; do
    case "$s" in
      present) ;;
      missing) verdict=bootstrap ;;
      *) return 1 ;;
    esac
  done
  echo "$verdict"
}

# Fails closed, naming the secret, when the bootstrap job runs without its token.
require_token() {
  local value="$1" name="$2"
  [ -n "$value" ] && return 0
  die "${name} is not set. A brand-new package needs it for its first publish; see the refresh skill's references/owner-setup.md. Nothing was published."
}

# owner/repo/.github/workflows/release.yml@refs/tags/v1 -> release.yml
workflow_file_from_ref() {
  local path="${1%%@*}"
  [ -n "$path" ] && [ "$path" != "$1" ] || return 1
  echo "${path##*/}"
}

crates_config_body() {
  jq -cn --arg c "$1" --arg o "$2" --arg r "$3" --arg w "$4" --arg e "$5" \
    '{github_config:{crate:$c,repository_owner:$o,repository_name:$r,workflow_filename:$w,environment:$e}}'
}

# Does a github_configs listing hold a config for exactly this crate/repo/workflow/environment?
crates_config_matches() {
  jq -e --arg c "$2" --arg o "$3" --arg r "$4" --arg w "$5" --arg e "$6" \
    '[.github_configs[]? | select(.crate==$c and (.repository_owner|ascii_downcase)==($o|ascii_downcase)
       and (.repository_name|ascii_downcase)==($r|ascii_downcase) and .workflow_filename==$w and .environment==$e)] | length > 0' \
    <<<"$1" >/dev/null
}

npm_has_version() { jq -e --arg v "$2" '.versions | has($v)' <<<"$1" >/dev/null; }

npm_latest_is() { jq -e --arg v "$2" '.["dist-tags"].latest == $v' <<<"$1" >/dev/null; }

npm_path() { local p="$1"; echo "${p/\//%2f}"; }

# ---- I/O -----------------------------------------------------------------------------------

# http_get <url> <body-file> [token] -> prints the status code. The token, when given, goes to
# curl as a config line on stdin.
http_get() {
  local url="$1" out="$2" token="${3:-}"
  if [ -n "$token" ]; then
    printf 'header = "Authorization: %s"\n' "$token" |
      curl -sS -K - -A "$USER_AGENT" -o "$out" -w '%{http_code}' "$url" || echo 000
  else
    curl -sS -A "$USER_AGENT" -o "$out" -w '%{http_code}' "$url" || echo 000
  fi
}

crates_post_config() {
  local token="$1" body="$2" out="$3"
  printf 'header = "Authorization: %s"\n' "$token" |
    curl -sS -K - -A "$USER_AGENT" -H 'Content-Type: application/json' -X POST \
      --data-binary "$body" -o "$out" -w '%{http_code}' "$CRATES_API/trusted_publishing/github_configs" || echo 000
}

status_of() {
  local url="$1" body code
  body=$(mktemp)
  code=$(http_get "$url" "$body")
  rm -f "$body"
  classify_status "$code" || die "could not tell whether ${url} exists (HTTP ${code}); refusing to guess"
}

probe() {
  local kind="$1"; shift
  [ "$#" -gt 0 ] || die "probe ${kind}: no package names given"
  local name url s statuses=() verdict
  for name in "$@"; do
    case "$kind" in
      crates) url="$CRATES_API/crates/$name" ;;
      npm) url="$NPM_REGISTRY/$(npm_path "$name")" ;;
      *) die "probe: unknown registry '${kind}' (crates | npm)" ;;
    esac
    s=$(status_of "$url") || exit 1
    statuses+=("$s")
    echo "${kind} ${name}: ${s}"
  done
  verdict=$(plan "${statuses[@]}")
  [ "$verdict" = bootstrap ] && echo "::notice::a package is not on ${kind} yet; the bootstrap job will publish it"
  echo "bootstrap=$([ "$verdict" = bootstrap ] && echo true || echo false)" >>"${GITHUB_OUTPUT:?}"
}

bootstrap_crates() {
  [ "$#" -gt 0 ] || die "bootstrap-crates: no crates given"
  local token="${CRATES_BOOTSTRAP_TOKEN:-}"
  require_token "$token" CRATES_BOOTSTRAP_TOKEN
  echo "::add-mask::${token}"
  local version="${VERSION:?VERSION is required}" env_name="${TP_ENVIRONMENT:?TP_ENVIRONMENT is required}"
  local repo="${GITHUB_REPOSITORY:?}" workflow
  workflow=$(workflow_file_from_ref "${GITHUB_WORKFLOW_REF:?}") || die "cannot read the workflow file from GITHUB_WORKFLOW_REF"
  local owner="${repo%%/*}" name="${repo#*/}" crate tmp code s
  tmp=$(mktemp)
  for crate in "$@"; do
    s=$(status_of "$CRATES_API/crates/$crate/$version") || exit 1
    if [ "$s" = present ]; then
      echo "::notice::${crate} ${version} is already on crates.io; not publishing it again"
    else
      CARGO_REGISTRY_TOKEN="$token" cargo publish --locked -p "$crate"
    fi
  done
  for crate in "$@"; do
    code=$(http_get "$CRATES_API/trusted_publishing/github_configs?crate=$crate" "$tmp" "$token")
    [ "$code" = 200 ] || die "listing trusted-publishing configs for ${crate} returned HTTP ${code} (token needs the trusted-publishing scope)"
    if ! crates_config_matches "$(cat "$tmp")" "$crate" "$owner" "$name" "$workflow" "$env_name"; then
      code=$(crates_post_config "$token" "$(crates_config_body "$crate" "$owner" "$name" "$workflow" "$env_name")" "$tmp")
      [ "$code" = 200 ] || [ "$code" = 201 ] || die "creating the trusted-publishing config for ${crate} returned HTTP ${code}: $(cat "$tmp")"
      code=$(http_get "$CRATES_API/trusted_publishing/github_configs?crate=$crate" "$tmp" "$token")
      if [ "$code" != 200 ] || ! crates_config_matches "$(cat "$tmp")" "$crate" "$owner" "$name" "$workflow" "$env_name"; then
        die "the trusted-publishing config for ${crate} did not read back"
      fi
    fi
    echo "${crate}: trusted publishing → ${repo} ${workflow} environment ${env_name}"
  done
  rm -f "$tmp"
}

bootstrap_npm() {
  local pkg="${1:?bootstrap-npm <package> <tarball>}" tarball="${2:?bootstrap-npm <package> <tarball>}"
  local token="${NPM_BOOTSTRAP_TOKEN:-}"
  require_token "$token" NPM_BOOTSTRAP_TOKEN
  echo "::add-mask::${token}"
  local version="${VERSION:?VERSION is required}" env_name="${TP_ENVIRONMENT:?TP_ENVIRONMENT is required}"
  local repo="${GITHUB_REPOSITORY:?}" workflow npmrc tmp i
  workflow=$(workflow_file_from_ref "${GITHUB_WORKFLOW_REF:?}") || die "cannot read the workflow file from GITHUB_WORKFLOW_REF"
  [ -f "$tarball" ] || die "tarball ${tarball} not found"
  tmp=$(mktemp)
  if [ "$(http_get "$NPM_REGISTRY/$(npm_path "$pkg")" "$tmp")" = 200 ] && npm_has_version "$(cat "$tmp")" "$version"; then
    echo "::notice::${pkg}@${version} is already on npm; not publishing it again"
  else
    # npm expands ${NODE_AUTH_TOKEN} itself; the value is never written to disk.
    npmrc=$(mktemp)
    # shellcheck disable=SC2016
    printf '//registry.npmjs.org/:_authToken=${NODE_AUTH_TOKEN}\n' >"$npmrc"
    NODE_AUTH_TOKEN="$token" NPM_CONFIG_USERCONFIG="$npmrc" npm publish "$tarball" --access public --provenance
    rm -f "$npmrc"
  fi
  for ((i = 1; i <= NPM_POLL_ATTEMPTS; i++)); do
    if [ "$(http_get "$NPM_REGISTRY/$(npm_path "$pkg")" "$tmp")" = 200 ] && npm_latest_is "$(cat "$tmp")" "$version"; then
      break
    fi
    [ "$i" -lt "$NPM_POLL_ATTEMPTS" ] || die "${pkg}@${version} never became dist-tags.latest"
    sleep "$NPM_POLL_SECONDS"
  done
  rm -f "$tmp"
  echo "${pkg}@${version} is live as latest"
  # npm refuses trusted-publisher changes from any token that can publish unattended (bypass-2FA
  # granular tokens lost that right on 2026-07-31), so the one remaining step is the owner's.
  local cmd="npx -y npm@11.21.2 trust github ${pkg} --file ${workflow} --repo ${repo} --env ${env_name} --allow-publish -y"
  {
    echo "### ${pkg}@${version} published — one owner step left"
    echo "Run once, approving with your passkey, so the next release can use trusted publishing:"
    echo '```sh'; echo "$cmd"; echo "npx -y npm@11.21.2 trust list ${pkg}"; echo '```'
  } >>"${GITHUB_STEP_SUMMARY:-/dev/null}"
  die "${pkg}@${version} is published, but trusted publishing is not configured yet. Owner: ${cmd}"
}

main() {
  local cmd="${1:-}"; shift || true
  case "$cmd" in
    probe) probe "$@" ;;
    bootstrap-crates) bootstrap_crates "$@" ;;
    bootstrap-npm) bootstrap_npm "$@" ;;
    *) die "usage: registry-bootstrap.sh probe <crates|npm> <name>... | bootstrap-crates <crate>... | bootstrap-npm <package> <tarball>" ;;
  esac
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then main "$@"; fi
