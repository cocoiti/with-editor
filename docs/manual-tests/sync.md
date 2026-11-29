# 同時の変更の収束

SPEC: [docs/spec/sync.md](../spec/sync.md)。アプリの文書のウィンドウと、実際の Claude Code からのツールの呼び出しで確かめる。本体と画面の同期の仕組みは `crates/with-editor-core/tests/acceptance/sync.rs`・`e2e/sync.spec.ts` でも確かめる。

## 準備（共通）

- 確かめる文書を用意する（例 `/tmp/with-editor-sync.md`）
- `npm run tauri dev` で起動し、メニューの「開く…」（Cmd+O）で `/tmp/with-editor-sync.md` を開く（デバッグのビルドでは `WITH_EDITOR_OPEN=/tmp/with-editor-sync.md npm run tauri dev` でも開ける）
- 開始ウィンドウに出ているコマンドで Claude Code に with-editor を登録する

## SYNC-014: 人間が打っている間のエージェントの置き換えが両方残る

準備
- 文書を 12 行にし、2 行目を `古い`、10 行目を空の行にしておく

操作
1. 文書のウィンドウで 10 行目にカーソルを置き、`人間の文` をゆっくり打ち始める
2. 打っている間に、Claude Code から `replace_text` で `oldText: "古い"`・`newText: "新しい"` を呼ばせる
3. `人間の文` を打ち終えたら、Claude Code から `read_document` を呼ばせる
4. Cmd+S を押し、`cat` でファイルを見る

期待する結果
- ウィンドウの 2 行目が `新しい` になり、10 行目に `人間の文` が残る（打った文字は消えず、カーソルは打っていた位置のまま）
- 手順 3 の `read_document` の 2 行目が `新しい`、10 行目が `人間の文`
- 手順 4: ファイルの 2 行目が `新しい`、10 行目が `人間の文`

## SYNC-008: エージェントの編集が 0.5 秒以内にウィンドウに出る

操作
1. 文書のウィンドウを見ながら、Claude Code から `insert_text` で `at: "end"`・`text: "エージェントの文\n"` を呼ばせる

期待する結果
- Claude Code に成功の結果が出たのとほぼ同時（0.5 秒以内）に、ウィンドウの末尾に `エージェントの文` が出る
- 続けて Cmd+Z を押しても `エージェントの文` は消えない（EDIT-004）
