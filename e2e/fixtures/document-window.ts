import "../../src/app/style.css";
import { type DocumentWindow, mountDocumentWindow } from "../../src/document/window";

/**
 * 画面の受け入れテスト用の入口（/e2e/fixtures/document-window.html。本番のビルドには入らない）。
 * 本番の入口（index.html）と同じ #app に文書のウィンドウを作り、テストから枠（帯の欄・エディタ・右の欄・
 * 下端の欄）を触れるように window.__documentWindow に置く。本体との同期は e2e/support/fake-canonical.ts で模す。
 */
declare global {
  interface Window {
    __documentWindow?: DocumentWindow;
  }
}

const root = document.getElementById("app");
if (root) {
  // 本番の入口で文書のウィンドウ（ラベル window-1）の #app に付く印と同じものを付ける。
  root.dataset.window = "window-1";
  root.dataset.kind = "document";
  void mountDocumentWindow(root).then((documentWindow) => {
    window.__documentWindow = documentWindow;
    root.dataset.ready = "true";
  });
}
