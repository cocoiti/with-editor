import { describe, expect, it, vi } from "vitest";
import { fakeTimers } from "../document/test-support";
import { createRenderScheduler, RENDER_DEBOUNCE_MS, RENDER_MAX_WAIT_MS } from "./schedule";

describe("createRenderScheduler", () => {
  it("最後の変更から 100ms たったら 1 回だけ描き直す", async () => {
    const timers = fakeTimers();
    const render = vi.fn();
    const scheduler = createRenderScheduler(render, timers.setTimer);

    scheduler.change();
    await timers.advance(50);
    scheduler.change();
    await timers.advance(RENDER_DEBOUNCE_MS - 1);
    expect(render).not.toHaveBeenCalled();
    await timers.advance(1);
    expect(render).toHaveBeenCalledTimes(1);
    await timers.advance(RENDER_MAX_WAIT_MS);
    expect(render).toHaveBeenCalledTimes(1);
    expect(scheduler.pending).toBe(false);
  });

  it("100ms の間が空かずに変更が続いても、300ms たったら描き直す", async () => {
    const timers = fakeTimers();
    const render = vi.fn();
    const scheduler = createRenderScheduler(render, timers.setTimer);

    for (let t = 0; t < RENDER_MAX_WAIT_MS; t += 50) {
      scheduler.change();
      await timers.advance(50);
    }
    expect(render).toHaveBeenCalledTimes(1);
    for (let t = 0; t < RENDER_MAX_WAIT_MS; t += 50) {
      scheduler.change();
      await timers.advance(50);
    }
    expect(render).toHaveBeenCalledTimes(2);
  });

  it("やめたら、待っていた描き直しはしない", async () => {
    const timers = fakeTimers();
    const render = vi.fn();
    const scheduler = createRenderScheduler(render, timers.setTimer);

    scheduler.change();
    scheduler.cancel();
    await timers.advance(RENDER_MAX_WAIT_MS);
    expect(render).not.toHaveBeenCalled();
  });
});
