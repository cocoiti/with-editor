---
status: accepted
domain: files
summary: 開ける・作れるファイルを拡張子で絞らず、先頭の 8000 バイトに NUL（00）があればバイナリとして開かず（UTF-16 の BOM で始まるときを除く）、表の文書と Markdown のハイライトは今のまま拡張子で決める（人間の決定 Q-016）
related: [docs/spec/files.md, docs/spec/table.md, docs/spec/editor.md, crates/with-editor-core/src/text.rs, crates/with-editor-core/src/files.rs, crates/with-editor-core/src/recovery.rs, crates/with-editor-core/src/watch.rs, crates/with-editor-core/src/save.rs, src-tauri/src/files.rs]
---

# テキストのファイルなら拡張子に関係なく開き、バイナリは中身の先頭の NUL で見分ける

## 背景
- 開ける・作れるファイルは拡張子 `.md`・`.markdown`・`.txt`・`.csv`・`.tsv` に限っていた。この一覧は ADR のない SPEC だけの決まりだった
- エージェントと使う場面では `.json`・`.yaml`・`.py`・`Makefile`・`.env` なども人が開いて一緒に直したい。TextEdit・CotEditor・BBEdit・VS Code・Zed は拡張子で絞らず、中身がバイナリのときだけ開かない
- 人間の決定 Q-016: テキストのファイルなら拡張子に関係なく開き、バイナリなら開けないと出す
- このあと文字コードの推測（Q-015）が続くので、「テキストかどうか」の判定は UTF-8 でない文字コードのテキストも通す形にしておく必要がある

## 決定
- ファイルを選ぶ画面・保存先の画面に絞り込みを置かず、どの拡張子（拡張子のない名前を含む）も開ける・作れる。拡張子のない名前に `.md` を足す規則は残す
- 先頭の 8000 バイト（短ければ全体）に `00` があればバイナリとし、開かない・外部の変更として取り込まない（git と同じ判定）。先頭が UTF-16 の BOM（`FF FE`・`FE FF`）なら `00` があってもバイナリとしない。空のファイルはテキスト
- 判定は開く・外部の変更・上書きの確かめ・戻ってきたファイル・控えからの復元で同じものを使い、コードの 1 か所（with-editor-core）に置く。順は「読めるか → バイナリか → 文字コード」で、文字コードの段は後から差し替えられる
- 表の文書（`.csv`・`.tsv`）と Markdown のハイライト（`.md`・`.markdown`）は今のまま拡張子で決め、中身から推測しない。`list_documents` の `kind` も同じ
- 控えは `path` の拡張子では捨てない（どの拡張子のファイルも開けるため）
- ファイルを選ぶ画面を本体から出す決定（2026-11-28-file-dialogs-from-rust）は変えない

## 却下した案
- 拡張子の一覧を広げる: いつまでも足りず、拡張子のないファイル（`Makefile`）を開けない
- UTI の `public.text` に合うかで決める: UTI のない拡張子・拡張子のないファイルを開けず、macOS に縛られる
- 中身から表の文書を推測する: `,` を含むふつうのテキストを誤って表にする
- ファイル全体を見てバイナリを判定する: 大きいファイルで遅い。8000 バイトで実用上足りる（git と同じ）
- NUL のほかに制御文字の割合で判定する: しきい値の根拠がなく、誤判定の説明がしにくい

## 影響
- `FILE-014`・`FILE-056`・`FILE-057` は欠番にし、`FILE-119`〜`FILE-131` に置き換え・足した
- `crates/with-editor-core/src/files.rs` の拡張子の一覧（`EXTENSIONS`）と、対象でない拡張子で作らない分岐・控えを拡張子で捨てる分岐（`recovery.rs`）がなくなる
- 外部の変更に「テキストでない内容」の帯が増える。UTF-8 でない内容の帯とは同時に出さない
- Finder・Dock から開く書類の種類の登録（`public.text`）は別の Issue で扱う
