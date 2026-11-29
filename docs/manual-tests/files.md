# ファイルを開く・新しく作る

SPEC: [docs/spec/files.md](../spec/files.md)・[docs/spec/app.md](../spec/app.md)。OS のファイルを選ぶ画面・保存先を決める画面・警告のダイアログ・ウィンドウの位置など、Tauri のアプリを起動しないと確かめられないことを確かめる。開く・作るの本体の側（開けない理由・作るファイル・`list_documents`）は `crates/with-editor-core/tests/acceptance/files.rs` でも確かめる。

共通の準備
- `mkdir -p /tmp/we-files/x /tmp/we-files/y` を実行し、`printf '# 見出し\n本文\n' > /tmp/we-files/a.md`、`printf 'x\n' > /tmp/we-files/x/a.md`、`printf 'y\n' > /tmp/we-files/y/a.md`、`printf '{}' > /tmp/we-files/a.json`、`printf 'x,y\n' > /tmp/we-files/a.csv`、`printf 'x\ty\n' > /tmp/we-files/b.tsv`、`printf 'x,y\n' > /tmp/we-files/C.CSV`、`printf 'all:\n' > /tmp/we-files/Makefile`、`printf '\x89PNG\r\n\x1a\n\0\0\0\rIHDR' > /tmp/we-files/a.png` でファイルを作る
- `npm run tauri dev` でアプリを起動する。手順のあいだ、開始ウィンドウの接続情報で Claude Code を登録しておき、`list_documents` を呼べるようにする

## FILE-001・FILE-015・FILE-016・FILE-018・FILE-119: メニュー・開始ウィンドウから開く

操作
1. メニューの「ファイル」を開く
2. 開始ウィンドウの「ファイルを開く」を押す。出た画面で `/tmp/we-files/` を開き、`a.md`・`a.csv`・`a.json`・`a.png`・`Makefile` がそれぞれ選べる（灰色でない）ことと、画面の下に絞り込み（ファイルの種類）の選択肢がないことを見る
3. `a.md` だけを選んで「開く」を押す

期待する結果
- 手順 1: 先頭に「新規作成」（⌘N）・「開く…」（⌘O）がこの順で並ぶ
- 手順 2: ファイルを選ぶ画面が出る。絞り込みの選択肢は出ない。`a.md`・`a.csv`・`a.json`・`a.png`・`Makefile` はどれも灰色にならず選べる（FILE-119）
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

## FILE-023・FILE-121・FILE-132: 開けないファイルと Shift_JIS のファイル

準備
- `printf '\x93\xfa\x96\x7b\x8c\xea\n\x93\xf1\x8d\x73\x96\xda\n' > /tmp/we-files/sjis.txt`（`日本語\n二行目\n` の Shift_JIS）、`printf '\xff\xfea' > /tmp/we-files/odd.txt`（BOM 付き UTF-16 で長さが奇数）、`printf 'a' > /tmp/we-files/noread.md && chmod 000 /tmp/we-files/noread.md` を実行する

操作
1. Cmd+O で `sjis.txt` を開く。末尾に `追記` と打って Cmd+S を押し、`xxd /tmp/we-files/sjis.txt` を実行する
2. Cmd+O で `noread.md` を開く
3. Cmd+O で `a.png` を開く
4. Cmd+O で `odd.txt` を開く
5. 終わったら `chmod 644 /tmp/we-files/noread.md` を実行する

期待する結果
- 手順 1: `sjis.txt` のタブが開き、本文が `日本語`・`二行目` の 2 行で文字化けしない。`xxd` の出力の末尾が `92c7 8b4c`（`追記` の Shift_JIS）で、ほかのバイトは元のまま（FILE-132）
- 手順 2: ウィンドウは開かず、題名 `開けません`・本文 `開けません: ` に理由が続く警告のダイアログが出る
- 手順 3: タブもウィンドウも開かず、題名 `開けません`・本文 `テキストのファイルではないため開けません`・ボタン「OK」の警告のダイアログが出る。`list_documents` に `a.png` は出ない（FILE-121）
- 手順 4: タブもウィンドウも開かず、題名 `開けません`・本文 `文字コードを判別できないため開けません`・ボタン「OK」の警告のダイアログが出る。`list_documents` に `odd.txt` は出ない

## FILE-012・FILE-024・FILE-025・FILE-125・FILE-030・FILE-031: 新しく作る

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
- 手順 5: `/tmp/we-files/a2.json` が 0 バイトで作られ（`a2.json.md` にならない）、題名が `a2.json` の空のタブが開き、`list_documents` に `kind: "text"` で出る（FILE-125）
- 手順 6: 題名が `new.csv` の空のウィンドウが開く。`xxd` の出力が空。`list_documents` で `kind: "table"`（FILE-125）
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

## FILE-085・FILE-158・APP-071・FILE-061・FILE-062・FILE-037: 「ファイル」のメニュー・未保存の印・保存

準備
- `printf '一\n二\n' > /tmp/we-files/save.md` を実行し、アプリで `save.md` を開く

操作
1. メニューの「ファイル」を開く
2. `save.md` のウィンドウで末尾に `追記` と打ち、3 秒待ってから `cat /tmp/we-files/save.md` を実行する
3. Cmd+S を押し、もう一度 `cat` を実行する
4. 末尾に `x` と打ってから Cmd+Z を押す。`stat -f %m /tmp/we-files/save.md` を実行する
5. 何も打たずに Cmd+S を押し、もう一度 `stat -f %m` と `cat` を実行する

期待する結果
- 手順 1: 「新規作成」（⌘N）・「開く…」（⌘O）・「フォルダを開く…」（⇧⌘O）・「最近使った項目を開く」（キーの表示なし。FILE-196）のあとに区切りがあり、「タブを閉じる」（⌘W）・「ウィンドウを閉じる」（⇧⌘W）・「保存」（⌘S）・「すべて保存」（⌥⌘S）がこの順で並ぶ（FILE-085）。「すべて保存」のすぐ後に「別名で保存…」（⇧⌘S）・「複製…」（キーの表示なし）がこの順で並び、どちらも押せる（FILE-158）。「複製…」のすぐ後に「名称変更…」「移動…」（どちらもキーの表示なし）がこの順で並び、どちらも押せる（FILE-168）。「移動…」の後ろに「最後に保存した版に戻す」（キーの表示なし。FILE-191）・区切り・「文字コードを指定して開き直す」が並ぶ（APP-071）
- 手順 2: 題名が `save.md ●` になり、タブの `×` の位置に `●` が出て、3 秒たっても消えない。ファイルの中身は `一` と `二` のまま（FILE-061）
- 手順 3: 1 秒以内に題名が `save.md` に戻り、タブの `●` が消える。ファイルの末尾が `追記` になる（FILE-061）
- 手順 4: `x` を打つと `●` が出て、Cmd+Z で消える。題名は `save.md`（FILE-062）
- 手順 5: 更新日時の数が手順 4 より大きくなり、中身は変わらない（FILE-037）

## FILE-090: ウィンドウの閉じるボタンの未保存の点

準備
- `printf '一\n' > /tmp/we-files/dot-a.md && printf '二\n' > /tmp/we-files/dot-b.md` を実行し、アプリで `dot-a.md`・`dot-b.md` を開いて 1 つのウィンドウのタブにする

操作
1. `dot-b.md` のタブを選び、閉じるボタン（赤いボタン）を見る
2. Claude Code から `insert_text` で `path: "/tmp/we-files/dot-a.md"`・`at: "end"`・`text: "エージェント"` を呼ばせる
3. `dot-a.md` のタブを選んで Cmd+S を押す
4. `dot-b.md` のタブを選び、`x` と打つ。続けて Cmd+Z を押す
5. 開始ウィンドウ（文書のウィンドウをすべて閉じたとき）・設定のウィンドウ（Cmd+,）・MCP の接続情報のウィンドウの閉じるボタンを見る。文書が未保存の間にも見る

期待する結果
- 手順 1: 閉じるボタンの中に点は出ない（ポインタを載せていないとき）
- 手順 2: 題名は `dot-b.md` のまま、閉じるボタンの中に黒い点が出る
- 手順 3: 点が消える
- 手順 4: `x` を打つと点が出て、Cmd+Z で消える
- 手順 5: どのウィンドウの閉じるボタンにも点は出ない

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

