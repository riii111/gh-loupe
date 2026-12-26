#!/usr/bin/env bash
set -Eeuo pipefail

repo_root="$(cd "$(dirname "$0")/.." && pwd)"
source "$repo_root/tests/assertions.sh"

tmpdir="$(mktemp -d "${TMPDIR:-/tmp}/gh-loupe-wait.XXXXXX")"
trap 'rm -f "$tmpdir/bin/gh" "$tmpdir/out" "$tmpdir/err" "$tmpdir/count"; rmdir "$tmpdir/bin" "$tmpdir"' EXIT
mkdir "$tmpdir/bin"

cat > "$tmpdir/bin/gh" <<'GH'
#!/usr/bin/env bash
set -Eeuo pipefail
head=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
payload="$(cat)"
if [[ "$MODE" == diagnostic-* ]]; then
  jq -r 'if .variables | has("cursor") then .variables.cursor // "first" else "verify" end' <<<"$payload" >>"$COUNT_FILE"
  if ! jq -e '.variables | has("cursor")' <<<"$payload" >/dev/null; then
    jq -e '.query | contains("headRefOid") and contains("commits(last: 1)") and contains("oid") and
      (contains("statusCheckRollup") or contains("mergeStateStatus") | not)' <<<"$payload" >/dev/null
    oid=$head
    changed=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb
    case "$MODE" in
      diagnostic-head) head=$changed ;;
      diagnostic-commit) oid=$changed ;;
      diagnostic-timeout) sleep 2 ;;
    esac
    jq -n --arg head "$head" --arg oid "$oid" \
      '{data:{repository:{pullRequest:{headRefOid:$head, commits:{nodes:[{commit:{oid:$oid}}]}}}}}'
    exit 0
  fi
fi
if jq -e '.variables | has("cursor")' <<<"$payload" >/dev/null; then
  jq -e '.query | contains("headRefOid") and contains("mergeStateStatus")' <<<"$payload" >/dev/null
fi
if [[ "$MODE" == fetch-error ]]; then
  printf 'network connection refused\n' >&2
  exit 1
fi
if [[ "$MODE" == changed ]]; then head=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb; fi
if [[ "$MODE" == current-changed ]]; then
  if [[ -e "$COUNT_FILE" ]]; then head=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb; else touch "$COUNT_FILE"; fi
fi
state=SUCCESS
if [[ "$MODE" == failed || "$MODE" == diagnostic-* ]]; then state=FAILURE; fi
merge_state=CLEAN
if [[ "$MODE" == blocked ]]; then merge_state=BLOCKED; fi
jq --arg head "$head" --arg state "$state" --arg merge_state "$merge_state" --argjson request "$payload" '
  .data.repository.pullRequest |= (
    .headRefOid = $head | .mergeStateStatus = $merge_state |
    .commits.nodes[0].commit |= (
      .oid = $head |
      .statusCheckRollup |= (
        .contexts.nodes = [{"__typename":"StatusContext","context":"ci","isRequired":true,"state":$state,"targetUrl":null}] |
        if env.MODE | startswith("diagnostic-") then
          if $request.variables.cursor == "next" then .contexts.nodes[0].context = "second"
          else .contexts.pageInfo = {hasNextPage:true, endCursor:"next"} end
        elif env.MODE != "missing-rollup" then .
        elif $request.variables.cursor == "next" then null
        else .contexts.pageInfo = {hasNextPage:true, endCursor:"next"}
        end
      )
    )
  )' "$FIXTURE"
GH
chmod +x "$tmpdir/bin/gh"

export PATH="$tmpdir/bin:$PATH"
export FIXTURE="$repo_root/tests/fixtures/data/gh-diagnostics/no-failures.json"
export COUNT_FILE="$tmpdir/count"
head=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa

