# アプリの起動・設定

SPEC: [docs/spec/app.md](../spec/app.md)。アプリのウィンドウ・メニュー・クリップボード・Dock など、Tauri のアプリを起動しないと確かめられないことを確かめる。画面の中の振る舞い（出す文言・出し直し）は `e2e/` でも確かめる。

## APP-001・APP-002: 設定ファイルができ、起動し直してもトークンが変わらない

準備
- アプリを終了し、`~/Library/Application Support/local.with-editor.desktop.dev/settings.json` があれば別の場所に移す（終わったら戻す）

操作
1. `npm run tauri dev` でアプリを起動する
2. `cat ~/Library/Application\ Support/local.with-editor.desktop.dev/settings.json` と `stat -f %Lp ~/Library/Application\ Support/local.with-editor.desktop.dev/settings.json` を実行する
3. メニューの「with-editor を終了」（Cmd+Q）で終わり、もう一度 `npm run tauri dev` で起動する

期待する結果
- 手順 1: 開始ウィンドウの URL が `http://127.0.0.1:39218/mcp`、トークンが 64 文字の 16 進数で出る
- 手順 2: ファイルがあり、`port` が `39218`、`token` が開始ウィンドウに出ているトークンと同じ。権限は `600`
- 手順 3: 出るトークンが手順 1 と同じ
- 開始ウィンドウに出ているコマンドをターミナルで実行して Claude Code に登録し、Claude Code から with-editor のツールの一覧（`tools/list`）が取れる

## APP-004: ポートを変えると新しいポートで接続できる

操作
1. 設定のウィンドウでポートを `40001` にして「保存」を押す
2. 開始ウィンドウに出ている新しいコマンドで Claude Code に登録し直し（`claude mcp remove with-editor-dev` のあとに実行する）、ツールの一覧を取る
3. `curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:39218/mcp` を実行する

期待する結果
- 手順 1: URL が `http://127.0.0.1:40001/mcp` になる
- 手順 2: 一覧が取れる
- 手順 3: 接続できない（`000`）
- 終わったらポートを `39218` に戻す

## APP-006: ポートがほかのプログラムに使われているとき

準備
- アプリを終了し、別のターミナルで `nc -l 39218` を実行したままにする
- `printf '# 見出し\n本文\n' > /tmp/we-app-006.md` を実行する

操作
1. `npm run tauri dev` でアプリを起動する
2. 開始ウィンドウの「ファイルを開く」を押し、`/tmp/we-app-006.md` を選んで「開く」を押す
3. 文書のウィンドウのエディタの末尾を押し、`追記` と打つ

期待する結果
- 手順 1: アプリは起動し、開始ウィンドウの状態に「MCP サーバを起動できません: ポート 39218 はほかのプログラムが使っています」が出る。URL は `http://127.0.0.1:39218/mcp` のまま
- 手順 2: 題名が `we-app-006.md` の文書のウィンドウが開き、`# 見出し` と `本文` が出る
- 手順 3: 打った `追記` がエディタに出る。2 秒待って `cat /tmp/we-app-006.md` を実行すると、末尾に `追記` が入っている
- 終わったら `nc` を止める

## APP-007: トークンを作り直すと古いトークンは拒否される

操作
1. 開始ウィンドウのトークンを控えてから、設定のウィンドウの「トークンを作り直す」を押し、確かめのシートで「作り直す」を押す
2. 控えた古いトークンで `curl -s -o /dev/null -w '%{http_code}\n' -X POST http://127.0.0.1:39218/mcp -H "Authorization: Bearer {古いトークン}" -H 'Content-Type: application/json' -H 'Accept: application/json, text/event-stream' -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"manual","version":"0"}}}'` を実行する
3. 新しいトークンで同じことをする

期待する結果
- 手順 1: 出るトークンが変わる
- 手順 2: `401`
- 手順 3: `200`

## APP-020: 起動すると開始ウィンドウに接続情報と状態が出る

準備
- `npm run tauri dev` でアプリを起動する

期待する結果
- 題名が `with-editor` のウィンドウが 1 つ出る
- `URL`・`トークン`・`Claude Code に登録するコマンド` の 3 行が、値を `…` で切らずに出て、それぞれの右に「コピー」のボタンがある。コマンドはウィンドウの幅で折り返す
- 3 行の下に `待ち受け中（127.0.0.1:39218）`（設定のポート）が出る

## APP-021・APP-003: 「コピー」でクリップボードに入る

操作
1. 開始ウィンドウの URL の「コピー」を押し、テキストエディタ（TextEdit など）に Cmd+V で貼る
2. トークン、コマンドの「コピー」でも同じことをする

期待する結果
- 貼られるのは、それぞれ `http://127.0.0.1:39218/mcp`・出ているトークン・出ているコマンドそのもの
- 押したボタンの文言が「コピーしました」になり、2 秒ほどで「コピー」に戻る
- 手順 2 のコマンドをターミナルで実行して登録した Claude Code から、with-editor のツールの一覧が取れる

## APP-022: クリップボードに書けないとき

WKWebView でクリップボードに書けない状態は作りにくい。`e2e/` と単体テスト（`src/app/copy-button.test.ts`）で確かめ、アプリでは確かめない。

## APP-023・APP-025: 設定のウィンドウでポートを変える

準備
- 開始ウィンドウが出ている状態で、メニューの「with-editor」の「MCP の接続情報」を選び、MCP の接続情報のウィンドウも出す

操作
1. Cmd+, を押して設定のウィンドウを出す。ポートの欄が `39218` になっている
2. 欄を `80` にして「保存」を押す
3. 欄を `40001` にして Enter を押す

期待する結果
- 手順 2: 欄の下に赤で「1024〜65535 の整数を入力してください」が出て、欄は `80` のまま。開始ウィンドウの URL は `http://127.0.0.1:39218/mcp` のまま
- 手順 3: 赤の文が消え、欄が `40001` になる。開始ウィンドウと MCP の接続情報のウィンドウの両方で、URL が `http://127.0.0.1:40001/mcp`、コマンドの URL が同じものに、状態が `待ち受け中（127.0.0.1:40001）` になる（ウィンドウは開き直さない）
- 終わったらポートを `39218` に戻す

## APP-117: メニューの並び

期待する結果
- メニューバーの最上位が「with-editor」「ファイル」「編集」「表示」「ウィンドウ」「ヘルプ」の順に並ぶ
- 「with-editor」を開くと、上から「with-editor について」・区切り・「設定…」（⌘,）・「MCP の接続情報」・区切り・「サービス」（右に ▸ が付き、サブメニューが開く）・区切り・「with-editor を隠す」（⌘H）・「ほかを隠す」（⌥⌘H）・「すべてを表示」・区切り・「with-editor を終了」（⌘Q）の順に並ぶ
- 「with-editor」を開いたまま Option を押すと、「with-editor を終了」だけが「終了してウィンドウを保持」（⌥⌘Q）に変わり、ほかの並びは変わらない

## APP-118: 隠す・ほかを隠す・すべてを表示

準備
- ファイルを 1 つ開いて文書のウィンドウを出し、メニューの「ウィンドウ」から開始ウィンドウも出す（`npm run tauri dev` の起動のあとに文書のウィンドウを出してから、開始ウィンドウが残るようにする。出せないときは文書のウィンドウだけでよい）
- Finder とテキストエディット（TextEdit）のウィンドウも出しておく

操作
1. with-editor を前にして Cmd+H を押す
2. Dock の with-editor のアイコンを押す
3. with-editor を前にして Option+Cmd+H を押す
4. メニューの「with-editor」の「すべてを表示」を選ぶ

期待する結果
- 手順 1: with-editor のすべてのウィンドウが消え、ほかのアプリが前に出る
- 手順 2: 手順 1 で消えたウィンドウがすべて同じ位置に戻る
- 手順 3: Finder とテキストエディットのウィンドウが消え、with-editor のウィンドウは残る
- 手順 4: Finder とテキストエディットのウィンドウが戻る

## APP-119: with-editor について

操作
1. メニューの「with-editor」の「with-editor について」を選ぶ

期待する結果
- 小さな枠が開き、with-editor のアイコン、名前 `with-editor`、版 `0.1.0`（`バージョン 0.1.0` など。OS の言語で前の語は変わる）が出る
- 著作権の行（`Copyright …`・`©`）は出ない
- 枠の左上の閉じるボタンで閉じられる

## APP-120: ヘルプは探す欄だけ

操作
1. メニューの「ヘルプ」を開く
2. 出た欄に `保存` と入れる

期待する結果
- 手順 1: 項目はなく、上に探す欄だけが出る（欄にはすぐ文字を入れられる）
- 手順 2: 候補の「メニュー項目」に「ファイル」の「保存」が出て、候補にポインタを置くと「ファイル」のメニューが開いて「保存」を矢印で示す

## APP-121: トークンを作り直す前の確かめ

