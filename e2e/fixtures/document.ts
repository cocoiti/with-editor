import * as Y from "yjs";
import { mountEditor } from "../../src/editor/editor";
import { connectEditMenu } from "../../src/editor/edit-menu";

/**
 * 画面の受け入れテスト用の入口（/e2e/fixtures/document.html。本番のビルドには入らない）。
 * editor.html と同じくエディタを起動し、さらにメニューの「取り消す」「やり直す」（本体が文書のウィンドウに送る
 * イベント）につなぐ。IPC は e2e/support/mock-ipc.ts で模し、イベントは emitEvent で送る。
 * テストからは window.__editor で文書の内容を確かめられる（型は editor.ts で宣言している）。
 */
const params = new URLSearchParams(window.location.search);
const doc = new Y.Doc();
const ytext = doc.getText("content");
ytext.insert(0, params.get("content") ?? "");

const root = document.getElementById("editor");
if (root) {
  const handle = mountEditor(root, { ytext, fileName: params.get("name") ?? "a.md" });
  handle.view.focus();
  window.__editor = { handle, ytext, text: () => ytext.toString() };
  void connectEditMenu(handle).then(() => {
    root.dataset.ready = "true";
  });
}
