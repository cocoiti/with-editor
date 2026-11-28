# ファイルを開く・新しく作る

SPEC: [docs/spec/files.md](../spec/files.md)・[docs/spec/app.md](../spec/app.md)。OS のファイルを選ぶ画面・保存先を決める画面・警告のダイアログ・ウィンドウの位置など、Tauri のアプリを起動しないと確かめられないことを確かめる。開く・作るの本体の側（開けない理由・作るファイル・`list_documents`）は `crates/with-editor-core/tests/acceptance/files.rs` でも確かめる。

共通の準備
- `mkdir -p /tmp/we-files/x /tmp/we-files/y` を実行し、`printf '# 見出し\n本文\n' > /tmp/we-files/a.md`、`printf 'x\n' > /tmp/we-files/x/a.md`、`printf 'y\n' > /tmp/we-files/y/a.md`、`printf '{}' > /tmp/we-files/a.json` でファイルを作る
- `npm run tauri dev` でアプリを起動する。手順のあいだ、開始ウィンドウの接続情報で Claude Code を登録しておき、`list_documents` を呼べるようにする

## FILE-001・FILE-014・FILE-015・FILE-016・FILE-017・FILE-018: メニュー・開始ウィンドウから開く

操作
1. メニューの「ファイル」を開く
2. 開始ウィンドウの「ファイルを開く」を押す。出た画面で `/tmp/we-files/` を開き、`a.md` を選んだまま Cmd を押して `x` のフォルダの中の `a.md` も選ぼうとし、`a.json` を選ぼうとする
3. `a.md` だけを選んで「開く」を押す

期待する結果
- 手順 1: 先頭に「新規作成」（⌘N）・「開く…」（⌘O）がこの順で並ぶ
- 手順 2: ファイルを選ぶ画面が出る。絞り込みは `Markdown・テキスト`。2 つ目のファイルは同時に選べない。`a.json` は灰色で選べない
- 手順 3: 題名が `a.md` の文書のウィンドウが開き、`# 見出し` と `本文` が出る。開始ウィンドウが閉じる

## FILE-019: 選ぶ画面を取り消す

操作
1. Cmd+O で出た画面で「キャンセル」を押す

期待する結果
- ウィンドウは増えない。`list_documents` の結果が手順の前と同じ

## FILE-002・FILE-020・FILE-021・FILE-022・APP-032: 同じファイル・同じ名前・シンボリックリンク・最小化・ウィンドウの位置

準備
- `ln -s /tmp/we-files/a.md /tmp/we-files/link.md` を実行する。`a.md` だけを開いている状態にする

操作
1. `a.md` のウィンドウの大きさを見る（`osascript -e 'tell application "System Events" to get size of windows of process "with-editor"'` でもよい）
2. Cmd+O で `x/a.md` を、続けて `y/a.md` を開く
3. Cmd+O で `link.md` を開く
4. `a.md` のウィンドウを最小化（Cmd+M）し、Cmd+O でもう一度 `a.md` を開く

期待する結果
- 手順 1: 大きさが 960×720
- 手順 2: 2 つのウィンドウが開き、どちらの題名も `a.md`。それぞれ前のウィンドウから右下にずれていて、同じ位置に重ならない
- 手順 3: ウィンドウは増えず、最初の `a.md` のウィンドウが前に出る。`list_documents` の `/tmp/we-files/a.md`（`/private/tmp/...`）は 1 件のまま
- 手順 4: 最小化した `a.md` のウィンドウが戻って前に出る。ウィンドウは増えない

## FILE-003・FILE-023: 開けないファイル

準備
- `printf '\x93\xfa\x96\x7b\x8c\xea\n' > /tmp/we-files/sjis.txt`、`printf 'a' > /tmp/we-files/noread.md && chmod 000 /tmp/we-files/noread.md` を実行する

操作
1. Cmd+O で `sjis.txt` を開く
2. Cmd+O で `noread.md` を開く
3. 終わったら `chmod 644 /tmp/we-files/noread.md` を実行する

期待する結果
- 手順 1: ウィンドウは開かず、題名 `開けません`・本文 `UTF-8 のテキストではないため開けません`・ボタン「OK」の警告のダイアログが出る。「OK」で閉じる。`list_documents` に `sjis.txt` は出ない
- 手順 2: ウィンドウは開かず、題名 `開けません`・本文 `開けません: ` に理由が続く警告のダイアログが出る

## FILE-012・FILE-024・FILE-025・FILE-026・FILE-030・FILE-031: 新しく作る

操作
1. Cmd+N を押す
2. `/tmp/we-files/` で名前を `new.md` にして「保存」を押す。`xxd /tmp/we-files/new.md` を実行する
3. 開始ウィンドウを出した状態（文書のウィンドウをすべて閉じる）で「新規作成」を押し、「キャンセル」を押す
4. Cmd+N で名前を `memo` にして「保存」を押す
5. Cmd+N で名前を `a2.json` にして「保存」を押す（OS が拡張子を聞いたら `.json` を使う）
6. `memo.md` のウィンドウを閉じ、`printf '中身\n' > /tmp/we-files/memo.md` を実行する。Cmd+N で名前を `memo` にして「保存」を押す。`cat /tmp/we-files/memo.md` を実行する

期待する結果
- 手順 1: 保存先を決める画面が出て、名前の欄が `untitled.md`
- 手順 2: 題名が `new.md` の空のウィンドウが開く。`xxd` の出力が空（0 バイト、BOM なし）
- 手順 3: ファイルもウィンドウも作られない
- 手順 4: `/tmp/we-files/memo.md` が 0 バイトで作られ、題名が `memo.md` のウィンドウが開く
- 手順 5: ファイルもウィンドウも作られず、題名 `作れません`・本文 `拡張子は .md・.markdown・.txt のどれかにしてください` の警告のダイアログが出る
- 手順 6: ウィンドウは開かず、題名 `作れません`・本文 `memo.md は既にあります` の警告のダイアログが出る。`cat` の出力が `中身`
- FILE-030 の「2 行打って保存したとき改行が LF で書かれる」は、自動保存ができてから確かめる

## FILE-027・FILE-028・FILE-029: 置き換え・作れないとき

準備
- `printf '中身\n' > /tmp/we-files/b.md`、`mkdir -p /tmp/we-files/locked && chmod 555 /tmp/we-files/locked` を実行する。`a.md` を開いておく

操作
1. Cmd+N で `b.md` を選び、OS の置き換えの確かめで「置き換える」を押す
2. Cmd+N で `a.md` を選び、「置き換える」を押す
3. Cmd+N で `locked` のフォルダに `c.md` を決める
4. 終わったら `chmod 755 /tmp/we-files/locked` を実行する

期待する結果
- 手順 1: `b.md` が 0 バイトになり、題名が `b.md` の空のウィンドウが開く
- 手順 2: `a.md` の中身は変わらず（`cat` で `# 見出し` と `本文`）、ウィンドウは増えず、`a.md` のウィンドウが前に出る
- 手順 3: ウィンドウは開かず、題名 `作れません`・本文 `作れません: ` に理由が続く警告のダイアログが出る（OS の画面が書けないフォルダを選ばせないときは、そのことを PR に書く）

## APP-008: 文書のウィンドウをすべて閉じる

操作
1. 開いている文書のウィンドウをすべて Cmd+W で閉じる

期待する結果
- アプリは終了せず、開始ウィンドウが出る。`list_documents` が空の一覧を返す
