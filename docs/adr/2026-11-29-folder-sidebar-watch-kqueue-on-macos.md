---
status: accepted
domain: folders
summary: サイドバーの一覧は見えている開いたフォルダ（と開いたフォルダの親）だけをそれぞれ中のフォルダを含めずに監視し、macOS は FSEvents が混むと数秒遅れるので kqueue で直に、ほかは notify で監視する
related: [docs/spec/folders.md, crates/with-editor-core/src/folders.rs, crates/with-editor-core/src/folders/kqueue.rs, src-tauri/src/folders.rs, src-tauri/src/commands/folders.rs, src/folders/sidebar.ts, src/folders/tree.ts]
---

# サイドバーは見えている開いたフォルダだけを監視し、macOS は kqueue で監視する

## 背景
`docs/spec/folders.md` の「一覧の更新」は、サイドバーに出しているフォルダの中でファイル・フォルダが増えた・消えた・名前が変わったら 2 秒以内に一覧に出すことと、開いたフォルダそのものがなくなった・戻ってきたことを出すことを求める。開くフォルダには `node_modules`・`.git` など中身のとても多いものがある。手元は macOS、CI は Linux（inotify）で、監視のロジックは Tauri に依存しない `with-editor-core` に置く。

前の決定（[folder-sidebar-watch-expanded-only](2026-11-29-folder-sidebar-watch-expanded-only.md)）は macOS でも `notify`（FSEvents）で監視した。FSEvents は知らせを `fseventsd` を通して届けるため、ほかの処理（Spotlight の索引、並行するビルドやテスト）でディスクが混むと知らせが遅れる。負荷の高い Mac で測ると、ファイルを作ってから知らせが届くまで FSEvents は最大 1.7 秒（受け入れテストでは 4.58 秒）かかり、同じ時に kqueue は 10 ms 未満だった。FOLDER-004・FOLDER-021・FOLDER-022 は 10 回に 1 回ほど 2 秒を超えた。

## 決定
- `folders::FolderWatcher` をフォルダのウィンドウごとに 1 つ持ち、開いたフォルダとその親と、見えている開いたフォルダ（開いた行のフォルダのうち親がすべて開いているもの）を、それぞれ中のフォルダを含めずに監視する
- macOS は `folders::kqueue::KqueueDirWatcher`（`notify::Watcher` を実装した自前の監視。依存に `libc` を足す）で監視する。フォルダごとに `O_EVTONLY` で開いて `EVFILT_VNODE` を付け、`NOTE_WRITE` で中身を読み直して前の名前と種類と比べ、増えた・消えた・種類が変わったもののパスを知らせる。フォルダそのものの `NOTE_DELETE`・`NOTE_RENAME`・`NOTE_REVOKE` はフォルダのパスで知らせる。ほかの OS は `notify` の `RecommendedWatcher`（`RecursiveMode::NonRecursive`）
- 画面は行を開閉するたびに見えている開いたフォルダの一覧を `folder_watch` で本体に渡す。外れたフォルダの監視はやめ、増えたフォルダの監視を始める。閉じている間の変化は追わず、行を開くたびに中身を読み直す
- 知らせのパスがどの見えている開いたフォルダの中かを決め（シンボリックリンクを解いた先のパスでも当てる）、200 ms まとめてから、変わったフォルダをイベント `folder-changed` で画面に渡す。何が変わったかは知らせの種類で決めず、読み直して決める
- 開いたフォルダそのものがなくなった・戻ってきたことは親の監視で知り、戻ってきたら開いたフォルダの監視を付け直す。ウィンドウを閉じたら監視を捨てる。文書のファイルの監視（[watch-parent-folder-with-notify](2026-11-28-watch-parent-folder-with-notify.md)）は変えない

## 却下した案
- macOS も FSEvents のまま、待ちを長くする・テストを並べずに流す: 2 秒以内の決まりは人間が使うときの負荷でも守る必要があり、遅れは `fseventsd` の側で起き、こちらでは縮められない
- `notify` の `macos_kqueue` の機能を使う: クレート全体で FSEvents が使えなくなり文書の監視も変わる。また中のフォルダができる（リンクの数が変わる）たびにフォルダを中のフォルダごと監視し直し、`node_modules` などでファイルの数だけ記述子を開く
- 開いたフォルダを中のフォルダごと監視する・ポーリングする・閉じた行のフォルダも監視し続ける: 前の決定と同じ理由で却下（監視と知らせが中のフォルダの数だけ増える、10,000 件で重い、出していないものまで追う）

## 影響
- FOLDER-004・FOLDER-021〜FOLDER-023: `crates/with-editor-core/tests/acceptance/folders.rs`（macOS は kqueue、Linux の CI は inotify で流れる）
- kqueue は監視するフォルダごとに記述子を 1 つ使う。数は見えている開いたフォルダの数と親の 1 つに限られる。知らせのたびにそのフォルダを 1 階層だけ読む
- エージェントにフォルダの一覧を見せないこと（[single-human-local-agents](2026-11-28-single-human-local-agents.md)）は変えない
