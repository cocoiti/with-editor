import { describe, expect, it, vi } from "vitest";
import { createConnectionInfoView } from "./connection-info";
import { connectionInfo } from "./test-support";

function row(element: HTMLElement, field: string) {
  const row = element.querySelector<HTMLElement>(`[data-field="${field}"]`)!;
  return {
    heading: row.querySelector("dt")!.textContent,
    value: row.querySelector(".connection-value")!.textContent,
    button: row.querySelector<HTMLButtonElement>("button")!,
  };
}

describe("createConnectionInfoView", () => {
  it("URL・トークン・2 つのコマンドの 4 行を値を省略せずに出し、その下に状態を出す", () => {
    const view = createConnectionInfoView();
    const info = connectionInfo();
    view.update(info);

    const rows = view.element.querySelectorAll(".connection-row");
    expect([...rows].map((r) => r.querySelector("dt")!.textContent)).toEqual([
      "URL",
      "トークン",
      "Claude Code に登録するコマンド",
      "イベントの流れ（SSE）",
    ]);
    expect(row(view.element, "url").value).toBe("http://127.0.0.1:39217/mcp");
    expect(row(view.element, "token").value).toBe(info.token);
    expect(row(view.element, "command").value).toBe(info.command);
    expect(row(view.element, "command").button.textContent).toBe("コピー");
    expect(row(view.element, "eventsCommand").value).toBe(
      `curl -N -H "Authorization: Bearer ${info.token}" http://127.0.0.1:39217/events | grep --line-buffered "^data: "`,
    );
    expect(row(view.element, "eventsCommand").button.textContent).toBe("コピー");

    const status = view.element.querySelector<HTMLElement>(".server-status")!;
    expect(status.textContent).toBe("待ち受け中（127.0.0.1:39217）");
    expect(rows[3].compareDocumentPosition(status) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(view.element.querySelector<HTMLElement>(".save-error")!.hidden).toBe(true);
    expect(view.element.querySelector<HTMLElement>(".migration-error")!.hidden).toBe(true);
  });

  it("コピーのボタンは、その行の今の値を書く", async () => {
    const writeText = vi.fn(async () => {});
    const view = createConnectionInfoView(writeText);
    view.update(connectionInfo());
    view.update(connectionInfo(40001, "c".repeat(64)));

    row(view.element, "url").button.click();
    row(view.element, "token").button.click();
    row(view.element, "command").button.click();
    row(view.element, "eventsCommand").button.click();
    await vi.waitFor(() => expect(writeText).toHaveBeenCalledTimes(4));

    expect(writeText.mock.calls.map((c) => (c as unknown[])[0])).toEqual([
      "http://127.0.0.1:40001/mcp",
      "c".repeat(64),
      connectionInfo(40001, "c".repeat(64)).command,
      `curl -N -H "Authorization: Bearer ${"c".repeat(64)}" http://127.0.0.1:40001/events | grep --line-buffered "^data: "`,
    ]);
  });

  it("起動できない状態と、設定を保存できない文を出す", () => {
    const view = createConnectionInfoView();
    view.update({
      ...connectionInfo(),
      status: {
        state: "failed",
        port: 39217,
        reason: "ポート 39217 はほかのプログラムが使っています",
      },
      statusMessage: "MCP サーバを起動できません: ポート 39217 はほかのプログラムが使っています",
      saveError: "設定を保存できません: Permission denied",
    });

    const status = view.element.querySelector<HTMLElement>(".server-status")!;
    expect(status.textContent).toBe(
      "MCP サーバを起動できません: ポート 39217 はほかのプログラムが使っています",
    );
    expect(status.dataset.state).toBe("failed");
    const saveError = view.element.querySelector<HTMLElement>(".save-error")!;
    expect(saveError.hidden).toBe(false);
    expect(saveError.textContent).toBe("設定を保存できません: Permission denied");
  });

  it("以前のデータを引き継げなかった文を、設定を保存できない文の下に出す", () => {
    const view = createConnectionInfoView();
    view.update({
      ...connectionInfo(),
      saveError: "設定を保存できません: Permission denied",
      migrationError: "以前のデータを引き継げません: Permission denied (os error 13)",
    });

    const saveError = view.element.querySelector<HTMLElement>(".save-error")!;
    const migrationError = view.element.querySelector<HTMLElement>(".migration-error")!;
    expect(migrationError.hidden).toBe(false);
    expect(migrationError.textContent).toBe(
      "以前のデータを引き継げません: Permission denied (os error 13)",
    );
    expect(
      saveError.compareDocumentPosition(migrationError) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();

    view.update({ ...connectionInfo(), migrationError: null });
    expect(migrationError.hidden).toBe(true);
  });
});
