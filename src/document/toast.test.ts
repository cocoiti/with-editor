import { describe, expect, it } from "vitest";
import { fakeTimers } from "./test-support";
import { createToast } from "./toast";

describe("createToast", () => {
  it("出した文を決めた時間だけ出して消す", async () => {
    const timers = fakeTimers();
    const toast = createToast(timers.setTimer);
    expect(toast.element.hidden).toBe(true);

    toast.show("取り込みました", 3000);
    expect(toast.element.hidden).toBe(false);
    expect(toast.element.textContent).toBe("取り込みました");

    await timers.advance(2999);
    expect(toast.element.hidden).toBe(false);
    await timers.advance(1);
    expect(toast.element.hidden).toBe(true);
  });

  it("出ている間にまた出したら、そこから出し直す", async () => {
    const timers = fakeTimers();
    const toast = createToast(timers.setTimer);

    toast.show("一回目", 3000);
    await timers.advance(2000);
    toast.show("二回目", 3000);
    await timers.advance(1000);
    expect(toast.element.hidden).toBe(false);
    expect(toast.element.textContent).toBe("二回目");

    await timers.advance(2000);
    expect(toast.element.hidden).toBe(true);
  });
});
