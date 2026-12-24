#!/usr/bin/env bash
# Tests for registry-bootstrap.sh. Usage: registry-bootstrap.test.sh <path-to-registry-bootstrap.sh>
# No network: the only replaced functions are the I/O edges (http_get, crates_post_config) and the
# cargo/npm binaries, so every decision runs as production code. Exit 0 only if all pass.
set -uo pipefail
SUT="${1:?usage: registry-bootstrap.test.sh <path-to-registry-bootstrap.sh>}"
pass=0 fail=0
ok() { pass=$((pass + 1)); printf '  ok    %s\n' "$1"; }
bad() { fail=$((fail + 1)); printf '  FAIL  %s\n' "$1"; }
expect() { if [ "$2" = "$3" ]; then ok "$1"; else bad "$1 (expected '$3', got '$2')"; fi; }
expect_fail() { if (eval "$2") >/dev/null 2>&1; then bad "$1 (succeeded)"; else ok "$1"; fi; }

# shellcheck source=/dev/null
source "$SUT"
set +e

list="https://crates.io/api/v1/trusted_publishing/github_configs?crate="
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
export GITHUB_REPOSITORY=Avarok-Cybersecurity/example
export GITHUB_WORKFLOW_REF=Avarok-Cybersecurity/example/.github/workflows/release.yml@refs/tags/v1.0.0
export VERSION=1.0.0 TP_ENVIRONMENT=crates-io

# Fake registry: FAKE_<key>=<status> decides each URL; bodies live in files so that a POST made
# inside a command substitution (as production code does) is visible to the next read.
key() { echo "$1" | tr -c 'A-Za-z0-9\n' '_'; }
http_get() {
  local k; k=$(key "$1")
  local code_var="FAKE_${k}"
  echo "GET $1 auth=$([ -n "${3:-}" ] && echo yes || echo no)" >>"$WORK/calls"
  if [ -f "$WORK/body_$k" ]; then cp "$WORK/body_$k" "$2"; else : >"$2"; fi
  echo "${!code_var:-404}"
}
# A POST stores the config so the next listing returns it, unless FAKE_POST_DROPS is set.
crates_post_config() {
  echo "POST config $2" >>"$WORK/calls"
  local c; c=$(jq -r .github_config.crate <<<"$2")
  [ -n "${FAKE_POST_DROPS:-}" ] || set_body "${list}${c}" "{\"github_configs\":[$(jq -c .github_config <<<"$2")]}"
  echo '{}' >"$3"; echo 200
}
cargo() { echo "cargo $*" >>"$WORK/calls"; }
npm() { echo "npm $*" >>"$WORK/calls"; }
sleep() { :; }   # the npm poll's clock; a broken build must fail fast, not wait 10 minutes
reset() { : >"$WORK/calls"; : >"$WORK/out"; rm -f "$WORK"/body_*; for v in $(compgen -v FAKE_); do unset "$v"; done; }
set_fake() { printf -v "FAKE_$(key "$1")" '%s' "$2"; }
set_body() { printf '%s' "$2" >"$WORK/body_$(key "$1")"; }

echo "classify_status"
expect "200 is present" "$(classify_status 200)" present
expect "404 is missing" "$(classify_status 404)" missing
for c in 429 500 503 000 301; do expect_fail "$c is not evidence either way" "classify_status $c"; done

echo "plan"
expect "all present -> skip" "$(plan present present)" skip
expect "one missing -> bootstrap" "$(plan present missing)" bootstrap
expect_fail "no statuses is an error" "plan"
expect_fail "unknown status is an error" "plan present unknown"

echo "require_token"
expect_fail "empty token fails closed" "require_token '' CRATES_BOOTSTRAP_TOKEN"
msg=$( (require_token '' NPM_BOOTSTRAP_TOKEN) 2>&1)
case "$msg" in *"::error::NPM_BOOTSTRAP_TOKEN is not set"*) ok "error names the secret" ;; *) bad "error names the secret: $msg" ;; esac
expect "a token passes" "$(require_token x Y && echo yes)" yes

echo "workflow_file_from_ref"
expect "release.yml from the ref" "$(workflow_file_from_ref "$GITHUB_WORKFLOW_REF")" release.yml
expect_fail "a ref without @ is refused" "workflow_file_from_ref owner/repo/.github/workflows/release.yml"

echo "crates_config_matches"
cfg='{"github_configs":[{"crate":"foo","repository_owner":"avarok-cybersecurity","repository_name":"example","workflow_filename":"release.yml","environment":"crates-io"}]}'
expect "exact config matches (owner case-insensitive)" "$(crates_config_matches "$cfg" foo Avarok-Cybersecurity example release.yml crates-io && echo y)" y
expect_fail "other environment does not match" "crates_config_matches '$cfg' foo Avarok-Cybersecurity example release.yml npm"
expect_fail "other workflow does not match" "crates_config_matches '$cfg' foo Avarok-Cybersecurity example ci.yml crates-io"
expect_fail "other crate does not match" "crates_config_matches '$cfg' bar Avarok-Cybersecurity example release.yml crates-io"
expect_fail "empty listing does not match" "crates_config_matches '{\"github_configs\":[]}' foo Avarok-Cybersecurity example release.yml crates-io"
expect "body has every field" "$(crates_config_body foo o r release.yml crates-io | jq -r '.github_config | [.crate,.repository_owner,.repository_name,.workflow_filename,.environment] | join(" ")')" "foo o r release.yml crates-io"