## FILE-093・FILE-094・FILE-095・FILE-097・FILE-098・FILE-100: 未保存の間の外部の変更の取り込みと帯

準備
- `printf '一\n二\n三\n四\n五\n' > /tmp/we-files/ask.md` を実行し、アプリで `ask.md` を開く

操作
1. 1 行目の末尾に `人間` と打つ。`printf '一\n二\n三\n外の変更\n五\n' > /tmp/we-files/ask.md` を実行する
2. Cmd+S を押し、`cat /tmp/we-files/ask.md` を実行する
3. `printf '一\n二\n三\n四\n五\n' > /tmp/we-files/ask.md` を実行してから 3 行目の末尾に `人間` と打ち、編集の一覧の件数を見てから `printf '一\n二\n外の変更\n四\n五\n' > /tmp/we-files/ask.md` を実行する
4. 帯の「ディスクの内容にする」を押し、`cat /tmp/we-files/ask.md` と `stat -f %m /tmp/we-files/ask.md` を実行する
5. `printf '一\n二\n三\n四\n五\n' > /tmp/we-files/ask.md` を実行してから 3 行目の末尾に `人間` と打ち、`printf '一\n二\n外の変更\n四\n五\n' > /tmp/we-files/ask.md` を実行する。帯の「自分の内容を残す」を押す
6. Cmd+S を押し、`cat /tmp/we-files/ask.md` を実行する
7. 3 行目の末尾に `x` と打ち、`printf '一\n二\n外\n四\n五\n' > /tmp/we-files/ask.md` を実行する。帯が出たら `printf '一\n二\n三人間\n四\n五\n' > /tmp/we-files/ask.md`（手順 6 で書いた内容）を実行する

期待する結果
- 手順 1: 2 秒以内に文書の 1 行目が `一人間`、4 行目が `外の変更` になり、右下に `アプリの外での変更を取り込みました` が出る。帯は出ず、題名は `ask.md ●` のまま。編集の一覧に `アプリの外` の 1 件（テキスト `外の変更`）が出る（FILE-093）
- 手順 2: シートは出ずに書かれ、ファイルが `一人間`・`二`・`三`・`外の変更`・`五` の 5 行になる。`●` が消える（FILE-094）
- 手順 3: 2 秒以内に帯の欄に `アプリの外でファイルが変更されました。保存していない変更があります。` の帯が出る。帯のボタンは左から「ディスクの内容にする」「自分の内容を残す」。文書の 3 行目は `三人間` のままで、右下に `アプリの外での変更を取り込みました` は出ず、編集の一覧の件数は変わらない。題名は `ask.md ●`（FILE-095）
- 手順 4: 文書の 3 行目が `外の変更` になる。帯と題名・タブの `●` が消える。ファイルの中身と更新日時は変わらない（FILE-097）
- 手順 5: 帯が消え、文書の 3 行目は `三人間` のまま、`●` が残る（FILE-098）
- 手順 6: シートは出ずに書かれ、ファイルの 3 行目が `三人間` になる。`●` が消える（FILE-098）
- 手順 7: 2 秒以内に帯が消え、文書は変わらず（3 行目は `三人間x`）、`●` は残る（FILE-100）

## FILE-099・FILE-079・FILE-102: 上書きの確かめのシート

準備
- `printf '一\n二\n三\n四\n五\n' > /tmp/we-files/over.md` を実行し、アプリで `over.md` を開く

操作
1. 3 行目の末尾に `人間` と打つ。`printf '一\n二\n外の変更\n四\n五\n' > /tmp/we-files/over.md` を実行し、帯が出たら Cmd+S を押す
2. シートの題名・本文・ボタンの並びを見て、Return を押す。`cat /tmp/we-files/over.md` を実行する
3. もう一度 Cmd+S を押し、Esc を押す
4. もう一度 Cmd+S を押し、「上書き保存」を押す。`cat /tmp/we-files/over.md` を実行する
5. 3 行目の末尾に `!` と打ち、`printf '一\n二\n外\n四\n五\n' > /tmp/we-files/over.md; osascript -e 'tell application "with-editor" to activate' -e 'tell application "System Events" to keystroke "s" using command down'` を実行する（書き換えてから 200 ms のうちに Cmd+S を押す）。シートが出たら `cat /tmp/we-files/over.md` を実行し、「キャンセル」を押す
6. 帯が出ている状態で Cmd+W を押し、確かめのダイアログで「保存」を押す。出たシートで「キャンセル」を押し、`cat /tmp/we-files/over.md` を実行する
7. もう一度 Cmd+W から「保存」を押し、シートで「上書き保存」を押す。`cat /tmp/we-files/over.md` を実行する

期待する結果
- 手順 1: 文書のウィンドウに付いたシート（ウィンドウの題名の下から出る）で警告が出る（FILE-099）
- 手順 2: 題名 `“over.md” はアプリの外で変更されています`・本文 `最後に読み込んでから、別のプログラムがこのファイルを変更しました。上書きすると、その変更は失われます。`。ボタンは右から「キャンセル」（既定。青い）・「上書き保存」、左端に離れて「ディスクの内容にする」。Return で「キャンセル」が効き、ファイルは `外の変更` を含むまま、帯と `●` が残る（FILE-099）
- 手順 3: Esc でも「キャンセル」が効き、ファイルは変わらない（FILE-099）
- 手順 4: ファイルの 3 行目が `三人間` になり、帯と `●` が消える（FILE-099）
- 手順 5: 手順 2 と同じシートが出て、そのあいだファイルは `外` を含むまま。「キャンセル」を押すと、同じ行の変更なので外部の変更の帯が出る（FILE-079）
- 手順 6: 手順 2 と同じシートが出る。「キャンセル」でタブは閉じず、ファイルは `外` を含むまま（FILE-102）
- 手順 7: ファイルが文書の内容（3 行目 `三人間!`）になってからタブが閉じる（FILE-102）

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

## FILE-154・FILE-157・FILE-159・FILE-160・FILE-162〜FILE-165: 別名で保存と複製の保存先の画面

書く内容・文字コード・パスの変わり方・帯・控え・エージェントの編集の記録は `crates/with-editor-core/tests/acceptance/save_as.rs` で確かめる。ここでは、Tauri を起動しないと出ない OS の保存先の画面（シートで出ること・名前の欄と場所の既定・OS の置き換えの確かめ・取り消し）と、メニューの項目・キー・人間の取り消しを確かめる。

準備
- `mkdir -p /tmp/we-files/sa/x /tmp/we-files/sa/y && printf '一\n' > /tmp/we-files/sa/x/a.md && printf '中身\n' > /tmp/we-files/sa/x/c.md && printf 'メモ\n' > /tmp/we-files/sa/x/memo.md && printf 'all:\n' > /tmp/we-files/sa/Makefile && printf 'd\n' > /tmp/we-files/sa/data.tar.gz` を実行する
- アプリを起動し、開始ウィンドウだけが出ている状態にする