準備
- 開始ウィンドウ・MCP の接続情報のウィンドウ・設定のウィンドウを出す
- 開始ウィンドウのコマンドで Claude Code を登録し、Claude Code から `list_documents` を呼べる状態にする
- ターミナルで、開始ウィンドウの「イベントの流れを受け取るコマンド」（`curl -N … /events`）を実行したままにする

操作
1. 設定のウィンドウの「トークンを作り直す」を押す
2. 「キャンセル」を押す
3. Claude Code から `list_documents` を呼ぶ
4. もう一度「トークンを作り直す」を押し、「作り直す」を押す
5. Claude Code から `list_documents` を呼ぶ

期待する結果
- 手順 1: 設定のウィンドウの上端からシートが出る（別のウィンドウにはならない）。注意のアイコンと、題名 `トークンを作り直しますか？`、本文 `接続中のエージェントはすべて切断され、イベントの流れ（SSE）の接続も切れます。エージェントには新しいトークンで登録し直す必要があります。この操作は取り消せません。` が出る。ボタンは右に「キャンセル」（強調の色の既定のボタン）、その左に「作り直す」
- 手順 2: シートが閉じ、3 つのウィンドウのトークンは押す前のまま。`cat ~/Library/Application\ Support/local.with-editor.desktop.dev/settings.json` の `token` も変わらない。ターミナルの `curl` は終わらない
- 手順 3: 成功する
- 手順 4: 3 つのウィンドウのトークンが、どれも同じ、押す前と違う 64 文字になる。開始ウィンドウと MCP の接続情報のウィンドウのコマンドの `Bearer` の後ろも同じトークンになる。ターミナルの `curl` が終わる
- 手順 5: 失敗する（それまでのセッションは終わり、古いトークンでは HTTP 401）。新しいコマンドで登録し直すと成功する

## APP-122: 確かめのシートで Return・Esc

準備
- 設定のウィンドウを出し、出ているトークンを控える

操作
1. 「トークンを作り直す」を押し、シートが出たら Return を押す
2. 「トークンを作り直す」を押し、シートが出たら Esc を押す

期待する結果
- どちらの手順でもシートが閉じ、出ているトークンは控えたものと同じ。設定ファイルの `token` も変わらない
- 控えたトークンで APP-007 の手順 2 の `curl` を実行すると `200` が出る

## APP-027: 1 つだけのウィンドウは前に出る

操作
1. Cmd+, で設定のウィンドウを出し、開始ウィンドウを押して前に出してから、もう一度 Cmd+, を押す
2. メニューの「MCP の接続情報」を 2 回選ぶ

期待する結果
- 手順 1: 設定のウィンドウは 1 つのままで、それが前に出る
- 手順 2: MCP の接続情報のウィンドウは 1 つだけ出る

## APP-028: 入力欄と接続情報でのカット・コピー・ペースト

操作
1. 設定のウィンドウのポートの欄で Cmd+A、Cmd+C を押し、欄の値を消してから Cmd+V を押す
2. 開始ウィンドウのトークンの文字をマウスで選び、Cmd+C を押して TextEdit に貼る

期待する結果
- 手順 1: 欄が元の値に戻る
- 手順 2: 貼られるのは出ているトークン

## APP-029: メニューの「取り消す」「やり直す」は人間の編集だけを戻す

文書のウィンドウ（docs/spec/files.md・docs/spec/sync.md）ができてから確かめる。

操作
1. 文書のウィンドウで `あいう` と打つ
2. メニューの「編集」の「取り消す」を選び、続けて「やり直す」を選ぶ
3. エージェントから `insert_text` で文字を足し、メニューの「取り消す」を選ぶ

期待する結果
- 手順 2: 「取り消す」で `あいう` が消え、「やり直す」で戻る
- 手順 3: エージェントが足した文字は消えない

## APP-030: 開始ウィンドウを閉じても終わらない

操作
1. 文書のウィンドウがない状態で、開始ウィンドウの閉じるボタンを押す
2. 登録した Claude Code から with-editor のツールの一覧を取る
3. Dock の with-editor のアイコンを押す

期待する結果
- 手順 1: アプリは終わらず、Dock にアイコンが残る
- 手順 2: 一覧が取れる
- 手順 3: 開始ウィンドウが出る（接続情報は閉じる前と同じ）
- 手順 1 のあと、メニューの「with-editor」の「設定…」で設定のウィンドウだけを開いた状態で Dock のアイコンを押しても、開始ウィンドウが出る（MCP の接続情報のウィンドウだけを開いた状態でも同じ）
- 文書のウィンドウが開いているときに Dock のアイコンを押しても、開始ウィンドウは出ない
- メニューの「with-editor を終了」（Cmd+Q）でアプリが終わる

## APP-056・APP-059: 打った直後の終了（Cmd+Q・Dock の「終了」・ログアウト）の確かめ

Cmd+Q・Dock のメニューの「終了」・macOS のログアウトと再起動は OS からの終了の要求で、画面の受け入れテストで模せないので、
手で確かめる。

準備
- `printf '一\n' > /tmp/we-quit.md` を実行する

操作
1. アプリで `/tmp/we-quit.md` を開き、末尾に `終了前` と打って 1 秒以内に Cmd+Q を押す。ダイアログを見て「保存」を押す
2. `cat /tmp/we-quit.md` を実行し、Claude Code から `list_documents` を呼ぶ
3. アプリを起動し直して手順 1 と同じく開き、`Dock 前` と打って Dock のアイコンを右クリックして「終了」を選ぶ。ダイアログで「キャンセル」を押し、Claude Code から `list_documents` を呼ぶ
4. もう一度 Dock の「終了」を選び、「保存しない」を押す。`cat /tmp/we-quit.md` を実行する
5. アプリを起動し直して `/tmp/we-quit.md` を開き、何も打たずに Dock の「終了」を選ぶ
6. アプリを起動し直して `/tmp/we-quit.md` を開き、`ログアウト前` と打ってから、アップルメニューの「ログアウト」を選ぶ（確かめの画面では「ログアウト」）。with-editor のダイアログで「キャンセル」を押す
7. もう一度「ログアウト」を選び、with-editor のダイアログで「保存」を押す。ログインし直して `cat /tmp/we-quit.md` を実行する（再起動でも同じことを確かめる）

期待する結果
- 手順 1: アプリは終わらず、ウィンドウのシートで題名 `“we-quit.md” への変更を保存しますか？` の確かめのダイアログ（FILE-064 と同じ文言・ボタン）が出る（APP-056）
- 手順 2: 「保存」でアプリが終わり、ファイルの末尾に `終了前` が入っている。MCP サーバに接続できない（APP-056）
- 手順 3: Cmd+Q と同じ確かめのダイアログが出る。「キャンセル」でアプリは終わらず、`list_documents` を呼べる（APP-059）
- 手順 4: アプリが終わり、ファイルに `Dock 前` は入っていない
- 手順 5: 確かめを出さずにアプリが終わる（APP-059）
- 手順 6: ログアウトが止まり、with-editor の確かめのダイアログが出る。「キャンセル」でログアウトがやめになり（macOS が「with-editor がログアウトを中断しました」と知らせることがある）、アプリと MCP サーバは動き続ける
- 手順 7: ファイルに `ログアウト前` が入ってからアプリが終わり、ログアウトが続く

## APP-009: 起動し直しても前回のファイルを開かない

準備
- システム設定の「デスクトップと Dock」の「アプリケーションを終了するときにウィンドウを閉じる」が入っている（macOS の既定）ことを確かめる
- `printf '一\n' > /tmp/we-app-009.md` を実行する

操作
1. アプリで `/tmp/we-app-009.md` を開き、Cmd+W で閉じる
2. Cmd+Q で終わり、`npm run tauri dev` でもう一度起動する

期待する結果
- 手順 2: 開始ウィンドウだけが出て、`we-app-009.md` のウィンドウは開かない。Claude Code から `list_documents` を呼ぶと空の一覧が返る

## APP-072・APP-073・APP-074: ウィンドウを残す設定と Option+Cmd+Q で開き直す

準備
- `printf '一\n' > /tmp/we-a.md && printf '二\n' > /tmp/we-b.md` を実行する
- 記録のファイルは `~/Library/Application Support/local.with-editor.desktop.dev/session.json`（以下 `session.json`）

操作
1. システム設定の「デスクトップと Dock」の「アプリケーションを終了するときにウィンドウを閉じる」を切る（`defaults read -g NSQuitAlwaysKeepsWindows` が `1` になる）
2. アプリで `we-a.md`・`we-b.md` を開いて `we-b.md` のタブを選び、ウィンドウを画面の左上寄り（位置 (100, 80) 付近）に動かし、右下の角で大きさを変える。Cmd+Q で終わる
3. `cat session.json` と `stat -f %Lp session.json` を実行する
4. `npm run tauri dev` で起動し直す。Claude Code から `list_documents` を呼ぶ
5. 「with-editor」のメニューを開いて Option を押し、出た項目の名前を見る。Option+Cmd+Q で終わり、起動し直す
6. 手順 1 の設定を入れ直す（`defaults read -g NSQuitAlwaysKeepsWindows` が `0` か値なし）。`we-a.md` を開いたまま「with-editor」のメニューを開いて Option を押し、出た項目の名前を見る。Option+Cmd+Q で終わり、起動し直す
7. Cmd+Q で終わり、`ls session.json` を実行してから起動し直す

