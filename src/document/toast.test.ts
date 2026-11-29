import { describe, expect, it } from "vitest";
import { fakeTimers } from "./test-support";
import { createToast, NOTICE_FADE_MS } from "./toast";

/** 出ていて、消えかけてもいない。 */
const visible = (element: HTMLElement) => !element.hidden && element.dataset.leaving === undefined;

describe("createToast", () => {
  it("出した文を決めた時間だけ出し、200 ms かけて消す（APP-107）", async () => {
    const timers = fakeTimers();
    const toast = createToast({ setTimer: timers.setTimer, reducedMotion: () => false });
    expect(toast.element.hidden).toBe(true);
    expect(toast.element.getAttribute("role")).toBe("status");

    toast.show("取り込みました", 3000);
    expect(visible(toast.element)).toBe(true);
    expect(toast.element.textContent).toBe("取り込みました");

    await timers.advance(2999);
    expect(visible(toast.element)).toBe(true);
    await timers.advance(1);
    // 3 秒たったら消えるフェードを始め、200 ms たったら隠す。
    expect(toast.element.hidden).toBe(false);
    expect(toast.element.dataset.leaving).toBe("true");
    await timers.advance(NOTICE_FADE_MS);
    expect(toast.element.hidden).toBe(true);
    expect(toast.element.dataset.leaving).toBeUndefined();
  });

  it("視差効果を減らす設定では、3 秒たったらすぐに消す（APP-107）", async () => {
    const timers = fakeTimers();
    const toast = createToast({ setTimer: timers.setTimer, reducedMotion: () => true });

    toast.show("取り込みました", 3000);
    await timers.advance(2999);
    expect(visible(toast.element)).toBe(true);
    await timers.advance(1);
    expect(toast.element.hidden).toBe(true);
    expect(toast.element.dataset.leaving).toBeUndefined();
  });

  it("出ている間にまた出したら、そこから出し直す", async () => {
    const timers = fakeTimers();
    const toast = createToast({ setTimer: timers.setTimer, reducedMotion: () => true });

    toast.show("一回目", 3000);
    await timers.advance(2000);
    toast.show("二回目", 3000);
    await timers.advance(1000);
    expect(visible(toast.element)).toBe(true);
    expect(toast.element.textContent).toBe("二回目");

    await timers.advance(2000);
    expect(toast.element.hidden).toBe(true);
  });

  it("消えかけているときにまた出したら、消すのをやめて出し直す", async () => {
    const timers = fakeTimers();
    const toast = createToast({ setTimer: timers.setTimer, reducedMotion: () => false });

    toast.show("一回目", 3000);
    await timers.advance(3000 + NOTICE_FADE_MS / 2);
    toast.show("二回目", 3000);
    expect(visible(toast.element)).toBe(true);
    await timers.advance(NOTICE_FADE_MS);
    expect(visible(toast.element)).toBe(true);
  });

  it("同じ文を続けて出しても読まれるよう、出すたびに中身の要素を作り直す（APP-106）", () => {
    const toast = createToast({ setTimer: () => {}, reducedMotion: () => true });

    toast.show("同じ文", 3000);
    const first = toast.element.firstChild;
    toast.show("同じ文", 3000);
    expect(toast.element.firstChild).not.toBe(first);
    expect(toast.element.textContent).toBe("同じ文");
  });

  it("ポインタを置いている間は消さず、離してから決めた時間がたったら消す（FILE-247）", async () => {
    const timers = fakeTimers();
    const toast = createToast({ setTimer: timers.setTimer, reducedMotion: () => true });

    toast.show("取り込みました", 3000);
    await timers.advance(1000);
    toast.element.dispatchEvent(new Event("pointerenter"));
    await timers.advance(5000);
    expect(visible(toast.element)).toBe(true);

    toast.element.dispatchEvent(new Event("pointerleave"));
    await timers.advance(2900);
    expect(visible(toast.element)).toBe(true);
    await timers.advance(100);
    expect(toast.element.hidden).toBe(true);
  });

  it("消えかけているときにポインタを置いたら、出したままにする", async () => {
    const timers = fakeTimers();
    const toast = createToast({ setTimer: timers.setTimer, reducedMotion: () => false });

    toast.show("取り込みました", 3000);
    await timers.advance(3000);
    expect(toast.element.dataset.leaving).toBe("true");
    toast.element.dispatchEvent(new Event("pointerenter"));
    await timers.advance(NOTICE_FADE_MS * 10);
    expect(visible(toast.element)).toBe(true);

    toast.element.dispatchEvent(new Event("pointerleave"));
    await timers.advance(3000);
    await timers.advance(NOTICE_FADE_MS);
    expect(toast.element.hidden).toBe(true);
  });
});
