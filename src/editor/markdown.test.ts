import { describe, expect, it } from "vitest";
import { LINK_COLOR, LIST_MARK_COLOR, isMarkdownDocument, isMarkdownFileName } from "./markdown";

describe("isMarkdownFileName", () => {
  it.each(["a.md", "A.MD", "b.markdown", "x.Markdown", "dir.name/c.md"])(
    "%s は Markdown として扱う",
    (name) => {
      expect(isMarkdownFileName(name)).toBe(true);
    },
  );

  it.each(["c.txt", "a.md.txt", "md", "a.mdx", "notes", "a.json", "Makefile", ".env"])(
    "%s は Markdown として扱わない",
    (name) => {
      expect(isMarkdownFileName(name)).toBe(false);
    },
  );
});

describe("isMarkdownDocument", () => {
  it("名称未設定の文書は拡張子がなくても Markdown として扱う（EDIT-034）", () => {
    expect(isMarkdownDocument("名称未設定", true)).toBe(true);
    expect(isMarkdownDocument("名称未設定 2", true)).toBe(true);
  });

  it("ファイルのある文書は拡張子で決める", () => {
    expect(isMarkdownDocument("n.md")).toBe(true);
    expect(isMarkdownDocument("n.txt")).toBe(false);
    expect(isMarkdownDocument("名称未設定", false)).toBe(false);
  });
});

describe("Markdown の色（docs/spec/editor.md の「色」）", () => {
  it("リンクとリストの印は画面の色の変数を使う", () => {
    expect(LINK_COLOR).toBe("var(--link)");
    expect(LIST_MARK_COLOR).toBe("var(--secondary-label)");
  });
});
