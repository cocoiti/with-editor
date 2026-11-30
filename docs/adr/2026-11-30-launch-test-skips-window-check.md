---
status: accepted
domain: app
summary: 起動のテスト（APP-127）は、ウィンドウの一覧が取れない環境ではウィンドウの確かめだけを飛ばして ::warning:: を出し、プロセスの生死と MCP の応答で判定する。CI の launch のジョブは落ちたら CI 全体を失敗にする
related: [docs/spec/app.md, src-tauri/tests/launch.rs, Makefile, .github/workflows/ci.yml, README.md]
---

# 起動のテストは、ウィンドウの一覧が取れなければウィンドウの確かめだけを飛ばす

## 背景
起動のテスト（`src-tauri/tests/launch.rs`、APP-127）は、10 秒たってもプロセスが動いていること・ウィンドウが出ていること（CoreGraphics のウィンドウの一覧）・MCP の `list_documents` が成功することを確かめる。macOS の runner（`with-editor-macos`）では GUI のセッションに入れ直しても `CGWindowListCopyWindowInfo` が null を返し、2 件とも落ちた。画面収録の許可などの runner の設定は人間の作業待ちで、その間 launch のジョブを `continue-on-error: true` にしていたため、CI で起動のクラッシュを捕まえられなかった。#150 のクラッシュはウィンドウがキーになったとき（起動して 1〜2 秒）に起きたので、プロセスが 10 秒動き続けて MCP が応えることが一番の確かめになる。

## 決定
- ウィンドウの一覧が null のとき（と、手元でその経路を通すための `WITH_EDITOR_LAUNCH_NO_WINDOW_LIST=1` のとき）は、ウィンドウの確かめだけを飛ばし、理由と `::warning::` を出す。プロセスの生死と MCP の応答（ファイルを渡したときは一覧にそのファイルが出る）はいつも確かめる
- 一覧が取れる環境（手元の macOS）では今までどおりウィンドウも確かめる
- `make check-launch` は `--nocapture` で流し、通ったテストの `::warning::` も CI のログに出す
- launch のジョブの `continue-on-error` を外し、落ちたら CI 全体を失敗にする
- SPEC（APP-127）の文言は変えない

## 却下した案
- runner の設定（画面収録の許可など）が済むまで `continue-on-error: true` のままにする: その間、起動のクラッシュを CI で捕まえられない
- 一覧が null なら落とす（今まで）: 環境のせいで毎回落ち、ジョブを失敗にできない
- 一覧の代わりにアクセシビリティ（AXUIElement）でウィンドウを数える: アクセシビリティの許可が要り、同じく人間の設定待ちになる
- 一覧が取れないことを黙って通す: ウィンドウを確かめていないことが CI のログから分からない

## 影響
- APP-127。`src-tauri/tests/launch.rs`・`Makefile` の `check-launch`・`.github/workflows/ci.yml` の `launch`・`README.md` の「テスト」と「CI」
- runner でウィンドウの一覧が取れるようになると、テストはそのままウィンドウも確かめる（`::warning::` が出なくなる）
