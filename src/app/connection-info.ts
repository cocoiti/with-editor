import type { ConnectionInfo } from "./backend";
import { type ClipboardWriter, createCopyButton } from "./copy-button";
import { t } from "../i18n";

/** 接続情報の部品。`update` で出し直す。 */
export interface ConnectionInfoView {
  readonly element: HTMLElement;
  update(info: ConnectionInfo): void;
}

type Field = "url" | "token" | "command" | "eventsCommand";

const ROWS: { field: Field; heading: string }[] = [
  { field: "url", heading: "URL" },
  { field: "token", heading: t("app.connection.token") },
  { field: "command", heading: t("app.connection.command") },
  { field: "eventsCommand", heading: t("app.connection.events") },
];

/**
 * 接続情報（docs/spec/app.md の「接続情報」）: URL・トークン・Claude Code に登録するコマンド・イベントの流れ（SSE）を
 * 受けるコマンドの 4 行と、その下の MCP サーバの状態と、設定を保存できないときの文と以前のデータを引き継げなかったときの文。値は省略せず、選べる文字で出す。
 */
export function createConnectionInfoView(writeText?: ClipboardWriter): ConnectionInfoView {
  const element = document.createElement("section");
  element.className = "connection-info";
  let current: ConnectionInfo | undefined;

  const rows = document.createElement("dl");
  rows.className = "connection-rows";
  const values = {} as Record<Field, HTMLElement>;
  for (const { field, heading } of ROWS) {
    const row = document.createElement("div");
    row.className = "connection-row";
    row.dataset.field = field;
    const dt = document.createElement("dt");
    dt.textContent = heading;
    const dd = document.createElement("dd");
    const value = document.createElement("code");
    value.className = "connection-value";
    values[field] = value;
    dd.append(
      value,
      createCopyButton(() => current?.[field] ?? "", writeText),
    );
    row.append(dt, dd);
    rows.append(row);
  }

  const status = document.createElement("p");
  status.className = "server-status";
  status.setAttribute("role", "status");
  const saveError = document.createElement("p");
  saveError.className = "save-error";
  saveError.hidden = true;
  const migrationError = document.createElement("p");
  migrationError.className = "migration-error";
  migrationError.hidden = true;

  element.append(rows, status, saveError, migrationError);

  return {
    element,
    update(info) {
      current = info;
      for (const { field } of ROWS) {
        values[field].textContent = info[field];
      }
      status.textContent = info.statusMessage;
      status.dataset.state = info.status.state;
      saveError.textContent = info.saveError ?? "";
      saveError.hidden = info.saveError == null;
      migrationError.textContent = info.migrationError ?? "";
      migrationError.hidden = info.migrationError == null;
    },
  };
}
