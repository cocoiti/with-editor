import { describe, expect, it } from "vitest";
import { isMarkdownFileName } from "./markdown";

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
