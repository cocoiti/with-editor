---
status: accepted
domain: files
summary: 開いている文書のファイルは notify のクレートでファイルのあるフォルダを（中のフォルダを含めずに）監視し、そのパスに当たる変化を知ったら SPEC と同じ 200 ms まとめてから読んで最後に書いた内容と比べる。読むのは保存の書き込みと同じロックで 1 つずつにする
related: [docs/spec/files.md, crates/with-editor-core/src/watch.rs, crates/with-editor-core/src/save.rs, Cargo.toml, crates/with-editor-core/Cargo.toml]
---

# 文書のファイルはフォルダごと notify で監視し、読んで比べる

## 背景
- `2026-11-28-watch-parent-folder-with-notify` の決定を引き継ぎ、記述を今の実装に合わせる。元の ADR の「200 ms（仮定）」は SPEC で人間が採用済みで仮定ではない。「自動保存の書き込みと同じロック」は、明示的な保存（Issue #41）のあとは保存の書き込みと同じロックになり、`autosave.rs` はなくなった
- `docs/spec/files.md` の「外部の変更」「ファイルがなくなったとき」は、開いている文書のファイルが書き換え・一時ファイルからの置き換え（エディタや git）・削除・作り直しをされても同じパスとして追い、2 秒以内に取り込むことを求める。手元は macOS（FSEvents）、CI は Linux（inotify）で、どちらでも同じに動く必要がある。監視のロジックは Tauri に依存しない `with-editor-core` に置く。保存も同じフォルダの一時ファイルに書いてから置き換えるので、自分が書いた変化も知らせとして届く

## 決定
- 依存に `notify`（8.x。macOS は FSEvents、Linux は inotify）を足す。`watch::FileWatcher` が文書ごとに 1 つ持つ（`save::Saver`）
- ファイルそのものでなく、そのフォルダを `RecursiveMode::NonRecursive` で監視する。知らせのパスのファイル名が文書のファイル名か、パスがフォルダ（またはその上）か、パスのない・取りこぼしの知らせなら当たるとする
- 当たる知らせが来たら `watch::DEBOUNCE`（200 ms。`docs/spec/files.md` の「外部の変更」の 200 ms と同じ値）待ち、その間の知らせをまとめて 1 回だけ読む。何が変わったかは知らせの種類で決めず、ファイルを読んで（ない・テキストでない・最後に書いた内容と同じ・違う）決める
- 読んで比べるのは保存の書き込みと同じロックの中で行う（`save::Shared::check_file`）。書いている途中の内容を外部の変更と取り違えない。保存の前にディスクを読んで上書きを確かめる手順は[外部の変更の ADR](2026-11-29-external-change-merge-unless-overlapping.md)の決定に従う
- 「別名で保存…」「名称変更…」などで文書のパスが変わったら、監視の先を新しいフォルダに付け替える。文書のフォルダがなくなったときの監視の張り直しと名前の変更の追いかけは[追いかけの ADR](2026-11-30-follow-renamed-file-by-bookmark.md)に従う。文書を閉じたら監視を捨てる

## 却下した案
- 一定の間隔でファイルの更新日時・大きさを見に行く（ポーリング）: 依存は増えないが、2 秒以内に入れるには短い間隔で全部の文書を見続けることになり、更新日時の分解能や同じ大きさの書き換えで取りこぼす
- ファイルそのものを監視する: inotify は置き換え（rename）や削除で監視が外れ、作り直したファイルを追えない
- `notify-debouncer-mini` などのまとめるクレートを足す: 待つのは 1 つのファイルの 200 ms だけで、自前の 1 本のスレッドで足りる
- 知らせの種類（作成・変更・削除）で振る舞いを決める: FSEvents は知らせをまとめ、種類が OS で違う。読んで決める方が両方で同じになる

## 影響
- FILE-007〜FILE-010・FILE-041〜FILE-053 ほか外部の変更の条件: `crates/with-editor-core/tests/acceptance/external.rs`（Linux の CI でも inotify で流れる）
- 同じフォルダのほかのファイルの変化では読まない。自分の一時ファイル（`.{名前}.with-editor.tmp`）の変化でも読まない
- フォルダのウィンドウのサイドバーの監視は別の決定（[ADR](2026-11-29-folder-sidebar-watch-kqueue-on-macos.md)）で、この監視とは分ける