操作
1. 開始ウィンドウだけが出ている間にメニューの「ファイル」を開く
2. `x/a.md` を開き、末尾に `追記` と打つ。メニューの「ファイル」の「複製…」を選ぶ。出た画面の出方・名前の欄・場所を見て「キャンセル」を押す。`ls /tmp/we-files/sa/x` を実行する
3. もう一度「複製…」を選び、そのまま「保存」を押す。タブの並びと `●` を見て、`cat "/tmp/we-files/sa/x/a のコピー.md" /tmp/we-files/sa/x/a.md` を実行する
4. `a.md` のタブを選び、Cmd+Shift+S を押す。出た画面の名前の欄・場所を見て「キャンセル」を押す
5. Cmd+Shift+S を押し、名前に `c.md` を入れて「保存」を押す。出た置き換えの確かめで「置き換える」を押し、`cat /tmp/we-files/sa/x/c.md` を実行する
6. `c.md` に `x` と打ち、Cmd+Shift+S で名前に `memo` を入れて「保存」を押す。出たダイアログを見て「OK」を押す
7. Cmd+Shift+S で `../y/b.md`（`y` のフォルダの `b.md`）を決める。`ls /tmp/we-files/sa/y` を実行し、題名と `●` を見る
8. Claude Code から `insert_text` で `path: "/tmp/we-files/sa/y/b.md"`・`at: "end"`・`text: "エージェント"` を呼ばせ、`b.md` で `人間` と打つ。Cmd+Shift+S で `y/b2.md` を決める。右の欄の「エージェントの編集」の一覧を見て、Cmd+Z を押す
9. `Makefile` と `data.tar.gz` を開き、それぞれで「複製…」を選んで名前の欄を見る。`Makefile` の画面では「保存」を押し、`ls /tmp/we-files/sa` を実行する
10. `rm /tmp/we-files/sa/x/a のコピー.md` を実行して `ファイルが見つかりません` の帯が出るのを待ち、`rm -r /tmp/we-files/sa/x` も実行する。そのタブで Cmd+Shift+S を押し、場所を見る

期待する結果
- 手順 1: 「別名で保存…」「複製…」は押せない（灰色）（FILE-162）
- 手順 2: 保存先の画面は文書のウィンドウのシートで出て、「新規フォルダ」のボタンがあり、絞り込み（ファイルの種類）の選択肢はない。名前の欄が `a のコピー.md`、場所が `x` のフォルダになっている。取り消すとファイルもタブも作られない（FILE-157・FILE-160）
- 手順 3: `a のコピー.md` のタブが `a.md` のタブのすぐ右に開いて選ばれ、`●` は出ていない。`a.md` のタブには `●` が残る。`a のコピー.md` の中身は `一` と `追記`、`a.md` は `一` のまま（FILE-157）
- 手順 4: シートで出て、名前の欄が `a.md`、場所が `x` のフォルダになっている。取り消すと題名は `a.md ●` のままで、ファイルは作られない（FILE-160）
- 手順 5: OS の置き換えの確かめ（`“c.md”はすでに存在します。置き換えますか?`）が出る。置き換えると、題名が `c.md` になって `●` が消え、`c.md` の中身が `一` と `追記` になる（FILE-164）
- 手順 6: OS の置き換えの確かめは出ずに、題名 `保存できません`・本文 `memo.md は既にあります`・ボタン「OK」の警告のダイアログが出る。`memo.md` は `メモ` のまま、題名は `c.md ●` のまま（FILE-164）
- 手順 7: `y` に `b.md` ができ、題名が `b.md` になって `●` が消える（FILE-154）
- 手順 8: 一覧に `エージェント` の編集が残り、本文の強調も出たまま。Cmd+Z で `人間` だけが消える（FILE-159）
- 手順 9: 名前の欄の既定は `Makefile のコピー` と `data.tar のコピー.gz`。保存すると `Makefile のコピー` ができ、`Makefile のコピー.md` はない（FILE-163）
- 手順 10: 場所は OS の画面の既定の場所（`x` のフォルダではない）になっている。決めると帯が消える（FILE-165）

## FILE-168・FILE-169・FILE-171・FILE-179・FILE-182・FILE-183: 名称変更の枠と移動のフォルダを選ぶ画面

ファイルの名前・場所の変わり方・理由の文・ダイアログの文・控え・エージェントの編集の記録・コメントは `crates/with-editor-core/tests/acceptance/relocate.rs` と `recovery.rs` で、名称変更の枠の部品（題名・既定の値と選択・ボタン・Esc・Tab・理由の文）は `src/document/rename-dialog.test.ts`・`src/document/window.test.ts` で確かめる。ここでは、Tauri を起動しないと出ないメニューの項目と押せるか、枠の見た目とフォーカス、OS のフォルダを選ぶ画面（シートで出ること・ボタンの文言・既定の場所・取り消し）、人間の取り消し、サイドバーの一覧を確かめる。

準備
- `mkdir -p /tmp/we-files/mv/x /tmp/we-files/mv/y && printf '一\n' > /tmp/we-files/mv/x/a.md && printf 'c\n' > /tmp/we-files/mv/x/c.md && printf 'p\n' > /tmp/we-files/mv/x/p.md` を実行する
- アプリを起動し、開始ウィンドウだけが出ている状態にする

操作
1. 開始ウィンドウだけが出ている間にメニューの「ファイル」を開く
2. `x/a.md` を開き、メニューの「ファイル」を開く。続けて `rm /tmp/we-files/mv/x/a.md` を実行して `ファイルが見つかりません` の帯が出るのを待ち、メニューの「ファイル」を開く。帯の「元の場所に保存」を押し、もう一度メニューの「ファイル」を開く
3. 「名称変更…」を選ぶ。出た枠の位置・題名・入力欄・ボタンを見て、Tab を 4 回押してフォーカスの移り方を見る。タブの列やエディタを押してみる。Esc を押し、題名とフォーカスを見る
4. 「名称変更…」を選び、`c.md` を入れて Return を押す。そのまま `A.md` に入れ直して Return を押す
5. Claude Code から `insert_text` で `path: "/tmp/we-files/mv/x/A.md"`・`at: "end"`・`text: "エージェント"` を呼ばせ、`A.md` で `人間` と打つ。「名称変更…」で `b.md` にする。右の欄の「エージェントの編集」の一覧を見て、Cmd+Z を押す
6. 「移動…」を選ぶ。出た画面の出方・決めるボタンの文言・場所・「新規フォルダ」のボタンを見て「キャンセル」を押す。もう一度「移動…」を選び、`x` のフォルダのまま決める
7. 「移動…」で `y` のフォルダを選んで決める。`ls /tmp/we-files/mv/x /tmp/we-files/mv/y` を実行し、題名を見る
8. メニューの「フォルダを開く…」で `/tmp/we-files/mv/x` を開き、サイドバーから `p.md` を開く。「名称変更…」で `q.md` にし、サイドバーの一覧と題名を見る。メニューの「タブを閉じる」でタブを 0 個にして、メニューの「ファイル」を開く

期待する結果
- 手順 1: 「名称変更…」「移動…」は押せない（灰色）（FILE-169）
- 手順 2: 「複製…」のすぐ後に「名称変更…」「移動…」がキーの表示なしでこの順に並び、押せる（FILE-168）。帯が出ている間は 2 つとも押せず、帯が消えると押せる（FILE-169）
- 手順 3: ウィンドウの中のエディタの上の中央に、幅 360px ほどの題名 `名称変更` の枠が出る。入力欄は `a.md` で `a` だけが選ばれ、右寄せで「キャンセル」「名称変更」（既定。青い）が並ぶ。Tab でフォーカスは入力欄・「キャンセル」・「名称変更」・入力欄と枠の中だけを回る。タブの列とエディタは押しても反応しない。Esc で枠が閉じ、題名は `a.md` のまま、エディタにカーソルが戻る（FILE-171）
- 手順 4: `c.md` では枠が閉じず、入力欄の下に赤い文字で `“c.md” はすでにあります。別の名前にしてください。` が出て、入れ直すと消える。`A.md` では枠が閉じ、題名が `A.md` になる（FILE-172）
- 手順 5: 題名が `b.md ●` になる。一覧に `エージェント` の編集が残り、本文の強調も出たまま。Cmd+Z で `人間` だけが消える（FILE-182）
- 手順 6: 画面は文書のウィンドウのシートで出て、決めるボタンの文言が `移動`、場所が `x` のフォルダになっていて、「新規フォルダ」のボタンがある。取り消しても、`x` を選んでも、ダイアログは出ず、ファイルも題名も変わらない（FILE-179）
- 手順 7: `x` に `b.md` がなく、`y` に `b.md` がある。題名は `b.md ●` のまま（FILE-177）
- 手順 8: 2 秒以内にサイドバーの一覧から `p.md` の行が消えて `q.md` の行が出て、`q.md` の行が今の文書の行として強調され、題名が `q.md — x` になる（FILE-183）。タブが 0 個のときは「名称変更…」「移動…」が押せない（FILE-169）

## FILE-180: 別のボリュームへの移動

