import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  COPIED_LABEL,
  COPY_FAILED_LABEL,
  COPY_FEEDBACK_MS,
  COPY_LABEL,
  createCopyButton,
} from "./copy-button";

/** クリックの処理（クリップボードへの書き込みを待つ）を、時間を進めずに済ませる。 */
const flush = () => vi.advanceTimersByTimeAsync(0);

describe("createCopyButton", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("押すと値をそのまま書き、2 秒だけ「コピーしました」にして「コピー」に戻す", async () => {
    const writeText = vi.fn(async () => {});
    const button = createCopyButton(() => "http://127.0.0.1:39217/mcp", writeText);
    expect(button.textContent).toBe(COPY_LABEL);

    button.click();
    await flush();
    expect(button.textContent).toBe(COPIED_LABEL);
    expect(writeText).toHaveBeenCalledWith("http://127.0.0.1:39217/mcp");

    vi.advanceTimersByTime(COPY_FEEDBACK_MS - 1);
    expect(button.textContent).toBe(COPIED_LABEL);
    vi.advanceTimersByTime(1);
    expect(button.textContent).toBe(COPY_LABEL);
  });

  it("書けないときは 2 秒だけ「コピーできません」にする", async () => {
    const button = createCopyButton(
      () => "x",
      async () => {
        throw new Error("denied");
      },
    );

    button.click();
    await flush();
    expect(button.textContent).toBe(COPY_FAILED_LABEL);
    vi.advanceTimersByTime(COPY_FEEDBACK_MS);
    expect(button.textContent).toBe(COPY_LABEL);
  });

  it("2 秒の間にもう一度押すと、そこから 2 秒出す", async () => {
    const button = createCopyButton(
      () => "x",
      async () => {},
    );

    button.click();
    await flush();
    expect(button.textContent).toBe(COPIED_LABEL);
    vi.advanceTimersByTime(1500);
    button.click();
    await flush();
    vi.advanceTimersByTime(1500);
    expect(button.textContent).toBe(COPIED_LABEL);
    vi.advanceTimersByTime(500);
    expect(button.textContent).toBe(COPY_LABEL);
  });

  it("navigator.clipboard がないときの既定の書き込みは失敗する", async () => {
    const original = Object.getOwnPropertyDescriptor(navigator, "clipboard");
    Object.defineProperty(navigator, "clipboard", { value: undefined, configurable: true });
    try {
      const button = createCopyButton(() => "x");
      button.click();
      await flush();
      expect(button.textContent).toBe(COPY_FAILED_LABEL);
    } finally {
      if (original) Object.defineProperty(navigator, "clipboard", original);
      else delete (navigator as { clipboard?: unknown }).clipboard;
    }
  });
});
