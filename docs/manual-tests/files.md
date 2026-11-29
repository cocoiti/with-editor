# ファイルを開く・新しく作る

SPEC: [docs/spec/files.md](../spec/files.md)・[docs/spec/app.md](../spec/app.md)。OS のファイルを選ぶ画面・保存先を決める画面・警告のダイアログ・ウィンドウの位置など、Tauri のアプリを起動しないと確かめられないことを確かめる。開く・作るの本体の側（開けない理由・作るファイル・`list_documents`）は `crates/with-editor-core/tests/acceptance/files.rs` でも確かめる。

共通の準備
- `mkdir -p /tmp/we-files/x /tmp/we-files/y` を実行し、`printf '# 見出し\n本文\n' > /tmp/we-files/a.md`、`printf 'x\n' > /tmp/we-files/x/a.md`、`printf 'y\n' > /tmp/we-files/y/a.md`、`printf '{}' > /tmp/we-files/a.json`、`printf 'x,y\n' > /tmp/we-files/a.csv`、`printf 'x\ty\n' > /tmp/we-files/b.tsv`、`printf 'x,y\n' > /tmp/we-files/C.CSV` でファイルを作る
- `npm run tauri dev` でアプリを起動する。手順のあいだ、開始ウィンドウの接続情報で Claude Code を登録しておき、`list_documents` を呼べるようにする

## FILE-001・FILE-014・FILE-015・FILE-016・FILE-017・FILE-018・FILE-056: メニュー・開始ウィンドウから開く

操作
1. メニューの「ファイル」を開く
2. 開始ウィンドウの「ファイルを開く」を押す。出た画面で `/tmp/we-files/` を開き、`a.md` を選んだまま Cmd を押して `x` のフォルダの中の `a.md` も選ぼうとし、`a.json` を選ぼうとする。`a.csv`・`b.tsv`・`C.CSV` がそれぞれ選べる（灰色でない）ことを見る
3. `a.md` だけを選んで「開く」を押す

期待する結果
- 手順 1: 先頭に「新規作成」（⌘N）・「開く…」（⌘O）がこの順で並ぶ
- 手順 2: ファイルを選ぶ画面が出る。絞り込みは `Markdown・テキスト・CSV・TSV`。2 つ目のファイルは同時に選べない。`a.json` は灰色で選べない。`a.csv`・`b.tsv`・`C.CSV` は選べる
- 手順 3: 題名が `a.md` の文書のウィンドウが開き、`# 見出し` と `本文` が出る。開始ウィンドウが閉じる

## FILE-019: 選ぶ画面を取り消す

操作
1. Cmd+O で出た画面で「キャンセル」を押す

期待する結果
- ウィンドウは増えない。`list_documents` の結果が手順の前と同じ

## FILE-002・FILE-021・FILE-022・APP-043・APP-047: 同じファイル・同じ名前・シンボリックリンク・最小化・ウィンドウの大きさ

準備
- `ln -s /tmp/we-files/a.md /tmp/we-files/link.md` を実行する。文書のウィンドウを閉じ、`a.md` だけを開いている状態にする

操作
1. `a.md` のウィンドウの大きさとタブの列を見る（`osascript -e 'tell application "System Events" to get size of windows of process "with-editor"'` でもよい）
2. Cmd+O で `x/a.md` を、続けて `y/a.md` を開く
3. Cmd+O で `link.md` を開く
4. ウィンドウを最小化（Cmd+M）し、Cmd+O でもう一度 `a.md` を開く

期待する結果
- 手順 1: 大きさが 960×720 で、上端の高さ 36px のタブの列に `a.md` のタブが 1 つ出る（APP-047）
- 手順 2: ウィンドウは増えず、タブが `a.md — we-files`・`a.md — x`・`a.md — y` の 3 つになる（同じ名前のタブがすべて親フォルダの名前で区別される）。題名は `a.md`（APP-043）
- 手順 3: ウィンドウもタブも増えず、最初の `a.md` のタブが選ばれてウィンドウが前に出る。`list_documents` の `/tmp/we-files/a.md`（`/private/tmp/...`）は 1 件のまま
- 手順 4: 最小化したウィンドウが戻って前に出て、`a.md` のタブが選ばれる。ウィンドウもタブも増えない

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

