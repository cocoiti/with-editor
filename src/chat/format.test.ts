import { describe, expect, it } from "vitest";
import {
  authorName,
  canSend,
  contextText,
  counterText,
  countChars,
  formatDateTime,
  formatTime,
  messageNumber,
  receiptText,
} from "./format";
import { agentMessage, humanMessage, openDocument } from "./test-support";

describe("countChars", () => {
  it("CRLF を LF にし、前後の空白を除いたコードポイントで数える", () => {
    expect(countChars("\r\n  直して\r\n")).toBe(3);
    expect(countChars("a\r\nb")).toBe(3);
    expect(countChars("  \n\t ")).toBe(0);
    expect(countChars("😀")).toBe(1);
  });
});

describe("canSend・counterText", () => {
  it("空白だけ・10000 文字を超えるときは送れない", () => {
    expect(canSend(" \n ")).toBe(false);
    expect(canSend("見て")).toBe(true);
    expect(canSend("あ".repeat(10000))).toBe(true);
    expect(canSend("あ".repeat(10001))).toBe(false);
  });

  it("9000 文字を超えたら数を出す", () => {
    expect(counterText("あ".repeat(9000))).toBeNull();
    expect(counterText("あ".repeat(9001))).toBe("9001 / 10000");
    expect(counterText("あ".repeat(10001))).toBe("10001 / 10000");
  });
});

describe("時刻", () => {
  it("HH:MM と YYYY/MM/DD HH:MM:SS をローカルの時刻で出す", () => {
    const at = new Date(2026, 10, 29, 9, 5, 7);
    expect(formatTime(at)).toBe("09:05");
    expect(formatDateTime(at)).toBe("2026/11/29 09:05:07");
  });

  it("受け取りの行", () => {
    expect(receiptText(null)).toBe("未受け取り");
    const at = new Date(2026, 10, 29, 10, 16, 0);
    expect(receiptText(at.toISOString())).toBe("受け取り済み 10:16");
  });
});

describe("authorName", () => {
  it("人はあなた、エージェントは名前", () => {
    expect(authorName(humanMessage("x"))).toBe("あなた");
    expect(authorName(agentMessage("x", { name: "claude-code" }))).toBe("claude-code");
  });
});

describe("contextText", () => {
  const docs = ["a.md", "b.md", "c.md", "d.md", "e.md"].map((n) => openDocument(n));

  it("3 つまでは名前を並べ、選んでいた文書を付ける", () => {
    const message = humanMessage("見て", {
      openDocuments: docs.slice(0, 2),
      focusedDocumentId: docs[1].documentId,
    });
    expect(contextText(message)).toBe("開いていた文書: a.md、b.md（選んでいた文書: b.md）");
  });

  it("4 つ以上なら残りの数を出す", () => {
    const message = humanMessage("見て", {
      openDocuments: docs,
      focusedDocumentId: docs[4].documentId,
    });
    expect(contextText(message)).toBe(
      "開いていた文書: a.md、b.md、c.md ほか 2 件（選んでいた文書: e.md）",
    );
  });

  it("開いている文書がなかったときは なし", () => {
    expect(contextText(humanMessage("見て"))).toBe("開いていた文書: なし");
  });
});

describe("messageNumber", () => {
  it("msg-{番号} の番号", () => {
    expect(messageNumber("msg-12")).toBe(12);
    expect(messageNumber("x")).toBe(0);
  });
});
