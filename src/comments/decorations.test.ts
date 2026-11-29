import { describe, expect, it } from "vitest";
import { commentSegments } from "./decorations";

describe("commentSegments", () => {
  it("重なる範囲を重ならない区間にし、選んでいるものが覆う区間を濃くする", () => {
    expect(
      commentSegments([
        { from: 0, to: 6, selected: false },
        { from: 3, to: 9, selected: true },
      ]),
    ).toEqual([
      { from: 0, to: 3, selected: false },
      { from: 3, to: 9, selected: true },
    ]);
  });

  it("離れた範囲は別の区間にし、隣り合う同じ濃さの区間はまとめる", () => {
    expect(
      commentSegments([
        { from: 0, to: 2, selected: false },
        { from: 2, to: 4, selected: false },
        { from: 6, to: 8, selected: false },
      ]),
    ).toEqual([
      { from: 0, to: 4, selected: false },
      { from: 6, to: 8, selected: false },
    ]);
  });
});