## FILE-012・FILE-024・FILE-025・FILE-057・FILE-030・FILE-031: 新しく作る

操作
1. Cmd+N を押す
2. `/tmp/we-files/` で名前を `new.md` にして「保存」を押す。`xxd /tmp/we-files/new.md` を実行する
3. 開始ウィンドウを出した状態（文書のウィンドウをすべて閉じる）で「新規作成」を押し、「キャンセル」を押す
4. Cmd+N で名前を `memo` にして「保存」を押す
5. Cmd+N で名前を `a2.json` にして「保存」を押す（OS が拡張子を聞いたら `.json` を使う）
6. Cmd+N で名前を `new.csv` にして「保存」を押す。`xxd /tmp/we-files/new.csv` を実行する
7. `memo.md` のウィンドウを閉じ、`printf '中身\n' > /tmp/we-files/memo.md` を実行する。Cmd+N で名前を `memo` にして「保存」を押す。`cat /tmp/we-files/memo.md` を実行する

期待する結果
- 手順 1: 保存先を決める画面が出て、名前の欄が `untitled.md`
- 手順 2: 題名が `new.md` の空のウィンドウが開く。`xxd` の出力が空（0 バイト、BOM なし）
- 手順 3: ファイルもウィンドウも作られない
- 手順 4: `/tmp/we-files/memo.md` が 0 バイトで作られ、題名が `memo.md` のウィンドウが開く
- 手順 5: ファイルもウィンドウも作られず、題名 `作れません`・本文 `拡張子は .md・.markdown・.txt・.csv・.tsv のどれかにしてください` の警告のダイアログが出る
- 手順 6: 題名が `new.csv` の空のウィンドウが開く。`xxd` の出力が空
- 手順 7: ウィンドウは開かず、題名 `作れません`・本文 `memo.md は既にあります` の警告のダイアログが出る。`cat` の出力が `中身`
- 手順 2 のあと、`new.md` のウィンドウで `一行目` Enter `二行目` Enter と打って Cmd+S を押し、`xxd /tmp/we-files/new.md` を実行すると、改行が `0a` だけで `0d` がない（FILE-030）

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

## FILE-059・FILE-061・FILE-062・FILE-037: 「ファイル」のメニュー・未保存の印・保存

準備
- `printf '一\n二\n' > /tmp/we-files/save.md` を実行し、アプリで `save.md` を開く

操作
1. メニューの「ファイル」を開く
2. `save.md` のウィンドウで末尾に `追記` と打ち、3 秒待ってから `cat /tmp/we-files/save.md` を実行する
3. Cmd+S を押し、もう一度 `cat` を実行する
4. 末尾に `x` と打ってから Cmd+Z を押す。`stat -f %m /tmp/we-files/save.md` を実行する
5. 何も打たずに Cmd+S を押し、もう一度 `stat -f %m` と `cat` を実行する

期待する結果
- 手順 1: 「新規作成」（⌘N）・「開く…」（⌘O）のあとに区切りがあり、「タブを閉じる」（⌘W）・「ウィンドウを閉じる」（⇧⌘W）・「保存」（⌘S）がこの順で並ぶ
- 手順 2: 題名が `save.md ●` になり、タブの `×` の位置に `●` が出て、3 秒たっても消えない。ファイルの中身は `一` と `二` のまま（FILE-061）
- 手順 3: 1 秒以内に題名が `save.md` に戻り、タブの `●` が消える。ファイルの末尾が `追記` になる（FILE-061）
- 手順 4: `x` を打つと `●` が出て、Cmd+Z で消える。題名は `save.md`（FILE-062）
- 手順 5: 更新日時の数が手順 4 より大きくなり、中身は変わらない（FILE-037）

## FILE-067: 書けないファイルの帯と、権限を戻して Cmd+S

準備
- `printf '一\n' > /tmp/we-files/ro2.md && chmod 444 /tmp/we-files/ro2.md` を実行し、アプリで `ro2.md` を開く

操作
1. `ro2.md` のウィンドウで `追記` と打ち、3 秒待つ
2. Cmd+S を押す。`ls -a /tmp/we-files` を実行する
3. 続けて `!` と打ち、3 秒待ってから `cat /tmp/we-files/ro2.md` を実行する
4. `chmod 644 /tmp/we-files/ro2.md` を実行し、`ro2.md` のウィンドウで Cmd+S を押す。`cat /tmp/we-files/ro2.md` を実行する

