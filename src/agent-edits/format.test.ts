import { describe, expect, it } from "vitest";
import { formatTime, rowText, summarize, tooltipTitle } from "./format";

describe("formatTime", () => {
  it("ローカルの時刻を 2 桁にゼロで詰めた 24 時間制の HH:MM にする", () => {
    expect(formatTime(new Date(2026, 10, 28, 9, 5))).toBe("09:05");
    expect(formatTime(new Date(2026, 10, 28, 23, 59))).toBe("23:59");
    expect(formatTime(new Date(2026, 10, 28, 0, 0))).toBe("00:00");
  });
});

describe("summarize", () => {
  it("1 行目だけを出し、30 文字を超えたら 30 文字と … にする", () => {
    expect(summarize("短い文\n2 行目")).toBe("短い文");
    expect(summarize("あ".repeat(30))).toBe("あ".repeat(30));
    expect(summarize("あ".repeat(31))).toBe(`${"あ".repeat(30)}…`);
    expect(summarize(`${"🎉".repeat(31)}\n次`)).toBe(`${"🎉".repeat(30)}…`);
  });
});

describe("rowText", () => {
  it("入れたテキストがあればその 1 行目、消しただけなら（削除）と消したテキスト", () => {
    expect(rowText({ insertedText: "追加の文\n二", deletedText: "" })).toBe("追加の文");
    expect(rowText({ insertedText: "", deletedText: "消す文" })).toBe("（削除）消す文");
    expect(rowText({ insertedText: "", deletedText: "い".repeat(40) })).toBe(
      `（削除）${"い".repeat(30)}…`,
    );
  });
});

describe("tooltipTitle", () => {
  it("名前・時刻・ツール名を · でつなぐ", () => {
    expect(
      tooltipTitle({
        agentName: "claude-code",
        at: new Date(2026, 10, 28, 9, 5),
        tool: "insert_text",
      }),
    ).toBe("claude-code · 09:05 · insert_text");
  });

  it("アプリの外の編集はツール名に ファイルの変更 を出す（AGENT-036）", () => {
    expect(
      tooltipTitle({
        agentName: "アプリの外",
        at: new Date(2026, 10, 28, 9, 5),
        tool: "ファイルの変更",
      }),
    ).toBe("アプリの外 · 09:05 · ファイルの変更");
  });
});
