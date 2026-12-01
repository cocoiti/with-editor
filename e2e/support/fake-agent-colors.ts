/**
 * 本体のエージェントの色の割り当て（crates/with-editor-core/src/session.rs。docs/spec/agent-edits.md の
 * 「エージェントの色」）を模したもの。本体はセッションと記録に色を載せて送るので、模した本体もここで色を決めて
 * 載せる。名前のもと（` #2` などを除いた名前）ごとに、初めて求められた順に並びの色を割り当て、終わっても変えない。
 *
 * 割り当てはアプリ（本体）の起動の間だけ残るので、テストごとに {@link resetAgentColors} で消す（同じ worker の
 * テストは順に流れる）。
 */

export const AGENT_COLORS = [
  "#2563eb",
  "#dc2626",
  "#16a34a",
  "#9333ea",
  "#ea580c",
  "#0891b2",
  "#db2777",
  "#65a30d",
] as const;

/** アプリの外の編集の色。並びの割り当てに数えない。 */
export const EXTERNAL_COLOR = "#4b5563";

const bases: string[] = [];

/** 割り当てを消す（アプリを起動し直したことにする）。 */
export function resetAgentColors(): void {
  bases.length = 0;
}

/** エージェントの名前（番号を含む）`name` の名前のもとの色。まだなければ次の色を割り当てる。 */
export function agentColor(name: string): string {
  const base = name.replace(/ #\d+$/, "").trim() || "agent";
  let index = bases.indexOf(base);
  if (index < 0) index = bases.push(base) - 1;
  return AGENT_COLORS[index % AGENT_COLORS.length];
}

/** 記録の色。アプリの外の編集は灰色で、それ以外は名前のもとの色。 */
export function editColor(record: { agentName: string; external?: boolean }): string {
  return record.external ? EXTERNAL_COLOR : agentColor(record.agentName);
}
