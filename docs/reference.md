# Command reference

All commands are read-only. `TARGET` is an Issue or pull request number, or its GitHub URL. A number uses the repository inferred from the current directory unless `--repo OWNER/REPO` is supplied.

## Output and exit codes

On success (exit 0), a read writes one line of JSON to stdout.
`schemaVersion` identifies the output format (`2` for successful `pr review-threads` results, `1` otherwise), `observedAt` is the UTC time when gh-loupe prepared the result (RFC 3339), and `data` contains the command-specific result.

On retrieval failure (exit 1), stdout is empty and stderr ends with a JSON object containing `schemaVersion` and `error`.

| Field | Meaning |
|---|---|
| `error.kind` | One of `authentication`, `authorization`, `notFound`, `rateLimited`, `timeout`, `network`, `githubCli`, or `invalidResponse`. |
| `error.message` | Description of the failure. |
| `error.retryable` | Whether retrying the request may succeed. |
| `error.retryAfterSeconds` | Suggested delay in seconds before retrying, or `null` when unavailable. |

Argument errors (exit 2) leave stdout empty and print a plain-text error with usage information to stderr.
[Pull request checks](#pull-request-checks) with `--wait` have additional outcomes (exits 3–6).

## Issue

Issue commands require an explicit subcommand:

```shell
gh-loupe issue overview TARGET
gh-loupe issue comments TARGET [--include-details] [--limit N] [--since TIMESTAMP]
gh-loupe issue relations TARGET [--limit N]
```

`overview` returns `data.repository` and `data.issue`. The Issue object contains the fixed metadata schema, including `body`, `state`, `stateReason`, `subIssues`, and `dependencies`. It does not retrieve or return comments.

`comments` returns `data.repository` and `data.comments`. Each comment has only `id`, `url`, `author`, `body`, `createdAt`, `updatedAt`, and `detailsOmitted`. All pages are retrieved and comments are ordered by `createdAt`, then by `id` for equal timestamps.

`--limit` accepts 1 through 100 and returns the latest comments in the same chronological order. [`--since TIMESTAMP`](#comment-timestamps) selects comments whose `updatedAt` is later than the timestamp, including comments created earlier and edited afterward. Either option adds `totalCount` for the comments remaining after `--since` and before `--limit`, and `truncated`, which is true only when `--limit` omits comments. Without either option, the existing response shape is preserved.

By default, closed `<details>` blocks in `body` are omitted using the same Markdown rules as pull request reviews. Human text, `<details open>`, incomplete or malformed tags, and tags inside code spans, fenced code, or HTML comments are preserved. `detailsOmitted` is true only when that comment body was changed. `--include-details` returns the original body and sets `detailsOmitted` to false for every comment.

`relations` returns `data.repository`, `data.parent`, `data.subIssues`, `data.blockedBy`, and `data.blocking`.

The parent is a relation summary or `null`. Each relation summary has `repository`, `number`, `title`, `url`, `state`, `stateReason`, and `assignees`. `repository` is always included because a relation may target another repository.

Each list has this shape:

```json
{
  "items": [],
  "totalCount": 0,
  "truncated": false
}
```

`--limit` defaults to 20 and accepts 1 through 100. It applies to the three lists, not to `parent`. The list order is the order returned by the corresponding GitHub GraphQL connection; `gh-loupe` does not sort the list. `truncated` is true when `totalCount` exceeds the requested limit.

No Issue or comment body is included in `relations`. A malformed or partial relation response, including a GraphQL error, fails the command without emitting partial JSON.

## Pull request triage

```shell
gh-loupe pr triage --author @me [--exclude-drafts] [--compact] [--repo OWNER/REPO]
gh-loupe pr triage NUMBER... [--compact] [--repo OWNER/REPO]
```

Triage returns merge decision evidence for PR numbers or open PRs matching an author. `data.pullRequests` contains successful results and `data.errors` contains per-PR errors with their number. Authentication, network, rate-limit, timeout and GitHub CLI errors fail the whole command. Author search returns at most 100 results; `data.search.totalCount`, `truncated`, and `incompleteResults` describe omissions. For explicit numbers `data.search` is null.

Each PR includes its identity, draft and merge state, base branch, head SHA, review decision, auto-merge request, merge queue entry, unresolved thread count and submitted approvals with their commit SHA. Approval entries are historical evidence and do not establish whether an approval is currently valid. Review bodies and logs are not returned. A head change during collection becomes a per-PR error.

`checks.required` counts reported required checks by outcome. Its `completeness` is `unconfirmed`: absent required checks and an absence of required rules cannot be distinguished from reported checks alone. `checks.problems` lists failed, cancelled and pending checks with their required marker. These results do not determine whether a PR can be merged.

Author search includes drafts by default. `--exclude-drafts` filters them before fetching details and requires `--author`. Search metadata describes the search response. After two seconds, progress appears on stderr if it is a terminal. Stdout remains JSON.

When `mergeStateStatus` is `UNKNOWN`, triage waits 300 ms and reads the merge state once more. A remaining `UNKNOWN` means the state is still undetermined.

With `--compact`, restore omitted fields on **successful PRs only** as follows.

| Omitted field | Value |
|---|---|
| `reviewDecision`, `autoMergeRequest`, `mergeQueueEntry` | `null` |
| `approvals`, `checks.problems` | `[]` |
| `url` | `https://github.com/{data.repository}/pull/{number}` (only exact matches are omitted) |
| `checks.required.completeness` | `data.checks.required.completeness`, present only when all successful PRs share a value. Different values stay on each PR. |

A PR in `data.errors` failed retrieval. Search omissions are unobserved. Neither has implied defaults. The standard format keeps all per-PR fields.

## Pull request checks

```shell
gh-loupe pr checks TARGET
gh-loupe pr checks TARGET --failed-only [--required] [--failed-diagnostics] [--include-failed-logs]
gh-loupe pr checks TARGET --wait --head SHA|current [--required] [--wait-timeout SECONDS]
```

The default output has `data.checks` with the existing check metadata. `--failed-diagnostics` does not change that output to failed-only. With `--failed-only`, the output has `data.summary` and `data.checks`; `summary` contains `total`, `passed`, `pending`, and `failed` for all retrieved checks, while `checks` contains only `fail` and `cancel` buckets. `skipping` counts as `passed` and `cancel` counts as `failed`. `--required` applies to both the summary and returned checks. Zero failures is a successful result with `summary.failed` set to `0` and an empty `checks` array.

### Failed check diagnostics

`--failed-diagnostics` adds `annotations` to each `fail` or `cancel` entry in `data.checks`.
Each annotation contains `path`, `startLine`, `endLine`, `annotationLevel`, nullable `title`, and `message`.
The array is empty when there are no annotations or the check has no check run ID.

`--include-failed-logs` includes the same annotations and adds `log` to those entries.
`log` is `null` if the check has no check run ID, its link does not identify a GitHub Actions job in the target repository, or the job's check run or head SHA does not match.
An API failure while fetching diagnostics fails the command.

| Field | Meaning |
|---|---|
| `log.text` | Tail of the job log, limited to 200 lines and 64 KiB per check. |
| `log.truncated` | Whether any bytes were omitted from the start of the log. |
| `log.omittedLines` | Number of newline characters omitted. |
| `log.omittedBytes` | Number of bytes omitted. |

These limits do not redact sensitive information.

`--timeout SECONDS` sets a shared deadline for diagnostics (default 90 seconds), including the initial check listing when running without `--wait`.
Diagnostics announce the number of failed checks once on stderr. Use `--quiet` to suppress this message.

### Waiting for checks

`--wait --head SHA` polls the pull request for the full 40-character head SHA. `--head current` first reads and fixes the PR head, then detects changes from that SHA; use an explicit SHA when validating a particular reviewed version. It returns `data.status`, `data.head`, and `data.requiredStatus` alongside the checks, and polls every 10 seconds. Empty checks and pending checks continue to wait. Without `--required`, `passed` means all observed checks passed; GitHub may schedule further checks after the response. `requiredStatus` is `confirmed` only when GitHub's merge state is `CLEAN`; otherwise it is `unconfirmed`. Draft status, missing approvals, conflicts, or other restrictions may prevent confirmation even when all required checks pass.

`--wait-timeout` bounds the polling operation in seconds (default 600); `--timeout` remains the separate diagnostic timeout. Diagnostics run only for the final snapshot and do not print progress while waiting. Exit 0 writes a `passed` result to stdout. Exit 3 writes a `failed` result and checks to stderr; exit 4 writes `headChanged` and `actualHead`; exit 5 writes `timeout`, with `waitingFor` set to `checks` for an empty selection, `completion` for pending checks, or `unknown` if no snapshot was obtained. `pendingChecks` lists the name and state of each pending check in the last successful snapshot, respecting `--required`. Exit 6 writes `unconfirmed` when `--required` checks passed but their completeness could not be confirmed. Retrieval failures use the existing structured error on stderr and exit 1. Argument errors exit 2. No output is emitted during polling.

## Pull request head

```shell
gh-loupe pr head TARGET [--repo OWNER/REPO]
```

Returns only `data.pullRequest.number` and `data.pullRequest.headRefOid` (40 lowercase hexadecimal characters). Compare this SHA with the reviewed commit before merging. Passing a URL or an explicit repository takes one GraphQL request.

## Pull request overview

```shell
gh-loupe pr overview TARGET [--include-body] [--include-details]
```

The default output keeps the existing `data.pullRequest` schema and does not retrieve or return the pull request body. `--include-body` adds `body` and `detailsOmitted` to `data.pullRequest`. Closed `<details>` blocks in the body are omitted by default using the shared Markdown rules; `detailsOmitted` is true only when the body was changed. `--include-details` returns the original body and is accepted only together with `--include-body`.

## Pull request comments

```shell
gh-loupe pr comments TARGET [--include-details] [--limit N] [--since TIMESTAMP]
```

`pr comments` returns `data.comments`. Each comment has only `id`, `url`, `author`, `body`, `createdAt`, `updatedAt`, and `detailsOmitted`. All pages are retrieved and comments are ordered by `createdAt`, then by `id` for equal timestamps.

`--limit` accepts 1 through 100 and returns the latest comments in the same chronological order. [`--since TIMESTAMP`](#comment-timestamps) selects comments whose `updatedAt` is later than the timestamp, including comments created earlier and edited afterward. Either option adds `totalCount` for the comments remaining after `--since` and before `--limit`, and `truncated`, which is true only when `--limit` omits comments. Without either option, the existing response shape is preserved.

By default, closed `<details>` blocks in `body` are omitted using the same Markdown rules as `issue comments`, `pr reviews`, and `pr review-thread`. Human text, `<details open>`, incomplete or malformed tags, and tags inside code spans, fenced code, or HTML comments are preserved. `detailsOmitted` is true only when that comment body was changed. `--include-details` returns the original body and sets `detailsOmitted` to false for every comment.

## Comment timestamps

Both `issue comments` and `pr comments` accept `--since` in the form `YYYY-MM-DDTHH:MM:SS` followed by optional fractional seconds and either `Z` or `±HH:MM`. For example, `2026-01-01T10:00:00+09:00` and `2026-01-01T01:00:00.000Z` both select updates strictly after `2026-01-01T01:00:00Z`. GitHub reports whole seconds, so gh-loupe converts the timestamp to UTC and discards fractional seconds before querying and filtering.

Earlier versions accepted any nonempty string. Invalid dates, dates without a time, lowercase `t` or `z`, leap seconds, and timestamps outside the four-digit UTC year range now exit with status 2.

For polling, overlap requests to catch edits during retrieval and within the same second. For example, if the previous request started at `01:00:00Z` on January 1, 2026, start the next window one second earlier:

```shell
gh-loupe issue comments 42 --since 2026-01-01T00:59:59Z
```

Deduplicate by `id` and `updatedAt`, comparing `body` as well to detect same-second edits. If `truncated` is true, repeat the same window without `--limit` before advancing. Using only `observedAt` or the largest `updatedAt` as the next boundary can skip updates.

## Pull request files

```shell
gh-loupe pr files TARGET [--limit N]
```

`pr files` returns at most `N` entries in `data.files`. Each entry contains only `path`, `status`, `additions`, and `deletions`; patches, diff hunks, and file contents are not retrieved. `--limit` defaults to 20 and accepts 1 through 100.

`data.summary` describes the whole pull request, not only the returned entries. It contains `total`, `additions`, and `deletions`. `data.totalCount` is the whole pull request file count, and `data.truncated` is true when the returned list is incomplete, including when GitHub cannot expose every changed file.

## Pull request reviews

```shell
gh-loupe pr reviews TARGET [--include-details] [--limit N]
```

`pr reviews` retrieves every REST review page and preserves chronological order by `submittedAt`, then by `id` for equal timestamps. Each review contains only `id`, `author`, `state`, `body`, `submittedAt`, `commitOid`, and `detailsOmitted`.

`--limit` accepts 1 through 100 and returns the latest reviews in the same chronological order. The limited response also contains `totalCount` for all review submissions and `truncated`, which is true only when a review submission was not returned. Without `--limit`, all reviews are returned with the existing response shape. Reviews with a null `submittedAt` remain in the result and retain their existing ordering.

By default, closed `<details>` blocks in `body` are omitted using the same Markdown rules as `pr review-thread`. Human text, `<details open>`, incomplete or malformed tags, and tags inside code spans, fenced code, or HTML comments are preserved. `detailsOmitted` is true only when that review body was changed. `--include-details` returns the original body and sets `detailsOmitted` to false for every review.

## Pull request review threads

```shell
gh-loupe pr review-threads TARGET [--include-resolved]
gh-loupe pr review-thread TARGET REVIEW_THREAD_ID [REVIEW_THREAD_ID ...]
```

`review-threads` returns unresolved threads by default. `--include-resolved` includes resolved threads as well.
In schema version 2, `data.reviewThreads` follows GitHub’s response order instead of creation time. Each entry contains `id`, `isResolved`, `isOutdated`, `path`, `line`, `originalLine`, `startLine`, and `diffSide`.
The list no longer fetches comments or returns `commentCount` and `lastUpdatedAt`. To obtain those values, use `review-thread` with the selected IDs and count the comments or take the latest `updatedAt` per thread.

`review-thread` accepts 1 through 20 thread IDs, returns them in input order under `data.reviewThreads`, and emits no partial JSON when any requested thread fails. Each comment includes its GitHub `state`, including `PENDING` for the authenticated reviewer’s pending comments. Closed `<details>` blocks in comments are omitted by default; `--include-details` preserves them, and `--include-diff-hunk` fetches and adds `diffHunk` to every comment.

## Search

Search commands are limited to one repository. `--repo OWNER/REPO` selects it explicitly; when omitted, the repository is inferred from the current directory and the command fails if inference is unavailable.

```shell
gh-loupe search issues QUERY [--repo OWNER/REPO] [--limit N]
gh-loupe search prs QUERY [--repo OWNER/REPO] [--limit N]
gh-loupe pr for-commit SHA [--repo OWNER/REPO] [--limit N]
```

`search issues` and `search prs` use the fixed GitHub Search issues REST GET endpoint. The command adds `repo:OWNER/REPO` and `is:issue` or `is:pr`; `QUERY` cannot add or override `repo:`, `org:`, `user:`, `is:issue`, `is:pr`, `type:issue`, or `type:pr`. No global, organization-wide, or user-wide search is exposed.

`--limit` defaults to 20 and accepts 1 through 100. Search output has this shape:

```json
{
  "repository": "OWNER/REPO",
  "issues": [],
  "totalCount": 0,
  "truncated": false,
  "incompleteResults": false
}
```

Issue items contain only `number`, `title`, `url`, `state`, `updatedAt`, and nullable `stateReason`. PR items contain only `number`, `title`, `url`, `state`, `updatedAt`, and `isDraft`. The response marker is checked strictly: an issue search item with a `pull_request` marker, or a PR search item without one, is invalid.

`pr for-commit` uses the fixed commit-to-pull-requests REST GET endpoint. `SHA` must be 7 through 40 hexadecimal characters; branch and ref names are rejected before any GitHub request. Its output has `repository`, a `pullRequests` array using the PR item summary above, and `truncated`. An empty array means that no related PR exists. Commit endpoint PR objects are validated without requiring the Search API's `pull_request` marker.
