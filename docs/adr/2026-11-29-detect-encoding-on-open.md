---
status: superseded
superseded_by: 2026-11-29-detect-encoding-and-reopen-by-choice
domain: files
summary: 開くとき・控えから復元するときに BOM → ISO-2022-JP のエスケープ → UTF-8 → chardetng（UTF-8 を除き、ドメインの手がかりなし）の順で文字コードを推測し、読み書きは encoding_rs（UTF-16 の書き込みだけ自前）で行い、保存は開いたときの文字コードのまま書き、表せない文字があれば書かず、控えに encoding を足す（人間の決定 Q-015）
related: [docs/spec/files.md, docs/spec/agent-edits.md, docs/spec/table.md, crates/with-editor-core/src/text.rs, crates/with-editor-core/src/document.rs, crates/with-editor-core/src/save.rs, crates/with-editor-core/src/recovery.rs, crates/with-editor-core/Cargo.toml, Cargo.toml, src/document/tab.ts, src-tauri/src/commands/document.rs]
---

# 開くときに文字コードを推測して開き、保存は開いたときの文字コードのまま書く

## 背景
- UTF-8 でないファイル（Shift_JIS・EUC-JP・ISO-2022-JP・BOM 付き UTF-16 など）は開けなかった。日本語の古い文書やほかのツールが書いたファイルを、人とエージェントが一緒に直せない
- 人間の決定 Q-015: 開くときに文字コードを推測して開き、保存は開いたときの文字コードのまま書く
- テキストかどうかの判定は `text.rs` の 1 か所にまとめてあり（2026-11-29-open-any-text-file）、文字コードの段を差し替えられる形になっていた
- 推測は短い中身では外れることがある（Shift_JIS で `日本語\n` だけの 7 バイトは windows-1250 と推測される）。外れても、推測した文字コードのまま読み書きすれば編集していないバイト列はほぼ変わらない（CP932 の同じ文字の別のバイト列だけは標準の形に変わる。下の「決定」）

## 決定
- 推測の順: 1. BOM（`EF BB BF`・`FF FE`・`FE FF`） 2. 7 ビットだけで ISO-2022-JP のエスケープを含む 3. 全体が UTF-8 として正しい 4. chardetng で推測する（`EncodingDetector::new(Iso2022JpDetection::Deny)` と `guess(None, Utf8Detection::Deny)`。0.1 の `guess(None, false)` と同じく、UTF-8 を候補から除き、ドメインの手がかりを使わない）。決めた文字コードで正しく読めなければ開かない（`文字コードを判別できないため開けません`）
- 推測するのは開くときと控えから復元するとき（ファイルがあるとき）だけ。外部の変更・上書きの確かめ・戻ってきたファイルは文書の文字コードで読み、推測し直さない
- 読み書きは encoding_rs で行う（置き換えをしない API）。encoding_rs の UTF-16 のエンコーダは UTF-8 を書くので、UTF-16 LE・BE の書き込みだけは自前で書く。`Shift_JIS` は encoding_rs の Shift_JIS（Windows-31J）
- 依存（`encoding_rs`・`chardetng`）は with-editor-core に足す（Linux の CI でもテストできる）
- 保存は開いたときの文字コード・BOM・改行コードのまま書く。文字コードを変えて保存する・指定し直して開き直す操作は持たない
- 本文に文書の文字コードで表せない文字があれば書かず、最初のその文字の行・列を `保存できません: …` の帯・閉じられないときのダイアログに出す。上書きの確かめより先に見つける
- encoding_rs のエンコーダは WHATWG の Encoding Standard に従い、一部の文字を Unmappable とせずに別の文字のバイトに書き換える（Shift_JIS・EUC-JP の `¥`→`\`・`‾`→`~`・`−`→`－`、ISO-2022-JP の半角カナ→全角）。書いたバイト列を同じ文字コードで読み戻し、元と違えば最初に違う文字を表せない文字とする。黙って書き換えると、置き換えて書かない決定に反するうえ、監視が読み戻した内容を外部の変更として取り込み、打った `¥` が `\` に変わる。そのため `ESC ( I` の半角カナを含む ISO-2022-JP のファイルは、その文字を直すまで保存できない
- CP932 で同じ文字に複数のバイト列がある文字（NEC 選定 IBM 拡張文字・NEC 特殊文字のうち JIS X 0208 にもある文字）は、読み戻すと同じ文字になるので書くが、encoding_rs の標準の形のバイト列になる。開いたときのバイト列を文字ごとに覚えて書き戻す方式は、文書のモデル（文字の列）にない情報を持つことになり、手間に見合わないので採らない
- 人間の入力・エージェントの編集（MCP）・外部の変更の取り込みは、表せない文字を含んでいても断らない。確かめるのは書くときだけ
- 控えに `encoding`（文字コードの名前）を足す。`encoding` のない控えは UTF-8 として読み、`version` は 1 のままにする。名前の一覧にない `encoding` の控えは読めない控えとして消す
- 画面への保存の状態は `notUtf8`（真偽値）をやめ、`invalidEncoding`（文字コードの名前か `null`）にする。帯の文言は画面が名前から作る

## 却下した案
- UTF-8 だけを開く（今まで）: Q-015 の決定に反し、日本語の古い文書を扱えない
- 保存のときに UTF-8 に変える: ほかのツールが読めなくなり、編集していないところのバイト列も変わる。人が気づかずにファイルの形式が変わる
- 表せない文字を `?` や数値文字参照に置き換えて書く: 人とエージェントが入れた文字が黙って失われる
- uchardet・ICU の推測: C/C++ のライブラリへの依存とビルドの手間が増える。chardetng は Rust で encoding_rs と組み合わせる前提で、Firefox で使われている
- chardetng にドメインの手がかり `jp` を渡す: 短い Shift_JIS は当たるが、中国語（GBK・Big5）・韓国語（EUC-KR）・ギリシャ語の中身まで Shift_JIS・EUC-JP と推測し、文字化けして開く
- 推測の前に Shift_JIS・EUC-JP として正しく読めるかを先に見る: 2 バイトの文字コードの多くの中身が Shift_JIS としても正しく、ほかの言語のファイルを取り違える

## 影響
- `FILE-003`・`FILE-113`・`FILE-124` を欠番にし、`FILE-132`〜`FILE-142` を足した。`FILE-043`・`FILE-129` の帯の文言が `アプリの外で {文字コードの名前} として正しくない内容に変わったため、取り込みませんでした` になる
- `crates/with-editor-core/src/text.rs` の `decode`（推測）・`decode_as`（文書の文字コード）・`encode`、`document.rs` の文書の文字コード、`save.rs` の書き込みと読み込み、`recovery.rs` の `encoding`
- 推測が外れた文書は文字化けして開く。文字コードを指定し直す操作がほしくなったら、この ADR を置き換えて決める
