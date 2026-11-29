---
status: accepted
domain: files
summary: アプリの外で名前・場所が変わった文書のファイルは、開いたとき・保存のあと・外部の変更を読んだあとに NSURL のブックマークを持ち、監視の知らせで読んでパスにファイルがないと決めたときだけブックマークを解決し、ファイルがある・ゴミ箱でない・ほかの開いている文書のパスでないときに「名称変更…」と同じく同じ文書のままパスを付け替え、文書のフォルダがなくなったら上のいちばん近いあるフォルダを監視して張り直す（watch-parent-folder-with-notify に足す決定）
related: [docs/spec/files.md, crates/with-editor-core/src/follow.rs, crates/with-editor-core/src/save.rs, crates/with-editor-core/src/watch.rs, crates/with-editor-core/src/sync.rs, crates/with-editor-core/src/recent.rs, crates/with-editor-core/Cargo.toml, src-tauri/src/lib.rs, src/document/tab.ts]
---

# 名前の変更・移動はブックマークで追いかけ、ないと決めたときだけ解決する

## 背景
`docs/spec/files.md` の「名前の変更・移動を追いかける」は、Finder・`mv`・`git mv` で開いている文書のファイルの名前やフォルダが変わったら、TextEdit などと同じく同じファイルを追いかけ、2 秒以内に文書を新しいパスの文書にすることを求める（それまでは `ファイルが見つかりません` の帯になっていた）。一方で、エディタや git の一時ファイルからの置き換え・`a.md` を `a.md~` に動かして作り直す書き方は、今までどおり同じパスの外部の変更として扱わなければならない。ゴミ箱への移動は削除と同じに扱う。監視は `2026-11-28-watch-parent-folder-with-notify` のとおりファイルのあるフォルダを notify で見ており、何が変わったかは知らせの種類でなくファイルを読んで決めている。フォルダそのものの名前が変わったり消えたりすると、そのフォルダの監視は役に立たなくなる。CI は Linux で、追いかけのロジックは `with-editor-core` に置く。

## 決定
- 依存に macOS だけ `objc2`・`objc2-foundation`（Tauri がすでに使っている版。`NSURL`・`NSData`・`NSError` の機能）を `with-editor-core` に足し、`follow::SystemLocator` が NSURL のブックマーク（`bookmarkDataWithOptions:…`・`URLByResolvingBookmarkData:…`。UI を出さず、ボリュームをマウントしない）を作る・解決する。ほかの OS では作らない（追いかけない）。手がかりの作り方は `follow::Locator` で差し替えられ、テストは inode で探す代わりを使う
- ブックマークは、文書を開いたとき・保存（「別名で保存…」・名称変更・移動を含む）で書けたとき・外部の変更でファイルを読めたときに作り直して保存の状態に持つ
- 監視の知らせで 200 ms まとめて読んだ時点でパスにファイルがないときだけ解決する（読めるなら今までどおり外部の変更）。得た場所にファイルがあり、ゴミ箱（`~/.Trash`・`.Trashes`）の中でなく、ほかのウィンドウの文書のパスでないときだけ追いかけ、外れれば `ファイルが見つかりません` の帯を出す。帯が出ている間も知らせのたびに同じく試す
- 追いかけは `Saver::relocate`（`2026-11-29-relocate-open-document`）と同じく書き込みのロックの中で文書のパス・控えの書き先・監視の先を付け替え、そのあと新しいパスのファイルを外部の変更と同じに扱う。知らせは追いかけた知らせ 1 つにまとめ、取り込みの知らせは出さない。最近使った項目は先頭に足さず同じ位置で置き換える
- 監視は、文書のフォルダがなければ上のフォルダのうちあるもののいちばん近いものを見て、知らせのたびに見るフォルダを決め直す（作り直されたフォルダは inode で見分けて張り直す）。フォルダの監視の決まり（中のフォルダを含めない・200 ms まとめる・読んで決める）は変えないので、`watch-parent-folder-with-notify` は置き換えずに足す

## 却下した案
- notify の rename の知らせの組（From と To）で新しい名前を知る: FSEvents は組を保証せず、別のフォルダへの移動は見ていないフォルダに入るので知らせが来ない。一時ファイルからの置き換えも rename なので、置き換えと名前の変更を知らせの種類で見分けることになり、読んで決める決まりと食い違う
- inode を覚え、なくなったら同じフォルダ（とその近く）を探す: 別のフォルダへの移動・フォルダの名前の変更を探す範囲が決まらず、APFS の inode の使い回しで別のファイルに取り違える。ボリュームをまたぐと意味がない
- 今までどおり削除として扱い、帯の「別の場所に保存」で選び直させる: Issue #55 の求め（追いかける）に応えない
- 知らせのたびに解決し、パスにファイルがあってもブックマークの先を優先する: `a.md~` に動かして作り直す書き方で古いファイルを追いかけてしまう

## 影響
- FILE-217〜FILE-232（FILE-010・FILE-041 は追いかけない側として同じ意味のまま）。`crates/with-editor-core/src/follow.rs`・`save.rs`（`Checked::Followed`・`Saver::start_following`）・`watch.rs`・`sync.rs`（`with_follow`・`with_followed_listener`）・`recent.rs`（`RecentItems::replace`）、`src-tauri/src/lib.rs`、`src/document/tab.ts`（`document-followed` の知らせ）
- ブックマークを作る・解決する処理は `follow::Locator` のトレイトで差し替える（単体テスト・受け入れテストは偽物を使う）。macOS の API を呼ぶ実装と `objc2` の依存は `#[cfg(target_os = "macos")]` の中だけに置き、ほかの OS の `SystemLocator` は手がかりを作らず「解決できない」（`None`）を返す。`with-editor-core` は Tauri なしでビルドできるまま（`2026-11-28-ci-excludes-tauri-crate`）
- ファイルのパスの付け替え（文書のパス・控えの書き先）は `Saver::relocate` と追いかけで同じ関数（`save.rs` の `repoint`）を使う
- アプリを閉じている間の名前の変更は追わない（ブックマークは記録に書かない）。macOS のほかの OS では今までどおり帯になる
