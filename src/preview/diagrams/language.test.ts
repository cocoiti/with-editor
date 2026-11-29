import { describe, expect, it } from "vitest";
import { DIAGRAM_FAILED_MESSAGE, errorSummary, fenceLanguage, MAX_ERROR_LENGTH } from "./language";

describe("fenceLanguage", () => {
  it("情報の文字列の最初の語を小文字にする", () => {
    expect(fenceLanguage("mermaid")).toBe("mermaid");
    expect(fenceLanguage("  MERMAID title=x")).toBe("mermaid");
    expect(fenceLanguage("PUML")).toBe("puml");
    expect(fenceLanguage("")).toBe("");
    expect(fenceLanguage("   ")).toBe("");
  });
});

describe("errorSummary", () => {
  it("失敗の理由の文の 1 行目だけにする", () => {
    expect(errorSummary("Parse error on line 2:\n...A-->\n-----^")).toBe("Parse error on line 2:");
    expect(errorSummary("\n  a\r\nb")).toBe("a");
  });

  it("300 文字を超えたら 300 文字目までに … を付ける", () => {
    expect(errorSummary("あ".repeat(MAX_ERROR_LENGTH))).toBe("あ".repeat(300));
    expect(errorSummary("あ".repeat(MAX_ERROR_LENGTH + 1))).toBe(`${"あ".repeat(300)}…`);
  });

  it("空なら「図を描けません」", () => {
    expect(errorSummary(" \n ")).toBe(DIAGRAM_FAILED_MESSAGE);
  });
});
