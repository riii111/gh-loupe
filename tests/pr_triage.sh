#!/usr/bin/env bash
set -Eeuo pipefail

repo_root="$(cd "$(dirname "$0")/.." && pwd)"
source "$repo_root/tests/assertions.sh"

tmpdir="$(mktemp -d "${TMPDIR:-/tmp}/gh-loupe-triage.XXXXXX")"
trap 'rm -f "$tmpdir/bin/gh" "$tmpdir/out" "$tmpdir/err" "$tmpdir/calls"; rmdir "$tmpdir/bin" "$tmpdir"' EXIT
mkdir "$tmpdir/bin"

cat > "$tmpdir/bin/gh" <<'GH'
#!/usr/bin/env bash
set -Eeuo pipefail
if [[ -n "${CALLS_FILE:-}" ]]; then printf 'call\n' >> "$CALLS_FILE"; fi
if [[ "$*" == *search/issues* ]]; then
  [[ "$*" == *'is%3Aopen'* && "$*" == *'author%3A%40me'* && "$*" == *'repo%3Aowner%2Frepo'* && "$*" == *'is%3Apr'* ]]
  if [[ "$MODE" == exclude ]]; then [[ "$*" == *'draft%3Afalse'* ]]; else [[ "$*" != *'draft%3Afalse'* ]]; fi
  jq -n '{total_count:2,incomplete_results:false,items:[1,3 | {
    number:.,title:"PR",html_url:"https://github.com/owner/repo/pull/\(.)",state:"open",
    updated_at:"2026-01-01T00:00:00Z",draft:(.==1),pull_request:{}
  }]}'
  exit 0
