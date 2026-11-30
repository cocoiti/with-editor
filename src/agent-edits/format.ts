import { t } from "../i18n";
import type { AgentEditStatus } from "./store";
/** 一覧の行に出すテキストの長さ（docs/spec/agent-edits.md の「編集の一覧」）。 */
export const SUMMARY_LENGTH = 30;

/** 切り詰めたときに後ろに付ける印。 */
export const ELLIPSIS = "…";

/** 消しただけの編集の行のテキストの頭。 */
export const DELETED_PREFIX = t("agentEdits.deletedPrefix");

const STATUS_KEYS = {
  未確認: "agentEdits.status.unconfirmed",
  確認済み: "agentEdits.status.confirmed",
  変更済み: "agentEdits.status.modified",
  取り消し済み: "agentEdits.status.reverted",
} as const;

/** 編集の状態の、画面に出す言葉（状態の値は言語によらず同じ）。 */
export const statusLabel = (status: AgentEditStatus): string => t(STATUS_KEYS[status]);

/** ローカルの 24 時間制の `HH:MM`（時・分とも 2 桁にゼロで詰める）。 */
export function formatTime(at: Date): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(at.getHours())}:${pad(at.getMinutes())}`;
}

/** `text` の 1 行目を 30 文字まで。超えたら 30 文字の後ろに `…` を付ける。文字は Unicode のコードポイントで数える。 */
export function summarize(text: string): string {
  const [first] = text.split("\n");
  const chars = Array.from(first);
  return chars.length > SUMMARY_LENGTH ? chars.slice(0, SUMMARY_LENGTH).join("") + ELLIPSIS : first;
}

/** 一覧の行のテキスト。消しただけの編集（入れたテキストが空）は `（削除）` に続けて消したテキストを出す。 */
export function rowText(edit: { insertedText: string; deletedText: string }): string {
  return edit.insertedText === ""
    ? DELETED_PREFIX + summarize(edit.deletedText)
    : summarize(edit.insertedText);
}

/** 浮かぶ枠の 1 行目（`{名前} · {HH:MM} · {ツール名}`）。 */
export function tooltipTitle(edit: { agentName: string; at: Date; tool: string }): string {
  return `${edit.agentName} · ${formatTime(edit.at)} · ${edit.tool}`;
}

/**
 * 一覧の行と浮かぶ枠の読み上げの名前（`{名前}、{HH:MM}、{ツール名}、{状態}`。docs/spec/agent-edits.md の「編集の一覧」）。
 */
export function rowLabel(edit: {
  agentName: string;
  at: Date;
  tool: string;
  status: AgentEditStatus;
}): string {
  return [edit.agentName, formatTime(edit.at), edit.tool, statusLabel(edit.status)].join(
    t("common.listSeparator"),
  );
}
