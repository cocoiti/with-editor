---
status: superseded
superseded_by: 2026-11-29-folder-sidebar-watch-kqueue-on-macos
domain: folders
summary: フォルダのウィンドウのサイドバーの一覧は、見えている開いたフォルダだけをそれぞれ中のフォルダを含めずに notify で監視し（開いたフォルダそのものの消失・復活はその親を同じく監視して知る）、閉じたら監視をやめ、閉じている間の変化は開いたときに読み直す
related: [docs/spec/folders.md, crates/with-editor-core/src/folders.rs, src-tauri/src/folders.rs, src-tauri/src/commands/folders.rs, src/folders/sidebar.ts, src/folders/tree.ts]
---

# サイドバーは見えている開いたフォルダだけを、中のフォルダを含めずに監視する

## 背景
`docs/spec/folders.md` の「一覧の更新」は、サイドバーに出しているフォルダの中でファイル・フォルダが増えた・消えた・名前が変わったら 2 秒以内に一覧に出すことと、開いたフォルダそのものがなくなった・戻ってきたことを出すことを求める。開くフォルダには `node_modules`・`.git`・ビルドの出力など、中のフォルダとファイルがとても多いものがある。手元は macOS（FSEvents）、CI は Linux（inotify）で、監視のロジックは Tauri に依存しない `with-editor-core` に置く。文書のファイルの監視（[watch-parent-folder-with-notify](2026-11-28-watch-parent-folder-with-notify.md)）はすでに `notify` を使っている。

## 決定
- `folders::FolderWatcher` をフォルダのウィンドウごとに 1 つ持ち、`notify`（依存は増やさない）で、開いたフォルダと、見えている開いたフォルダ（開いた行のフォルダのうち親がすべて開いているもの）を、それぞれ `RecursiveMode::NonRecursive` で監視する
- 画面は行を開閉するたびに、見えている開いたフォルダの一覧をコマンド `folder_watch` で本体に渡す。外れたフォルダの監視はやめ、増えたフォルダの監視を始める。閉じている間の変化は追わず、行を開くたびに中身を読み直す
- 知らせのパスがどの見えている開いたフォルダの中かを決め（シンボリックリンクを解いた先のパスでも当てる）、200 ms まとめてから、変わったフォルダをイベント `folder-changed` で画面に渡す。画面はその階層だけを読み直す。何が変わったかは知らせの種類で決めず、読み直して決める
- 開いたフォルダそのものがなくなった・戻ってきたことは、開いたフォルダの親も中のフォルダを含めずに監視して知る。戻ってきたら開いたフォルダの監視を付け直す
- ウィンドウを閉じたら監視を捨てる。文書のファイルの監視（watch-parent-folder-with-notify）は変えない

## 却下した案
- 開いたフォルダを中のフォルダごと（`RecursiveMode::Recursive`）監視する: 作りは簡単だが、`node_modules` などで inotify の監視の数（上限がある）と知らせが中のフォルダの数だけ増え、出していない階層の変化まで受け取る
- 一定の間隔で見えている開いたフォルダを読み直す（ポーリング）: 2 秒以内に出すには短い間隔で読み続けることになり、10,000 件のフォルダでは重い
- 閉じた行のフォルダも監視し続ける: 閉じている間は出していないので要らず、開いたことのあるフォルダの数だけ監視が増える

## 影響
- FOLDER-004・FOLDER-021〜FOLDER-023: `crates/with-editor-core/tests/acceptance/folders.rs`（Linux の CI でも inotify で流れる）
- 閉じている中のフォルダの変化は知らせない。開いたときに読むので、出すものは変わらない
- エージェントにフォルダの一覧を見せないこと（[single-human-local-agents](2026-11-28-single-human-local-agents.md)）は変えない。一覧と監視は画面（人間）にだけ渡す