fi
payload="$(cat)"
number="$(jq -r '.variables.number' <<<"$payload")"
head=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
if [[ "$MODE" == network ]]; then printf 'network connection refused\n' >&2; exit 1; fi
if [[ "$payload" == *'p0:pullRequest'* ]]; then
  if jq -e '.variables | any(. == 2)' <<<"$payload" >/dev/null; then
    printf 'gh: Could not resolve to a PullRequest with the number of 2.\n' >&2
    exit 1
  fi
  jq --arg head "$head" --arg mode "$MODE" '
    .query as $q | ($q|contains("reviews(first:")) as $details |
    .variables | to_entries | map(select(.key|test("^n[0-9]+$")) |
      .value as $n | .key as $key | ("p"+$key[1:]) as $alias |
      ($q|split($alias+":pullRequest(")[1]|split("}")[0]|contains("mergeStateStatus")) as $state |
      {key:$alias,value:({number:$n,headRefOid:$head}
        + (if $state then {mergeable:"MERGEABLE",mergeStateStatus:(if $mode=="mixed" and $n==9 and ($q|contains("p0:pullRequest(number:$n0){number headRefOid mergeable")) then "UNKNOWN" else "BLOCKED" end)} else {} end)
        + (if $details then
            if ($q|contains("isRequired(pullRequestNumber: $"+$key+")")|not) then error("wrong PR") else
            {title:"PR",url:"link",baseRefName:"main",isDraft:false,reviewDecision:null,autoMergeRequest:null,mergeQueueEntry:null,
             reviews:{nodes:[],pageInfo:{hasNextPage:($mode=="mixed" and $n==4),endCursor:"next"}},
             reviewThreads:{nodes:[],pageInfo:{hasNextPage:false}},
             commits:{nodes:[{commit:{oid:$head,statusCheckRollup:null}}]}} end
           elif $mode=="mixed" and $n==7 and ($state|not) then {headRefOid:"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}
           else {} end))}) | {data:{repository:from_entries}}' <<<"$payload"
  exit 0
fi
if [[ "$number" == 2 ]]; then printf '%s\n' '{"data":{"repository":{"pullRequest":null}}}'; exit 0; fi
if jq -e '.query | contains("reviewsCursor")' <<<"$payload" >/dev/null; then
  cursor="$(jq -r '.variables.reviewsCursor // "first"' <<<"$payload")"
  if [[ "$MODE" == changed-page && "$cursor" == next ]]; then head=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb; fi
  if [[ "$cursor" == first && ( "$MODE" == page || "$MODE" == changed-page ) ]]; then next=true; else next=false; fi
  jq -n --argjson number "$number" --arg head "$head" --argjson next "$next" --arg cursor "$cursor" --arg mode "$MODE" --argjson request "$payload" '
    {number:$number,title:"PR",url:"https://github.com/owner/repo/pull/1",isDraft:($mode=="draft" and $number==1),baseRefName:"main",
     headRefOid:$head,mergeable:"MERGEABLE",mergeStateStatus:"BLOCKED",reviewDecision:"APPROVED",autoMergeRequest:null,mergeQueueEntry:null,
     reviews:{nodes:[{state:"APPROVED",author:{login:$cursor},commit:{oid:"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"},submittedAt:"2026-01-01T00:00:00Z"}],pageInfo:{hasNextPage:$next,endCursor:"next"}},
     reviewThreads:{nodes:[{isResolved:false}],pageInfo:{hasNextPage:false,endCursor:null}}}
    | if ($mode|startswith("retry")) then .mergeStateStatus="UNKNOWN" | .mergeable="UNKNOWN" else . end
    | if $request.variables.includeChecks and ($request.query|contains("contexts(first:")) then
        .commits={nodes:[{commit:{oid:$head,statusCheckRollup:{contexts:{
          nodes:[{__typename:"StatusContext",context:"ci",isRequired:true,state:"PENDING",targetUrl:null}],
          pageInfo:{hasNextPage:($mode=="checks-page" or $mode=="changed-checks"),endCursor:"checks"}}}}}]}
      else . end
    | if $mode=="empty" then .reviews.nodes=[] | .reviewDecision=null | .commits.nodes[0].commit.statusCheckRollup=null else . end
    | {data:{repository:{pullRequest:.}}}'
elif jq -e '.query | contains("contexts(first:")' <<<"$payload" >/dev/null; then
  if [[ "$MODE" == changed-checks ]]; then head=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb; fi
  if [[ "$MODE" == checks-page ]]; then jq -e '.variables.cursor == "checks"' <<<"$payload" >/dev/null; fi
  jq -n --arg head "$head" '{data:{repository:{pullRequest:{headRefOid:$head,mergeStateStatus:"BLOCKED",commits:{nodes:[{commit:{oid:$head,statusCheckRollup:{contexts:{nodes:[{__typename:"StatusContext",context:"ci2",isRequired:true,state:"PENDING",targetUrl:null}],pageInfo:{hasNextPage:false,endCursor:null}}}}}]}}}}}'
elif [[ "$MODE" == retry* ]]; then
  [[ "$payload" == *mergeStateStatus* && "$payload" == *mergeable* ]]
  if [[ "$MODE" == retry-changed ]]; then head=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb; fi
  state=BLOCKED
  if [[ "$MODE" == retry-unknown ]]; then state=UNKNOWN; fi
  jq -n --arg head "$head" --arg state "$state" '{data:{repository:{pullRequest:{headRefOid:$head,mergeable:"MERGEABLE",mergeStateStatus:$state}}}}'
else
  [[ "$payload" != *mergeStateStatus* ]]
  if [[ "$MODE" == changed-final ]]; then head=bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb; fi
  jq -n --arg head "$head" '{data:{repository:{pullRequest:{headRefOid:$head}}}}'
fi
GH
chmod +x "$tmpdir/bin/gh"
export PATH="$tmpdir/bin:$PATH"

MODE=normal "$GH_LOUPE_BIN" pr triage 1 2 --repo owner/repo >"$tmpdir/out" 2>"$tmpdir/err"
assert_json '.data.pullRequests | length == 1' "$tmpdir/out" >/dev/null
assert_json '.data.errors[0].number == 2 and .data.errors[0].error.kind == "notFound" and .data.pullRequests[0].checks.required.pending == 1 and .data.pullRequests[0].checks.required.completeness == "unconfirmed" and .data.pullRequests[0].checks.problems[0].required == true' "$tmpdir/out" >/dev/null

MODE=page "$GH_LOUPE_BIN" pr triage 1 --repo owner/repo >"$tmpdir/out" 2>"$tmpdir/err"

assert_json '(.data.pullRequests[0].approvals | length) == 2 and
  .data.pullRequests[0].approvals[0].commitOid == "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb" and
  .data.pullRequests[0].unresolvedThreads == 1' "$tmpdir/out" >/dev/null

MODE=draft "$GH_LOUPE_BIN" pr triage --author @me --repo owner/repo >"$tmpdir/out" 2>"$tmpdir/err"
assert_json '.data.search.totalCount == 2 and .data.pullRequests[0].isDraft and [.data.pullRequests[].number] == [1,3]' "$tmpdir/out" >/dev/null

for mode in changed-page changed-final changed-checks retry-changed; do
  MODE="$mode" "$GH_LOUPE_BIN" pr triage 1 --repo owner/repo >"$tmpdir/out" 2>"$tmpdir/err"
  assert_json '(.data.pullRequests | length) == 0 and .data.errors[0].number == 1' "$tmpdir/out" >/dev/null
done

status=0
MODE=network "$GH_LOUPE_BIN" pr triage 1 --repo owner/repo >"$tmpdir/out" 2>"$tmpdir/err" || status=$?

test "$status" -eq 1
test ! -s "$tmpdir/out"
assert_json '.error.kind == "network"' "$tmpdir/err" >/dev/null

for input in numbers author; do
  status=0
  if [[ "$input" == numbers ]]; then
    PATH=/nonexistent "$GH_LOUPE_BIN" pr triage 1 2 --repo owner/repo >"$tmpdir/out" 2>"$tmpdir/err" || status=$?
  else
    PATH=/nonexistent "$GH_LOUPE_BIN" pr triage --author @me --repo owner/repo >"$tmpdir/out" 2>"$tmpdir/err" || status=$?
  fi

  test "$status" -eq 1
  test ! -s "$tmpdir/out"
  assert_json '.error.kind == "githubCli" and (.error.message | contains("failed to execute GitHub CLI"))' "$tmpdir/err" >/dev/null
done

for option in --repo --help; do
  status=0
  "$GH_LOUPE_BIN" pr triage --repo owner/repo --author "$option" >"$tmpdir/out" 2>"$tmpdir/err" || status=$?

  test "$status" -eq 2
  test ! -s "$tmpdir/out"
  grep -F 'argument --author: expected one argument' "$tmpdir/err" >/dev/null
done

CALLS_FILE="$tmpdir/calls" MODE=normal "$GH_LOUPE_BIN" pr triage 1 3 4 5 6 7 8 9 10 11 12 13 14 15 16 --repo owner/repo >"$tmpdir/out" 2>"$tmpdir/err"

assert_json '(.data.pullRequests | length) == 15' "$tmpdir/out" >/dev/null
test "$(wc -l < "$tmpdir/calls" | tr -d ' ')" -eq 6
test ! -s "$tmpdir/err"

MODE=checks-page "$GH_LOUPE_BIN" pr triage 1 --repo owner/repo >"$tmpdir/out"
assert_json '.data.pullRequests[0].checks.required.pending == 2' "$tmpdir/out" >/dev/null

for mode in retry retry-unknown; do
  : >"$tmpdir/calls"
  CALLS_FILE="$tmpdir/calls" MODE="$mode" "$GH_LOUPE_BIN" pr triage 1 --repo owner/repo >"$tmpdir/out"

  test "$(wc -l < "$tmpdir/calls")" -eq 2
  expected=BLOCKED
  if [[ "$mode" == retry-unknown ]]; then expected=UNKNOWN; fi
  jq -e --arg state "$expected" '.data.pullRequests[0] | .mergeStateStatus == $state and .mergeable == "MERGEABLE"' "$tmpdir/out" >/dev/null
done

: >"$tmpdir/calls"
CALLS_FILE="$tmpdir/calls" MODE=exclude "$GH_LOUPE_BIN" pr triage --author @me --exclude-drafts --compact --repo owner/repo >"$tmpdir/out"

test "$(wc -l < "$tmpdir/calls")" -eq 3
assert_json '.data | [.pullRequests[].number] == [3] and .errors == [] and
  .pullRequests[0].approvals[0].author == "first" and
  .pullRequests[0].checks.problems == [{"name":"ci","state":"PENDING","required":true}]' "$tmpdir/out" >/dev/null

MODE=normal "$GH_LOUPE_BIN" pr triage 2 --compact --repo owner/repo >"$tmpdir/out"
assert_json '.data | .pullRequests == [] and .errors[0].number == 2 and (has("checks")|not)' "$tmpdir/out" >/dev/null

status=0
"$GH_LOUPE_BIN" pr triage 1 --exclude-drafts --repo owner/repo >"$tmpdir/out" 2>"$tmpdir/err" || status=$?

test "$status" -eq 2
test ! -s "$tmpdir/out"
grep -F -- '--exclude-drafts requires --author' "$tmpdir/err" >/dev/null

MODE=empty "$GH_LOUPE_BIN" pr triage 1 2 3 --compact --repo owner/repo >"$tmpdir/out"

assert_json '.data | .checks.required.completeness == "unconfirmed" and .errors[0].number == 2 and
  [.pullRequests[].number] == [1,3] and (.pullRequests[0]|has("url")|not) and .pullRequests[1].url == "https://github.com/owner/repo/pull/1" and
  all(.pullRequests[]; ([has("approvals"),has("reviewDecision"),has("autoMergeRequest"),has("mergeQueueEntry"),(.checks|has("problems")),(.checks.required|has("completeness"))]|any|not))' "$tmpdir/out" >/dev/null

: >"$tmpdir/calls"
CALLS_FILE="$tmpdir/calls" MODE=normal "$GH_LOUPE_BIN" pr triage 1 3 4 5 6 7 8 9 10 11 --repo owner/repo >"$tmpdir/out"

test "$(wc -l < "$tmpdir/calls")" -eq 6
assert_json '[.data.pullRequests[].number] == [1,3,4,5,6,7,8,9,10,11]' "$tmpdir/out"

MODE=mixed "$GH_LOUPE_BIN" pr triage 1 2 3 4 5 6 7 8 9 10 --repo owner/repo >"$tmpdir/out"

assert_json '.data | [.pullRequests[].number] == [1,3,4,5,6,8,9,10] and
  [.errors[].number] == [2,7] and .errors[0].error.kind == "notFound" and
  .errors[1].error.kind == "invalidResponse" and .pullRequests[2].approvals[0].author == "next" and
  .pullRequests[6].mergeStateStatus == "BLOCKED"' "$tmpdir/out"