期待する結果
- 手順 3: `keepWindows` が `true`、`windows` の 1 つ目の `tabs` が `/tmp/we-a.md`（シンボリックリンクを解いた `/private/tmp/we-a.md`）・`we-b.md` の順、`selected` が `1`、`frame` が手順 2 で置いた位置と大きさ。権限は `600`
- 手順 4: 開始ウィンドウは出ず、手順 2 と同じ位置と大きさのウィンドウに `we-a.md`・`we-b.md` のタブがこの順で開いて `we-b.md` が選ばれている。`list_documents` は `we-a.md`（`doc-1`）・`we-b.md`（`doc-2`）の順で、どちらも `unsaved` が `false`
- 手順 5: 「with-editor を終了」の代わりに「終了してすべてのウィンドウを閉じる」（Option+Cmd+Q）が出る。起動し直すと開始ウィンドウだけが出る
- 手順 6: 「終了してウィンドウを保持」（Option+Cmd+Q）が出る。起動し直すと `we-a.md` のタブの文書のウィンドウが開く
- 手順 7: `session.json` はない（`No such file or directory`）。起動し直すと開始ウィンドウだけが出る

## APP-078: 強制終了したあとの開き直し

準備
- `printf '一\n' > /tmp/we-a.md` を実行する

操作
1. ウィンドウを残す設定を「残す」にし（APP-072 の手順 1）、アプリで `we-a.md` を開いて 2 秒待ち、`pkill -9 -f with-editor` でアプリのプロセスを強制終了する。起動し直す
2. 開いたウィンドウを Cmd+Q で閉じずに、ウィンドウを残す設定を「閉じる」に戻してから、もう一度 2 秒待って強制終了する。起動し直し、`ls ~/Library/Application\ Support/local.with-editor.desktop.dev/session.json` を実行する

期待する結果
- 手順 1: 復元のダイアログは出ず（未保存の変更はない）、`we-a.md` のタブの文書のウィンドウが開く
- 手順 2: 開始ウィンドウだけが出て、`session.json` はない

## APP-080: 画面の外の位置と、複数の画面での開き直し

準備
- `printf '一\n' > /tmp/we-a.md` を実行し、ウィンドウを残す設定を「残す」にする（APP-072 の手順 1）
- 外付けの画面をつなげるときは、つないだ状態で始める

操作
1. アプリで `we-a.md` を開き、Cmd+Q で終わる。`session.json` の 1 つ目のウィンドウの `frame` を `{"x": 20000, "y": 20000, "width": 800, "height": 600}` に書き換えて起動し直す
2. （外付けの画面があるとき）ウィンドウを外付けの画面に動かして Cmd+Q で終わり、起動し直す。終わってから外付けの画面を外し、もう一度起動し直す

期待する結果
- 手順 1: ウィンドウは大きさ 960×720 で主の画面の中央に開く
- 手順 2: 1 回目は外付けの画面の同じ位置に開く。外したあとは、大きさ 960×720 で主の画面の中央に開く

## APP-057・APP-058: 2 個以上の文書・書けない文書があるときの終了

準備
- `printf '一\n' > /tmp/we-a.md && printf '二\n' > /tmp/we-b.md && printf '一\n' > /tmp/we-ro.md && chmod 444 /tmp/we-ro.md` を実行し、アプリで `we-a.md`・`we-b.md` を開く

操作
1. 2 つのタブに 1 文字ずつ打ち、Cmd+Q を押す。ダイアログを見て「キャンセル」を押し、Claude Code から `list_documents` を呼ぶ
2. もう一度 Cmd+Q を押し、「保存しない」を押す。`cat /tmp/we-a.md /tmp/we-b.md` を実行する
3. アプリを起動し直して 2 つを開き、同じように打ってから Cmd+Q を押し、「すべて保存」を押す。`cat` を実行する
4. アプリを起動し直して `we-ro.md` を開き、`追記` と打って Cmd+Q を押し、確かめのダイアログで「保存」を押す。出たダイアログで「キャンセル」を押し、`list_documents` を呼ぶ
5. もう一度 Cmd+Q から「保存」を押し、「保存せずに閉じる」を押す。`cat /tmp/we-ro.md` を実行する
6. 終わったら `chmod 644 /tmp/we-ro.md` を実行する

期待する結果
- 手順 1: 題名 `保存していない変更のある文書が 2 個あります`、本文は `保存しないと、変更は失われます。` と空行に続けて `we-a.md`・`we-b.md` の行。ボタンは右から「すべて保存」・「キャンセル」、左端に「保存しない」。「キャンセル」でアプリは終わらず、`list_documents` を呼べる（APP-057）
- 手順 2: アプリが終わり、2 つのファイルの中身は変わらない（APP-057）
- 手順 3: 2 つのファイルに打った内容が入ってからアプリが終わる（APP-057）
- 手順 4: アプリは終わらず、`we-ro.md` のタブが選ばれ、そのウィンドウのシート（題名の下から降りてウィンドウに付いて動く。画面の中央のアプリのダイアログではない）で、題名 `閉じられません`・本文 `保存できません: 書き込みの権限がありません`・ボタン「保存せずに閉じる」「キャンセル」のダイアログが出る。「キャンセル」のあともウィンドウが残り、`list_documents` を呼べる（APP-058）
- 手順 5: アプリが終わり、中身は `一` のまま（APP-058）

## APP-116: 動いていないアプリに開けないファイルを渡す（アプリのダイアログ）

`a.md` を渡したときと、まとめたダイアログ・開き始めたウィンドウのシートは [files.md](files.md) の「複数選択・Finder・Dock・`open -a`・ドロップで開く」「通知をシートで出すかアプリのダイアログで出すか」で確かめる。ここでは、起動の途中の通知がアプリのダイアログになることを確かめる。

準備
- `npm run tauri build -- --debug --bundles app` で `.app` を作り、`A=target/debug/bundle/macos/with-editor.app` とする。`printf '\x89PNG\r\n\x1a\n\0\0\0\rIHDR' > /tmp/we-a.png` を実行する。システム設定の「デスクトップと Dock」の「アプリケーションを終了するときにウィンドウを閉じる」を入にする（開き直さない）

操作
1. アプリを終えた状態で `open -a "$A" /tmp/we-a.png` を実行する。出たダイアログを見てから「OK」を押す

期待する結果
- 手順 1: 開始ウィンドウも文書のウィンドウも出ていない状態で、どのウィンドウにも付かない画面の中央のアプリのダイアログが出る。題名 `書類“we-a.png”を開けませんでした。`・本文 `テキストのファイルではありません。`・ボタン「OK」。「OK」を押すと開始ウィンドウが出る（APP-116）

## APP-036: すべて閉じてもセッションが続く

操作
1. 文書を 2 つ開き、Claude Code から `list_documents` を呼ぶ
2. 2 つのウィンドウを Cmd+W で閉じ、同じ Claude Code のセッションで `list_documents` を呼ぶ

期待する結果
- 手順 2: エラーにならず、空の一覧が返る

## APP-060・FILE-074: タブのあるウィンドウを閉じるときの確かめと、出している間の変更

ネイティブのダイアログ・ウィンドウの閉じるボタンは画面の受け入れテストで模せないので、手で確かめる。

準備
- `mkdir -p /tmp/we-tabs && printf 'a\n' > /tmp/we-tabs/a.md && printf 'b\n' > /tmp/we-tabs/b.md && printf 'c\n' > /tmp/we-tabs/c.md` を実行する
- アプリで `a.md`・`b.md`・`c.md` をこの順に開く（1 つのウィンドウに 3 つのタブ）

操作
1. `a.md`・`c.md` のタブに `追記` と打ち、`stat -f %m /tmp/we-tabs/b.md` を実行してから、ウィンドウの閉じるボタン（左上の赤い丸）を押す
2. 出たダイアログで「キャンセル」を押す
3. もう一度閉じるボタンを押し、「すべて保存」を押す。`cat /tmp/we-tabs/*.md` と `stat -f %m /tmp/we-tabs/b.md` を実行する
4. `printf 'b\n' > /tmp/we-tabs/b.md` を実行し、開始ウィンドウから `a.md` を開き、Cmd+O で `b.md` を開く（1 つのウィンドウに 2 つのタブ）。`a.md` のタブに `打った` と打ち、ウィンドウの閉じるボタンを押す。`a.md` のダイアログを出したまま、Claude Code から `replace_text` で `path: "/tmp/we-tabs/b.md"`・`oldText: "b"`・`newText: "エージェント"` を呼ばせ、そのあと「保存」を押す
5. 出たダイアログで「保存しない」を押し、`cat /tmp/we-tabs/a.md /tmp/we-tabs/b.md` を実行する
6. もう一度 `a.md`・`b.md` を開き、`a.md` のタブに打って Cmd+W を押す。ダイアログを出したまま手順 4 と同じく `b.md` を書き換えさせ、「保存」を押す