本体の側の別のボリュームへの動かし方（中身と権限を写して元を消す）は `crates/with-editor-core/tests/acceptance/relocate.rs` でも同じボリュームの中で確かめる。ここでは、本当に別のボリュームへ動かす。

準備
- `hdiutil create -size 10m -fs APFS -volname we-vol /tmp/we-files/we-vol.dmg && hdiutil attach /tmp/we-files/we-vol.dmg && mkdir /Volumes/we-vol/v` を実行し、別のボリューム `/Volumes/we-vol` を作る
- `mkdir -p /tmp/we-files/vx && printf '一\n二\n' > /tmp/we-files/vx/a.md && chmod 640 /tmp/we-files/vx/a.md` を実行する

操作
1. アプリで `/tmp/we-files/vx/a.md` を開き、末尾に `追記` と打つ
2. メニューの「ファイル」の「移動…」を選び、`/Volumes/we-vol/v` を選んで「移動」を押す
3. `ls -l /tmp/we-files/vx /Volumes/we-vol/v` と `cat /Volumes/we-vol/v/a.md` を実行し、Claude Code から `list_documents` を呼ばせる。`ls -a /Volumes/we-vol/v` も実行する
4. 3 秒待ってから、`printf '外\n' > /Volumes/we-vol/v/a.md` を実行する
5. 片付けとして、アプリで文書を閉じ（保存しない）、`hdiutil detach /Volumes/we-vol && rm /tmp/we-files/we-vol.dmg` を実行する

期待する結果
- 手順 2: ダイアログは出ず、題名が `a.md ●` のまま
- 手順 3: `/tmp/we-files/vx` に `a.md` がなく、`/Volumes/we-vol/v/a.md` が権限 `-rw-r-----`（0640）で中身 `一` と `二` のままある。`list_documents` の `path` が `/Volumes/we-vol/v/a.md`、`unsaved` が `true`。`.a.md.with-editor.tmp` は残っていない（FILE-180）
- 手順 4: `ファイルが見つかりません` の帯は出ず、未保存の変更があるので外部の変更の帯（または重ならなければ取り込みの知らせ）が出る（FILE-177 と同じく監視が移動先に付け替わる）

## FILE-107・FILE-108・FILE-109・FILE-111・FILE-112・FILE-131・FILE-114・APP-066: 強制終了のあとの復元のダイアログ

控えの中身・書く時点・消す時点・復元した本文は `crates/with-editor-core/tests/acceptance/recovery.rs` で確かめる。ここでは、実際にプロセスを強制終了して起動し直したときに OS のダイアログが出ることと、その文言・ボタン・キーを確かめる。

準備
- `R="$HOME/Library/Application Support/local.with-editor.app/recovery"` を実行し、`rm -rf "$R"` で前の控えを消す
- `printf '一\n二\n' > /tmp/we-files/r.md`、`printf '一\n二\n三\n四\n五\n' > /tmp/we-files/m.md`、`printf '一\n二\n三\n四\n五\n' > /tmp/we-files/o.md`、`printf '\xef\xbb\xbf一\r\n' > /tmp/we-files/crlf.md` でファイルを作る
- 「強制終了する」は、`pkill -9 -x with-editor` を実行して、アプリのプロセスを終了の手順を通さずに止めること（`npm run tauri dev` も終わるので、起動し直すときはもう一度実行する）

操作
1. アプリで `r.md` を開き、末尾に `三` と打って 2 秒待つ。`ls -l "$R"` を実行してから強制終了し、アプリを起動し直す
2. 出たダイアログの題名・本文・ボタンの並びを見て、Esc を押す。続けて Return を押す
3. Cmd+Z を押す。`cat /tmp/we-files/r.md` を実行する
4. `r.md` で Cmd+Q を押して「保存しない」を押し、`ls "$R"` を実行してからアプリを起動し直す
5. `m.md` を開いて 1 行目の末尾に `人間` と打って 2 秒待ち、`o.md` を開いて 3 行目の末尾に `人間` と打って 2 秒待ってから強制終了する。`printf '一\n二\n三\n外の変更\n五\n' > /tmp/we-files/m.md; printf '一\n二\n外の変更\n四\n五\n' > /tmp/we-files/o.md` を実行してから起動し直し、ダイアログで「復元」を押す
6. 2 つのタブを順に選ぶ。Cmd+Q を押して「保存しない」を押す
7. `crlf.md` を開いて `二` と打ち、2 秒待って強制終了する。`rm /tmp/we-files/crlf.md` を実行してから起動し直し、「復元」を押す。帯の「元の場所に保存」を押し、`xxd /tmp/we-files/crlf.md | head -2` を実行する
8. `r.md` を開いて `四` と打ち、2 秒待って強制終了する。`printf '\x89PNG\r\n\x1a\n\0\0\0\rIHDR' > /tmp/we-files/r.md` を実行してから起動し直し、「復元」を押す。出たダイアログで「OK」を押し、Cmd+Q で終えてから起動し直す
9. 手順 8 で出たダイアログで「破棄」を押し、`ls "$R"` を実行してからもう一度起動し直す
10. `for i in $(seq -w 1 12); do printf 'x\n' > /tmp/we-files/n$i.md; done` を実行し、`n01.md` から `n12.md` まで順に、開いて打ってから 2 秒待つ（控えの時刻を 1 個ずつずらす）。強制終了して起動し直す。ダイアログの本文を見て「破棄」を押す

期待する結果
- 手順 1: `$R` が権限 `drwx------` で作られ、その中に権限 `-rw-------` の `{64 文字の 16 進数}.json` が 1 つある（FILE-104）。起動し直すと、開始ウィンドウが出たあとにアプリのモーダルの警告のダイアログが出る（FILE-107）
- 手順 2: 題名 `保存されずに終わった変更があります`、本文は `前回、with-editor が正しく終了しなかったため、次の 1 個の文書の変更が保存されていません。` と空行と `r.md`。ボタンは右に「復元」（既定。青い）、その左に「破棄」。Esc では何も起きずダイアログが残り、Return で「復元」が効く。`r.md` のタブが開き、本文が `一\n二\n三`、題名が `r.md ●` になり、ウィンドウの右下に `保存されていなかった変更を復元しました` が 3 秒出て消える。開始ウィンドウは閉じる（FILE-107）
- 手順 3: Cmd+Z を押しても `三` は消えない。ファイルは `一\n二\n` のまま（FILE-107）
- 手順 4: `$R` は空で、起動し直してもダイアログは出ず、開始ウィンドウだけが出る（APP-066・APP-009）
- 手順 5: ダイアログの本文に 2 個の文書（`o.md`・`m.md` の順。あとで打ったほうが上）が出る。1 つの文書のウィンドウに `o.md`・`m.md` のタブがこの順に左から並び、`o.md` が選ばれている（FILE-114）
- 手順 6: `m.md` は 1 行目が `一人間`、4 行目が `外の変更` で `●` が出て、帯は出ない（FILE-108）。`o.md` は 3 行目が `三人間` で、`●` と帯 `アプリの外でファイルが変更されました。保存していない変更があります。` が出る（FILE-109）
- 手順 7: `crlf.md` のタブが本文 `一\n二` で開き、`●` と `ファイルが見つかりません` の帯が出る。「元の場所に保存」のあと、ファイルの先頭が `efbb bf` で、改行が `0d0a` になり、帯と `●` が消える（FILE-112）
- 手順 8: `r.md` は開かず、題名 `開けません`・本文 `テキストのファイルではないため開けません` のダイアログが出る。Cmd+Q で終えて起動し直すと、また `r.md` の行のある復元のダイアログが出る（FILE-131）
- 手順 9: 文書は開かず、開始ウィンドウだけが残り、`$R` は空。起動し直してもダイアログは出ない（FILE-111）
- 手順 10: 本文の 1 行目は `前回、with-editor が正しく終了しなかったため、次の 12 個の文書の変更が保存されていません。`、空行のあとに `n12.md` から `n03.md` までの 10 行と、最後の行 `ほか 2 個` が出る（FILE-114）

