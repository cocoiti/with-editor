---
status: superseded
superseded_by: 2026-11-29-explicit-save-with-save-as-and-duplicate
domain: files
summary: ファイルを内容の正本のままにし、ファイルに書くのは人間の保存（Cmd+S・閉じる・終了の確かめの「保存」「すべて保存」・帯の「元の場所に保存」「別の場所に保存」）のときだけにし、未保存は本文と最後に書いた内容の比較で決め、閉じる・終了（Dock の「終了」・ログアウトを含む）で未保存があれば確かめる
related: [docs/spec/files.md, docs/spec/app.md, docs/spec/sync.md, docs/spec/agent-edits.md, crates/with-editor-core/src/save.rs, crates/with-editor-core/src/closing.rs, crates/with-editor-core/src/document.rs, src-tauri/src/closing.rs, src-tauri/src/alert.rs, src-tauri/src/terminate.rs, src-tauri/src/lib.rs, src-tauri/src/menu.rs]
---

# 自動保存をやめ、人間が保存したときだけファイルに書き、閉じる・終了で未保存を確かめる

## 背景
- [ローカルのファイルが正本](2026-11-28-local-file-canonical.md)は、最後の変更から 1 秒後に自動保存すると決め、「Cmd+S の手動保存」を却下していた。閉じる・終了は確かめずに書いてから閉じ、Dock の「終了」は止めずに `RunEvent::Exit` で書くだけだった（[閉じる前の送り切り](2026-11-28-flush-before-close-and-exit.md)。送り切りは[タブの ADR](2026-11-29-tabs-address-documents-by-id.md) が引き継ぎ、書く時期は保存の決まりに任せた）
- 人間が、ファイルに出す時点を自分で選びたいとして、明示的な保存への変更を 2026-11-29 に承認した
- 自動保存がないと、Dock の「終了」・ログアウトで止めずに終わると未保存の変更をすべて失う

## 決定
- ファイルを内容の正本のままにする。外部の変更を差分で取り込むこと、CRDT の状態とエージェントの編集の記録をディスクに残さないことは、元の ADR のまま引き継ぐ
- ファイルに書くのは、メニューの「保存」（Cmd+S）、閉じる・終了の確かめの「保存」「すべて保存」、`ファイルが見つかりません` の帯の「元の場所に保存」「別の場所に保存」のときだけ。人間の編集・エージェントの編集・外部の変更の取り込み・時間の経過では書かない。書く前に画面の未送信の変更を送り切る（最長 2 秒）
- 未保存は、本体で文書の本文（LF）と「最後に書いた内容」を比べて決める。人間の編集とエージェントの編集を分けない。取り消しで同じに戻れば未保存でなくなる
- 閉じる（タブ・ウィンドウ）・終了で未保存の文書があれば、ウィンドウのシートで「保存（すべて保存）／保存しない／キャンセル」を確かめる（macOS の HIG・TextEdit・VS Code にならう）
- Dock の「終了」・ログアウト・再起動も Cmd+Q と同じ手順にする。tao（0.37）のアプリの delegate は `applicationShouldTerminate:` を持たず、この要求では `RunEvent::ExitRequested` が来ない（`RunEvent::Exit` は止められない）ので、起動のときに tao の delegate のクラスに `applicationShouldTerminate:` を足して `NSTerminateLater` を返し、手順が終わったら `replyToApplicationShouldTerminate:` で返す
- 確かめのダイアログは、macOS では本体から `NSAlert` を直接ウィンドウのシートで出す。tauri-plugin-dialog（rfd）の 3 つのボタンのメッセージでは、ボタンにキー（Return・Esc・Cmd+D）を割り当てられず、日本語の「キャンセル」「保存しない」にキーが付くかが OS の言語の設定に任されるため。macOS 以外は tauri-plugin-dialog の 3 つのボタンで出す（[ファイルのダイアログ](2026-11-28-file-dialogs-from-rust.md)の「本体から出す」に沿う）
- 人間の決定（2026-11-29）

## 却下した案
- 1 秒の自動保存（今までの決定）: 人間がファイルに出す時点を選べない
- 自動保存を設定で切り替える: 両方の規則（未保存の印・閉じる・外部の変更との関係）を保ち、テストする手間が倍になる
- エージェントの編集だけは自動で書く: 同じ文書で人間とエージェントの変更が混ざっていると、分けて書けない
- Dock の「終了」は止めずに `RunEvent::Exit` で正本にある分を書く: 人間が保存しないと決める機会がなく、明示的な保存の意味がなくなる

## 影響
- `FILE-061`〜`FILE-074`・`APP-056`〜`APP-062`・`SYNC-014`・`SYNC-015`。`FILE-004`・`FILE-008`・`FILE-011`・`FILE-013`・`FILE-032`〜`FILE-035`・`FILE-038`・`FILE-039`・`FILE-044`・`FILE-048`・`FILE-051`・`APP-033`〜`APP-035`・`APP-041`・`APP-044`・`SYNC-001` は欠番
- 元の ADR が却下の理由にした欠点を、人間は受け入れた: エージェントが自分のファイル編集ツール・テスト・git でディスクのファイルを読むと、保存前の内容（MCP で入れた編集を含む）を見ない。エージェントに未保存を知らせる・保存させる手段は別に決める
- クラッシュしたときは未保存の変更を失う。控えと復元は別に決める
- 外部の変更の読み込みは、保存の書き込みと同じロックで 1 つずつ行う（[フォルダの監視](2026-11-28-watch-parent-folder-with-notify.md)のまま。ロックは保存の書き込みにそのまま当たる）
- `applicationShouldTerminate:` を差し替えるには objc の依存か unsafe のコードが要り、Tauri の版を上げるときに確かめ直す