期待する結果
- 手順 1: ウィンドウは閉じず、シートで題名 `保存していない変更のある文書が 2 個あります`、本文に `a.md`・`c.md` の行のダイアログが出る（APP-060）
- 手順 2: 3 つのタブがすべて残る（APP-060）
- 手順 3: ウィンドウが閉じ、開始ウィンドウが出る。`a.md`・`c.md` の末尾に `追記` が入り、`b.md` は元のままで更新日時も変わらない（APP-060）
- 手順 4: `a.md` に `打った` が書かれ、続けて題名 `“b.md” への変更を保存しますか？` のダイアログが出る（FILE-074）
- 手順 5: ウィンドウが閉じ、`b.md` は `b` のまま
- 手順 6: `a.md` のタブだけが閉じ、`b.md` のダイアログは出ない。`b.md` のタブに `●` が残る（FILE-074）

## FILE-058: 最小化したウィンドウの背景のタブをもう一度開く

実際のウィンドウの最小化と、最小化から戻すことは画面の受け入れテストで模せないので、手で確かめる。

操作
1. `a.md`・`b.md` を 1 つのウィンドウに開き、`b.md` のタブを選ぶ
2. Cmd+M でウィンドウを Dock にしまう
3. 開始ウィンドウがないので、メニューの「ファイル」の「開く…」（Cmd+O）で `a.md` を選ぶ

期待する結果
- 手順 3: ウィンドウが最小化から戻って前に出て、`a.md` のタブが選ばれる。タブは 2 つのまま、ウィンドウも増えない

## APP-171・APP-172: エージェントが作った名称未設定の文書はアプリを前面に出さない

アプリが前面に出ないこと・キーウィンドウが変わらないこと・最小化したウィンドウが戻らないことは、本物のウィンドウと macOS の前面のアプリで決まるので、手で確かめる（タブの置き場所と選び方は `cargo test` の受け入れテスト `app_171`・`app_172` でも確かめる）。新しいウィンドウを `focused(false)` で作っても、macOS が前に出す・アプリをアクティブにすることがないかをここで確かめる。

準備
- `make dev` でアプリを起動し、開始ウィンドウの登録するコマンドで Claude Code に登録する
- ターミナルを 1 つ開いておく（Claude Code を動かす）

操作
1. `a.md`・`b.md` を 1 つの文書のウィンドウに開き、`a.md` のタブを選ぶ。ターミナルを前面にする
2. Claude Code に「with-editor の create_untitled_document を呼んで」と頼む
3. 文書のウィンドウを Cmd+M で Dock にしまい、ターミナルを前面にして、手順 2 をもう一度行う
4. 文書のウィンドウをすべて閉じ、開始ウィンドウだけにする。ターミナルを前面にして、手順 2 をもう一度行う

期待する結果
- 手順 2: 前面のアプリはターミナルのまま（メニューバーの太字の名前が変わらず、Dock のアイコンも跳ねない）。文書のウィンドウの `a.md` のすぐ右に `名称未設定` のタブができて選ばれ、ウィンドウの題名が `名称未設定` になる
- 手順 3: ウィンドウは最小化したまま。Dock からウィンドウを戻すと、`名称未設定 2` のタブが選ばれている
- 手順 4: 開始ウィンドウが閉じ、`名称未設定` のタブ 1 つの 960×720 の文書のウィンドウが開く。前面のアプリはターミナルのままで、新しいウィンドウはターミナルのウィンドウの後ろに出る

確かめた結果
- （確かめた日・macOS の版と、手順 2〜4 で実際に起きたこと（特に手順 4 の新しいウィンドウが前に出たか）をここに書く）

## APP-039・APP-052: 中ボタンでタブを閉じる

マウスの中ボタンは画面の受け入れテストで押せても、実際のマウスでの挙動（オートスクロールが始まらないこと）は手で確かめる。

操作
1. `a.md`・`b.md`・`c.md` を 1 つのウィンドウに開き、`b.md` のタブを選ぶ
2. `a.md` のタブを中ボタン（ホイールを押す）で押す
3. 選んでいる `b.md` のタブを中ボタンで押す

期待する結果
- 手順 2: `a.md` のタブが閉じ、`b.md` のタブが選ばれたまま。ページのオートスクロールの印は出ない
- 手順 3: `b.md` のタブが閉じ、`c.md` のタブが選ばれる

## APP-055: タブの列を横にスクロールする

操作
1. `/tmp/we-tabs/` に 12 個のファイル（`for i in $(seq 1 12); do printf 'x\n' > /tmp/we-tabs/long-name-$i.md; done`）を作り、すべて 1 つのウィンドウに開く
2. トラックパッドで、タブの列の上を 2 本指で左右にスクロールする
3. マウスのホイールを、タブの列の上で上下に回す
4. 「ウィンドウ」の「次のタブを表示」（Ctrl+Tab）を何度か押し、右端から左端へ回す

期待する結果
- 手順 2: タブの列が横にスクロールする。エディタはスクロールしない
- 手順 3: タブの列が横にスクロールする（下に回すと右へ）
- 手順 4: 選んだタブが、いつも列の見える位置に出る

## APP-051: 「ウィンドウ」のメニューのタブの項目

操作
1. `a.md` だけを開き、メニューの「ウィンドウ」を開く
2. Cmd+O で `b.md` を開き、もう一度「ウィンドウ」を開く
3. Cmd+, で設定のウィンドウを前に出し、「ウィンドウ」を開く

期待する結果
- 手順 1: 先頭に「次のタブを表示」（⌃⇥）・「前のタブを表示」（⌃⇧⇥）がこの順で並び、そのあとに区切りと「しまう」（⌘M）が並ぶ。2 つのタブの項目は押せない
- 手順 2: 2 つのタブの項目が押せる
- 手順 3: 前に文書のウィンドウがないので、2 つのタブの項目は押せない

## APP-146: 「編集」の「コメントを追加」と「表示」の並び

準備
- `WITH_EDITOR_OPEN=<絶対パス> npm run tauri dev` で起動し、文書のウィンドウを 1 つ開く

操作
1. メニューの「編集」と「表示」を開く
2. 文書のウィンドウ・開始ウィンドウ（「ウィンドウ」から出す）・設定のウィンドウ（Cmd+,）をそれぞれ前に出し、そのたびに「表示」を開いて「チャット」を選ぶ（または Ctrl+Cmd+I を押す）

期待する結果
- 手順 1: 「編集」の「検索」の後ろに区切り・「コメントを追加」（⇧⌘K）・区切り・サブメニュー「エージェントの編集」がこの順で並ぶ（「エージェントの編集」の中は下の APP-097）。「表示」に「エージェントの編集」（⇧⌘E）・「コメント」（⌥⇧⌘A）・区切り・「チャット」（⌃⌘I）の順に並ぶ
- 手順 2: 文書のウィンドウが前のときは「チャット」が押せ、そのウィンドウの右端にチャットの欄が出る（新しいウィンドウは開かない）。開始ウィンドウ・設定のウィンドウが前のときは「チャット」も「編集」の「コメントを追加」も押せず、Ctrl+Cmd+I を押しても何も起きない

## APP-097: 「編集」の「エージェントの編集」のサブメニュー

準備
- `/tmp/with-editor-agent.md`（中身は `一\n二\n三\n`）を `WITH_EDITOR_OPEN=/tmp/with-editor-agent.md npm run tauri dev` で開き、開始ウィンドウに出ているコマンドで Claude Code に with-editor を登録して起動する
- Claude Code から `insert_text` で `before: "二"`・`text: "追加の文"` を呼ばせる

操作
1. カーソルを 1 行目の始まりに置き、メニューの「編集」の「エージェントの編集」にポインタを置いてサブメニューを出す
2. メニューを閉じて Cmd+Option+] を押し、もう一度サブメニューを出す
3. Cmd+Option+Return を押し、もう一度サブメニューを出す
4. Cmd+Option+Delete を押す
5. Cmd+Z を押してから、カーソルを 3 行目に置いてサブメニューを出す
6. 「表示」の「表で表示」を選べる CSV の文書（例 `/tmp/with-editor-agent.csv`）を開いて表で表示し、サブメニューを出す。Markdown の文書に戻り、「表示」の「プレビューだけを表示」にしてサブメニューを出す
7. 文書のウィンドウを閉じて開始ウィンドウだけにし、「編集」の「エージェントの編集」を開く

