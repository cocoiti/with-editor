---
status: accepted
domain: files
summary: 開くときに BOM → ISO-2022-JP のエスケープ → UTF-8 → chardetng（UTF-8 を除き、ドメインの手がかりなし）の順で文字コードを推測し、読み書きは encoding_rs（UTF-16 の書き込みだけ自前）で行い、保存は文書の文字コードのまま書き、表せない文字があれば書かず、控えに encoding を足すことは引き継ぎ、人が文字コードを指定して開き直す操作を持ち、控えからの復元は控えの encoding で読めればそれを使い、UTF-16 の文書ではバイナリの判定をしない（人間の決定 Q-015 と #76）
related: [docs/spec/files.md, docs/spec/agent-edits.md, docs/spec/table.md, crates/with-editor-core/src/text.rs, crates/with-editor-core/src/document.rs, crates/with-editor-core/src/save.rs, crates/with-editor-core/src/reopen.rs, crates/with-editor-core/src/recovery.rs, crates/with-editor-core/Cargo.toml, Cargo.toml, src/document/tab.ts, src-tauri/src/commands/document.rs, src-tauri/src/reopen.rs]
---

# 文字コードは開くときに推測し、外れたら人が指定して開き直せるようにする

## 背景
- 2026-11-29-detect-encoding-on-open（Q-015）は、開くときに推測し、文書の文字コードを閉じるまで変えず、指定し直して開き直す操作は持たないとした。推測が外れたら、その ADR を置き換えて決めるとしていた
- 推測は短い中身で外れる（Shift_JIS で `日本語\n` だけの 7 バイトは windows-1250 と推測される）。#76 で、人が文字コードを選んで読み直せるようにする
- 指定して開き直した文書の控えから復元するときに推測し直すと、また文字化けして開く
- 人が UTF-16 を選ぶと、BOM のない UTF-16 の文書ができる。その中身は `00` を含むので、2026-11-29-open-any-text-file の NUL の判定（UTF-16 の BOM で始まるときを除く）をそのまま当てると、外部の変更・上書きの確かめ・戻ってきたファイル・復元で読めなくなる

## 決定
- 2026-11-29-detect-encoding-on-open の決定のうち、次は変えずに引き継ぐ: 推測の順（BOM → ISO-2022-JP のエスケープ → UTF-8 → chardetng を `Iso2022JpDetection::Deny`・`guess(None, Utf8Detection::Deny)` で）と、読めなければ開かないこと。読み書きを encoding_rs（置き換えない API。UTF-16 の書き込みだけ自前）で行うこと。依存を with-editor-core に置くこと。保存は文書の文字コード・BOM・改行コードのまま書き、文字コードを変えて保存する操作は持たないこと。表せない文字は書かず（読み戻して違えば表せない文字とする）、行・列を出し、入力・MCP・外部の変更では断らないこと。CP932 の別のバイト列は標準の形で書くこと。控えの `encoding`（ない控えは UTF-8、一覧にない名前の控えは消す）。画面への `invalidEncoding`
- 文字コードを指定して開き直す操作を持つ（入口・一覧・確かめは `docs/spec/files.md` の「開き直す」）。選んだ文字コードで推測もバイナリの判定もせずに読み、BOM はその文字コードの BOM があるかで決める（`text::decode_with`）。差分の入れ方と記録・履歴の扱いは 2026-11-29-reopen-with-encoding-as-external-diff
- 推測するのは開くときと、控えの `encoding` で読めないときの控えからの復元（ファイルがあるとき）だけ。控えから復元するときは、控えの `encoding` で正しく読めればそれにする。外部の変更・上書きの確かめ・戻ってきたファイルは今までどおり文書の文字コードで読み、推測し直さない
- 文書の文字コードが UTF-16（LE・BE）なら、外部の変更・上書きの確かめ・戻ってきたファイル・控えからの復元でバイナリの判定をしない（`text::decode_as`・`document.rs` の `decode_backup`）。開くとき（推測）の判定は 2026-11-29-open-any-text-file のまま。2026-11-29-open-any-text-file の「判定は同じものを使う」は、この例外を除いて変えない

## 却下した案
- 指定し直す操作を持たない（今まで）: 推測が外れた文書は直しようがなく、文字化けしたまま編集・保存することになる
- 開き直しで文書を閉じて開き直す: 文書の ID・タブ・コメントが変わる（2026-11-29-reopen-with-encoding-as-external-diff）
- 控えから復元するときはいつも推測する（今まで）: 指定して開き直した文書が、異常終了のあとに推測し直されて文字化けする
- UTF-16 の文書でも NUL でバイナリを判定する: BOM のない UTF-16 を選んで開き直した文書が、外部の変更や復元で「テキストでない内容」になる
- 開き直しでもバイナリを判定する: 人が UTF-16 を選ぶ場面が BOM のない UTF-16 で、判定に必ず当たる

## 影響
- 2026-11-29-detect-encoding-on-open を置き換える。2026-11-29-open-any-text-file は UTF-16 の文書の例外を除いて変わらない
- SPEC: `docs/spec/files.md` の「文字コード」「開き直す」「復元」・FILE-143〜FILE-153
- パス: `crates/with-editor-core/src/text.rs`（`decode`・`decode_as`・`decode_with`・`encode`）、`document.rs`（`decode_backup`）、`save.rs`（`Saver::reopen`）、`recovery.rs`（`encoding`）
