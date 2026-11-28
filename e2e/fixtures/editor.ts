import * as Y from "yjs";
import { type EditorHandle, mountEditor } from "../../src/editor/editor";

/**
 * 画面の受け入れテスト用の入口（Vite の開発サーバーから /e2e/fixtures/editor.html で開く。本番のビルドには入らない）。
 * IPC を使わずに、URL の `name`（ファイル名）と `content`（文書の内容）でエディタを起動する。
 * テストからは window.__editor で、文書の内容（`text()`）とエディタを確かめられる。
 */
declare global {
  interface Window {
    __editor?: { handle: EditorHandle; ytext: Y.Text; text: () => string };
  }
}

const params = new URLSearchParams(window.location.search);
const doc = new Y.Doc();
const ytext = doc.getText("content");
ytext.insert(0, params.get("content") ?? "");

const root = document.getElementById("editor");
if (root) {
  const handle = mountEditor(root, { ytext, fileName: params.get("name") ?? "a.md" });
  handle.view.focus();
  window.__editor = { handle, ytext, text: () => ytext.toString() };
  root.dataset.ready = "true";
}
