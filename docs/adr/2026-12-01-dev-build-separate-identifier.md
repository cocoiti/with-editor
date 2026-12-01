---
status: accepted
domain: app
summary: 開発用のビルド（デバッグのビルド）は、build.rs が debug_assertions のときだけ src-tauri/tauri.dev.conf.json（ID local.with-editor.desktop.dev・名前 with-editor Dev）を TAURI_CONFIG で tauri.conf.json に重ね、以前のデータのフォルダからは引き継がず、ポートの既定値を 39218、登録の名前を with-editor-dev にする。フックのスクリプトの既定は配るビルドのまま
related: [docs/spec/app.md, docs/spec/mcp.md, src-tauri/build.rs, src-tauri/tauri.dev.conf.json, src-tauri/tauri.conf.json, src-tauri/src/lib.rs, src-tauri/src/menu.rs, src-tauri/src/windows.rs, crates/with-editor-core/src/build.rs, crates/with-editor-core/src/data_dir.rs, crates/with-editor-core/src/settings.rs, crates/with-editor-core/src/server.rs, scripts/claude-code/pre-tool-use.sh, src-tauri/tests/support, scripts/screenshots/capture.py, docs/development.md]
---

# 開発用のビルドは build.rs が tauri.dev.conf.json を重ねて別の ID・ポート・名前にし、配るビルドのデータに触れない

## 背景
開発用のビルドと配るビルドが同じ ID `local.with-editor.desktop` と既定のポート `39217` を使っていたため、`make dev` を動かすと配るビルドの設定ファイル（トークン）・ウィンドウの記録・控えを読み書きし、同時に起動するとポートがぶつかっていた（Issue #203）。[2026-11-30-app-data-dir-copied-from-legacy-identifier](2026-11-30-app-data-dir-copied-from-legacy-identifier.md) の引き継ぎも、開発用のビルドが以前のデータのフォルダを読む経路になる。その ADR の決定は配るビルドについてのものなので変えず、この ADR は開発用のビルドの分け方を足す。

開発用のビルドは `npx tauri dev` だけでなく、Tauri の CLI を通らない `cargo build`・`cargo test`（`make e2e-app`・`make check-launch`・Linux の Docker の E2E）でも作る。`tauri::generate_context!` はコンパイルのときに設定を読む。

## 決定
- 開発用のビルドはデバッグのビルド（`debug_assertions`。`webdriver` の feature の有無に依らない）。配るビルドはリリースのビルド
- ID と名前の上書きは `src-tauri/tauri.dev.conf.json`（`identifier`・`productName` だけ）に置き、`src-tauri/build.rs` が `CARGO_CFG_DEBUG_ASSERTIONS` のときだけ、Tauri の CLI の `--config` と同じ環境変数 `TAURI_CONFIG`（JSON の merge patch。CLI から渡された値があればその上に重ねる）にして、`tauri_build` と `cargo:rustc-env`（`generate_context!`）に渡す。`tauri.conf.json` は配るビルドの値のまま、分岐を入れない
- ID がアプリのデータのフォルダの名前を決める。起動したアプリは ID からビルドを見分け（`BuildKind::from_identifier`）、ポートの既定値（`39218`）・以前のデータのフォルダから引き継ぐか（しない）・登録の名前（`with-editor-dev`）をそこから決める。メニュー・開始ウィンドウの題名の名前は同じ条件の `cfg!(debug_assertions)` で決める
- 開発用のビルドは `local.with-editor.desktop`・`local.with-editor.app` を読まず、写さず、書き換えない。初めての起動では新しいトークンで設定ファイルを作る
- フックのスクリプトの既定は配るビルドの設定ファイルのまま。開発用のビルドには `WITH_EDITOR_SETTINGS` で向ける
- Dock のアイコンは配るビルドと同じ（DEV の帯は付けない。SPEC の仮定）

## 却下した案
- `tauri dev --config tauri.dev.conf.json`（Makefile・npm のスクリプトで渡す）だけにする: `cargo build`・`cargo test` で作る E2E のビルドに効かず、テストが配るビルドの ID のフォルダを使い続ける
- `tauri.conf.json` を開発用の値にし、リリースのときに `--config` で配るビルドの値に戻す: 渡し忘れたリリースが開発用の ID で配られ、利用者のデータのフォルダが変わる。間違えたときの害が配る側に出る
- ID を変えず、実行時に `cfg(debug_assertions)` でデータのフォルダの名前だけを変える: Tauri の `app_data_dir`・WebView のデータ・埋め込みの `Info.plist`（Dock の名前）は ID と `productName` から決まるので、一部だけが分かれる
- 開発用のビルドも配るビルドのフォルダから写して引き継ぐ: 開発中のデータの形の変更が配るビルドのデータと混ざり、トークンが同じになって両方を同時に登録できない
- ポートの既定値を同じにし、ぶつかったら別のポートを選ぶ: 起動のたびにポートが変わり得て、Claude Code の登録が切れる

## 影響
- `APP-164`〜`APP-170`、`MCP-098`、`APP-141`（配るビルドの確かめは変わらない）
- 本物のアプリの E2E（`src-tauri/tests/support` の `IDENTIFIER`、`src-tauri/tests/launch.rs`）・撮影のスクリプト（`scripts/screenshots/capture.py`）・`docs/manual-tests/` の `npm run tauri dev` の手順は開発用のビルドの値を使う。cask の `zap`・`docs/agents.md`・README のパスは配るビルドのもので変えない