期待する結果
- 手順 1: 帯は出ない。題名は `ro2.md ●`
- 手順 2: 帯に `保存できません: 書き込みの権限がありません` が出て、題名は `ro2.md ●` のまま。エディタに `追記` が残る。`.ro2.md.with-editor.tmp` はない
- 手順 3: ファイルの中身は `一` のまま
- 手順 4: 帯と `●` が消え、題名が `ro2.md` に戻る。`cat` の出力が `一` と `追記!`

## FILE-064〜FILE-066・FILE-068: 閉じるときの確かめのダイアログ

準備
- `printf '一\n' > /tmp/we-files/a.md && printf '一\n' > /tmp/we-files/ro.md && chmod 444 /tmp/we-files/ro.md` を実行する

操作
1. `a.md` を開き、末尾に `閉じる前` と打って 1 秒以内に Cmd+W を押す。ダイアログを見る
2. Esc を押す。もう一度 Cmd+W を押し、Cmd+D を押す。`cat /tmp/we-files/a.md` と `list_documents` を実行する
3. もう一度 `a.md` を開き、`保存する` と打ってウィンドウの閉じるボタン（左上の赤い丸）を押し、Return を押す。手順 2 と同じことをする
4. もう一度 `a.md` を開き、何も打たずに `stat -f %m /tmp/we-files/a.md` を実行してから Cmd+W を押し、もう一度 `stat -f %m` を実行する
5. `ro.md` を開き、`追記` と打って Cmd+W を押し、確かめのダイアログで「保存」を押す。出たダイアログで「キャンセル」を押し、`list_documents` を呼ぶ
6. もう一度 Cmd+W から「保存」を押し、「保存せずに閉じる」を押す。`cat /tmp/we-files/ro.md` と `list_documents` を実行する
7. 終わったら `chmod 644 /tmp/we-files/ro.md` を実行する

期待する結果
- 手順 1: タブは閉じず、ウィンドウに付いたシート（ウィンドウの題名の下から出る）で警告のダイアログが出る。題名 `“a.md” への変更を保存しますか？`・本文 `保存しないと、変更は失われます。`。ボタンは右から「保存」（既定。青い）・「キャンセル」、左端に離れて「保存しない」（FILE-064）
- 手順 2: Esc（「キャンセル」）ではタブが閉じず、`閉じる前` と `●` が残る。Cmd+D（「保存しない」）でタブが閉じ、ファイルは `一` のまま。`list_documents` に `a.md` が出ない（FILE-065）
- 手順 3: 閉じるボタンでも手順 1 と同じダイアログが出る。Return（「保存」）でファイルの末尾が `保存する` になってからウィンドウが閉じる。`list_documents` に `a.md` が出ない（FILE-064）
- 手順 4: ダイアログを出さずに閉じ、更新日時は変わらない（FILE-066）
- 手順 5: タブは閉じず、題名 `閉じられません`・本文 `保存できません: 書き込みの権限がありません`・ボタン「保存せずに閉じる」「キャンセル」の警告のダイアログが出る。「キャンセル」のあともタブと `追記` が残り、`list_documents` に `ro.md` が出る（FILE-068）
- 手順 6: タブが閉じ、中身は `一` のまま。`list_documents` に `ro.md` が出ない（FILE-068）

## 確かめのダイアログ: 2 個以上の文書の一覧

準備
- `mkdir -p /tmp/we-files/many/x /tmp/we-files/many/y && for i in $(seq 1 12); do printf '一\n' > /tmp/we-files/many/$i.md; done && printf '一\n' > /tmp/we-files/many/x/a.md && printf '一\n' > /tmp/we-files/many/y/a.md` を実行する

操作
1. `many/x/a.md`・`many/y/a.md`・`many/1.md` を開き、3 つとも 1 文字ずつ打って Cmd+Shift+W を押す。ダイアログを見て「キャンセル」を押す
2. `many/2.md`〜`many/12.md` も開き、すべてのタブに 1 文字ずつ打ってから Cmd+Shift+W を押す。ダイアログを見て「キャンセル」を押す