echo "npm"
expect "scoped path is encoded" "$(npm_path @avarok/glance)" "@avarok%2fglance"
expect_fail "0.0.0-stage is not the release" "npm_latest_is '{\"dist-tags\":{\"latest\":\"0.0.0-stage\"}}' 1.0.0"
expect "real latest is the release" "$(npm_latest_is '{"dist-tags":{"latest":"1.0.0"}}' 1.0.0 && echo y)" y

echo "probe"
reset; export GITHUB_OUTPUT="$WORK/out"
set_fake https://crates.io/api/v1/crates/foo 200
(probe crates foo) >/dev/null 2>&1
expect "existing crate -> bootstrap=false" "$(cat "$WORK/out")" "bootstrap=false"
reset; set_fake https://crates.io/api/v1/crates/foo 200
(probe crates foo foo-cli) >/dev/null 2>&1
expect "one new crate in a workspace -> bootstrap=true" "$(cat "$WORK/out")" "bootstrap=true"
reset; set_fake https://registry.npmjs.org/@avarok%2fglance 200
(probe npm @avarok/glance) >/dev/null 2>&1
expect "existing npm package -> bootstrap=false" "$(cat "$WORK/out")" "bootstrap=false"
reset; set_fake https://crates.io/api/v1/crates/foo 503
expect_fail "registry outage fails the probe" "probe crates foo"
expect "registry outage writes no decision" "$(cat "$WORK/out")" ""
expect "probe never sends a token" "$(grep -c 'auth=yes' "$WORK/calls")" 0

echo "bootstrap-crates"
reset; unset CRATES_BOOTSTRAP_TOKEN
expect_fail "no secret -> fails" "bootstrap_crates foo"
expect "no secret -> nothing published, no request made" "$(wc -l <"$WORK/calls" | tr -d ' ')" 0
reset; export CRATES_BOOTSTRAP_TOKEN=cio_SECRET_VALUE
set_fake https://crates.io/api/v1/crates/foo/1.0.0 200
set_fake "${list}foo" 200; set_body "${list}foo" "$cfg"
set_fake "${list}foo-cli" 200; set_body "${list}foo-cli" "${cfg//\"foo\"/\"foo-cli\"}"
out=$( (bootstrap_crates foo foo-cli) 2>&1); rc=$?
expect "happy path exits 0" "$rc" 0
expect "publishes only the missing version" "$(grep '^cargo' "$WORK/calls")" "cargo publish --locked -p foo-cli"
expect "existing configs are not re-created" "$(grep -c '^POST' "$WORK/calls")" 0
expect "token is masked before any output" "$(head -1 <<<"$out")" "::add-mask::cio_SECRET_VALUE"
expect "token appears nowhere else in the log" "$(grep -c cio_SECRET_VALUE <<<"$out")" 1
reset; set_fake https://crates.io/api/v1/crates/foo/1.0.0 404
set_fake "${list}foo" 200; set_body "${list}foo" '{"github_configs":[]}'
(bootstrap_crates foo) >/dev/null 2>&1; rc=$?
expect "new crate: publishes, creates the config, reads it back" "$rc $(grep -c '^cargo publish' "$WORK/calls") $(grep -c '^POST config' "$WORK/calls")" "0 1 1"
expect "the created config names this repo, release.yml and crates-io" "$(grep '^POST' "$WORK/calls" | sed 's/^POST config //' | jq -r '.github_config | [.repository_owner,.repository_name,.workflow_filename,.environment] | join(" ")')" "Avarok-Cybersecurity example release.yml crates-io"
reset; set_fake https://crates.io/api/v1/crates/foo/1.0.0 404; FAKE_POST_DROPS=1
set_fake "${list}foo" 200; set_body "${list}foo" '{"github_configs":[]}'
expect_fail "a config that never reads back fails" "bootstrap_crates foo"
unset FAKE_POST_DROPS
reset; set_fake "${list}foo" 403; set_fake https://crates.io/api/v1/crates/foo/1.0.0 404
expect_fail "a token without the trusted-publishing scope fails" "bootstrap_crates foo"

echo "bootstrap-npm"
reset; unset NPM_BOOTSTRAP_TOKEN; touch "$WORK/pkg.tgz"
expect_fail "no secret -> fails" "bootstrap_npm @avarok/x '$WORK/pkg.tgz'"
expect "no secret -> npm never runs" "$(grep -c '^npm' "$WORK/calls")" 0
reset; export NPM_BOOTSTRAP_TOKEN=npm_SECRET_VALUE TP_ENVIRONMENT=npm
set_fake https://registry.npmjs.org/@avarok%2fx 200
set_body https://registry.npmjs.org/@avarok%2fx '{"dist-tags":{"latest":"1.0.0"},"versions":{"1.0.0":{}}}'
out=$( (bootstrap_npm @avarok/x "$WORK/pkg.tgz") 2>&1)
expect "a version already live is not published again" "$(grep -c '^npm publish' "$WORK/calls")" 0
case "$out" in *"trust github @avarok/x --file release.yml --repo Avarok-Cybersecurity/example --env npm"*) ok "ends by naming the owner's trust command" ;; *) bad "owner trust command missing" ;; esac
expect "npm token appears only in the mask line" "$(grep -c npm_SECRET_VALUE <<<"$out")" 1

printf '\n%d passed, %d failed\n' "$pass" "$fail"
[ "$fail" -eq 0 ]
