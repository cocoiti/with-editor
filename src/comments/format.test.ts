import { describe, expect, it } from "vitest";
import {
  canSubmit,
  cardLabel,
  counterText,
  quoteLine,
  resolvedHeading,
  sendErrorText,
  threadNumber,
} from "./format";

describe("コメントの文言", () => {
  it("前後の空白を除いて空なら付けず、5000 文字を超えても付けない（COMMENT-026）", () => {
    expect(canSubmit(" \n\t ")).toBe(false);
    expect(canSubmit(" 直して ")).toBe(true);
    expect(canSubmit("あ".repeat(5000))).toBe(true);
    expect(canSubmit("あ".repeat(5001))).toBe(false);
  });

  it("4500 文字を超えたら文字の数を出す（COMMENT-026）", () => {
    expect(counterText("あ".repeat(4500))).toBeNull();
    expect(counterText("あ".repeat(4501))).toBe("4501 / 5000");
    expect(counterText(`  ${"😀".repeat(5001)}\n`)).toBe("5001 / 5000");
  });

  it("札の範囲の文字は 1 行目の 40 文字まで", () => {
    expect(quoteLine("古い文\n次の行")).toBe("古い文");
    expect(quoteLine("あ".repeat(40))).toBe("あ".repeat(40));
    expect(quoteLine("😀".repeat(41))).toBe(`${"😀".repeat(40)}…`);
  });

  it("札の読み上げの名前に範囲の文字・コメントの数・状態を含める（COMMENT-029）", () => {
    const thread = { quotedText: "古い文", state: "open" as const, comments: [1, 2] };
    expect(cardLabel(thread, false)).toBe("古い文、コメント 2 件、未解決");
    expect(cardLabel(thread, true)).toBe("古い文、コメント 2 件、範囲がなくなりました");
    expect(cardLabel({ ...thread, state: "resolved" }, false)).toBe(
      "古い文、コメント 2 件、解決済み",
    );
  });

  it("見出しと送れなかったときの文", () => {
    expect(resolvedHeading(1)).toBe("解決済み（1）");
    expect(sendErrorText("切れました")).toBe("送れませんでした: 切れました");
    expect(threadNumber("thread-12")).toBe(12);
  });
});
