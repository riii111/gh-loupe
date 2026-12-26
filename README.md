# gh-loupe

gh-loupe は、AI エージェントが GitHub の PR や Issue を必要な分だけ読める CLI です。

たとえば、PR に残った指摘を調べるときは、まず未解決のスレッドの場所を一覧で確認できます。
気になる箇所だけ本文を読めば、解決済みの議論や長い差分を会話に持ち込まずに済みます。

## 読み取りをまとめて許可する

エージェントに `gh api` の実行を広く許可すると、GitHub への書き込みもできてしまいます。
かといって、読み取るたびに承認を求めると、その都度作業が止まります。

gh-loupe が実行できるのは、あらかじめ用意した読み取り操作だけです。
エージェントの実行許可ルールに `gh-loupe` を追加すれば、更新操作を許可せずに承認待ちを減らせます。

## エージェントに渡す情報量

公開リポジトリ 1 件で、マージ済み PR のうちコメントが多い上位 5 件を調べました。
表は標準出力の JSON を `o200k_base` で数えた 5 件分の合計です。

| 取得内容 | `gh api`（トークン） | `gh-loupe`（トークン） |
|---|---:|---:|
| PR の概要 | 28,123 | 945 |
| 未解決の指摘（全 120 スレッド中 13 件） | 249,353 | 6,658 |

概要は REST の応答全体と、本文を省いて CI の集計を含めた出力を比べました。
指摘は GraphQL で全件の本文と差分を取得した場合と、未解決の一覧とその 13 件の本文を取得した場合の比較です。
`gh api` でも `--jq` で未解決分に絞ると 17,462 トークン、gh-loupe でも折り畳みの中身と差分を含めると 16,901 トークンでした。

計測日は 2026 年 12 月 20 日で、`gh` 2.106.0 と gh-loupe [`38404bd`](https://github.com/riii111/gh-loupe/commit/38404bd3797a187451d8701a501e3d031a4ad0ce) を使いました。
通信量や会話全体のトークン数は含みません。

## インストール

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

## 未解決の指摘を読む

例の URL を対象の PR の URL に置き換えて一覧を取得します。
最後のコマンドの `REVIEW_THREAD_ID` は、読みたいスレッドの `id` に置き換えてください。

```bash
PR=https://github.com/OWNER/REPO/pull/123
gh-loupe pr review-threads "$PR"
gh-loupe pr review-thread "$PR" REVIEW_THREAD_ID
```

結果は 1 行の JSON で返ります。
ほかの操作は `gh-loupe --help`、各操作の指定方法は `gh-loupe pr review-thread --help` のように確認できます。
省略された項目や終了コードの意味は[出力の読み方](skills/gh-loupe/references/output.md)を参照してください。