期待する結果
- 手順 1: 「次のエージェントの編集」（⌥⌘]）・「前のエージェントの編集」（⌥⌘[）・区切り・「確認済みにする」（⌥⌘↩）・「取り消す」（⌥⌘⌫）がこの順で並ぶ。「次」「前」は押せ、カーソルがどの編集の中にもないので「確認済みにする」「取り消す」は灰色で押せない
- 手順 2: `追加の文` が選ばれてそこまでスクロールし、サブメニューの 4 つの項目がどれも押せる
- 手順 3: `追加の文` の強調が消えて確認済みになり、「次」「前」「確認済みにする」は灰色、「取り消す」だけが押せる
- 手順 4: 本文から `追加の文` が消える
- 手順 5: Cmd+Z で `追加の文` が戻る。3 行目では「確認済みにする」「取り消す」は灰色で押せない
- 手順 6: 表で表示しているとき・「プレビューだけ」のときは、4 つの項目がどれも灰色で押せない
- 手順 7: 4 つの項目は灰色で押せない

## APP-088: 「編集」の「検索」のサブメニュー

準備
- `WITH_EDITOR_OPEN=<絶対パス> npm run tauri dev` で起動し、`りんご` を 3 か所含む文書のウィンドウを 1 つ開く

操作
1. 文書のウィンドウを前にしてメニューの「編集」を開き、「検索」にポインタを置いてサブメニューを出す
2. サブメニューの 5 つの項目をそれぞれ選ぶ（「検索…」で欄が出る、「検索と置換…」で置換の欄も出る、など。動きは e2e/search.spec.ts でも確かめる）
3. 文書のウィンドウを閉じて開始ウィンドウだけにし、「編集」の「検索」を開く

期待する結果
- 手順 1: 「編集」の「すべてを選択」（⌘A）の後ろに、区切り・「検索」・区切り・「コメントを追加」（⇧⌘K）がこの順で並ぶ。「検索」のサブメニューに「検索…」（⌘F）・「検索と置換…」（⌥⌘F）・「次を検索」（⌘G）・「前を検索」（⇧⌘G）・「選択部分を検索に使用」（⌘E）がこの順で並び、どれも押せる
- 手順 2: どの項目も、前にある文書のウィンドウの選んでいるタブの文書に効く
- 手順 3: 5 つの項目はどれも押せない

## APP-145: 送る欄にカーソルがあるときの「取り消す」「やり直す」

準備
- `WITH_EDITOR_OPEN=<絶対パス> npm run tauri dev` で起動し、文書のウィンドウを 1 つ開く

操作
1. エディタで `あいう` と打つ
2. Ctrl+Cmd+I でチャットの欄を出し、送る欄に `かきく` と打つ
3. 送る欄にカーソルがあるまま、メニューの「編集」の「取り消す」（Cmd+Z）を選ぶ。続けて「やり直す」（Cmd+Shift+Z）を選ぶ
4. エディタを押してカーソルを戻し、「取り消す」を選ぶ

期待する結果
- 手順 3: 「取り消す」で送る欄の `かきく` が消え、文書の `あいう` は残る。「やり直す」で送る欄に `かきく` が戻る
- 手順 4: 文書の `あいう` が消え、送る欄の `かきく` は残る

## APP-147: チャットの欄の状態をウィンドウの記録に書き、開き直す

準備
- ウィンドウを残す設定を「残す」にする（システム設定の「デスクトップと Dock」の「アプリケーションを終了するときにウィンドウを閉じる」を切る）
- `npm run tauri dev` で起動し、`a.md` の文書のウィンドウ `A` と `b.md` の文書のウィンドウ `B` を開く

操作
1. `A` で Ctrl+Cmd+I を押してチャットの欄を出し、幅を 420px にする（境目を左に 60px ドラッグ）。`B` は欄を隠したままにする
2. Cmd+Q で終了し、アプリのデータのフォルダの `session.json` を開く
3. 起動し直す
4. Cmd+Q で終了し、`session.json` の `windows` の各要素から `chatPanel` を消してから起動し直す

期待する結果
- 手順 2: `A` の要素の `chatPanel` が `{"open": true, "width": 420}`、`B` の要素の `chatPanel` の `open` が `false`
- 手順 3: `A` にだけ欄が幅 420px で出る
- 手順 4: 記録は消されずに 2 つのウィンドウとタブが開き直り、チャットの欄は設定ファイル（`settings.json`）の `chatPanelOpen`・`chatPanelWidth` のとおりに出る

## APP-106: VoiceOver が通知・帯・通知の一覧を読み上げる

準備
- `WITH_EDITOR_OPEN=<絶対パス>/a.md npm run tauri dev` で起動し、`a.md` の文書のウィンドウを 1 つ開く
- Cmd+F5 で VoiceOver を入れる

操作
1. ターミナルで `echo 追記 >> a.md` を実行し、外部の変更を取り込ませる。3 秒たったあと、もう一度実行する
2. F6 を何回か押して下端の欄の文字コードの要素に移り、Shift+Tab で通知の一覧のボタンに移る
3. Space を押して通知の一覧の枠を出し、VO+→ で中の行を順に読ませる
4. Esc を押す
5. ターミナルで `chmod a-w a.md` を実行し、文書に 1 文字打って Cmd+S を押す。終わったら `chmod u+w a.md` で戻す

期待する結果
- 手順 1: どちらの回も、VoiceOver が `アプリの外での変更を取り込みました` を読む（今の読み上げを遮らずに、終わってから読む）
- 手順 2: `通知（2）、ボタン` と読み、展開していないことを伝える
- 手順 3: 枠にフォーカスが移り、`通知の一覧` とダイアログであることを読み、行を `{HH:MM} アプリの外での変更を取り込みました` と 1 行ずつ読む。ボタンの文字は `通知` になる
- 手順 4: 枠が閉じ、`通知、ボタン` と読む（フォーカスがボタンに戻る）
- 手順 5: 帯 `保存できません: 書き込みの権限がありません` が出た時点で、VoiceOver が今の読み上げを遮って帯の文を読む

## APP-107・APP-108: 「視差効果を減らす」「コントラストを上げる」を切り替える

準備
- `WITH_EDITOR_OPEN=<絶対パス>/a.md npm run tauri dev` で起動し、タブ `a.md`・`b.md` の文書のウィンドウを開く（`b.md` は Cmd+O で開く）。`a.md` を選んでおく
- MCP のクライアントから `a.md` に `insert_text` で 1 行足し、エージェントの編集の強調とカーソルを出しておく
- システム設定の「アクセシビリティ」の「ディスプレイ」を、ウィンドウと並べて見えるように開いておく

操作
1. ターミナルで `echo 追記 >> a.md` を実行し、通知の出方を見る
2. 「視差効果を減らす」を入れ、ウィンドウを開き直さずに手順 1 をもう一度する
3. 「視差効果を減らす」を外し、「コントラストを上げる」を入れる。ウィンドウを開き直さずに見る。F6 でタブに移り、手順 1 をもう一度する
4. 「コントラストを上げる」を外す

期待する結果
- 手順 1: 通知がふわっと（約 0.2 秒かけて）現れ、3 秒たつとふわっと消える
- 手順 2: 設定を入れてから 1 秒以内に切り替わり、通知が出たときから濃さが変わらずに出て、3 秒たつとすぐに消える
- 手順 3: 設定を入れてから 1 秒以内に、選んでいないタブ `b.md` の文字が選んでいるタブと同じ濃さになり、エージェントの編集の強調が濃くなってカーソルの線が太くなる。通知・帯・通知の一覧の枠に文字の色の細い枠線が付き、タブのフォーカスの輪が太く（3px）なる
- 手順 4: 1 秒以内に、手順 3 の前の見た目（タブの文字が薄い、枠線がない、輪が 2px、強調が薄い）に戻る

## APP-111・APP-113〜APP-115: 設定のウィンドウのフォントと大きさ・文書のウィンドウがないときの拡大（ネイティブのメニューと WKWebView）

メニューの項目が押せるか・メニューのキー、ポップアップの見た目（macOS のポップアップボタン）、フォントの見た目（Osaka−等幅・ヒラギノ角ゴシック）、VoiceOver の読み上げは WKWebView と OS でだけ確かめられる。

準備
- `docs/manual-tests/editor.md` の「EDIT-040〜EDIT-043・EDIT-047」の準備のとおりに起動する

操作と期待する結果（APP-114: 文書のウィンドウがないとき）
1. 文書のウィンドウをすべて閉じ、開始ウィンドウだけにする
   - 「表示」の「拡大」「縮小」「実際のサイズ」「行を折り返す」が押せる
2. 「拡大」を押してから `a.md` を開く
   - `editorFontSize` が `15` になり、`a.md` の本文が 15px で出る
3. 「with-editor」の「設定…」で設定のウィンドウを開き、前面にしたまま Cmd++ と Cmd+= を押す
   - 設定のウィンドウの大きさが 480×420 で、「大きさ」の欄が開き直さずに 16・17 と出し直される

操作と期待する結果（設定のウィンドウのフォント・APP-111・APP-113）
1. 設定のウィンドウの「フォント」のポップアップを押す
   - macOS のポップアップの形で `SF Mono`・`Menlo`・`Monaco`・`Courier New`・`Osaka−等幅`・`ヒラギノ角ゴシック`・`システムのフォント` がこの順で出る
2. 順に選ぶ
   - 選ぶたびに、開いている文書のウィンドウの本文の文字の種類が開き直さずに変わる。`Osaka−等幅` では日本語も等幅で出る。`ヒラギノ角ゴシック`・`システムのフォント` でも `` `コード` `` は等幅のまま
3. 「大きさ」の増減のボタンの上・下を押す。VoiceOver（Cmd+F5）で「フォント」「大きさ」と増減のボタンに移る
   - 1 ずつ変わる。VoiceOver が `フォント`・`大きさ`・`大きさを大きくする`・`大きさを小さくする` と読み上げる

操作と期待する結果（APP-115: 設定ファイルを書けないとき）
1. `chmod 500 ~/Library/Application\ Support/local.with-editor.desktop.dev` にして、文書のウィンドウと「with-editor」の「MCP の接続情報…」のウィンドウを開き、Cmd++ を押す
   - 本文の文字が 1px 大きくなり、MCP の接続情報のウィンドウの接続情報の下に「設定を保存できません: {理由}」が出る
2. `chmod 700` で戻す

## APP-170: make dev の Dock とメニューバーの名前が with-editor Dev になる

準備
- `make dist` で配るビルドを作っておく（手順 3 で使う）

操作
1. `make dev` で開発用のビルドを起動する
2. Dock のアイコンにポインタを置き、メニューバーの太字のアプリの名前と、最初のメニューの項目を見る
3. `open -n target/release/bundle/macos/with-editor.app` で配るビルドも起動し、Dock のそれぞれのアイコンにポインタを置く。どちらも開始ウィンドウの URL を見る

期待する結果
- 手順 2: Dock の名前とメニューバーの太字の名前が `with-editor Dev`。最初のメニューに「with-editor Dev について」「with-editor Dev を隠す」「with-editor Dev を終了」がある。開始ウィンドウの題名が `with-editor Dev`、URL が `http://127.0.0.1:39218/mcp`、登録するコマンドが `claude mcp add --transport http with-editor-dev ` で始まる
- 手順 3: Dock に 2 つのアイコンが並び、名前（`with-editor Dev`・`with-editor`）で見分けられる。配るビルドの URL は `http://127.0.0.1:39217/mcp` で、どちらのアプリも動き続ける
- 終わったら両方を終了する

## APP-176: wedt skill install の上書きを端末で確かめる

端末での問い（`Overwrite? [y/N]`）は、標準入力と標準エラーが端末のときだけ出るので手で確かめる。端末でないときの振る舞い（APP-175）は `crates/with-editor-core/tests/acceptance/wedt.rs` で確かめる。本物の `~/.claude` に触れないよう、一時のフォルダを `HOME` にする。

準備
1. ターミナル（Terminal.app）でリポジトリのルートに移り、`H=$(mktemp -d)` で一時のフォルダを作る
2. `mkdir -p "$H/.claude/skills/with-editor" && printf old > "$H/.claude/skills/with-editor/SKILL.md"` で違う中身を置く

操作と期待する結果
1. `HOME="$H" scripts/cli/wedt skill install` を実行する
   - `{H}/.claude/skills/with-editor/SKILL.md already exists and differs from the bundled skill. Overwrite? [y/N] ` が出て入力を待つ
2. 何も打たずに Return を押し、`echo $?` を実行する
   - `wedt: canceled` が出て、`1` が出る。`cat "$H/.claude/skills/with-editor/SKILL.md"` は `old` のまま
3. もう一度 `HOME="$H" scripts/cli/wedt skill install` を実行し、`y` を打って Return を押し、`echo $?` を実行する
   - `Installed the with-editor skill to {H}/.claude/skills/with-editor/SKILL.md` が出て、`0` が出る。`cmp "$H/.claude/skills/with-editor/SKILL.md" scripts/skills/with-editor/SKILL.md` が何も出さない
4. `printf old > "$H/.claude/skills/with-editor/SKILL.md"` で戻し、`HOME="$H" scripts/cli/wedt skill install` で `YES` を打つ
   - 大文字でも上書きされ、終了コードが 0 になる
5. 終わったら `rm -rf "$H"` で消す

## APP-123・APP-126: 前の版のデータを実際の Application Support から引き継ぐ

アプリの ID を `local.with-editor.app` から `local.with-editor.desktop` に変えたこと（[app.md](../spec/app.md) の「アプリのデータのフォルダ」）を、実際の `~/Library/Application Support` で確かめる。引き継ぎの細部（権限・中身・一時のフォルダ・写せないとき）は `crates/with-editor-core/src/data_dir.rs` の単体テストと `crates/with-editor-core/tests/acceptance/` でも確かめる。

準備
- アプリを終了する。`S="$HOME/Library/Application Support"`、`O="$S/local.with-editor.app"`、`N="$S/local.with-editor.desktop"` とする
- `$N` があれば別の場所に移す（終わったら戻す）
- 前の版（`git switch --detach 338d80d` などアプリの ID が `local.with-editor.app` の版）を `npm run tauri dev` で起動し、`/tmp/we-a.md` を開いて保存しないまま文字を打ち、2 秒待ってから `pkill -9 with-editor` で強制終了する（`$O/recovery/` に控えが残る）。開始ウィンドウのトークン（以下 `T`）を控えておく
- `(cd "$O" && find . -exec stat -f '%Lp %N' {} \; && shasum -a 256 settings.json session.json recent.json) > /tmp/we-old.txt` で、以前のデータのフォルダの権限と中身を控える
- 新しい版（このブランチ）に戻し、`make dist` で配るビルドを作る（開発用のビルドは以前のデータのフォルダから引き継がないので、`npm run tauri dev` では確かめられない。[app.md](../spec/app.md) の「開発用のビルドと配るビルドの分け方」）

操作
1. `open -n target/release/bundle/macos/with-editor.app` で新しい版（配るビルド）を起動する。手順 4・6 の「起動する」も同じ
2. `(cd "$N" && find . -exec stat -f '%Lp %N' {} \; && shasum -a 256 settings.json session.json recent.json) | diff /tmp/we-old.txt -` と、同じコマンドを `$O` で実行して `/tmp/we-old.txt` と比べる。`ls -a "$S" | grep with-editor` を実行する
3. 開始ウィンドウ（または開き直したウィンドウ）に出ているコマンドで Claude Code に登録し直し、ツールの一覧を取る。「ファイル」の「最近使った項目を開く」を開く
4. アプリを終了し、`rm -rf "$N"` と `chmod 500 "$S"` を実行してから起動する
5. 「with-editor」の「MCP の接続情報…」を開き、「トークンを作り直す」で作り直してから `cat "$O/settings.json"` を実行する
6. アプリを終了し、`chmod 755 "$S"`（元の権限に戻す）を実行してから起動する

期待する結果
- 手順 1: 復元のダイアログに `we-a.md` が出る。接続情報のトークンが `T` で、接続情報の下に「以前のデータを引き継げません」は出ない
- 手順 2: どちらの `diff` も何も出さない（`settings.json`・`session.json`・`recent.json` は `600`、`recovery` は `700`、中の控えは `600`）。`local.with-editor.app` と `local.with-editor.desktop` だけがあり（開発用のビルドを使っていれば `local.with-editor.desktop.dev` もあるが、中身は変わらない）、`.local.with-editor.desktop.migrating` はない
- 手順 3: `T` のまま一覧が取れる。最近使った項目に `we-a.md` が出る
- 手順 4: アプリは起動し、トークンが手順 1 と同じ `T` で、接続情報の下に「以前のデータを引き継げません: {理由}」が出る。`ls -a "$S" | grep with-editor` は `local.with-editor.app` だけ。ターミナル（標準エラー出力）にも同じ文が出る
- 手順 5: `$O/settings.json` の `token` が新しいトークンになる
- 手順 6: `$N` ができて手順 5 のトークンで出て、「以前のデータを引き継げません」は出ない

## アプリの ID（CFBundleIdentifier）を変えたことで OS の扱いが変わるか

`CFBundleIdentifier` が `local.with-editor.app` から `local.with-editor.desktop` に変わったとき、macOS がアプリごとに覚えているもの（書類の種類の登録・最近使った項目・ファイルのアクセスの権限）がどうなるかを確かめ、結果をこの節の「確かめた結果」に書き足す。

準備
- 前の版で `npm run tauri build -- --debug --bundles app` を実行し、できた `with-editor.app` を `/tmp/we-old/` に写す。新しい版でも同じように作り、`/tmp/we-new/` に写す
- 前の版の `.app` を一度起動し、デスクトップ（`~/Desktop`）と書類（`~/Documents`）の `.md` をそれぞれ「ファイル」の「開く…」と Finder の「このアプリケーションで開く」で開いておく。`.md` の既定のアプリを Finder の「情報を見る」の「このアプリケーションで開く」で前の版の with-editor にしておく

操作
1. `/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' -c 'Print :CFBundleDocumentTypes' /tmp/we-new/with-editor.app/Contents/Info.plist` を実行する
2. 新しい版の `.app` を起動し、`/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -dump | grep -B2 -A2 'local.with-editor'` を実行する
3. Finder で `.md` を右クリックし、「このアプリケーションで開く」のサブメニューを見る。`.md` をダブルクリックする
4. 新しい版で「ファイル」の「最近使った項目を開く」を開く。Dock のアイコンを右クリックする
5. 新しい版で `~/Desktop` と `~/Documents` の `.md` を「ファイル」の「開く…」で開く。Finder から `~/Desktop` の `.md` を Dock のアイコンにドロップする。`WITH_EDITOR_OPEN=~/Documents/a.md` を付けて起動し直し、開き直しで `~/Desktop` の文書が開くかを見る。システム設定の「プライバシーとセキュリティ」の「ファイルとフォルダ」を開く

期待する結果
- 手順 1: `local.with-editor.desktop` と、前の版と同じ書類の種類（Text・Folder。`LSHandlerRank` は `Alternate`）が出る。ビルドの出力に、`identifier` が `.app` で終わるという警告は出ない
- 手順 2: `local.with-editor.desktop` の登録があり、書類の種類が前の版と同じに登録される（前の版の `local.with-editor.app` の登録は、`/tmp/we-old/` を消すまで別のアプリとして残る）
- 手順 3: 「このアプリケーションで開く」に with-editor が出る（前の版の `.app` が残っていれば 2 つ出る）。既定のアプリを前の版にしていたときは、ダブルクリックで前の版が開く（ID が変わると別のアプリとして扱われるため、既定のアプリは新しい版に引き継がれない）。前の版を消すと、既定のアプリは新しい版か macOS の既定に戻る
- 手順 4: 「最近使った項目を開く」は `recent.json`（引き継いだもの）の一覧が出る（with-editor は macOS のシステムの最近使った項目に登録しないため、ID の変更の影響を受けない）。Dock のメニューの最近使った項目は前の版の分は出ない
- 手順 5: 「開く…」・ドロップ・Finder で開くのは、どれも人が選んだファイルなので尋ねられずに開く。アプリが自分から読みに行くとき（開き直し・`WITH_EDITOR_OPEN`）に `~/Desktop`・`~/Documents` へのアクセスを尋ねるダイアログが出るか、出るなら新しい ID で改めて尋ねられるかを書き留める。「ファイルとフォルダ」には新しい版が前の版とは別の項目で出る（前の版に与えた許可は引き継がれない）

確かめた結果
- （確かめた日・macOS の版と、手順 2〜5 で実際に起きたことをここに書く）

## APP-133: Homebrew の cask でインストールして、quarantine を外して開く

署名・公証をしていないアプリを、利用者と同じ経路（ダウンロード → quarantine の属性付き）でインストールして開けることを確かめる。リリースのワークフローが作った cask（このリポジトリの `Casks/with-editor.rb`）と GitHub Releases の DMG を使う。手で cask を試すときは、[docs/release.md](../release.md) の「cask の雛形」を手元の tap に置いて使ってよい。

準備
- with-editor を終了する。`/Applications/with-editor.app` があれば別の場所に移す（終わったら戻す）
- 試しの cask `with-editor@rc` を入れていれば `brew uninstall --cask with-editor@rc` で外す（`conflicts_with` で手順 1 が断られる。断られることの確かめは APP-163）

操作
1. `brew tap cocoiti/with-editor https://github.com/cocoiti/with-editor` のあと、`brew trust --cask cocoiti/with-editor/with-editor`（`brew trust` がない古い Homebrew では飛ばす）と `brew install --cask with-editor` を実行する
2. `xattr -l /Applications/with-editor.app` を実行する
3. quarantine を外さずに `open /Applications/with-editor.app` を実行する
4. `brew info --cask cocoiti/with-editor/with-editor` の caveats（または手順 1 の出力）にある `xattr -dr com.apple.quarantine /Applications/with-editor.app` を実行し、もう一度 `xattr -l /Applications/with-editor.app` を実行する
5. Finder で `/Applications/with-editor.app` をダブルクリックする
6. `ls /Applications/with-editor.app/Contents/Resources/scripts/claude-code/pre-tool-use.sh` を実行する
7. `brew uninstall --cask with-editor` を実行する

期待する結果
- 手順 1: `brew trust` を実行しないと `Refusing to load cask ... from untrusted tap` で止まる（新しい Homebrew）。実行すればインストールが終わり、caveats に署名・公証をしていないことと `xattr -dr com.apple.quarantine /Applications/with-editor.app` の手順が出る。Apple シリコンで macOS 11 以降の Mac で入る（Intel の Mac では `depends_on arch: :arm64`、macOS 10.15 以前では `depends_on macos: :big_sur` で断られる）
- 手順 2: `com.apple.quarantine` の属性がある
- 手順 3: Gatekeeper のダイアログ（開発元を確かめられない・壊れている、など）が出て開かない（今の macOS の振る舞いの確かめ。ここで開いてしまうときは、cask とマニュアルの手順を見直す）
- 手順 4: 2 回目の `xattr -l` に `com.apple.quarantine` が出ない
- 手順 5: Gatekeeper のダイアログが出ずに開き、開始ウィンドウが出て、MCP の接続情報（URL とトークン）が出る。「with-editor について」の版がリリースの版と同じ
- 手順 6: ファイルがある
- 手順 7: `/Applications/with-editor.app` がなくなる

## APP-156: Homebrew の cask で入れた `wedt` でファイル・フォルダを開く

cask の `binary` で `wedt` が PATH に入り、本物の `open` とアプリで開けること、アンインストールで消えることを確かめる（`open` を差し替えた振る舞いの確かめは APP-149〜APP-153 の自動のテスト）。APP-133 と同じ cask と DMG を使う。

準備
- APP-133 の手順 1〜4 で cask を入れて quarantine を外す
- Markdown のファイル `a.md` のあるフォルダ（例 `~/tmp/wedt-test/`）を作る
- アプリを起動し、何かの文書のウィンドウを 1 つ開いて前に出しておく

操作
1. 新しいターミナルを開き、`command -v wedt` と `ls -l "$(command -v wedt)"` を実行する
2. `wedt --version` を実行する
3. `a.md` のあるフォルダで `wedt a.md` を実行する
4. 同じフォルダで `wedt .` を実行する
5. アプリを終了してから、引数なしで `wedt` を実行する
6. `wedt missing.md` を実行し、`echo $?` を実行する
7. `brew uninstall --cask with-editor` を実行し、新しいターミナルで `command -v wedt` を実行する

期待する結果
- 手順 1: Homebrew の `bin`（`$(brew --prefix)/bin/wedt`）が出て、そのリンクが `/Applications/with-editor.app/Contents/Resources/bin/wedt` を指す
- 手順 2: `wedt {版}` が出て、版が「with-editor について」の版と同じ
- 手順 3: 最後に前面にあった文書のウィンドウに `a.md` のタブができて選ばれ、アプリが前に出る
- 手順 4: そのフォルダの新しいフォルダのウィンドウが開く
- 手順 5: アプリが起動し、開始ウィンドウ（またはウィンドウの復元）が出る
- 手順 6: `wedt: missing.md: No such file or directory` が出て、`1` が出る。アプリに何も開かず、`missing.md` は作られない
- 手順 7: 何も出ない（`wedt` が PATH からなくなる）

## APP-163: 試しのタグの版を with-editor@rc で入れ、正式の版に戻す

試しのタグ（例 `v0.1.0-rc.2`）のリリースが公開のプレリリースになり、試しの cask `with-editor@rc`（`Casks/with-editor@rc.rb`）で入れられること、正式の版の cask とぶつかること、戻せることを確かめる。cask の中身の確かめは APP-161・APP-155 の自動のテスト。リリースのワークフローが試しのタグで `Casks/with-editor@rc.rb` を main に push したあとに行う（[docs/release.md](../release.md) の「試しのリリース」）。正式の版のリリースが 1 つ以上あること（手順 5 で入れる）。

準備
- with-editor を終了する。`/Applications/with-editor.app` があれば別の場所に移す（終わったら戻す）
- 正式の版の cask を入れていれば `brew uninstall --cask with-editor` で外す

操作
1. GitHub のリリースのページ（`https://github.com/cocoiti/with-editor/releases`）を、サインインしていないブラウザ（プライベートウィンドウ）で開く
2. `brew tap cocoiti/with-editor https://github.com/cocoiti/with-editor`（tap 済みなら `brew update`）のあと `brew trust --cask cocoiti/with-editor/with-editor@rc`（古い Homebrew では飛ばす）と `brew install --cask with-editor@rc` を実行する
3. caveats の `xattr -dr com.apple.quarantine /Applications/with-editor.app` を実行し、新しいターミナルで `wedt --version` を実行してから、Finder で `/Applications/with-editor.app` をダブルクリックする
4. アプリを終了し、`with-editor@rc` を入れたまま `brew install --cask with-editor` を実行する
5. `brew uninstall --cask with-editor@rc` のあと `brew trust --cask cocoiti/with-editor/with-editor`（信頼済みなら不要）と `brew install --cask with-editor` を実行し、quarantine を外して `wedt --version` を実行する
6. `git -C <リポジトリ> log --oneline -3 origin/main -- Casks/` を実行する

期待する結果
- 手順 1: 試しのタグのリリースが「Pre-release」の印付きで見え（下書きではない）、`with-editor_{版}_aarch64.dmg` を落とせる。「Latest」の印は正式の版のリリースに付いたまま
- 手順 2: インストールが終わり、caveats に `xattr -dr com.apple.quarantine /Applications/with-editor.app` の手順が出る。`brew info --cask cocoiti/with-editor/with-editor@rc` の版が `{版}-{識別子}`（例 `0.1.0-rc.2`）
- 手順 3: `wedt {版}`（識別子なしのアプリの版。例 `wedt 0.1.0`）が出る。Gatekeeper のダイアログが出ずに開き、開始ウィンドウが出る
- 手順 4: `with-editor@rc` とぶつかる（conflicts）ことが出て断られ、`/Applications/with-editor.app` は試しの版のまま
- 手順 5: 正式の版が入り、`wedt --version` が正式の版を出す
- 手順 6: 試しのタグのリリースのコミット（「chore: with-editor@rc の cask を {版}-{識別子} にする」）は `Casks/with-editor@rc.rb` だけを変えていて、`Casks/with-editor.rb` は変えていない

## APP-136: 英語を選んで起動すると、メニュー・ダイアログ・画面の文言が英語で出る

英語の文言は `locales/en.json`（日本語の `locales/ja.json` と同じキーの表）で決める。macOS が出す部品（「Services」の中身・「Window」の既定の項目・ファイルを開く・保存のパネル）の言語はアプリのバンドルの対応する言語（`Info.plist` の `CFBundleLocalizations`）で決まるので、`npm run tauri dev` ではなく `.app` で確かめる。

準備
- `npm run tauri build -- --debug --bundles app` で `.app` を作る
- システム設定の「一般」の「言語と地域」の「優先する言語」の先頭を English にする（終わったら戻す）。日本語は一覧に残したままでよい
- 未保存にできる `.md` を 1 つ用意する（例 `/tmp/we-lang/a.md`）

操作
1. 作った `with-editor.app` を開く。メニューバーの最上位と、アプリのメニュー（「with-editor」）を開く
2. 開始ウィンドウを見る。アプリのメニューの「Settings…」で設定のウィンドウを、「MCP Connection Info」で接続情報のウィンドウを開く
3. 開始ウィンドウの「Open File」で `/tmp/we-lang/a.md` を開き、文書のウィンドウの下端の欄・右の欄（「View」の「Agent Edits」「Comments」）・メニューの「File」「Edit」「View」「Window」を見る
4. 文書に 1 文字入れて未保存にし、「File」の「Close Tab」（Cmd+W）を選ぶ
5. シートの「Cancel」を押し、「File」の「Save As…」を選んでパネルを見てから取り消す
6. 設定のウィンドウの「Regenerate Token」を押してシートを見て、「Cancel」を押す

期待する結果
- 手順 1: 最上位が「with-editor」「File」「Edit」「View」「Window」「Help」の順に出る。アプリのメニューに「About with-editor」「Settings…」「MCP Connection Info」「Services」「Hide with-editor」「Hide Others」「Show All」「Quit with-editor」が出る。Option を押している間は「Quit with-editor」の代わりに「Quit and Keep Windows」か「Quit and Close All Windows」が出る
- 手順 2: 開始ウィンドウのボタンが「Open File」「Open Folder」「New」、接続情報の見出しが「Token」「Command to Register with Claude Code」「Event Stream (SSE)」、MCP サーバの状態が「Listening (127.0.0.1:{ポート})」、設定のウィンドウの欄が「Port」「Save」「Font」「Size」「Token」「Regenerate Token」で出る。ウィンドウの題名が「Settings」「MCP Connection Info」
- 手順 3: 下端の欄の行と列が「Line 1, Column 1」、右の欄が「Agent Edits」「Comments」、「File」に「New」「Open…」「Open Folder…」「Open Recent」「Close Tab」「Close Window」「Save」「Save All」「Save As…」「Duplicate…」「Rename…」「Move To…」「Revert to Saved」「Reopen with Encoding」「Print…」、「Edit」に「Undo」「Redo」「Cut」「Copy」「Paste」「Select All」「Find」「Add Comment」「Notify Agents」「Agent Edits」が出る。「Window」の macOS の既定の項目（「Minimize」「Zoom」など）も英語で出る
- 手順 4: 題名が「Do you want to save the changes made to the document “a.md”?」のシートが出て、ボタンが右から「Save」（既定）・「Cancel」、左端に「Don’t Save」で出る。キー（Return・Esc・Cmd+D）と並びは日本語のときと同じ
- 手順 5: 保存のパネルのボタン（「Save」「Cancel」など）が英語で出る
- 手順 6: 題名が「Are you sure you want to regenerate the token?」のシートが出て、ボタンが「Cancel」（既定）と「Regenerate」で出る
- どの手順でも、日本語の文言が混ざって出ない（ファイル名・文書の本文・エージェントの名前・文字コードの名前を除く）

確かめた結果
- （確かめた日・macOS の版と、英語で出なかった文言があればここに書く）

## APP-138: 言語は起動のときに決まり、起動している間は変わらない

準備
- APP-136 と同じ `.app` を使う。システム設定の「優先する言語」の先頭を日本語にしておく

操作
1. `with-editor.app` を開き、メニューバーと開始ウィンドウを見る
2. アプリを開いたまま、システム設定の「優先する言語」の先頭を English にする（「再起動しますか」と聞かれたら「Later」を選ぶ）
3. with-editor に戻り、メニューバーと開始ウィンドウを見る。「ファイル」の「新規作成」で文書のウィンドウを開き、設定のウィンドウも開く
4. 「with-editor を終了」で終了し、もう一度 `with-editor.app` を開く
5. 終わったら「優先する言語」の先頭を元に戻す

期待する結果
- 手順 1: メニューと開始ウィンドウが日本語で出る
- 手順 3: メニュー・開始ウィンドウ・新しく開いた文書のウィンドウ・設定のウィンドウの文言は日本語のまま。名称未設定の文書の名前は「名称未設定」
- 手順 4: メニューの最上位が「with-editor」「File」「Edit」「View」「Window」「Help」になり、開始ウィンドウのボタンが「Open File」「Open Folder」「New」で出る（開き直した文書のウィンドウ・名称未設定の文書の名前「Untitled」も英語）

確かめた結果
- （確かめた日・macOS の版と、手順 3・4 で実際に起きたことをここに書く）

## APP-159: アプリのアイコン（ライト・ダークの外観）

準備
- DMG（`npx tauri build --bundles app,dmg` で作ったもの、またはリリースの DMG）から `with-editor.app` を `/Applications` に入れるか、Homebrew の cask で入れる。前の版のアイコンが残って見えるときは `killall Dock; killall Finder` で出し直す
- システム設定の「外観」をライトにしておく

操作
1. Finder で `/Applications` を開き、アイコンの表示で `with-editor.app` を見る。次にリストの表示（16px のアイコン）にして見る
2. `with-editor.app` を開き、Dock のアイコンを見る
3. ほかのアプリを 1 つ開いた状態で Cmd+Tab を押したままにし、アプリの切り替えの並びを見る
4. メニューの「with-editor」の「with-editor について」を選び、枠のアイコンを見る
5. システム設定の「外観」をダークにして、手順 1〜4 をもう一度行う。終わったら外観を元に戻す

期待する結果
- どの手順でも、白の角丸の正方形の地に、墨の色（ほぼ黒）の「W」と紫の「E」の二文字のアイコンが出る（Tauri の既定のアイコンや、白紙のアイコンは出ない）
- 手順 1 のリストの表示（16px）でも「WE」と読める
- ライトとダークのどちらの外観でも、アイコンの地と字、地とまわりの背景が見分けられる

確かめた結果
- （確かめた日・macOS の版・入れ方（DMG か cask）と、読めなかった・見分けにくかった箇所があればここに書く）
