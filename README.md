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

実際のPRを対象に、`gh-loupe`と`gh api`で取得したJSONを比較しました。
`gh-loupe`では、AI Agentへ渡すトークン数を29〜98%削減できました。

| Scenario | `gh api` | `gh-loupe` | Reduction |
|---|---:|---:|---:|
| PR overview | 5,032 | 188 | 96% |
| Conversation comments | 11,099 | 6,581 | 41% |
| Review submissions | 30,242 | 21,413 | 29% |
| 未解決review threadの段階取得 | 55,134 | 982 | 98% |

手書きで未解決threadへ絞ったGraphQLとの比較でも、段階取得のtoken数は53%少なくなりました。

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

gh-loupe pr overview "$PR"
gh-loupe pr review-threads "$PR"
gh-loupe pr review-thread "$PR" REVIEW_THREAD_ID
gh-loupe pr checks --failed-only "$PR"
gh-loupe pr checks --failed-only --failed-diagnostics "$PR"
gh-loupe pr checks "$PR" --wait --head current
gh-loupe pr checks "$PR" --wait --head "$HEAD_SHA" --required --wait-timeout 900
```

各コマンドのオプションは、`gh-loupe pr checks --help` のようにコマンドの末尾に `--help` を付けて確認できます。

| Command | 取得内容 |
|---|---|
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
