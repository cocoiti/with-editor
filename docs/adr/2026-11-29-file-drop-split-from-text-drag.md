---
status: superseded
superseded_by: 2026-11-30-file-drop-replace-webview-methods
domain: files
summary: ウィンドウへのファイルのドロップは Tauri の受け口を切り、WebView のクラスをドラッグのメソッドだけ差し替えた子のクラスに替えて、中身にファイルがあるときだけ本体で受け、ないとき（文字のドラッグ）は WebKit に渡す
related: [docs/spec/files.md, src-tauri/src/file_drop.rs, src-tauri/src/opening.rs, src-tauri/src/windows.rs, src-tauri/src/relaunch.rs, docs/manual-tests/files.md]
---

# ファイルのドロップは WebView のドラッグのメソッドを差し替えて受け、文字のドラッグは WebKit に渡す

## 背景
- FILE-214・FILE-215 は、Finder からのファイルのドロップを本体で開き、エディタの中・ほかのアプリからの文字のドラッグはエディタ（CodeMirror）に入れることを求める
- Tauri（2.12）のドラッグとドロップの受け口（`WindowEvent::DragDrop`）は既定で有効で、tauri-runtime-wry（2.12.5）の受け口は中身にファイルがなくても常に `true`（受けた）を返す。wry（0.57.4、`src/wkwebview/drag_drop.rs`）は `true` のとき WKWebView の元の `draggingEntered:`・`draggingUpdated:`・`performDragOperation:` を呼ばないので、WebKit にドロップが届かず、文字のドラッグが効かない。受け口から、ドラッグごとに WebView へ渡すかを決める手段はない
- 受け口を切る（`disable_drag_drop_handler`）と、ファイルのドロップは HTML のドロップのイベントになるが、WKWebView は `File` のパスを画面に渡さない。開くにはパスが要る
- 受け口を切った WebView にファイルを落とすと、WebKit がそのファイルを読み込んで画面が替わることがある（受けないウィンドウでも捨てる必要がある）

## 決定
- アプリのすべてのウィンドウで Tauri の受け口を切る（`file_drop::disable`）
- ウィンドウを作ったら、WKWebView の実体のクラス（wry の `WryWebView`）を、それを継いでドラッグの 4 つのメソッド（`draggingEntered:`・`draggingUpdated:`・`draggingExited:`・`performDragOperation:`）だけを差し替えた子のクラスに替える（`object_setClass`。`file_drop::watch`）
- 差し替えたメソッドは、ドラッグのペーストボードにファイルの URL があるときだけ本体で受ける。受けるウィンドウ（文書のウィンドウ・開始ウィンドウ）では枠の出し入れとドロップを `opening::drag_drop` に渡し、受けないウィンドウでは受けない（`NSDragOperationNone`）。ファイルがないときは親のクラスのメソッドを呼び、WebKit（CodeMirror の HTML のドロップ）に渡す

## 却下した案
- Tauri の受け口のまま `paths` が空のドラッグを見送る: 受け口は常に `true` を返すので、見送っても WebKit には届かない（枠が出ないだけで、文字は入らない）
- 受け口を切って画面の HTML のドロップのイベントで受ける: WKWebView ではファイルのパスが取れず、開けない
- FILE-215 の文字のドラッグの半分を SPEC から外す: エディタの中で選んだ文字を動かせないのは、テキストエディタとして基本の操作を欠く
- `WryWebView` のクラスそのもののメソッドを差し替える（method swizzling）: アプリのすべての WebView に効き、wry の実装を上書きする。子のクラスなら替えたインスタンスにだけ効き、親のメソッドをそのまま呼べる

## 影響
- `FILE-214`・`FILE-215`・`FOLDER-030`・files.md の「受けないウィンドウ」。e2e は DOM のイベントで確かめるだけなので、AppKit からの渡し方は `docs/manual-tests/files.md` の手順で確かめる
- wry の WebView のクラスとそのドラッグのメソッドの形に頼る。Tauri・wry の版を上げるときは手動の手順を流し直す。wry がドラッグごとに WebKit へ渡せる受け口を持つようになったら、そちらに戻せる
- 新しくウィンドウを作るところでは `file_drop::disable` と `file_drop::watch` を必ず通す
