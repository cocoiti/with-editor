import { describe, expect, it } from "vitest";
import { createHistoryView } from "./history";
import { agentMessage, humanMessage, openDocument } from "./test-support";

/** jsdom はレイアウトしないので、スクロールの大きさを決める。 */
function layout(log: HTMLElement, { scrollHeight = 1000, clientHeight = 300, scrollTop = 700 }) {
  Object.defineProperty(log, "scrollHeight", { configurable: true, value: scrollHeight });
  Object.defineProperty(log, "clientHeight", { configurable: true, value: clientHeight });
  log.scrollTop = scrollTop;
}

function setup() {
  const view = createHistoryView();
  document.body.replaceChildren(view.element);
  const jump = view.element.querySelector<HTMLButtonElement>(".chat-new-messages")!;
  const empty = view.element.querySelector<HTMLElement>(".chat-empty")!;
  const rows = () =>
    [...view.log.querySelectorAll<HTMLElement>(".chat-message")].map((m) => ({
      id: m.dataset.messageId,
      author: m.querySelector(".chat-author")!.textContent,
      time: m.querySelector(".chat-time")!.textContent,
      title: m.querySelector<HTMLElement>(".chat-time")!.title,
      text: m.querySelector(".chat-text")!.textContent,
      receipt: m.querySelector(".chat-receipt")?.textContent ?? null,
      context: m.querySelector(".chat-context")?.textContent ?? null,
    }));
  return { view, jump, empty, rows };
}

describe("createHistoryView", () => {
  it("履歴は role=log・aria-live=polite・名前 チャットの履歴", () => {
    const { view } = setup();
    expect(view.log.getAttribute("role")).toBe("log");
    expect(view.log.getAttribute("aria-live")).toBe("polite");
    expect(view.log.getAttribute("aria-label")).toBe("チャットの履歴");
  });

  it("本文なしのメッセージは本文の代わりに 知らせました: {名前}（…行目を選択） を斜体で出す（CHAT-040）", () => {
    const { view, rows } = setup();
    const a = openDocument("a.md");
    view.add(
      humanMessage("", {
        messageId: "msg-1",
        openDocuments: [a],
        focusedDocumentId: a.documentId,
        selection: { startLine: 2, startColumn: 1, endLine: 2, endColumn: 4, text: "古い文" },
      }),
    );
    expect(rows()[0]).toMatchObject({
      author: "あなた",
      text: "知らせました: a.md（2 行目を選択）",
      receipt: "未受け取り",
      context: "開いていた文書: a.md（選んでいた文書: a.md）",
    });
    const text = view.log.querySelector<HTMLElement>(".chat-text")!;
    expect(text.dataset.notification).toBe("true");
    view.add(humanMessage("見て", { messageId: "msg-2" }));
    expect(view.log.querySelectorAll<HTMLElement>(".chat-text")[1].dataset.notification).toBe(
      undefined,
    );
  });

  it("1 件もないときは案内を出し、足したら消す", () => {
    const { view, empty } = setup();
    expect(empty.hidden).toBe(false);
    expect(empty.textContent).toMatch(/^エージェントに頼みたいことを送ると、/);
    view.add(humanMessage("見て"));
    expect(empty.hidden).toBe(true);
  });

  it("人のメッセージは あなた・時刻・本文・受け取り・手がかりを出し、受け取ったら出し直す", () => {
    const { view, rows } = setup();
    const a = openDocument("a.md");
    const b = openDocument("b.md");
    const sentAt = new Date(2026, 10, 29, 9, 5, 30).toISOString();
    view.add(
      humanMessage("直して", {
        messageId: "msg-1",
        sentAt,
        openDocuments: [a, b],
        focusedDocumentId: b.documentId,
      }),
    );
    expect(rows()).toEqual([
      {
        id: "msg-1",
        author: "あなた",
        time: "09:05",
        title: "2026/11/29 09:05:30",
        text: "直して",
        receipt: "未受け取り",
        context: "開いていた文書: a.md、b.md（選んでいた文書: b.md）",
      },
    ]);
    const receipt = view.log.querySelector(".chat-receipt")!;
    expect(receipt.getAttribute("aria-live")).toBe("off");

    view.received("msg-1", new Date(2026, 10, 29, 9, 6, 0).toISOString());
    expect(rows()[0].receipt).toBe("受け取り済み 09:06");
  });

  it("エージェントのメッセージは受け取りと手がかりの行を出さない", () => {
    const { view, rows } = setup();
    const sentAt = new Date(2026, 10, 29, 9, 5, 0).toISOString();
    view.add(agentMessage("直しました", { name: "claude-code", sentAt }));
    const [row] = rows();
    expect([row.author, row.time, row.text]).toEqual(["claude-code", "09:05", "直しました"]);
    expect(row.receipt).toBeNull();
    expect(row.context).toBeNull();
  });

  it("同じメッセージは 2 回足さず、先に届いた受け取りも反映する", () => {
    const { view, rows } = setup();
    const message = humanMessage("見て", { messageId: "msg-7" });
    view.received("msg-7", new Date(2026, 10, 29, 10, 0).toISOString());
    view.add(message);
    view.add(message);
    expect(rows()).toHaveLength(1);
    expect(rows()[0].receipt).toBe("受け取り済み 10:00");
  });

  it("番号の順に並べる", () => {
    const { view, rows } = setup();
    view.add(humanMessage("2", { messageId: "msg-2" }));
    view.add(humanMessage("1", { messageId: "msg-1" }));
    view.add(agentMessage("3", { messageId: "msg-3" }));
    expect(rows().map((r) => r.id)).toEqual(["msg-1", "msg-2", "msg-3"]);
  });

  it("上にスクロールしているときのエージェントのメッセージは位置を変えずにボタンを出し、押すと一番下に移る", () => {
    const { view, jump } = setup();
    view.add(humanMessage("見て", { messageId: "msg-1" }));
    layout(view.log, { scrollTop: 100 });
    view.add(agentMessage("直しました", { messageId: "msg-2" }));
    expect(view.log.scrollTop).toBe(100);
    expect(jump.hidden).toBe(false);
    expect(jump.textContent).toBe("新しいメッセージ ↓");

    jump.click();
    expect(view.log.scrollTop).toBe(1000);
    expect(jump.hidden).toBe(true);
  });

  it("一番下（下端から 40px 以内）にいるときは一番下までスクロールし、ボタンは出さない", () => {
    const { view, jump } = setup();
    layout(view.log, { scrollTop: 660 });
    view.add(agentMessage("直しました"));
    expect(view.log.scrollTop).toBe(1000);
    expect(jump.hidden).toBe(true);
  });

  it("人が一番下までスクロールしたらボタンを消す", () => {
    const { view, jump } = setup();
    layout(view.log, { scrollTop: 0 });
    view.add(agentMessage("直しました"));
    expect(jump.hidden).toBe(false);
    view.log.scrollTop = 700;
    view.log.dispatchEvent(new Event("scroll"));
    expect(jump.hidden).toBe(true);
  });

  it("1000 件を超えたらいちばん古いものを消す", () => {
    const { view, rows } = setup();
    for (let i = 1; i <= 1001; i++) view.add(agentMessage(`m${i}`, { messageId: `msg-${i}` }));
    const all = rows();
    expect(all).toHaveLength(1000);
    expect(all[0].id).toBe("msg-2");
    expect(all[999].id).toBe("msg-1001");
  });
});