## FILE-143〜FILE-146・FILE-148・FILE-150・APP-070・APP-071: 文字コードを指定して開き直す（メニュー・下端の欄・シート）
読み直した本文・文字コード・未保存の印・帯の消え方・控え・エージェントの編集の記録は `crates/with-editor-core/tests/acceptance/files.rs` と `crates/with-editor-core/src/save.rs` の単体テストで、下端の欄の要素とポップアップの一覧・✓・Esc は `e2e/` で確かめる。ここでは、Tauri を起動しないと出ないアプリのメニューのサブメニューと、確かめ・開き直せないときのシート（文言・ボタンの並び・既定のボタン・キー）を確かめる。

準備
- `printf '\x93\xfa\x96\x7b\x8c\xea\n' > /tmp/we-files/s.txt`（Shift_JIS の `日本語\n`。推測では `windows-1250`）、`printf 'abc\n' > /tmp/we-files/u.txt`、`printf '\xe3\x81\x82' > /tmp/we-files/j.txt`（UTF-8 の `あ`）、`printf 'p\n' > /tmp/we-files/p.txt`、`printf 'm\n' > /tmp/we-files/m.txt` でファイルを作る

操作
1. アプリを起動し、開始ウィンドウだけが出ている間にメニューの「ファイル」を開く
2. `s.txt` を開く。下端の欄の右端を見て、ポインタを置く。メニューの「ファイル」を開き、「文字コードを指定して開き直す」にポインタを置く
3. 下端の欄の右端の要素を押し、出た一覧を見て Esc を押す。もう一度押して `Shift_JIS` を選ぶ。続けて末尾に `追記` と打って Cmd+S を押し、`xxd /tmp/we-files/s.txt` を実行する
4. `u.txt` を開き、末尾に `x` と打つ。メニューの「ファイル」の「文字コードを指定して開き直す」の `UTF-8` を選ぶ。出たシートの題名・本文・ボタンの並びを見て Return を押す。もう一度 `UTF-8` を選び、Esc を押す。もう一度選び、「開き直す」を押す
5. `j.txt` を開き、下端の欄の要素から `Shift_JIS` を選ぶ。出たシートを見て Return を押す。末尾に `x` と打ち、もう一度 `Shift_JIS` を選んで、確かめのシートで「開き直す」を押す
6. `p.txt` を開き、`chmod 000 /tmp/we-files/p.txt` を実行してから、メニューから `UTF-8` を選ぶ。出たシートを見て「OK」を押し、`chmod 644 /tmp/we-files/p.txt` を実行する
7. `m.txt` を開き、`rm /tmp/we-files/m.txt` を実行して帯 `ファイルが見つかりません` が出るのを待つ。メニューの「ファイル」を開き、下端の欄の要素を押す

期待する結果
- 手順 1: 「すべて保存」（⌥⌘S）の後ろに「別名で保存…」（⇧⌘S）・「複製…」・「名称変更…」・「移動…」が並び、どれも押せない（灰色）（FILE-162・FILE-169）。「移動…」の後ろに「最後に保存した版に戻す」・区切り・「文字コードを指定して開き直す」が並び、押せない（灰色）（FILE-188・APP-071）
- 手順 2: 下端の欄の右端（右から 12px）に、薄い 12px の文字で `windows-1250` が出て、ポインタを置くとツールチップ `文字コードを指定して開き直す` が出る。サブメニューに `UTF-8`・`UTF-16 LE`・`UTF-16 BE`・`Shift_JIS`・`EUC-JP`・`ISO-2022-JP`・区切り・`windows-1252`・`GBK`・`Big5`・`EUC-KR` がこの順に並び、どの項目にも ✓ が付かない（APP-070・APP-071）
- 手順 3: 一覧は要素の上にポップアップで出て、どの項目にも ✓ が付かない。Esc で閉じても何も変わらない。`Shift_JIS` を選ぶとシートは出ずに本文が `日本語` になり、下端の欄が `Shift_JIS` になり、右下に `Shift_JIS で開き直しました` が 3 秒出る。題名に `●` は出ない。メニューのサブメニューの `Shift_JIS` に ✓ が付く。保存したファイルは `93fa 967b 8cea 0a92 c78b 4c` になる（FILE-143）
- 手順 4: 文書のウィンドウのシートで、題名 `“u.txt”を UTF-8 で開き直しますか?`、本文 `保存していない変更は失われます。`、右に「キャンセル」（既定。青い）、その左に「開き直す」が出る。Return と Esc では本文に `x` と `●` が残る。「開き直す」で本文が `abc` になり、`●` が消え、右下に `UTF-8 で開き直しました` が出る。`cat /tmp/we-files/u.txt` は `abc` のまま（FILE-145）
- 手順 5: シート（題名 `“j.txt”を Shift_JIS で開き直せません`、本文 `Shift_JIS として正しくない部分があります。`、ボタン「OK」）が出て、Return で閉じる。本文は `あ`、下端の欄は `UTF-8` のままで、知らせは出ない（FILE-144）。`x` を打ったあとは確かめのシートのあとに同じシートが出て、本文は `あx`、`●` も残り、下端の欄は `UTF-8` のまま（FILE-146）
- 手順 6: 題名 `“p.txt”を開き直せません`、本文に読めない理由（権限がない旨）、ボタン「OK」のシートが出る。本文と下端の欄の `UTF-8` は変わらない（FILE-150）
- 手順 7: サブメニューの「文字コードを指定して開き直す」は押せず、下端の欄の要素は `UTF-8` を出したまま押しても一覧が出ない（FILE-148）

## FILE-186〜FILE-189・FILE-191〜FILE-193: 最後に保存した版に戻す（メニュー・確かめのシート・戻せないときのシート）
戻したあとの本文・未保存の印・帯の消え方・控え・文字コードと改行コード・エージェントの編集の記録は `crates/with-editor-core/tests/acceptance/` と `crates/with-editor-core/src/save.rs` の単体テストで確かめる。ここでは、Tauri を起動しないと出ないアプリのメニューの項目（並び・キー・押せるか）と、確かめ・戻せないときのシート（文言・ボタンの並び・既定のボタン・Return と Esc）を確かめる。

準備
- `printf '一\n' > /tmp/we-files/r.md`、`printf '一\n二\n三\n' > /tmp/we-files/o.md`、`printf 'd\n' > /tmp/we-files/d.md`、`printf 'q\n' > /tmp/we-files/q.md`、`printf '\x93\xfa\x96\x7b\x8c\xea\n\x93\xf1\x8d\x73\x96\xda\n' > /tmp/we-files/sjis.txt`（Shift_JIS の `日本語\n二行目\n`）でファイルを作る

操作
1. アプリを起動し、開始ウィンドウだけが出ている間にメニューの「ファイル」を開く
2. `r.md` を開き、メニューの「ファイル」を開く。続けて末尾に `追記` と打ち、もう一度メニューの「ファイル」を開く
3. 「最後に保存した版に戻す」を選ぶ。出たシートの題名・本文・ボタンの並び・既定のボタンを見て Return を押す。もう一度選び、Esc を押す。もう一度選び、「キャンセル」を押す
4. もう一度「最後に保存した版に戻す」を選び、「戻す」を押す。続けて Cmd+Z を押し、`cat /tmp/we-files/r.md` を実行する。メニューの「ファイル」を開く
5. `r.md` の末尾に `x` と打ってから Cmd+S を押し、メニューの「ファイル」を開く
6. `o.md` を開き、3 行目の末尾に `人間` と打つ。別のターミナルで `printf '一\n二\n外の変更\n' > /tmp/we-files/o.md` を実行し、帯 `アプリの外でファイルが変更されました。保存していない変更があります。` が出るのを待つ。「最後に保存した版に戻す」から「戻す」を押す
7. `d.md` の末尾に `追記` と打つ。`rm /tmp/we-files/d.md` を実行してすぐ（帯 `ファイルが見つかりません` が出る前に）「最後に保存した版に戻す」から「戻す」を押す。帯が出たら、メニューの「ファイル」を開く
8. `q.md` の末尾に `追記` と打ち、`chmod 000 /tmp/we-files/q.md` を実行してから「最後に保存した版に戻す」から「戻す」を押す。出たシートを見て Return を押し、`chmod 644 /tmp/we-files/q.md` を実行する
9. `sjis.txt` を開き、下端の欄の要素から `Shift_JIS` を選んで開き直す。末尾に `追記` と打つ。`printf 'あ\n' > /tmp/we-files/sjis.txt` を実行し、帯が出たら「最後に保存した版に戻す」から「戻す」を押す。出たシートを見て「OK」を押す
10. フォルダを開き、タブを 0 個にしたフォルダのウィンドウを前に出してメニューの「ファイル」を開く

