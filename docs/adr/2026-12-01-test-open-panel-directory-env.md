---
status: accepted
domain: cross
summary: E2E は開く画面（Cmd+O）でパスを打たず、開発用のビルドが環境変数 WITH_EDITOR_TEST_OPEN_PANEL_DIR（WITH_EDITOR_WEBDRIVER=1 のときだけ読む）で決めた最初のフォルダの一覧から行を選んで「開く」を押す。口は webdriver の feature を付けたデバッグのビルドにだけ入れる
related: [docs/spec/app.md, src-tauri/src/webdriver.rs, src-tauri/src/files.rs, src-tauri/tests/support, src-tauri/tests/ax/with-editor-ax.swift, src-tauri/tests/release_build.rs]
---

# テストのときだけ開く画面の最初のフォルダを環境変数で決める

## 背景
- 開く画面（NSOpenPanel）を使う E2E（APP-037・APP-072）は、「フォルダへ移動」の欄にパスを入れて確定する形だった。macOS 15 のホストの runner では欄の確定が効かず、開く画面が閉じないまま落ちる（Issue #172）
- 欄に AX で値を入れ、最後の 1 文字を実際のキー入力で打つ形も試したが、CI で 3 回とも落ちた。開く画面の中身を別のプロセスが描くことがあり、キーと欄の確定の届き方をテストから決められない
- 開く画面は tauri-plugin-dialog（rfd）で出していて、最初のフォルダ（`directoryURL`）は決められる

## 決定
- 開発用のビルド（`webdriver` の feature を付けたデバッグのビルド）は、`WITH_EDITOR_WEBDRIVER=1` で起動し、環境変数 `WITH_EDITOR_TEST_OPEN_PANEL_DIR` が空でないとき、Cmd+O の開く画面の最初のフォルダをその値にする。口の範囲は WebDriver の口（[2026-11-30-webdriver-port-opt-in-env](2026-11-30-webdriver-port-opt-in-env.md)）と同じで、feature を付けないビルド・配るビルドには処理も名前も入らない
- テストの補助はいつもこの環境変数をテストの `docs` のフォルダにして起動する。開く画面が出たら、アクセシビリティの API で一覧の行（表示名が開くファイルの名前）を選ばれた状態にし、識別子 `OKButton` のボタンを押す。各段は条件で待つ
- 配るビルドの確かめ（APP-141）は、実行ファイルにこの環境変数の名前が含まれないことも見る
- SPEC の受け入れ条件（Cmd+O の開く画面から開く）は変えない。開く画面はふだんと同じ部品で、変わるのは最初に出るフォルダだけ

## 却下した案
- 「フォルダへ移動」の欄を使い続ける: 上の背景のとおり、runner で確定を確かにできない
- WebDriver の口や MCP からファイルを開いて代える: Cmd+O と開く画面を通す条件を確かめられなくなる
- 環境変数を `WITH_EDITOR_WEBDRIVER` なしでも読む: 口の範囲が 2 つに分かれる。テストだけが使うので WebDriver の口に合わせる

## 影響
- `src-tauri/src/webdriver.rs` の `open_panel_directory`、`src-tauri/src/files.rs` の `open_file`、`src-tauri/tests/support/`（起動の環境変数と `Ax::open_in_panel`）、`src-tauri/tests/ax/with-editor-ax.swift` の `select-file`、`src-tauri/tests/release_build.rs`
- 開発者が `WITH_EDITOR_WEBDRIVER=1 make dev` で動かしても、`WITH_EDITOR_TEST_OPEN_PANEL_DIR` を付けなければ開く画面は変わらない