MODE=passed "$GH_LOUPE_BIN" pr checks 42 --repo owner/repo --wait --head "$head" --required >"$tmpdir/out" 2>"$tmpdir/err"
assert_json '.data.status == "passed" and .data.head == "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" and .data.requiredStatus == "confirmed" and (.data.checks | length == 1)' "$tmpdir/out" >/dev/null
test ! -s "$tmpdir/err"

MODE=passed "$GH_LOUPE_BIN" pr checks 42 --repo owner/repo --wait --head current >"$tmpdir/out" 2>"$tmpdir/err"
assert_json '.data.status == "passed" and .data.head == "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"' "$tmpdir/out" >/dev/null

status=0
MODE=current-changed "$GH_LOUPE_BIN" pr checks 42 --repo owner/repo --wait --head current >"$tmpdir/out" 2>"$tmpdir/err" || status=$?
test "$status" -eq 4
assert_json '.data.status == "headChanged" and .data.head == "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" and .data.actualHead == "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"' "$tmpdir/err" >/dev/null

MODE=blocked "$GH_LOUPE_BIN" pr checks 42 --repo owner/repo --wait --head "$head" >"$tmpdir/out" 2>"$tmpdir/err"
assert_json '.data.status == "passed" and .data.requiredStatus == "unconfirmed"' "$tmpdir/out" >/dev/null

status=0
MODE=blocked "$GH_LOUPE_BIN" pr checks 42 --repo owner/repo --wait --head "$head" --required >"$tmpdir/out" 2>"$tmpdir/err" || status=$?

test "$status" -eq 6
test ! -s "$tmpdir/out"
assert_json '.data.status == "unconfirmed" and .data.requiredStatus == "unconfirmed"' "$tmpdir/err" >/dev/null

for entry in failed:3 changed:4 fetch-error:1 missing-rollup:1; do
  mode="${entry%:*}"
  expected="${entry#*:}"
  status=0

  MODE="$mode" "$GH_LOUPE_BIN" pr checks 42 --repo owner/repo --wait --head "$head" >"$tmpdir/out" 2>"$tmpdir/err" || status=$?

  test "$status" -eq "$expected"
  test ! -s "$tmpdir/out"
  case "$mode" in
    failed) assert_json '.data.status == "failed" and .data.checks[0].bucket == "fail"' "$tmpdir/err" >/dev/null ;;
    changed) assert_json '.data.status == "headChanged" and .data.actualHead == "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"' "$tmpdir/err" >/dev/null ;;
    fetch-error) assert_json '.error.kind == "network"' "$tmpdir/err" >/dev/null ;;
    missing-rollup) assert_json '.schemaVersion == 1 and .error.kind == "invalidResponse"' "$tmpdir/err" >/dev/null ;;
  esac
done

for entry in stable:3 head:4 commit:4 timeout:1; do
  mode="${entry%:*}"
  : >"$COUNT_FILE"
  status=0

  MODE="diagnostic-$mode" "$GH_LOUPE_BIN" pr checks 42 --repo owner/repo --wait --head "$head" \
    --required --failed-diagnostics --timeout 1 >"$tmpdir/out" 2>"$tmpdir/err" || status=$?

  test "$status" -eq "${entry#*:}"
  test ! -s "$tmpdir/out"
  test "$(cat "$COUNT_FILE")" = $'first\nnext\nverify'
  case "$mode" in
    stable) assert_json '.data.status == "failed" and .data.requiredStatus == "confirmed" and (.data.checks | length == 2)' "$tmpdir/err" >/dev/null ;;
    head|commit) assert_json '.data.status == "headChanged" and .data.actualHead == "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"' "$tmpdir/err" >/dev/null ;;
    timeout) assert_json '.error.kind == "timeout" and .error.retryable' "$tmpdir/err" >/dev/null ;;
  esac
done

status=0
"$GH_LOUPE_BIN" pr checks 42 --repo owner/repo --wait >"$tmpdir/out" 2>"$tmpdir/err" || status=$?
test "$status" -eq 2
test ! -s "$tmpdir/out"