期待する結果
- 手順 1: 「移動…」のすぐ後に「最後に保存した版に戻す」がキーの表示なしで並び、押せない（灰色）。その後ろに区切りと「文字コードを指定して開き直す」が並ぶ（FILE-188・FILE-191）
- 手順 2: 打つ前は「最後に保存した版に戻す」が押せず（灰色）、`追記` を打ったあとは押せる（FILE-188）
- 手順 3: 文書のウィンドウのシートで、題名 `“r.md” を最後に保存した版に戻しますか？`、本文 `保存していない変更は失われます。この操作は取り消せません。`、右に「キャンセル」（既定。青い）、その左に「戻す」が出る。Return・Esc・「キャンセル」のどれでもシートが閉じ、本文に `追記` が残り、題名とタブの `●` も残る。`cat /tmp/we-files/r.md` は `一` のまま（FILE-186・FILE-187）
- 手順 4: 本文が `一` になり（`追記` が消え）、題名・タブ・閉じるボタンの `●` が消え、知らせは出ない。Cmd+Z を押しても `追記` は戻らない。ファイルは `一` のまま。メニューの「最後に保存した版に戻す」は押せない（FILE-186・FILE-188）
- 手順 5: 保存したあとは「最後に保存した版に戻す」が押せない（FILE-188）
- 手順 6: 本文が `一\n二\n外の変更` になり（`人間` が消え）、帯と `●` が消える。`cat /tmp/we-files/o.md` は `一`・`二`・`外の変更` のまま（FILE-189）
- 手順 7: シートは出ず、本文に `追記` と `●` が残り、帯 `ファイルが見つかりません` が出る。帯が出ている間は「最後に保存した版に戻す」が押せない（FILE-188・FILE-192）
- 手順 8: 題名 `“q.md” を最後に保存した版に戻せません`、本文に読めない理由（権限がない旨）、ボタン「OK」（Return）のシートが出る。本文に `追記` と `●` が残る（FILE-192）
- 手順 9: 題名 `“sjis.txt” を最後に保存した版に戻せません`、本文 `Shift_JIS として正しくない部分があります。`、ボタン「OK」のシートが出る。本文に `追記` と `●` が残り、下端の欄は `Shift_JIS` のまま（FILE-193）
- 手順 10: 「最後に保存した版に戻す」が押せない（FILE-188）

## FILE-196〜FILE-206: 最近使った項目を開く（メニュー）

一覧の並び・件数・文言・記録（`recent.json`）の中身・足す時点・開けないときの扱いは `crates/with-editor-core/tests/acceptance/recent.rs` で確かめる。ここでは、Tauri を起動しないと出ないアプリのメニューのサブメニュー（並び・キー・区切り・押せるか）と、項目を選んだときに実際に開く・選ぶ・ダイアログが出ることを確かめる。

準備
- `D="$HOME/Library/Application Support/local.with-editor.app"` を実行し、アプリを終えた状態で `rm -f "$D/recent.json"` で前の記録を消す
- `mkdir -p /tmp/we-recent/x /tmp/we-recent/y /tmp/we-recent/real` を実行し、`printf 'a\n' > /tmp/we-recent/a.md`、`printf 'b\n' > /tmp/we-recent/b.md`、`printf 'd\n' > /tmp/we-recent/del.md`、`printf 'x\n' > /tmp/we-recent/x/n.md`、`printf 'y\n' > /tmp/we-recent/y/n.md`、`printf 't\n' > /tmp/we-recent/real/t.md`、`ln -sf /tmp/we-recent/real/t.md /tmp/we-recent/l.md` でファイルを作る

操作
1. `npm run tauri dev` でアプリを起動し、開始ウィンドウだけが出ている間にメニューの「ファイル」を開き、「最近使った項目を開く」にポインタを置く
2. Cmd+O で `a.md` を、続けて `b.md` を開く。メニューの「ファイル」の「最近使った項目を開く」にポインタを置く
3. `a.md` のタブを閉じ、サブメニューの `a.md` を選ぶ。続けてサブメニューの `b.md` を選ぶ。そのたびにサブメニューの並びを見る
4. Cmd+O で `x/n.md` を、続けて `y/n.md` を開き、サブメニューを見る
5. Cmd+O で `l.md` を開き、`cat "$D/recent.json"` を実行する。続けて Cmd+O で `real/t.md` を開き、サブメニューを見る
6. Cmd+O で `del.md` を開いてそのタブを閉じる。`rm /tmp/we-recent/del.md` を実行してから、サブメニューの `del.md` を選ぶ。出たダイアログで「OK」を押し、サブメニューと `cat "$D/recent.json"` を見る
7. サブメニューの「メニューを消去」を押す。サブメニューを見て、Cmd+Q で終え（保存のダイアログが出たら「保存しない」）、`cat "$D/recent.json"` を実行してからアプリを起動し直してサブメニューを見る
8. アプリを終え、`printf '{x' > "$D/recent.json"` を実行してから起動し直し、サブメニューを見る。Cmd+O で `a.md` を開き、`cat "$D/recent.json"` と `stat -f %Lp "$D/recent.json"` を実行する
9. アプリを終え、`chmod 500 "$D"` を実行してから起動し直す。Cmd+O で `a.md`・`b.md` を開き、サブメニューを見る。`a.md` のタブを閉じてサブメニューの `a.md` を選ぶ。終えたら `chmod 700 "$D"` で戻す

期待する結果
- 手順 1: 「新規作成」（⌘N）・「開く…」（⌘O）・「フォルダを開く…」（⇧⌘O）の次に「最近使った項目を開く」（キーの表示なし。右に ▸）があり、その次が区切りで、その後ろに「タブを閉じる」（⌘W）が続く。開始ウィンドウだけのときも「最近使った項目を開く」は押せ（灰色でない）、サブメニューには押せない（灰色）「メニューを消去」だけが出る（FILE-196・FILE-202 の空の一覧）
- 手順 2: サブメニューに `b.md`・`a.md` がこの順で並び、区切りのあとに押せる「メニューを消去」がある。項目にキーの表示はない（FILE-197）
- 手順 3: `a.md` が新しいタブで開き、並びが `a.md`・`b.md` になる。`b.md` を選ぶとタブは増えずに `b.md` のタブが選ばれ、並びが `b.md`・`a.md` になる（FILE-197）
- 手順 4: 先頭の 2 つが `n.md — y`・`n.md — x` の順になる（FILE-199）
- 手順 5: サブメニューの先頭が `t.md` で、`recent.json` の `paths` の先頭が `/tmp/we-recent/real/t.md` を解決した絶対パス（`/private/tmp/we-recent/real/t.md`）になる。`real/t.md` を開いたあとも `t.md` は 1 つだけ（FILE-205）
- 手順 6: タブは開かず、題名 `開けません`・本文 `開けません: {理由}` のダイアログが出る。「OK」のあと、サブメニューと `recent.json` から `del.md` が消えている（FILE-200）
- 手順 7: 開いているタブはそのまま残り、サブメニューには押せない「メニューを消去」だけが出る。`recent.json` の `paths` は `[]` で、起動し直してもサブメニューは押せない「メニューを消去」だけ（FILE-201）
- 手順 8: アプリは起動して開始ウィンドウが出て、ダイアログは出ず、サブメニューは押せない「メニューを消去」だけ。`a.md` を開いたあと、`recent.json` が `{"version": 1, "paths": ["/private/tmp/we-recent/a.md"]}` の形に書き直され、権限が `600` になる（FILE-202）
- 手順 9: ダイアログ・帯・知らせは出ず、サブメニューに `b.md`・`a.md` が出て、`a.md` を選ぶと `a.md` が開く（FILE-206）

