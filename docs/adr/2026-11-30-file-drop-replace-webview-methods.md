---
status: accepted
domain: files
summary: ウィンドウへのファイルのドロップは Tauri の受け口を切り、WebView のクラス（wry の WryWebView）のドラッグの 4 つのメソッドの実装をその場で差し替えて（実体のクラスは替えない）、中身にファイルがあるときだけ本体で受け、ないとき（文字のドラッグ）は元の実装（WebKit）に渡す
related: [docs/spec/files.md, docs/spec/app.md, src-tauri/src/file_drop.rs, src-tauri/src/opening.rs, src-tauri/src/windows.rs, src-tauri/src/relaunch.rs, src-tauri/tests/launch.rs, docs/manual-tests/files.md, Makefile, .github/workflows/ci.yml]
---

# ファイルのドロップは WryWebView のドラッグのメソッドの実装を差し替えて受け、WebView のクラスは替えない

## 背景
- `docs/adr/2026-11-29-file-drop-split-from-text-drag.md` は、Tauri の受け口を切り、WKWebView の実体のクラス（`WryWebView`）を、ドラッグの 4 つのメソッドだけを差し替えた子のクラスに `object_setClass` で替えると決めた（Tauri の受け口ではファイルを含まないドラッグも WebKit に届かず、HTML のドロップではパスが取れないため。この背景は変わらない）
- この子のクラスに替えた WebView があるウィンドウを AppKit が前にしてキーにすると、`-[NSView safeAreaRect]` から `NSDP_getComputedPropertyValue` が `Assertion failed: (imp != NULL)`（または SIGSEGV）で落ちる（macOS 26、Issue #150。`WITH_EDITOR_OPEN` 付きで起動して 1〜2 秒）。AppKit の動的なプロパティ（NSDynamicProperties）は実体を作ったときのクラスで計算の実装を覚えるらしく、あとから替えたクラスでは引けない。`+initialize` を先に呼ばせても落ちる
- AppKit の内部の振る舞いなので、実体のクラスを替える方式では直せない

## 決定
- アプリのすべてのウィンドウで Tauri の受け口を切る（`file_drop::disable`。前の決定のまま）
- 最初にウィンドウの WebView を受けるとき（`file_drop::watch`）に、その実体のクラス（wry の `WryWebView`）の `draggingEntered:`・`draggingUpdated:`・`draggingExited:`・`performDragOperation:` の実装を、前の実装を控えてから `class_replaceMethod` で差し替える。1 回だけで、WebView の実体のクラスは替えない。クラスが継いでいるだけのメソッドは、そのクラスに足し、親（WKWebView）の実装は替えない
- 差し替えた実装は、受けると登録した WebView へのドラッグで、ペーストボードにファイルの URL があるときだけ本体で受ける（受けるウィンドウでは `opening::drag_drop` に渡し、受けないウィンドウでは `NSDragOperationNone`）。それ以外は控えた前の実装（wry から WebKit）を呼ぶ
- 起動して落ちないこと（APP-127）を、アプリを本当に起動する `src-tauri/tests/launch.rs`（`#[ignore]`）で確かめ、手元の macOS の `make check`（`make check-launch` の段）と、CI の Mac mini の macOS 本体の self-hosted runner（`[self-hosted, with-editor-macos]`、GUI のセッション）の `launch` のジョブで流す。Linux の `check` のジョブは Tauri のクレートを除いたまま（`docs/adr/2026-11-28-ci-excludes-tauri-crate.md`）。テストはアクセシビリティ・画面収録の許可が要らない形にする（プロセスが動いているか・ウィンドウの一覧の持ち主と層・MCP の応答だけを見る）

## 却下した案
- 子のクラスに替える方式のまま、`+initialize` を先に呼ばせる・替える時点をずらす: `+initialize` を呼ばせても落ちた。AppKit の内部に頼った回避で、版ごとに落ちうる
- 前の ADR が method swizzling を却下した理由（すべての WebView に効く・wry の実装を上書きする）: アプリの WebView はどれも `watch` を通るので全部に効いても同じで、wry の実装は控えて呼ぶので上書きしても振る舞いは同じ。落ちない方を取る
- 起動のテストを手元の `make check` だけで流す: 手元で流し忘れると main に落ちる起動が入る。Mac mini の macOS 本体に GUI のセッションで動く runner が用意された（product-owner、2026-11-30）ので、CI でも流す
- 起動のテストを Linux の `check` のジョブで流す: Linux の VM では Tauri のクレートをビルドしない（`docs/adr/2026-11-28-ci-excludes-tauri-crate.md`）
- 起動のテストを `cargo test --workspace` に入れる（`#[ignore]` にしない）: 画面のビルドを埋め込まないバイナリになり、`cargo test` のたびにウィンドウが出てキーを取る

## 影響
- `FILE-214`・`FILE-215`・`FOLDER-030`・`APP-127`。AppKit からのドラッグの渡し方は前と同じく `docs/manual-tests/files.md` の手順で確かめる
- wry の `WryWebView` がドラッグの 4 つのメソッドを持つ形に頼る。Tauri・wry の版を上げるときは、手動の手順と `make check-launch` を流し直す
- `make check` がアプリを 2 回起動して 10 秒ずつ待つ（ウィンドウが前に出る）
