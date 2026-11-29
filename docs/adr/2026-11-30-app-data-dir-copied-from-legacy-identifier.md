---
status: accepted
domain: app
summary: アプリの ID を local.with-editor.desktop にし、新しいアプリのデータのフォルダがないときは以前のフォルダ（local.with-editor.app）を権限ごと一時のフォルダに写してから名前を変えて引き継ぎ（以前のフォルダは消さない）、写せなければその起動の間は以前のフォルダを読み書きして接続情報の下に知らせる
related: [docs/spec/app.md, docs/spec/files.md, src-tauri/tauri.conf.json, src-tauri/src/lib.rs, crates/with-editor-core/src/data_dir.rs, crates/with-editor-core/src/server.rs, src/app/connection-info.ts, scripts/claude-code/pre-tool-use.sh, docs/spec/mcp.md]
---

# アプリの ID を local.with-editor.desktop にし、以前のデータのフォルダを写して引き継ぐ

## 背景
アプリの ID（`tauri.conf.json` の `identifier`、`CFBundleIdentifier`）が `local.with-editor.app` で、Tauri のビルドが「`.app` で終わる ID はアプリのバンドルの拡張子とまぎれる」と警告していた（Issue #67）。Tauri はこの ID をアプリのデータのフォルダ（`~/Library/Application Support/<ID>/`）の名前にも使うので、ID を変えるとトークン・ポート・未保存の変更の控え・最近使った項目・ウィンドウの記録が新しいフォルダに見えなくなる。トークンが変わるとエージェントの登録をやり直す必要があり、控えが見えないと強制終了で打った文字を失う。フックのスクリプト（`scripts/claude-code/pre-tool-use.sh`）も設定ファイルの場所を決め打ちで持っている。

## 決定
- ID は `local.with-editor.desktop`。アプリのデータのフォルダはこの名前のフォルダ
- 起動のとき、設定・記録・控えを読む前に使うフォルダを決める（`data_dir::resolve`）。新しいフォルダがあればそれだけを使う。なく、以前のフォルダがあれば中身をすべて（知らないファイルも）権限とシンボリックリンクのまま写す
- 写すのは同じ親の一時のフォルダ（`.local.with-editor.desktop.migrating`）で、写し終えてから `rename` で新しい名前にする。前の起動が残した一時のフォルダは始める前に消す
- 以前のフォルダは消さず、書き換えない（移動ではなく複写）
- 写せないときは一時のフォルダを消し、その起動の間は以前のフォルダを読み書きする。接続情報の下に「以前のデータを引き継げません: {理由}」（`ConnectionInfo.migrationError`）を出し、標準エラー出力にも残す。次の起動でまた写すのを試す
- WebView のデータ（`~/Library/WebKit/`）は引き継がない（画面は localStorage などに残すものを持たない）
- フックのスクリプトは、`WITH_EDITOR_SETTINGS` がなく新しいフォルダの `settings.json` もないときは以前のフォルダの `settings.json` を読む（写せなかった起動の間もフックが効くように）

## 却下した案
- ID をそのままにして警告を受け入れる: macOS の慣習に反し、Finder・LaunchServices で `.app` の名前とまぎれる。直すなら利用者の少ない未リリースのうち
- 以前のフォルダを `rename` で移す: 速く容量も使わないが、前の版のアプリに戻したときにトークン・控えがなくなる。人のデータを消す方向の操作は避ける（Issue の申し送り）
- アプリのデータのフォルダを ID に依らない固定の名前（`with-editor` など）にする: Tauri の `app_data_dir` の決まりから外れ、ほかのプラグインのデータの場所と分かれる
- 写せないときに新しいフォルダで既定から始める: トークンが変わってエージェントの登録が切れ、控えが復元されない。人が気づかないうちにデータが分かれる
- 写せないときにダイアログで止める: 起動して編集はできるので、止めるほどではない。接続情報の下の文で十分に気づける（「設定を保存できません」と同じ扱い）
- ファイルを 1 つずつ新しいフォルダに直接写す: 途中で失敗すると中途半端なフォルダが残り、次の起動で「ある」とみなして以前のデータを読まなくなる

## 影響
- `APP-001`・`APP-002`・`APP-012`・`APP-018`（場所の変更）、`APP-123`〜`APP-126`、`MCP-095`
- `docs/manual-tests/` と `README.md` のパス、フックのスクリプトの `WITH_EDITOR_SETTINGS` の既定（以前のフォルダへの戻り先を含む）
- `CFBundleIdentifier` の変更で、既定のアプリ・「ファイルとフォルダ」の許可などは OS では別のアプリとして扱われる（確かめ方は `docs/manual-tests/app.md`）