## FILE-207〜FILE-216・APP-085〜APP-087・FOLDER-030: 複数選択・Finder・Dock・`open -a`・ドロップで開く

開く順・開く先のウィンドウ・すでに開いているパス・まとめたダイアログの題名と本文・最近使った項目に足す順・起動の途中の頼みを控えることは `crates/with-editor-core/tests/acceptance/opening.rs` で、ドロップの枠の出し入れは `src/document/layout.test.ts`・`src/app.test.ts` でも確かめる。ここでは、Tauri のアプリを `.app` にしないと確かめられない書類の種類の登録（Finder・Dock・`open -a`）と、OS の画面での複数選択・ウィンドウへのドロップを確かめる。

準備
- `npm run tauri build -- --debug --bundles app` で `.app` を作り、`A=target/debug/bundle/macos/with-editor.app` とする。`/usr/libexec/PlistBuddy -c 'Print :CFBundleDocumentTypes' -c 'Print :UTImportedTypeDeclarations' "$A/Contents/Info.plist"` を実行する
- `open "$A"` で一度起動してから Cmd+Q で終える（macOS にアプリを知らせる）。以後の `open -a with-editor` は `open -a "$A"` でもよい
- `mkdir -p /tmp/we-open/notes` を実行し、`printf 'a\n' > /tmp/we-open/a.md`、`printf 'b\n' > /tmp/we-open/b.md`、`printf 'c\n' > /tmp/we-open/c.md`、`printf 'x\n' > /tmp/we-open/x.md`、`printf 't\n' > /tmp/we-open/a.txt`、`printf 'x,y\n' > /tmp/we-open/a.csv`、`printf '{}' > /tmp/we-open/a.json`、`printf 'n\n' > /tmp/we-open/notes/n.md` と、`for i in $(seq -w 1 12); do printf '\x89PNG\r\n\x1a\n\0\0\0\rIHDR' > /tmp/we-open/$i.png; done`・`cp /tmp/we-open/01.png /tmp/we-open/d.png` でファイルを作る
- 手を付ける前に、Finder で `a.md` を選んで「情報を見る」の「このアプリケーションで開く」に出ているアプリ（`.md` の既定のアプリ）を控える
- `D="$HOME/Library/Application Support/local.with-editor.app"` とする

### 書類の種類の宣言（tauri.conf.json の bundle.fileAssociations と src-tauri/Info.plist）

期待する結果
- `CFBundleDocumentTypes` が 2 つあり、1 つ目は `CFBundleTypeName` が `Text`・`CFBundleTypeRole` が `Editor`・`LSHandlerRank` が `Alternate`・`LSItemContentTypes` が `public.text` と `net.daringfireball.markdown`、2 つ目は `Folder`・`Editor`・`Alternate`・`public.folder`。どちらにも `CFBundleTypeExtensions` はない
- `UTImportedTypeDeclarations` に `net.daringfireball.markdown`（`UTTypeConformsTo` が `public.plain-text`、拡張子 `md`・`markdown`）がある。`UTExportedTypeDeclarations` はない

### FILE-212: Finder の「このアプリケーションで開く」と既定のアプリ

操作
1. Finder で `/tmp/we-open/` を開き、`a.md`・`a.txt`・`a.csv`・`a.json` をそれぞれ右クリックして「このアプリケーションで開く」を見る。`a.md` のサブメニューで with-editor を選ぶ
2. `notes` のフォルダを右クリックして「このアプリケーションで開く」を見る
3. `a.md` を Finder でダブルクリックする。続けて「情報を見る」の「このアプリケーションで開く」を見る

期待する結果
- 手順 1: どのファイルのサブメニューにも with-editor が出る。選ぶと with-editor が起動し、`a.md` のタブが開く
- 手順 2: with-editor が出る
- 手順 3: 控えておいた `.md` の既定のアプリで開く（with-editor ではない）。「情報を見る」の既定のアプリも控えたもののまま（with-editor を入れても既定は変わらない）

### APP-085・APP-086・APP-087: アプリが動いていないときに渡す

操作
1. アプリを終えた状態で、システム設定の「デスクトップと Dock」の「アプリケーションを終了するときにウィンドウを閉じる」を入にする（開き直さない）。`open -a with-editor /tmp/we-open/a.md` を実行し、`list_documents` を呼ぶ
2. Cmd+Q で終え、`open -a with-editor /tmp/we-open/d.png` を実行する。出たダイアログで「OK」を押す
3. Cmd+Q で終え、設定を切にする（開き直す）。`open -a with-editor /tmp/we-open/x.md` で起動して `x.md` のウィンドウだけにして Cmd+Q で終え、`open -a with-editor /tmp/we-open/a.md` を実行する
4. Cmd+Q で終え、もう一度 `open -a with-editor /tmp/we-open/x.md` を実行する
5. 設定を入に戻し、ウィンドウを閉じる。`open -a with-editor /tmp/we-open/b.md` で起動して `b.md` に `控え` と打ち、1 秒待ってから `pkill -9 with-editor` で強制終了する。`open -a with-editor /tmp/we-open/a.md` を実行し、復元のダイアログで「復元」を押す
6. 終えた状態で Dock に `$A` を入れておき、`a.md` と `notes` を Dock の with-editor のアイコンに 1 つずつドロップして起動する（終えてから次をドロップする）
7. 終えた状態で `open -a with-editor /tmp/we-open/notes` を実行する

期待する結果
- 手順 1: 開始ウィンドウは出ず（一瞬も出ない）、`a.md` の文書のウィンドウが開く。`list_documents` は `a.md` の 1 件（APP-085）
- 手順 2: 開始ウィンドウは出ずに題名 `開けません`・本文 `テキストのファイルではないため開けません` のダイアログが出て、「OK」を押すと開始ウィンドウが出る（APP-085）
- 手順 3: 開始ウィンドウは出ず、`x.md` のウィンドウが開き直され、そのウィンドウに `x.md`・`a.md` のタブが並んで `a.md` が選ばれる（APP-086）
- 手順 4: タブは `x.md` の 1 つだけで、それが選ばれている（APP-086）
- 手順 5: 開始ウィンドウは出ずに復元のダイアログが出て、「復元」を押すと 1 つの文書のウィンドウに `b.md`・`a.md` のタブがこの順に並び、`a.md` が選ばれる。`b.md` には `控え` がある（APP-087）
- 手順 6: `a.md` では開始ウィンドウが出ずに `a.md` のウィンドウが開く。`notes` では開始ウィンドウが出ずに題名が `notes` のフォルダのウィンドウ（タブ 0 個）が開く（APP-085・FOLDER-030）
- 手順 7: 題名が `notes` のフォルダのウィンドウが開く（FOLDER-030）

### FILE-207〜FILE-211・FILE-213・FILE-216: 動いているときに渡す・複数を選ぶ

操作
1. アプリを起動し、Cmd+O の画面で `b.md` を選んでから Cmd を押して `a.md` も選び、「開く」を押す。`list_documents` を呼ぶ
2. Cmd+Shift+O で `notes` を開き、そのフォルダのウィンドウ W2 を前にしておく（`a.md`・`b.md` のウィンドウを W1 とする）。Cmd+O の画面で `a.md` と `c.md` を選んで「開く」を押す。続けて W2 の `c.md` のタブを閉じ、W2 を前にしたまま `open -a with-editor /tmp/we-open/c.md /tmp/we-open/a.md` を実行する
3. Cmd+O の画面で `c.md` と `d.png` を選んで「開く」を押す。続けて `d.png` だけを選んで「開く」を押す
4. Cmd+O の画面で `01.png`〜`12.png` を Shift で選んで「開く」を押す。続けて `x.md`・`01.png`・`02.png` を選んで「開く」を押す
5. 文書のウィンドウを前にしたまま、ターミナルで `open -a with-editor /tmp/we-open/x.md` を実行する。続けて `open -a with-editor /tmp/we-open/a.txt /tmp/we-open/a.json` を実行し、メニューの「最近使った項目を開く」を見る
6. Finder で `a.md` を Dock の with-editor のアイコンにドロップする。続けて `a.csv` をドロップする
7. 文書のウィンドウをすべて閉じ（開始ウィンドウだけにする）、`open -a with-editor /tmp/we-open/b.md` を実行する

