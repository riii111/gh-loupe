# 出力の読み方

## 成功と失敗の区別

取得に成功すると、標準出力に 1 行の JSON が出る。
共通の `schemaVersion` は `1`、`observedAt` は結果を用意した時刻（UTC、RFC 3339）、`data` は取得結果を表す。

| 終了コード | 出力 |
|---|---|
| 0 | 取得成功。CI 待機時は `passed`。通常の取得ではチェックの失敗や PR ごとの取得エラーを含み得る |
| 1 | 標準出力は空。標準エラーの末尾に `schemaVersion` と `error` を含む JSON |
| 2 | 標準出力は空。標準エラーに引数エラーと使い方をテキストで表示 |
| 3〜6 | CI 待機の結果を標準エラーに出力。下記の判定表を参照 |

終了 1 では `error.message` に原因、`error.retryable` に再試行で成功する可能性、`error.retryAfterSeconds` に推奨待機秒数（不明なら `null`）が入る。
`error.kind` は `authentication`、`authorization`、`notFound`、`rateLimited`、`timeout`、`network`、`githubCli`、`invalidResponse` のいずれか。

## 複数 PR のマージ判断

`pr triage` の `data.pullRequests` は取得に成功した PR、`data.errors` は番号付きの取得エラーを示す。
取得中に対象の SHA が変わると、その PR はエラーになる。
認証、通信、レート制限、タイムアウト、GitHub CLI のエラーではコマンド全体が失敗する。

作者指定ではオープンな PR を最大 100 件取得する。既定では Draft も含む。
`--exclude-drafts` は検索条件に `draft:false` を加え、応答に残った Draft も詳細取得の対象から外す。
`data.search` の `totalCount`、`truncated`、`incompleteResults` は GitHub の検索応答の集計で、総数と詳細取得に成功した件数は異なる場合がある。
番号指定では `data.search` は `null`。端末では 2 秒後から進捗が標準エラーに出る。

`--compact` で省略された項目は **取得に成功した PR だけ** 次の値で補える。
検索から漏れた PR やエラーになった PR の状態は不明。

| 省略された項目 | 値 |
|---|---|
| `reviewDecision`、`autoMergeRequest`、`mergeQueueEntry` | `null` |
| `approvals`、`checks.problems` | `[]` |
| `url` | `https://github.com/{data.repository}/pull/{number}` と完全に一致する場合だけ省略 |
| `checks.required.completeness` | 共通の `data.checks.required.completeness`。成功が 1 件以上なら `unconfirmed`、0 件なら共通項目も省略 |

- `approvals` は承認時の SHA を含む履歴で、現在も承認が有効かどうかは分からない。レビュー本文やログは含まない。
- `checks.required` は報告済みの必須チェックの集計。未報告と必須ルールなしは区別できない。`checks.problems` は失敗・取消・保留と各チェックの必須区分を示す。
- `mergeStateStatus` が `UNKNOWN` なら 300 ミリ秒後に一度だけ再取得する。結果に残る `UNKNOWN` は未確定を表す。

## CI の集計と待機

`pr checks` の `--failed-only` では `data.checks` に `fail` と `cancel` だけが残る。
`data.summary` は対象全体の `total`、`passed`（`skipping` を含む）、`pending`、`failed`（`cancel` を含む）を示す。
失敗がなくても保留中なら `checks` は空になる。`--required` は一覧と集計の両方を必須分に絞る。

`--wait` は指定した 40 桁の SHA、または `current` で開始時に固定した SHA を基準に 10 秒間隔で確認する。
対象が 0 件の場合も待機を続ける。待機期限は既定で 600 秒。待機中は途中結果を出力しない。

| 終了コード | `data.status` | 判定と確認箇所 |
|---|---|---|
| 0 | `passed` | 観測した対象が合格。後からチェックが追加される可能性がある |
| 3 | `failed` | 失敗したチェックを確認する |
| 4 | `headChanged` | 対象の `head` と現在の `actualHead` が異なる |
| 5 | `timeout` | `waitingFor` が `checks` なら対象 0 件、`completion` なら保留中、`unknown` なら一度も結果を取得できなかった |
| 6 | `unconfirmed` | `--required` で観測した必須分は合格したが、網羅性を確認できなかった |

期限切れの `pendingChecks` は最後に取得できた対象のうち保留中の名前と状態を示す。
`data.requiredStatus` は GitHub のマージ状態が `CLEAN` のときだけ `confirmed` になる。
必須分がすべて合格していても、Draft、承認不足、競合などで `unconfirmed` になり得る。

### 失敗の診断

診断は失敗・取消の項目に `annotations` を追加する。一覧自体は失敗だけに絞られない。
各注釈は `path`、`startLine`、`endLine`、`annotationLevel`、`title`（`null` 可）、`message` を含む。
注釈またはチェック実行 ID がないときは空配列になる。

ログ取得時は注釈に加えて `log` が付く。チェック実行 ID がない、リンクから対象リポジトリの Actions ジョブを特定できない、チェック実行または SHA が一致しない場合は `null` になる。
`log.text` はチェックごとに末尾 200 行かつ 64 KiB までで、機密情報はマスクされない。
先頭の省略は `truncated`、省いた改行数は `omittedLines`、バイト数は `omittedBytes` で分かる。

診断中の API エラーは取得全体の失敗になる。診断の制限時間は既定で 90 秒で、通常は最初の一覧取得も含む。
待機時は最後の結果だけを診断し、待機期限と診断の制限時間は別に扱う。

