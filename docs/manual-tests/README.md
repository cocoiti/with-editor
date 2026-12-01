# 手で確かめる手順

自動化できない受け入れ条件（日本語の IME、アプリの WebView（WKWebView）に固有の表示、OS のメニュー・クリップボードなど）を、macOS のアプリを起動して手で確かめる手順を置く。自動化できる条件は、本体の MCP の受け入れテスト（`crates/with-editor-core/tests/acceptance/`）か画面の受け入れテスト（`e2e/`）に書く。

## 書き方

- SPEC の領域ごとに 1 ファイル（`docs/manual-tests/<領域>.md`）。骨組みの確かめは `scaffold.md`
- 1 つの手順は、見出しに受け入れ条件の ID を付ける（例 `## EDIT-005: 変換中にエージェントの編集が入る`）。根拠は SPEC の受け入れ条件だけ
- 各手順に「準備」「操作」「期待する結果」を書く。結果は画面で見える文言と状態で書く
- 確かめた人・日付・結果は PR の本文に残す（このファイルには書かない）

## 目次

| ファイル | 内容 |
|---|---|
| [scaffold.md](scaffold.md) | 骨組み |
| [app.md](app.md) | アプリの起動・設定 |
| [editor.md](editor.md) | エディタ |
| [files.md](files.md) | ファイルを開く・新しく作る |
| [folders.md](folders.md) | フォルダとサイドバー |
| [sync.md](sync.md) | 同時の変更の収束 |
| [agent-edits.md](agent-edits.md) | エージェントの編集の見え方 |
| [table.md](table.md) | 表の文書 |
| [chat.md](chat.md) | 文書のウィンドウのチャットの欄 |
| [comments.md](comments.md) | コメント |
| [preview.md](preview.md) | Markdown のプレビュー |

## アプリの起動

```sh
npm ci
npm run tauri dev
```