期待する結果
- 手順 1: 1 つの文書のウィンドウに `a.md`・`b.md` のタブがこの順で左から開き、`b.md` が選ばれる。`list_documents` は 2 件（FILE-207）
- 手順 2: 「開く」では `a.md` のタブは増えず、W2 に `c.md` のタブができて選ばれ、W2 が前に出る。`open -a` では W2 に `c.md` のタブができ、W1 の `a.md` のタブが選ばれて W1 が前に出る（FILE-208）
- 手順 3: `c.md` のタブが選ばれ、題名 `一部のファイルを開けません`・本文 `d.png: テキストのファイルではありません` のダイアログが 1 つだけ出る。`d.png` だけのときは題名 `開けません`・本文 `テキストのファイルではないため開けません`（FILE-209）
- 手順 4: 12 個のときは題名 `ファイルを開けません` のダイアログが 1 つだけ出て、本文は `01.png: テキストのファイルではありません` から `10.png: …` の 10 行と最後の行 `ほか 2 個`。タブもウィンドウも増えない。3 つのときは `x.md` が開き、題名 `一部のファイルを開けません`・本文 2 行（`01.png: …`・`02.png: …`）（FILE-210）
- 手順 5: 前にあった文書のウィンドウに `x.md` のタブができて選ばれ、そのウィンドウが前に出る。続けて `a.txt`・`a.json` のタブがこの順で並んで `a.json` が選ばれ、「最近使った項目を開く」の先頭が `a.json`・`a.txt` の順（FILE-211・FILE-216）
- 手順 6: `a.md` ではタブは増えず、`a.md` のタブが選ばれてそのウィンドウが前に出る。`a.csv` では最後に前面にあった文書のウィンドウに `a.csv` のタブができる（FILE-213）
- 手順 7: `b.md` の文書のウィンドウが開き、開始ウィンドウが閉じる（FILE-211）

### FILE-214・FILE-215・FOLDER-030: ウィンドウへのドロップとドロップの枠

操作
1. `a.md` のウィンドウ W1 と、Cmd+Shift+O で `notes` を開いたフォルダのウィンドウ W2 を並べ、W2 を前にしておく。Finder から `c.md` を W1 のエディタにドロップする
2. Finder から `b.md` を W1 の上にドラッグし、エディタ・プレビューの欄（Markdown のタブを「エディタとプレビュー」にして）・右の欄・タブの列の上を動かしてから、ウィンドウの外に出す。もう一度入れて Esc を押す。もう一度入れて右の欄の上でドロップする
3. W2（タブ 0 個に戻しておく）の上に `b.md` をドラッグして枠を見て、サイドバーの上でドロップする
4. Finder から `notes` のフォルダを W1 にドロップする。続けて `/tmp/we-open` のフォルダを W1 にドロップする
5. W1 のエディタで 1 行目の文字を選び、3 行目へドラッグしてドロップする。ほかのアプリ（テキストエディット）で選んだ文字を W1 のエディタにドラッグしてドロップする
6. メニューの「with-editor」の「設定…」・「MCP の接続情報」と、Ctrl+Cmd+I でチャットのウィンドウを出し、それぞれに Finder から `c.md` をドロップする
7. 文書のウィンドウをすべて閉じ、開始ウィンドウの上に `c.md` をドラッグしてからドロップする

期待する結果
- 手順 1: W1 に `c.md` のタブができて選ばれ、W1 が前に出る（W2 にはできない）。`list_documents` に `c.md` が出る（FILE-214）
- 手順 2: ドラッグを入れている間、エディタの場所（タブの列の下から下端の欄の上まで。右の欄を除き、プレビューの欄を含む）の内側に 2px の macOS のアクセントの色の枠が出る。ウィンドウの外に出す・Esc・ドロップで枠が消える。右の欄の上でドロップしても W1 に `b.md` のタブができる（FILE-214・FILE-215）
- 手順 3: 枠は空のエディタの場所（サイドバーを除く）に出る。W2 に `b.md` のタブができる（FILE-214・FILE-215）
- 手順 4: `notes` では W1 のタブは増えず、ウィンドウも増えず、W2 が前に出る。`/tmp/we-open` では W1 のタブは増えず、題名が `we-open` の新しいフォルダのウィンドウが開いて前に出る（FOLDER-030）
- 手順 5: 枠は出ず、タブは増えず、文字がドロップした位置に動く（入る）（FILE-215）。e2e は DOM のドラッグのイベントで確かめるだけで、macOS から WebView にドラッグを渡すか（`src-tauri/src/file_drop.rs`）はこの手順でしか確かめられない。Tauri・wry の版を上げたら必ず流す
- 手順 6: どちらのウィンドウでも枠は出ず、ドロップできる印（ポインタの＋）も出ず、何も開かず、ウィンドウの中身も替わらない（FILE-214 の受けないウィンドウ）
- 手順 7: 開始ウィンドウの中身の全体の内側に枠が出て、ドロップすると `c.md` の文書のウィンドウが開き、開始ウィンドウが閉じる（FILE-214・FILE-215）

## FILE-217・FILE-219・FILE-227・FILE-228: アプリの外での名前の変更・移動の追いかけ（Finder・ゴミ箱・別のボリューム）

追いかける条件・パスの変わり方・控え・最近使った項目・`list_documents`・コメントは `crates/with-editor-core/tests/acceptance/follow.rs` で、知らせの文言と 3 秒で消えることは `src/document/window.test.ts` で確かめる。ここでは、Finder での名前の変更とゴミ箱への移動（macOS のファイルのブックマークで追いかけること）、本当に別のボリュームへ動かすこと、人間の取り消しを確かめる。

準備
- `mkdir -p /tmp/we-files/fw && printf '一\n' > /tmp/we-files/fw/a.md && printf '二\n' > /tmp/we-files/fw/c.md && printf '三\n' > /tmp/we-files/fw/e.md` を実行する
- アプリで `fw/a.md`・`fw/c.md`・`fw/e.md` を開き、Finder で `/tmp/we-files/fw` を開いておく

操作
1. `a.md` のタブを選び、Finder で `a.md` の名前を `b.md` に変える（名前を選んで Return を押し、入れ直して Return）。題名・タブ・ウィンドウの右下を見て、3 秒待つ
2. `b.md` で `人間` と打ってから、Finder で `b.md` の名前を `d.md` に変える。題名を見て Cmd+Z を押す
3. `c.md` のタブを選び、Finder で `c.md` を選んで Cmd+Delete（「ゴミ箱に入れる」）を押す。題名と帯を見る
4. `hdiutil create -size 10m -fs APFS -volname we-vol2 /tmp/we-files/we-vol2.dmg && hdiutil attach /tmp/we-files/we-vol2.dmg` を実行し、`e.md` のタブを選んでから `mv /tmp/we-files/fw/e.md /Volumes/we-vol2/` を実行する。題名と帯を見て、帯の「元の場所に保存」を押し、`ls /tmp/we-files/fw` を実行する
5. 片付けとして、`hdiutil detach /Volumes/we-vol2 && rm /tmp/we-files/we-vol2.dmg` を実行し、ゴミ箱から `c.md` を戻すか消す

期待する結果
- 手順 1: 2 秒以内にタブの名前と題名が `b.md` になり、ウィンドウの右下に `ファイルの名前または場所が変わりました: b.md` が出て 3 秒たつと消える。`ファイルが見つかりません` の帯は出ない（FILE-217）
- 手順 2: 題名が `d.md ●` になり、`人間` は残る。Cmd+Z で `人間` が消える（FILE-222・FILE-228）
- 手順 3: 帯の欄に `ファイルが見つかりません` の帯が出て、題名は `c.md` のまま。知らせ `ファイルの名前または場所が変わりました` は出ない（FILE-219）
- 手順 4: `ファイルが見つかりません` の帯が出て、題名は `e.md` のまま。「元の場所に保存」で帯が消え、`/tmp/we-files/fw` に `e.md` が今の内容でできる（FILE-227）
