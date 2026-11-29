import { invoke } from "@tauri-apps/api/core";
import { type Table, tableValues } from "../table/table";

/**
 * 「プリント…」を選んだら、本体が文書を送り切ってから前にある文書のウィンドウに送るイベント（src-tauri/src/print.rs の
 * `MENU_PRINT`）。中身は `{ documentId }`。
 */
export const MENU_PRINT = "menu-print";

/** 印刷の中身を整えたあと、ウィンドウの WebView を macOS のプリントのダイアログで印刷するよう本体に頼むコマンド。 */
export const WINDOW_PRINT = "window_print";

/** 印刷の中身を入れる要素のクラス。`@media print` では、文書のウィンドウの中でこれだけを出す（src/app/style.css）。 */
export const PRINT_ROOT_CLASS = "print-root";

/**
 * 印刷する中身（docs/spec/editor.md の「プリント」）。タブの今の出し方で決める。
 * - `text`: 本文全体をソースのまま
 * - `preview`: 「プレビューだけ」のプレビューの欄の中身
 * - `table`: 表で表示している表のすべての行と列
 */
export type PrintSource =
  | { kind: "text"; text: string }
  | { kind: "preview"; pane: HTMLElement }
  | { kind: "table"; table: Table };

/** 本文をソースのまま出す。行番号・ハイライトは付けず、折り返しと空白は CSS（`.print-text`）で決める。 */
function renderText(text: string): HTMLElement {
  const pre = document.createElement("pre");
  pre.className = "print-text";
  pre.textContent = text;
  return pre;
}

/**
 * プレビューの欄のいま出ている子（描いた内容か、まだ描けていない・描けないときの文言）を写す。描いた図と画像は
 * そのまま写る。
 */
function renderPreview(pane: HTMLElement): HTMLElement {
  const wrapper = document.createElement("div");
  wrapper.className = "print-preview";
  for (const child of pane.children) {
    if (child instanceof HTMLElement && child.hidden) continue;
    wrapper.append(child.cloneNode(true));
  }
  return wrapper;
}

/**
 * 表のすべての行と列を罫線のある表にする。行の番号・列の見出し・足すための行と列は付けない。短い行は空のセルで
 * 埋める。値の中の改行は改行のまま入れ、CSS（`.print-table`）で改行として出す。
 */
function renderTable(table: Table): HTMLElement {
  const element = document.createElement("table");
  element.className = "print-table";
  const body = document.createElement("tbody");
  for (const values of tableValues(table)) {
    const row = document.createElement("tr");
    for (let column = 0; column < table.columnCount; column += 1) {
      const cell = document.createElement("td");
      cell.textContent = values[column] ?? "";
      row.append(cell);
    }
    body.append(row);
  }
  element.append(body);
  return element;
}

/** 印刷する中身の要素を作る。 */
export function renderPrintContent(source: PrintSource): HTMLElement {
  switch (source.kind) {
    case "text":
      return renderText(source.text);
    case "preview":
      return renderPreview(source.pane);
    case "table":
      return renderTable(source.table);
  }
}

export interface PrintRoot {
  /** 文書のウィンドウの中に置く要素。画面では隠し、`@media print` でだけ出す。 */
  readonly element: HTMLElement;
  /** 中身を `source` に入れ替える。 */
  show(source: PrintSource): void;
  /** 中身を空にする。 */
  clear(): void;
}

/**
 * 印刷の中身を入れる要素を作る。エディタ（CodeMirror）は見えている行しか描かないので、エディタの DOM ではなく、
 * 印刷するたびにここへ中身を作り直して印刷する（docs/adr/2026-11-29-print-via-webview.md）。
 */
export function createPrintRoot(): PrintRoot {
  const element = document.createElement("div");
  element.className = PRINT_ROOT_CLASS;
  element.setAttribute("aria-hidden", "true");
  return {
    element,
    show(source) {
      element.replaceChildren(renderPrintContent(source));
    },
    clear() {
      element.replaceChildren();
    },
  };
}

/** このウィンドウを macOS のプリントのダイアログで印刷するよう本体に頼む。ダイアログを出したら解決する。 */
export async function tauriPrintWindow(): Promise<void> {
  await invoke(WINDOW_PRINT);
}
