---
status: accepted
domain: files
summary: Finder・Dock・open -a から開く書類の種類は、拡張子を並べずに UTI の public.text と public.folder（と Markdown の net.daringfireball.markdown）を CFBundleTypeRole Editor・LSHandlerRank Alternate で宣言し、Markdown の UTI は export せず import し、ほかのアプリの既定を奪わない
related: [docs/spec/files.md, docs/spec/app.md, docs/spec/folders.md, src-tauri/tauri.conf.json, src-tauri/Info.plist, src-tauri/src/opening.rs, src-tauri/src/lib.rs, crates/with-editor-core/src/opening.rs, docs/manual-tests/files.md]
---

# 書類の種類は public.text とフォルダを Editor・Alternate で宣言し、Markdown の UTI は import する

## 背景
- Finder の「このアプリケーションで開く」・ダブルクリック・Dock のアイコンへのドロップで with-editor を選べるようにするには、Info.plist の `CFBundleDocumentTypes` に開ける書類の種類を宣言する必要がある（宣言のないファイルは Dock のアイコンが受けず、一覧にも出ない）
- [拡張子に関係なく開く](2026-11-29-open-any-text-file.md)と決め、開けるかは中身（バイナリの判定）で決める。書類の種類の登録はそこで別の Issue に回していた
- `.md` の UTI `net.daringfireball.markdown` は、macOS の版や入っているアプリによって宣言されていないことがあり、そのときの `.md` は `dyn.` の UTI になって `public.text` に当たらない
- Tauri は `bundle.fileAssociations` から `CFBundleDocumentTypes` を作るが、型の import（`UTImportedTypeDeclarations`）は書けない。`src-tauri/Info.plist` を置けば Tauri が作る Info.plist に足される
- TextEdit・CotEditor・VS Code は `.md` を既定で奪わない。人が入れたエディタで既定が勝手に変わるのは困る

## 決定
- `bundle.fileAssociations` に 2 つの種類を置く。`Text`（`LSItemContentTypes` が `public.text` と `net.daringfireball.markdown`）と `Folder`（`public.folder`）。どちらも `CFBundleTypeRole` を `Editor`、`LSHandlerRank` を `Alternate` にし、拡張子（`CFBundleTypeExtensions`）は書かない（`ext: []`）
- `src-tauri/Info.plist` で `net.daringfireball.markdown`（`public.plain-text` に従う、拡張子 `md`・`markdown`、`text/markdown`）を `UTImportedTypeDeclarations` に置く。export（`UTExportedTypeDeclarations`）はしない
- macOS がテキストと見なさないファイル（知られていない拡張子・拡張子なし）は一覧に出ないことを受け入れ、「その他…」・ウィンドウへのドロップ・`open -a` で開けるようにする（開けるかはバイナリの判定で決める）
- 渡されたものは「開く…」と同じ規則で開く。起動の途中に届いた頼みは、復元のダイアログと前回のウィンドウの開き直しを済ませるまで控える（`opening::LaunchRequests`）

## 却下した案
- 拡張子の一覧を並べる（`md`・`txt`・`csv`・`json`…）: いつまでも足りず、拡張子のない `Makefile` は書けない。`LSItemContentTypes` があると macOS は拡張子の一覧を見ないので二重の管理になる
- `public.data`・`public.item` を宣言する: 画像や動画など開けないファイルにも with-editor が出て、選ぶたびに `開けません` になる
- `LSHandlerRank` を `Default`・`Owner` にする: ほかに既定のアプリがない種類で with-editor が既定になり、入れただけでダブルクリックの動きが変わる。人が「情報を見る」で選んだときだけ既定にする
- `CFBundleTypeRole` を `Viewer` にする: 開いて編集し保存するアプリなので合わない。フォルダも、中のファイルを編集するウィンドウなので `Editor` に揃える
- Markdown の UTI を export する: 持ち主でない種類を export すると、ほかのアプリの宣言と食い違ったときに型の解決が乱れる。宣言がないときだけ効く import にする
- `NSDocument`・`NSDocumentController` に乗る: 最近使った項目の[自前の一覧](2026-11-29-recent-items-own-list.md)やタブの扱いと二重になる。Tauri の `RunEvent::Opened` で受ける

## 影響
- `FILE-211`〜`FILE-213`・`APP-085`〜`APP-087`・`FOLDER-030`。登録は Linux の CI で確かめられないので、`docs/manual-tests/files.md` で `.app` を作って `Info.plist` と Finder・Dock・`open -a` を確かめる
- 開く順・開く先・まとめたダイアログは `crates/with-editor-core/src/opening.rs`、ウィンドウとドロップは `src-tauri/src/opening.rs`
- 種類を足すとき（`public.folder` のほかのパッケージなど）は `fileAssociations` に足し、Alternate のままにする
