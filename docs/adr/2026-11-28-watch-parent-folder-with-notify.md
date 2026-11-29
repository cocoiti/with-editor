---
status: superseded
superseded_by: 2026-11-30-watch-parent-folder-with-notify
domain: files
summary: 開いている文書のファイルは notify のクレートでファイルのあるフォルダを（中のフォルダを含めずに）監視し、そのパスに当たる変化を知ったら 200 ms まとめてから読んで最後に書いた内容と比べる。読むのは自動保存の書き込みと同じロックで 1 つずつにする
related: [docs/spec/files.md, crates/with-editor-core/src/watch.rs, crates/with-editor-core/src/autosave.rs, Cargo.toml, crates/with-editor-core/Cargo.toml]
---

# 文書のファイルはフォルダごと notify で監視し、読んで比べる

## 背景
`docs/spec/files.md` の「外部の変更」「ファイルがなくなったとき」は、開いている文書のファイルが書き換え・一時ファイルからの置き換え（エディタや git）・削除・作り直しをされても同じパスとして追い、2 秒以内に取り込むことを求める。手元は macOS（FSEvents）、CI は Linux（inotify）で、どちらでも同じに動く必要がある。監視のロジックは Tauri に依存しない `with-editor-core` に置く（CI は Tauri のクレートをビルドしない）。自動保存も同じフォルダの一時ファイルに書いてから置き換えるので、自分が書いた変化も知らせとして届く。

## 決定
- 依存に `notify`（8.x。macOS は FSEvents、Linux は inotify）を足す。`watch::FileWatcher` が文書ごとに 1 つ持つ
- ファイルそのものでなく、そのフォルダを `RecursiveMode::NonRecursive` で監視する。知らせのパスのファイル名が文書のファイル名か、パスがフォルダ（またはその上）か、パスのない・取りこぼしの知らせなら当たるとする
- 当たる知らせが来たら 200 ms（仮定）待ち、その間の知らせをまとめて 1 回だけ読む。何が変わったかは知らせの種類で決めず、ファイルを読んで（ない・UTF-8 でない・最後に書いた内容と同じ・違う）決める
- 読んで比べるのは自動保存の書き込みと同じロックの中で行う（`autosave::Shared::check_file`）。書いている途中の内容を外部の変更と取り違えない
- 「別の場所に保存」のあとは監視の先を新しいフォルダに付け替える。文書を閉じたら監視を捨てる

## 却下した案
- 一定の間隔でファイルの更新日時・大きさを見に行く（ポーリング）: 依存は増えないが、2 秒以内に入れるには短い間隔で全部の文書を見続けることになり、更新日時の分解能や同じ大きさの書き換えで取りこぼす
- ファイルそのものを監視する: inotify は置き換え（rename）や削除で監視が外れ、作り直したファイルを追えない
- `notify-debouncer-mini` などのまとめるクレートを足す: 待つのは 1 つのファイルの 200 ms だけで、自前の 1 本のスレッドで足りる
- 知らせの種類（作成・変更・削除）で振る舞いを決める: FSEvents は知らせをまとめ、種類が OS で違う。読んで決める方が両方で同じになる

## 影響
- FILE-007〜FILE-010・FILE-041〜FILE-053: `crates/with-editor-core/tests/acceptance/external.rs`（Linux の CI でも inotify で流れる）
- フォルダごと消されたあとは、そのフォルダが作り直されても知らせが来ない（inotify の監視が外れる）。必要になったら、確かめたときに監視を張り直す
- 同じフォルダのほかのファイルの変化では読まない。自分の一時ファイル（`.{名前}.with-editor.tmp`）の変化でも読まない