期待する結果
- 手順 1: 題名 `保存していない変更のある文書が 3 個あります`。本文は `保存しないと、変更は失われます。` に続けて空行と、`a.md — x`・`a.md — y`・`1.md` の行がタブの左から順に並ぶ。ボタンは右から「すべて保存」・「キャンセル」、左端に「保存しない」。Return は「すべて保存」、Cmd+D は「保存しない」、Esc は「キャンセル」に効く
- 手順 2: 題名 `保存していない変更のある文書が 14 個あります`。名前の行は 10 個までで、最後の行が `ほか 4 個`

## FILE-007・FILE-042: 外部の変更の取り込みと知らせ

準備
- `printf '一\n二\n三\n' > /tmp/we-files/ext.md` を実行し、アプリで `ext.md` を開く

操作
1. `printf '一\n変更済み\n三\n' > /tmp/we-files/ext.md` を実行する
2. そのまま 3 秒待つ

期待する結果
- 手順 1: 2 秒以内にエディタの 2 行目が `変更済み` になり、ウィンドウの右下に `アプリの外での変更を取り込みました` が出る。帯の欄には何も出ず、エディタの広さは変わらない
- 手順 2: 知らせが消える

## FILE-075・FILE-076・FILE-077・FILE-080: 未保存の間の外部の変更の帯

準備
- `printf '\n二\n三\n' > /tmp/we-files/ask.md` を実行し、アプリで `ask.md` を開く

操作
1. 1 行目に `人間` と打つ。`printf '\n二\n外の変更\n' > /tmp/we-files/ask.md` を実行する
2. 帯の「ディスクの内容にする」を押し、`cat /tmp/we-files/ask.md` と `stat -f %m /tmp/we-files/ask.md` を実行する
3. `printf '\n二\n三\n' > /tmp/we-files/ask.md` を実行してから 1 行目に `人間` と打ち、`printf '\n二\n外の変更\n' > /tmp/we-files/ask.md` を実行する。帯の「自分の内容を残す」を押す
4. Cmd+S を押し、`cat /tmp/we-files/ask.md` を実行する
5. 2 行目に `x` と打ち、`printf '\n二\n外\n' > /tmp/we-files/ask.md` を実行する。帯が出たら `printf '人間\n二\n三\n' > /tmp/we-files/ask.md`（手順 4 で書いた内容）を実行する

期待する結果
- 手順 1: 2 秒以内に帯の欄に `アプリの外でファイルが変更されました。保存していない変更があります。` の帯が出る。帯のボタンは左から「ディスクの内容にする」「自分の内容を残す」。文書の 1 行目は `人間`、3 行目は `三` のままで、右下に `アプリの外での変更を取り込みました` は出ない。題名は `ask.md ●`（FILE-075）
- 手順 2: 文書の 1 行目が空になり、3 行目が `外の変更` になる。帯と題名・タブの `●` が消える。ファイルの中身と更新日時は変わらない（FILE-076）
- 手順 3: 帯が消え、文書は 1 行目 `人間`・3 行目 `三` のまま、`●` が残る（FILE-077）
- 手順 4: シートは出ずに書かれ、ファイルの 1 行目が `人間`、3 行目が `三` になる。`●` が消える（FILE-077）
- 手順 5: 2 秒以内に帯が消え、文書は変わらず（2 行目に `x` が残る）、`●` は残る（FILE-080）

## FILE-078・FILE-079・FILE-083: 上書きの確かめのシート

準備
- `printf '\n二\n三\n' > /tmp/we-files/over.md` を実行し、アプリで `over.md` を開く

操作
1. 1 行目に `人間` と打つ。`printf '\n二\n外の変更\n' > /tmp/we-files/over.md` を実行し、帯が出たら Cmd+S を押す
2. シートの題名・本文・ボタンの並びを見て、Return を押す。`cat /tmp/we-files/over.md` を実行する
3. もう一度 Cmd+S を押し、Esc を押す
4. もう一度 Cmd+S を押し、「上書き保存」を押す。`cat /tmp/we-files/over.md` を実行する
5. 1 行目の末尾に `!` と打ち、`printf '\n二\n外\n' > /tmp/we-files/over.md; osascript -e 'tell application "with-editor" to activate' -e 'tell application "System Events" to keystroke "s" using command down'` を実行する（書き換えてから 200 ms のうちに Cmd+S を押す）。シートが出たら `cat /tmp/we-files/over.md` を実行し、「キャンセル」を押す
6. 帯が出ている状態で Cmd+W を押し、確かめのダイアログで「保存」を押す。出たシートで「キャンセル」を押し、`cat /tmp/we-files/over.md` を実行する
7. もう一度 Cmd+W から「保存」を押し、シートで「上書き保存」を押す。`cat /tmp/we-files/over.md` を実行する

