import { describe, expect, it, vi } from "vitest";
import { parseTable } from "../table/table";
import { createPrintRoot, PRINT_ROOT_CLASS, renderPrintContent } from "./print";

describe("renderPrintContent", () => {
  it("本文は記号・空の行・行の頭の空白・タブをそのまま 1 つの pre に入れる（EDIT-016・EDIT-018）", () => {
    const text = "# 見出し\n\n  **強調**\n\tタブ\n";
    const element = renderPrintContent({ kind: "text", text });
    expect(element.tagName).toBe("PRE");
    expect(element.className).toBe("print-text");
    expect(element.textContent).toBe(text);
    expect(element.childElementCount).toBe(0);
  });

  it("200 行の本文は、見えているかに依らず全部の行を入れる（EDIT-018）", () => {
    const text = `${"あ".repeat(300)}\n${Array.from({ length: 200 }, (_, i) => `${i + 1}`).join("\n")}\n`;
    const element = renderPrintContent({ kind: "text", text });
    expect(element.textContent?.split("\n").length).toBe(202);
  });

  it("プレビューは欄の出ている子だけを写し、欄の要素は動かさない（EDIT-019）", () => {
    const pane = document.createElement("div");
    const message = document.createElement("div");
    message.className = "preview-message";
    message.textContent = "描いています";
    message.hidden = true;
    const content = document.createElement("div");
    content.className = "preview-content";
    content.innerHTML = "<h1>見出し</h1><p><strong>強調</strong></p>";
    pane.append(message, content);

    const element = renderPrintContent({ kind: "preview", pane });
    expect(element.className).toBe("print-preview");
    expect(element.querySelector(".preview-message")).toBeNull();
    expect(element.querySelector(".preview-content h1")?.textContent).toBe("見出し");
    expect(element.querySelector(".preview-content")).not.toBe(content);
    expect(pane.contains(content)).toBe(true);
  });

  it("表は全部の行と列を td にし、短い行を空のセルで埋め、値の改行を保つ（EDIT-020）", () => {
    const table = parseTable('名前,メモ,数\nりんご,"赤い\n果物"\nみかん\n', ",");
    const element = renderPrintContent({ kind: "table", table });
    expect(element.tagName).toBe("TABLE");
    expect(element.className).toBe("print-table");
    const rows = [...element.querySelectorAll("tr")].map((row) =>
      [...row.querySelectorAll("td")].map((cell) => cell.textContent),
    );
    expect(rows).toEqual([
      ["名前", "メモ", "数"],
      ["りんご", "赤い\n果物", ""],
      ["みかん", "", ""],
    ]);
    expect(element.querySelector("th")).toBeNull();
  });
});

describe("createPrintRoot", () => {
  it("中身を入れ替え、空にできる", () => {
    const root = createPrintRoot();
    expect(root.element.classList.contains(PRINT_ROOT_CLASS)).toBe(true);
    expect(root.element.getAttribute("aria-hidden")).toBe("true");
    root.show({ kind: "text", text: "一" });
    root.show({ kind: "text", text: "二" });
    expect(root.element.textContent).toBe("二");
    root.clear();
    expect(root.element.childElementCount).toBe(0);
  });

  it("描き直すものがなければすぐに、プレビューの図を描き直すなら描き終えてから ready を呼ぶ（EDIT-022）", async () => {
    const root = createPrintRoot();
    const ready = vi.fn();
    root.show({ kind: "text", text: "一" }, ready);
    expect(ready).toHaveBeenCalledTimes(1);

    const pane = document.createElement("div");
    pane.innerHTML = '<div class="preview-content"><div class="preview-diagram">暗い図</div></div>';
    let finish = () => {};
    const paintDiagrams = vi.fn(
      (copy: ParentNode) =>
        new Promise<void>((resolve) => {
          finish = () => {
            copy.querySelector(".preview-diagram")!.textContent = "明るい図";
            resolve();
          };
        }),
    );
    const previewReady = vi.fn();
    root.show({ kind: "preview", pane, paintDiagrams }, previewReady);
    expect(paintDiagrams).toHaveBeenCalledWith(root.element.firstElementChild);
    expect(root.element.textContent).toBe("暗い図");
    await Promise.resolve();
    expect(previewReady).not.toHaveBeenCalled();
    finish();
    await vi.waitFor(() => expect(previewReady).toHaveBeenCalledTimes(1));
    expect(root.element.textContent).toBe("明るい図");
    expect(pane.textContent).toBe("暗い図");

    // 描き終える前に入れ替え直したら、前の ready は呼ばない。
    const stale = vi.fn();
    root.show({ kind: "preview", pane, paintDiagrams }, stale);
    const next = vi.fn();
    root.show({ kind: "text", text: "二" }, next);
    finish();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(stale).not.toHaveBeenCalled();
    expect(next).toHaveBeenCalledTimes(1);
  });
});
