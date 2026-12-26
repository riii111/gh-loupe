# gh-loupe

GitHubの情報を必要な分だけ安全に取得し、AI Agentのトークン消費を抑えるread-only CLIです。

<!-- Documentation boundary: README explains value and entry points; the Skill explains retrieval choices; command and schema details belong in docs/reference.md and --help. Do not duplicate every option when adding commands. -->

## Why

AI Agentに`gh`でGitHubを操作させる場合、`gh api`をそのまま許可すると、読み取りだけを許可するcommand ruleを書くのが難しくなります。
任意の操作は許可したくない。
しかし、実行のたびに承認を求めれば、頻繁に作業が止まります。

Claude CodeのautoモードやCodexのApprove for meのように、AI Agent自身にcommandの許可を判断させる機能もあります。
これらは便利ですが、Loop Engineeringで長時間taskを任せる場合、GitHub操作のたびにAIへ判断を委ねるより、実行できる操作をあらかじめ読み取りだけに絞る方が安全です。

`gh-loupe`は、そのために、開発中によく使うGitHubの読み取り操作だけを提供します。
command ruleで`gh-loupe`を許可すれば、個々の`gh api`について許可を判断する必要がありません。
Agentを長時間動かしても、`gh-loupe`経由ではGitHubの更新操作を実行できません。
承認待ちと許可判断にかかる時間も減らせます。

## Token efficiency

公開リポジトリ1件で、マージ済みPRのうちコメントが多い上位5件を選びました。
表はAI Agentへ渡すJSONのトークン数を5件分合計したものです。

| 取得する情報 | `gh api`（トークン） | `gh-loupe`（トークン） | 削減率 |
|---|---:|---:|---:|
| PR概要 | 28,123 | 945 | 96.6% |
| PR全体へのコメント（15件） | 80,294 | 54,792 | 31.8% |
| レビュー（87件） | 90,271 | 10,297 | 88.6% |
| 同じレビューの全文（`--include-details`） | 90,271 | 52,367 | 42.0% |
| 未解決の指摘（全120スレッド中13件） | 249,353 | 6,658 | 97.3% |

PR概要・コメント・レビューはREST APIの応答全体と比較しました。
`gh-loupe` はPR概要では本文を省いてCIの集計を返し、コメントやレビューでは閉じた `<details>` を既定で省きます。

未解決の指摘は、GraphQLで全スレッドの本文と差分を取得した場合と比較しました。
`gh-loupe` では `pr review-threads` で未解決の一覧を取得し、`pr review-thread` でその13件すべての本文を読みました。
GraphQLの出力も `--jq` で未解決分に絞ると17,462トークンになり、`gh-loupe` の既定出力との差は61.9%に縮まります。
`gh-loupe` でも `--include-details --include-diff-hunk` で全文と差分を含めると16,901トークンで、差は3.2%でした。

2026年12月20日に `gh` 2.106.0 と `gh-loupe` [`38404bd`](https://github.com/riii111/gh-loupe/commit/38404bd3797a187451d8701a501e3d031a4ad0ce) で計測しました。
各コマンドの標準出力を `o200k_base` で数えました。通信量や会話全体のトークン数は測っていません。

## Install

Git、Rust、Cargo、GitHub CLI（`gh`）を用意し、`~/.cargo/bin` を `PATH` に含めてください。
GitHub CLIで認証済みなら `gh auth login` は省略できます。

```bash
gh auth login
git clone https://github.com/riii111/gh-loupe.git
cd gh-loupe
```

利用するエージェントに合わせて、次のコマンドを実行します。
どちらも実行ファイルを既定で `~/.cargo/bin/gh-loupe` に配置します。
**配置先に既存のSkillがある場合は、表のディレクトリごと置き換わります。**

| エージェント | インストールコマンド | Skillの配置先 |
|---|---|---|
| Codex（既定） | `./install.sh` | `~/.codex/skills/gh-loupe` |
| Claude Code | `./install.sh --skill-root ~/.claude/skills` | `~/.claude/skills/gh-loupe` |

## Usage

成功時のJSONは常に一行で出力されます。最初から本文や全コメントを取得せず、必要な段階まで進めます。

```bash
PR=https://github.com/OWNER/REPO/pull/123

gh-loupe pr triage --author @me --exclude-drafts --compact --repo OWNER/REPO
gh-loupe pr triage 101 102 103 --compact --repo OWNER/REPO
gh-loupe pr head "$PR"
gh-loupe pr overview "$PR"
gh-loupe pr review-threads "$PR"
gh-loupe pr review-thread "$PR" REVIEW_THREAD_ID
gh-loupe pr checks --failed-only "$PR"
gh-loupe pr checks --failed-only --failed-diagnostics "$PR"
gh-loupe pr checks "$PR" --wait --head current --failed-only
gh-loupe pr checks "$PR" --wait --head "$HEAD_SHA" --failed-only --required --wait-timeout 900
```

マージ候補の確認には `pr triage` を使います。作者指定では既定で Draft も含みます。`--exclude-drafts` で Draft を除外できます。
AI に渡す JSON を短くするには `--compact` を付けます。[省略した項目の読み方](docs/reference.md#pull-request-triage)を参照してください。

CLI v0.16.0 から、`pr review-threads` は作成日時順から GitHub の応答順に変わり、`commentCount` と `lastUpdatedAt` を省きます。
全コマンド共通の `schemaVersion` は `1` のままです。

番号で指定するときは、`--repo OWNER/REPO` を付けるとリポジトリを推定する通信を省けます。
レビューした版のCIを待つときは、`--head` にその版のSHAを渡します。保留中のジョブ名も確認するには `--failed-only` を外します。

各コマンドのオプションは、`gh-loupe pr checks --help` のようにコマンドの末尾に `--help` を付けて確認できます。

| Command | 取得内容 |
|---|---|
| `pr triage` | 複数PRのマージ判断材料 |
| `pr head` | PR番号と現在のコミットSHA |
| `pr overview` | PRの状態、review decision、CI集計 |
| `pr comments` | PR全体へのコメント |
| `pr files` | PRの変更ファイル一覧 |
| `pr reviews` | review submission |
| `pr review-threads` | inline review threadの一覧 |
| `pr review-thread` | 指定したinline review thread |
| `pr checks` | checkと失敗診断 |
| `pr for-commit` | commitに関連するPR |
| `issue overview` | Issue本文と件数要約 |
| `issue comments` | IssueのConversation comment |
| `issue relations` | Issueの親子・依存関係 |
| `search issues` / `search prs` | repository内のIssue/PR検索 |

各コマンドの仕様とJSONの出力形式は[`docs/reference.md`](docs/reference.md)を参照してください。