期待する結果
- 手順 1: 文書のウィンドウに付いたシート（ウィンドウの題名の下から出る）で警告が出る（FILE-078）
- 手順 2: 題名 `“over.md” はアプリの外で変更されています`・本文 `最後に読み込んでから、別のプログラムがこのファイルを変更しました。上書きすると、その変更は失われます。`。ボタンは右から「キャンセル」（既定。青い）・「上書き保存」、左端に離れて「ディスクの内容にする」。Return で「キャンセル」が効き、ファイルは `外の変更` を含むまま、帯と `●` が残る（FILE-078）
- 手順 3: Esc でも「キャンセル」が効き、ファイルは変わらない（FILE-078）
- 手順 4: ファイルの 1 行目が `人間`、3 行目が `三` になり、帯と `●` が消える（FILE-078）
- 手順 5: 手順 2 と同じシートが出て、そのあいだファイルは `外` を含むまま（FILE-079）
- 手順 6: 手順 2 と同じシートが出る。「キャンセル」でタブは閉じず、ファイルは `外` を含むまま（FILE-083）
- 手順 7: ファイルが文書の内容（1 行目 `人間!`、3 行目 `三`）になってからタブが閉じる（FILE-083）

## FILE-010・FILE-047・FILE-049・FILE-050・FILE-052・FILE-072: ファイルがなくなったときの帯とダイアログ

準備
- `mkdir -p /tmp/we-files/x /tmp/we-files/y && printf '一\n' > /tmp/we-files/x/a.md && printf 'b\n' > /tmp/we-files/b.md` を実行し、アプリで `x/a.md` と `b.md` を開く

操作
1. `rm /tmp/we-files/x/a.md` を実行する。`a.md` のウィンドウで `追記` と打ち、3 秒待つ
2. Cmd+W を押し、出たダイアログで「キャンセル」を押す
3. 帯の「別の場所に保存」を押し、出た画面で「キャンセル」を押す
4. 帯の「別の場所に保存」を押し、`/tmp/we-files/b.md` を決める（置き換えの確かめでは「置き換える」）
5. 帯の「別の場所に保存」を押し、`/tmp/we-files/y/b2.md` を決める。`ls /tmp/we-files/x` を実行する。続けて `二` と打ち、3 秒待ってから `cat /tmp/we-files/y/b2.md` を実行し、Cmd+S を押してもう一度 `cat` を実行する
6. `printf '一\n' > /tmp/we-files/x/c.md` を実行してアプリで開き、`rm -r /tmp/we-files/x` を実行してから帯の「元の場所に保存」を押す
7. `c.md` のウィンドウで Cmd+W を押し、「保存せずに閉じる」を押す

期待する結果
- 手順 1: 帯の欄に `ファイルが見つかりません` と「元の場所に保存」「別の場所に保存」のボタンの帯が出る。題名は `a.md ●` のままで、`x/a.md` は作られない
- 手順 2: 確かめのダイアログは出ず、題名 `閉じられません`・本文 `ファイルが見つかりません`・ボタン「保存せずに閉じる」「キャンセル」の警告のダイアログが出る。「キャンセル」のあともウィンドウと帯が残る
- 手順 3: ファイルは作られず、帯が残る（FILE-049）
- 手順 4: 題名 `保存できません`・本文 `すでに開いている文書です` のダイアログが出る。`b.md` の中身は `b` のまま、帯も残る（FILE-050）
- 手順 5: 題名が `b2.md` になり、帯が消える。`y/b2.md` に今の内容が入り、`x` に `a.md` はない。`二` を打って 3 秒たっても `y/b2.md` は変わらず、Cmd+S で `二` が入る（FILE-072）
- 手順 6: `保存できません: {理由}` の帯が出て、`ファイルが見つかりません` の帯も残る（FILE-047）
- 手順 7: ウィンドウが閉じ、`x/c.md` は作られない（FILE-052）
