import { describe, expect, it } from "vitest";
import {
  atEnd,
  atStart,
  type BlockPosition,
  createEchoGuard,
  createFollower,
  lineForPosition,
  positionForLine,
} from "./scroll-sync";

const block = (start: number, end: number, top: number, bottom: number): BlockPosition => ({
  start,
  end,
  top,
  bottom,
});

// 見出し（0 行目）、空の行、3 行の段落（2〜4 行目）、空の行、2 つの項目のリスト（6〜9 行目）、空の行が 2 つ。
const blocks = [
  block(0, 1, 0, 30),
  block(2, 5, 40, 100),
  block(6, 10, 120, 200),
  block(6, 8, 120, 160),
  block(8, 10, 160, 200),
];
const extent = { lines: 12, height: 260 };

describe("positionForLine", () => {
  it("行を含む要素の中は、要素の上端から下端までを範囲の行数で割って補間する", () => {
    expect(positionForLine(blocks, 0, extent)).toBe(0);
    expect(positionForLine(blocks, 0.5, extent)).toBe(15);
    expect(positionForLine(blocks, 2, extent)).toBe(40);
    expect(positionForLine(blocks, 3.5, extent)).toBe(70);
  });

  it("入れ子の要素は、いちばん内側の要素の中で補間する", () => {
    expect(positionForLine(blocks, 7, extent)).toBe(140);
    expect(positionForLine(blocks, 9, extent)).toBe(180);
  });

  it("含む要素がなければ、前の要素の下端と次の要素の上端の間を補間する", () => {
    expect(positionForLine(blocks, 1, extent)).toBe(30);
    expect(positionForLine(blocks, 1.5, extent)).toBe(35);
    expect(positionForLine(blocks, 5.5, extent)).toBe(110);
  });

  it("前の要素がなければ欄の先頭、次の要素がなければ欄の末尾を端にする", () => {
    expect(positionForLine([block(2, 3, 50, 70)], 1, extent)).toBe(25);
    expect(positionForLine(blocks, 10, extent)).toBe(200);
    expect(positionForLine(blocks, 11, extent)).toBe(230);
    expect(positionForLine(blocks, 12, extent)).toBe(260);
    expect(positionForLine(blocks, 50, extent)).toBe(260);
    expect(positionForLine([], 6, extent)).toBe(130);
  });

  it("要素の中の要素の間は、その要素の中で前後の要素の間を補間する", () => {
    const quote = [block(0, 4, 0, 100), block(0, 2, 10, 50), block(3, 4, 70, 90)];
    expect(positionForLine(quote, 0.5, extent)).toBe(20);
    expect(positionForLine(quote, 2.5, extent)).toBe(60);
  });
});

describe("lineForPosition", () => {
  it("位置を含む要素の中は、要素の範囲の行で補間する", () => {
    expect(lineForPosition(blocks, 0, extent)).toBe(0);
    expect(lineForPosition(blocks, 15, extent)).toBe(0.5);
    expect(lineForPosition(blocks, 70, extent)).toBe(3.5);
    expect(lineForPosition(blocks, 140, extent)).toBe(7);
    expect(lineForPosition(blocks, 180, extent)).toBe(9);
  });

  it("要素の間は、前の要素の終わりの行と次の要素の始まりの行の間を補間する", () => {
    expect(lineForPosition(blocks, 35, extent)).toBe(1.5);
    expect(lineForPosition(blocks, 110, extent)).toBe(5.5);
  });

  it("先頭の要素の前と末尾の要素の後ろは、欄の先頭と末尾を端にする", () => {
    expect(lineForPosition([block(2, 3, 50, 70)], 25, extent)).toBe(1);
    expect(lineForPosition(blocks, 230, extent)).toBe(11);
    expect(lineForPosition(blocks, 260, extent)).toBe(12);
    expect(lineForPosition(blocks, 999, extent)).toBe(12);
  });

  it("要素の中の要素の間は、その要素の中で前後の要素の間を補間する", () => {
    const quote = [block(0, 4, 0, 100), block(0, 2, 10, 50), block(3, 4, 70, 90)];
    expect(lineForPosition(quote, 30, extent)).toBe(1);
    expect(lineForPosition(quote, 60, extent)).toBe(2.5);
    expect(lineForPosition(quote, 5, extent)).toBe(0);
  });

  it("行番号から求めた位置を戻すと、元の行番号になる", () => {
    for (const line of [0, 0.25, 1.5, 3, 4.75, 5.5, 7.2, 9.9, 10.5, 11.5]) {
      expect(lineForPosition(blocks, positionForLine(blocks, line, extent), extent)).toBeCloseTo(
        line,
      );
    }
  });
});

