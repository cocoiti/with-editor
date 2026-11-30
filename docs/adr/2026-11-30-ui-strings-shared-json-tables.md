---
status: accepted
domain: app
summary: 人に見せる文言はリポジトリの根の locales/ja.json・locales/en.json（同じキーの平らな JSON）に置き、本体（with_editor_core::i18n。include_str!）と画面（src/i18n.ts。JSON の import）が同じキーで引く。言語は起動のときに NSLocale の preferredLanguages を core の choose_language で 1 度だけ決め、画面へはウィンドウの initialization_script で渡す（gettext・Fluent・.lproj・navigator.language・IPC のコマンドは却下）
related: [docs/spec/app.md, locales/ja.json, locales/en.json, crates/with-editor-core/src/i18n.rs, src/i18n.ts, src-tauri/src/language.rs, src-tauri/src/windows.rs, src-tauri/src/relaunch.rs, src-tauri/Info.plist]
---

# 文言は 2 つの JSON の表に置き、本体と画面が同じキーで引く

## 背景
Issue #153 で、メニュー・シート（本体の Rust）、帯・知らせの一部（本体が文を作って画面に送る）、画面の欄・ボタン・読み上げ（TypeScript）を日本語と英語で出すことになった。同じ文言（「ファイルが見つかりません」の帯など）を本体と画面の両方が作っている箇所がある。言語は起動のときに 1 度だけ決め、macOS の優先する言語から日本語か英語を選ぶ（SPEC）。判定は Tauri に依存しない関数にして単体テストで確かめる。e2e は Vite で画面だけを動かし、IPC を模している（模していないコマンドは失敗する）。

## 決定
- 文言の表はリポジトリの根の `locales/ja.json`・`locales/en.json` の 2 つ。キーは `領域.名前` の平らな JSON、値の差し込みは `{名前}`。値の中に差し込んだ文字は置き換え直さない
- 本体は `with_editor_core::i18n` が `include_str!` で読み、`t`・`tf` で引く。画面は `src/i18n.ts` が JSON を import し、`t` で引く。キーの型は日本語の表から作り（`keyof typeof ja`）、英語の表のキーが足りないと型の確かめで落ちる。本体のコードが使うキーが表にあることは core の単体テストでソースを読んで確かめる
- 言語は `src-tauri/src/language.rs` が起動の最初に `NSLocale.preferredLanguages` を読み、`choose_language` で決めて `set_language`（`OnceLock`）に入れる。決める前（テスト・Vite だけの画面）は日本語
- 画面へは、ウィンドウを作るときの `initialization_script` で `window.__WITH_EDITOR_LANGUAGE__` に入れる。ないときは日本語
- `Info.plist` の `CFBundleLocalizations` を `en`・`ja` にし、macOS が出す部品の言語をそろえる
- 英語の文言は日本語から訳さず、macOS の標準のアプリ（NSDocument を使うアプリ・TextEdit）と Apple の HIG の定番の言い方に合わせる。メニューは HIG の標準のメニューの項目名（About with-editor・Settings…・Services・Hide with-editor・Hide Others・Show All・Quit with-editor、New・Open…・Open Recent › Clear Menu・Close Window・Save・Save As…・Duplicate…・Rename…・Move To…・Revert to Saved・Print…、Undo・Redo・Cut・Copy・Paste・Select All・Find › Find…・Find Next・Find Previous・Use Selection for Find、Minimize・Zoom・Bring All to Front）。保存の確かめのシートは NSDocument の文（「Do you want to save the changes made to the document “…”?」「Your changes will be lost if you don’t save them.」、ボタンは Save・Don’t Save・Cancel）。項目とボタンは title case、続けて入力を求める項目は末尾に「…」、アポストロフィと引用符は ’ “ ” にする（HIG の Menus・Alerts・Writing）。Preferences… ではなく、macOS 13 からの Settings… にする
- MCP がエージェントに返す文・ツールの説明・フックの応答・ログは表に入れない（SPEC の「言語によって変えないもの」）。エージェントの編集の状態の値（`未確認` など）やアプリの外の編集の名前のように、本体と画面の間で値として使う文字は日本語のまま送り、画面が出すときに表の言葉にする

## 却下した案
- gettext（`.po`）・Fluent（`.ftl`）のクレートと JS のライブラリ: 依存が増え、Rust と TypeScript で同じ書式を読む部品を 2 つ持つことになる。複数形の規則が要る文言は少なく、数を「Agent edits received: 3」の形にすれば足りる
- macOS の `.lproj` の `Localizable.strings` と `NSLocalizedString`: 画面（WebView）からは引けず、Linux の CI でテストできない
- 画面が `navigator.language` で決める: 本体と画面で言語がずれることがあり、起動している間に変わらないという SPEC を守れない
- 画面が IPC のコマンドで言語を問い合わせる: 描く前に待つ必要があり、e2e の模した IPC をすべて直す必要がある
- 英語を日本語の直訳にする（「Discard Changes」「Settings of with-editor」など）: macOS の利用者が見慣れた文言とずれ、ほかのアプリと同じ操作だと分かりにくい
- 本体と画面で表を分ける: 同じ帯の文言が 2 か所にでき、キーがずれる

## 影響
- APP-134〜APP-138。文言を足す・変えるときは、両方の表に同じキーを足す（APP-135 のテストが落ちる）
- 言語を 1 度だけ決めるため、英語で動かす受け入れテスト（APP-137）は別のテストのプログラム（`crates/with-editor-core/tests/language_en.rs`）にする
