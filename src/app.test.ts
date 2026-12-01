import { describe, expect, it } from "vitest";
import { mountApp } from "./app";
import { connectionInfo, fakeBackend, fakeEditorDisplayBackend } from "./app/test-support";
import { fakeChatBackend } from "./chat/test-support";
import { fakeSyncBackend, fakeTabsBackend } from "./document/test-support";

describe("mountApp", () => {
  it("ルートの要素を作り直して、準備ができた印を付ける", async () => {
    const root = document.createElement("div");
    root.append(document.createElement("p"));

    await mountApp(root, { label: "other", backend: fakeBackend().backend });

    expect(root.childElementCount).toBe(0);
    expect(root.dataset.ready).toBe("true");
  });

  it("文書のウィンドウは枠とエディタを出し、正本の内容が届いてから準備ができた印を付ける", async () => {
    const root = document.createElement("div");
    const sync = fakeSyncBackend("本文\n");
    const listen = async () => () => {};

    await mountApp(root, {
      label: "window-1",
      backend: fakeBackend().backend,
      documentWindow: {
        transport: () => sync.transport,
        listen,
        agentEdits: () => ({ connect: async () => ({ sessions: [], edits: [] }) }),
        tabs: fakeTabsBackend().backend,
      },
    });

    expect(root.dataset.kind).toBe("document");
    expect(root.dataset.ready).toBe("true");
    expect(root.querySelector(".document-editor .cm-content")!.textContent).toBe("本文");
    expect(root.querySelector('[role="tablist"] [role="tab"]')?.getAttribute("aria-label")).toBe(
      "a.md",
    );
    expect(root.querySelector(".connection-info")).toBeNull();
  });

  it("文書のウィンドウは、設定ファイルで出すことになっていればチャットの欄を右端に出す", async () => {
    const root = document.createElement("div");
    const sync = fakeSyncBackend("本文\n");

    await mountApp(root, {
      label: "window-1",
      backend: fakeBackend().backend,
      documentWindow: {
        transport: () => sync.transport,
        listen: async () => () => {},
        agentEdits: () => ({ connect: async () => ({ sessions: [], edits: [] }) }),
        tabs: fakeTabsBackend().backend,
        chat: fakeChatBackend({ panel: { open: true, width: 360 } }).backend,
      },
    });

    const panel = root.querySelector<HTMLElement>('[role="complementary"][aria-label="チャット"]');
    expect(panel?.parentElement?.className).toBe("document-window");
    expect(panel?.nextElementSibling?.className).toBe("document-status");
    expect(panel?.querySelector('[role="log"]')?.getAttribute("aria-label")).toBe("チャットの履歴");
    expect(panel?.querySelector("textarea")?.getAttribute("aria-label")).toBe("メッセージ");
  });

  it("チャットのウィンドウのラベル chat はもう画面を出さない", async () => {
    const root = document.createElement("div");
    await mountApp(root, { label: "chat", backend: fakeBackend().backend });

    expect(root.dataset.kind).toBeUndefined();
    expect(root.querySelector("textarea")).toBeNull();
  });

  it("開始ウィンドウは接続情報と、「ファイルを開く」「フォルダを開く」「新規作成」のボタンを出す", async () => {
    const root = document.createElement("div");
    const fake = fakeBackend();
    await mountApp(root, { label: "main", backend: fake.backend });

    expect(root.querySelector(".connection-info")).not.toBeNull();
    const buttons = [...root.querySelectorAll<HTMLButtonElement>(".start-actions button")];
    expect(buttons.map((b) => b.textContent)).toEqual([
      "ファイルを開く",
      "フォルダを開く",
      "新規作成",
    ]);
    buttons[0]!.click();
    buttons[1]!.click();
    buttons[2]!.click();
    expect(fake.fileDialogs).toEqual(["open", "folder", "new"]);
    expect(root.querySelector('[data-field="url"] .connection-value')!.textContent).toBe(
      "http://127.0.0.1:39217/mcp",
    );
  });

  it("開始ウィンドウは、ファイルをドラッグして入れている間だけドロップの枠の印を付ける（FILE-215）", async () => {
    const root = document.createElement("div");
    const fake = fakeBackend();
    await mountApp(root, { label: "main", backend: fake.backend });

    fake.dropTarget(true);
    expect(root.dataset.dropTarget).toBe("true");
    fake.dropTarget(false);
    expect(root.dataset.dropTarget).toBeUndefined();
  });

  it("MCP の接続情報のウィンドウは接続情報だけを出す", async () => {
    const root = document.createElement("div");
    await mountApp(root, { label: "connection", backend: fakeBackend().backend });

    expect(root.querySelector(".connection-info")).not.toBeNull();
    expect(root.querySelector(".start-actions")).toBeNull();
  });

  it("設定のウィンドウはポートの欄とトークンを出す", async () => {
    const root = document.createElement("div");
    await mountApp(root, { label: "settings", backend: fakeBackend().backend });

    expect(root.querySelector<HTMLInputElement>("#port-input")!.value).toBe("39217");
    expect(root.querySelector(".settings-token")!.textContent).toBe("a".repeat(64));
  });

  it("設定のウィンドウはエディタの今のフォントと大きさを出し、メニューで変わったら出し直す（APP-114）", async () => {
    const root = document.createElement("div");
    const display = fakeEditorDisplayBackend({
      editorFontFamily: "Hiragino Sans",
      editorFontSize: 20,
      lineWrapping: true,
    });
    await mountApp(root, {
      label: "settings",
      backend: fakeBackend().backend,
      editorDisplay: display.backend,
    });

    const font = root.querySelector<HTMLSelectElement>("#editor-font-family")!;
    const size = root.querySelector<HTMLInputElement>("#editor-font-size")!;
    expect(font.selectedOptions[0].textContent).toBe("ヒラギノ角ゴシック");
    expect(size.value).toBe("20");

    display.emit({ ...display.current(), editorFontSize: 21 });
    expect(size.value).toBe("21");
  });

  it("本体から変わったことを受け取ると、開いているウィンドウのすべてを出し直す", async () => {
    const fake = fakeBackend();
    const roots = ["main", "connection", "settings"].map((label) => {
      const root = document.createElement("div");
      return { label, root, mounted: mountApp(root, { label, backend: fake.backend }) };
    });
    await Promise.all(roots.map((r) => r.mounted));

    fake.emit(connectionInfo(40001, "e".repeat(64)));

    for (const { label, root } of roots) {
      if (label === "settings") {
        expect(root.querySelector(".settings-token")!.textContent).toBe("e".repeat(64));
      } else {
        expect(root.querySelector('[data-field="url"] .connection-value')!.textContent).toBe(
          "http://127.0.0.1:40001/mcp",
        );
        expect(root.querySelector('[data-field="command"] .connection-value')!.textContent).toBe(
          connectionInfo(40001, "e".repeat(64)).command,
        );
        expect(root.querySelector(".server-status")!.textContent).toBe(
          "待ち受け中（127.0.0.1:40001）",
        );
      }
    }
  });

  it("取っている間に届いた変更を、取った古い値で上書きしない", async () => {
    const fake = fakeBackend();
    const stale = connectionInfo();
    const backend = {
      ...fake.backend,
      connectionInfo: async () => {
        fake.emit(connectionInfo(40001));
        return stale;
      },
    };
    const root = document.createElement("div");
    await mountApp(root, { label: "main", backend });

    expect(root.querySelector('[data-field="url"] .connection-value')!.textContent).toBe(
      "http://127.0.0.1:40001/mcp",
    );
  });
});
