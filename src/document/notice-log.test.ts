import { afterEach, describe, expect, it } from "vitest";
import {
  createNoticeLog,
  NOTICE_LOG_EMPTY,
  NOTICE_LOG_TOOLTIP,
  noticeLogLabel,
  noticeLogRow,
  type NoticeLog,
} from "./notice-log";

const logs: NoticeLog[] = [];

afterEach(() => {
  for (const log of logs.splice(0)) log.destroy();
  document.body.replaceChildren();
});

/** 1 回呼ぶたびに 1 分進む時計（9:00 から）。 */
function minuteClock() {
  let minute = 0;
  return () => new Date(2026, 10, 30, 9, minute++);
}

function setup() {
  const log = createNoticeLog({ now: minuteClock() });
  logs.push(log);
  document.body.append(log.button);
  return log;
}

const rows = (log: NoticeLog) =>
  [...(log.panel?.querySelectorAll('[role="listitem"]') ?? [])].map((row) => row.textContent);

describe("noticeLogLabel", () => {
  it("まだ見ていない数を括弧に書き、100 以上は 99+ にする（APP-104）", () => {
    expect(noticeLogLabel(0)).toBe("知らせ");
    expect(noticeLogLabel(2)).toBe("知らせ（2）");
    expect(noticeLogLabel(99)).toBe("知らせ（99）");
    expect(noticeLogLabel(100)).toBe("知らせ（99+）");
  });
});

describe("noticeLogRow", () => {
  it("時刻を HH:MM にし、ファイル名があれば文の前に書く（APP-101・APP-103）", () => {
    const at = new Date(2026, 10, 30, 9, 5);
    expect(noticeLogRow(at, "取り込みました", null)).toBe("09:05 取り込みました");
    expect(noticeLogRow(at, "取り込みました", "a.md")).toBe("09:05 a.md: 取り込みました");
  });
});

describe("createNoticeLog", () => {
  it("ボタンは button で、ツールチップを出し、閉じているときは aria-expanded=false", () => {
    const log = setup();
    expect(log.button.tagName).toBe("BUTTON");
    expect(log.button.textContent).toBe("知らせ");
    expect(log.button.title).toBe(NOTICE_LOG_TOOLTIP);
    expect(log.button.getAttribute("aria-expanded")).toBe("false");
  });

  it("押すと新しい順の一覧の枠を出してフォーカスを移し、まだ見ていない数を 0 にする（APP-101）", () => {
    const log = setup();
    log.add("一つ目", null);
    log.add("二つ目", null);
    expect(log.button.textContent).toBe("知らせ（2）");

    log.button.click();
    const panel = log.panel!;
    expect(panel.getAttribute("role")).toBe("dialog");
    expect(panel.getAttribute("aria-label")).toBe("知らせの一覧");
    expect(panel.querySelector('[role="list"]')).not.toBeNull();
    expect(rows(log)).toEqual(["09:01 二つ目", "09:00 一つ目"]);
    expect(document.activeElement).toBe(panel);
    expect(log.button.textContent).toBe("知らせ");
    expect(log.button.getAttribute("aria-expanded")).toBe("true");

    // 開いている間に出た知らせは、いちばん上に足し、数えない。
    log.add("三つ目", null);
    expect(rows(log)).toEqual(["09:02 三つ目", "09:01 二つ目", "09:00 一つ目"]);
    expect(log.button.textContent).toBe("知らせ");

    log.button.click();
    expect(log.panel).toBeNull();
    expect(log.button.getAttribute("aria-expanded")).toBe("false");
    expect(log.button.textContent).toBe("知らせ");
  });

  it("1 件もなければ「知らせはありません」を出し、開いている間に出たら一覧にする（APP-102）", () => {
    const log = setup();
    log.button.click();
    expect(log.panel?.textContent).toBe(NOTICE_LOG_EMPTY);
    log.add("一つ目", null);
    expect(rows(log)).toEqual(["09:00 一つ目"]);
  });

  it("Esc で閉じてボタンにフォーカスを戻し、枠の外を押したら閉じる（APP-102）", () => {
    const log = setup();
    const outside = document.createElement("div");
    document.body.append(outside);

    log.button.click();
    log.panel!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(log.panel).toBeNull();
    expect(document.activeElement).toBe(log.button);

    log.button.click();
    log.panel!.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    expect(log.panel).not.toBeNull();
    outside.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    expect(log.panel).toBeNull();
  });

  it("フォーカスが枠の外に移ったら閉じる", () => {
    const log = setup();
    const other = document.createElement("button");
    document.body.append(other);

    log.button.click();
    other.focus();
    expect(log.panel).toBeNull();
    expect(document.activeElement).toBe(other);
  });

  it("新しい方から 20 件だけを覚え、数は 20 を超えて数える（APP-104）", () => {
    const log = setup();
    for (let i = 1; i <= 21; i += 1) log.add(`知らせ ${i}`, null);
    expect(log.button.textContent).toBe("知らせ（21）");

    log.button.click();
    const list = rows(log);
    expect(list).toHaveLength(20);
    expect(list[0]).toBe("09:20 知らせ 21");
    expect(list.at(-1)).toBe("09:01 知らせ 2");

    log.add("知らせ 22", null);
    expect(rows(log)).toHaveLength(20);
    expect(rows(log).at(-1)).toBe("09:02 知らせ 3");

    log.close();
    for (let i = 0; i < 100; i += 1) log.add("もう一度", null);
    expect(log.button.textContent).toBe("知らせ（99+）");
  });

  it("枠はボタンの上に出し、右端がウィンドウからはみ出すときは右端から 8px 内側にそろえる", () => {
    const log = setup();
    const view = document.documentElement;
    Object.defineProperty(view, "clientWidth", { configurable: true, value: 1000 });
    Object.defineProperty(view, "clientHeight", { configurable: true, value: 600 });
    try {
      log.button.getBoundingClientRect = () =>
        ({ left: 400, right: 440, top: 576, bottom: 596 }) as DOMRect;
      log.button.click();
      expect(log.panel!.style.left).toBe("400px");
      expect(log.panel!.style.bottom).toBe("28px");
      log.close();

      log.button.getBoundingClientRect = () =>
        ({ left: 960, right: 1000, top: 576, bottom: 596 }) as DOMRect;
      log.button.click();
      expect(log.panel!.style.left).toBe(`${1000 - 8 - 320}px`);
    } finally {
      delete (view as unknown as Record<string, unknown>).clientWidth;
      delete (view as unknown as Record<string, unknown>).clientHeight;
    }
  });
});