describe("atStart・atEnd", () => {
  const scroller = (scrollTop: number, scrollHeight: number, clientHeight: number) =>
    ({ scrollTop, scrollHeight, clientHeight }) as Element;

  it("先頭と末尾を見分ける。中身が欄より短ければ先頭とする", () => {
    expect(atStart(scroller(0, 1000, 300))).toBe(true);
    expect(atEnd(scroller(0, 1000, 300))).toBe(false);
    expect(atStart(scroller(700, 1000, 300))).toBe(false);
    expect(atEnd(scroller(700, 1000, 300))).toBe(true);
    expect(atEnd(scroller(400, 1000, 300))).toBe(false);
    expect(atEnd(scroller(0, 200, 300))).toBe(false);
  });
});

describe("createEchoGuard", () => {
  it("動かした要素の知らせは次の描画のフレームまでと、動かした位置のままの間だけ見送る", () => {
    const frames: (() => void)[] = [];
    const guard = createEchoGuard((callback) => frames.push(callback));
    const el = { scrollTop: 100 } as Element;
    const other = { scrollTop: 0 } as Element;
    expect(guard.isEcho(el)).toBe(false);

    guard.mark(el);
    expect(guard.isEcho(other)).toBe(false);
    expect(guard.isEcho(el)).toBe(true);
    (el as { scrollTop: number }).scrollTop = 120;
    expect(guard.isEcho(el)).toBe(true);
    frames.splice(0).forEach((f) => f());
    (el as { scrollTop: number }).scrollTop = 100;
    expect(guard.isEcho(el)).toBe(true);
    (el as { scrollTop: number }).scrollTop = 130;
    expect(guard.isEcho(el)).toBe(false);
    (el as { scrollTop: number }).scrollTop = 100;
    expect(guard.isEcho(el)).toBe(false);
  });
});

describe("createFollower", () => {
  const setup = () => {
    const frames: (() => void)[] = [];
    const el = document.createElement("div");
    const follower = createFollower(el, (callback) => frames.push(callback), {
      stableFrames: 2,
      maxFrames: 5,
    });
    const runFrame = () => frames.splice(0).forEach((f) => f());
    const apply = () => {
      el.scrollTop = 100;
    };
    return { el, follower, runFrame, apply };
  };

  it("見張っている間の知らせは動かした先に動かし直し、位置が続けて変わらなくなったらやめる", () => {
    const { el, follower, runFrame, apply } = setup();
    expect(follower.onScroll()).toBe(false);
    follower.start(apply);
    apply();
    expect(follower.active).toBe(true);
    el.scrollTop = 140;
    expect(follower.onScroll()).toBe(true);
    expect(el.scrollTop).toBe(100);
    runFrame();
    runFrame();
    expect(follower.active).toBe(true);
    runFrame();
    expect(follower.active).toBe(false);
    expect(follower.onScroll()).toBe(false);
  });

  it("位置が変わり続けても、決めたフレームの数でやめる", () => {
    const { el, follower, runFrame, apply } = setup();
    follower.start(apply);
    for (let i = 0; i < 4; i++) {
      el.scrollTop = i % 2 ? 0 : 50;
      runFrame();
      expect(follower.active).toBe(true);
    }
    runFrame();
    expect(follower.active).toBe(false);
  });

  it("人が操作したらやめる。外したあとは操作で止まらない", () => {
    const { el, follower, apply } = setup();
    follower.start(apply);
    el.dispatchEvent(new Event("wheel"));
    expect(follower.active).toBe(false);
    follower.start(apply);
    el.dispatchEvent(new Event("keydown"));
    expect(follower.active).toBe(false);
    follower.start(apply);
    follower.dispose();
    expect(follower.active).toBe(false);
  });
});