## 本文とコメント

`issue overview` の `data.issue` は本文、状態とその理由、子 Issue や依存関係の集計を含む。コメントは含まない。
`pr overview` の `data.pullRequest` は既定では本文を取得せず、`--include-body` で `body` と `detailsOmitted` が加わる。
PR の概要で `--include-details` を使うには本文の指定も必要になる。

PR 本文、PR・Issue のコメント、レビュー、スレッド内のコメントでは、閉じた `<details>` を既定で省く。
開いたブロック、不完全なタグや不正なタグ、コードや HTML コメント内のタグは残る。
本文を変更したときだけ `detailsOmitted` が真になる。`--include-details` では原文が返り、この値は偽になる。

### コメントとレビューの順序

どちらも全ページを取得し、同時刻なら `id` 順に並べる。
`--limit` は末尾の指定件数を古い順のまま返す。件数指定の範囲は 1〜100 件。

| 結果 | 並び順 | 項目 |
|---|---|---|
| `data.comments` | `createdAt` 昇順 | `id`、`url`、`author`、`body`、`createdAt`、`updatedAt`、`detailsOmitted` |
| `pr reviews` | `submittedAt` 昇順。日時が `null` のレビューは末尾に並び、`--limit` の件数にも含まれる | `id`、`author`、`state`、`body`、`submittedAt`、`commitOid`、`detailsOmitted` |

件数またはコメントの更新日時を指定した場合だけ、`totalCount` と `truncated` が付く。
件数は日時で絞った後、件数制限を適用する前の総数で、件数制限による省略があるときだけ `truncated` が真になる。

### コメントの差分取得

`--since` は指定時刻より後に更新されたコメントを返す。作成がそれ以前でも編集されていれば含む。
時刻は `YYYY-MM-DDTHH:MM:SS` に任意の小数秒と必須の `Z` または `±HH:MM` を付ける。
UTC に変換し、小数秒を切り捨てて比較する。不正な日付、時刻なし、小文字の t・z、うるう秒、UTC で年が 4 桁の範囲を外れる値は終了 2 になる。

取得中や同じ秒の編集を拾うには、前回の取得開始時刻の 1 秒前から取り直す。
たとえば開始が `2026-01-01T01:00:00Z` なら、次は `--since 2026-01-01T00:59:59Z` を使う。
`observedAt` や最大の `updatedAt` だけを次の境界にすると更新を取りこぼし得る。
`id` と `updatedAt` に加えて同じ秒の本文も比較し、重複を除く。
`truncated` が真なら、時刻を進める前に同じ範囲を件数制限なしで取り直す。

## PR の指摘と変更ファイル

`pr review-threads` の `data.reviewThreads` は既定では未解決だけを GitHub の応答順で返す。
各項目は `id`、`isResolved`、`isOutdated`、`path`、`line`、`originalLine`、`startLine`、`diffSide` を持つ。
一覧はコメントを取得しない。件数と最終更新時刻は詳細のコメント数と最大の `updatedAt` から求める。

`pr review-thread` は指定した 1〜20 件を入力順で `data.reviewThreads` に返し、1 件でも失敗すると部分結果を出さない。
認証中のレビュアーがまだ送信していないコメントは `state` が `PENDING` になる。
`--include-diff-hunk` で各コメントに `diffHunk` が加わる。

`pr head` が返すのは `data.pullRequest` の `number` と `headRefOid`（小文字の 16 進数 40 桁）だけ。
`pr files` の `data.files` は `path`、`status`、`additions`、`deletions` だけで、差分やファイル本文は取得しない。
`data.summary` の `total`、`additions`、`deletions` と `data.totalCount`（ファイル数）は PR 全体が対象。
一覧は既定で 20 件（指定範囲は 1〜100 件）で、GitHub 側の制限も含め全件を返せない場合は `data.truncated` が真になる。

## Issue の関係

`issue relations` の `data.parent` は親の概要または `null`。
`subIssues`、`blockedBy`、`blocking` はそれぞれ GitHub の応答順の `items` と `totalCount`、`truncated` を持つ。
各一覧に個別に上限（既定 20 件、指定範囲 1〜100 件）が適用され、総数が上限を超えると `truncated` が真になる。

関連先は別リポジトリの場合があるため、`repository` と `number` を組み合わせて識別する。
ほかの項目は `title`、`url`、`state`、`stateReason`、`assignees` で、本文やコメントは含まない。
不正・不完全な応答や GraphQL エラーでは部分結果を出さない。

## 検索とコミットからの逆引き

対象は 1 リポジトリに限る。指定がなく作業ディレクトリからも推定できない場合は失敗する。
検索条件で `repo:`、`org:`、`user:` や Issue・PR の種別（`is:`、`type:`）を追加・上書きできない。
検索・逆引きの上限は既定 20 件で、1〜100 件を指定できる。

検索では `totalCount` と `truncated` に加え、検索自体が不完全かを `incompleteResults` で確認する。
`issues` と `pullRequests` の各項目には `number`、`title`、`url`、`state`、`updatedAt` があり、Issue には `stateReason`（`null` 可）、PR には `isDraft` が付く。
検索種別と応答の `pull_request` の有無が矛盾すると取得に失敗する。

`pr for-commit` は 7〜40 桁の 16 進数だけを受け付け、ブランチ名などは通信前に拒否する。
結果は `repository`、検索と同じ形式の `pullRequests`、`truncated` で、空配列なら関連 PR はない。
