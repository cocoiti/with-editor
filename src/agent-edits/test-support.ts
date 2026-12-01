import { toBase64 } from "lib0/buffer";
import * as Y from "yjs";
import type { AgentEditPayload, AgentSessionPayload } from "./store";

let nextEdit = 1;

/** 単体テストの既定の色（並びの 1 色目）。 */
export const BLUE = "#2563eb";

/** 単体テスト用のセッション。色は本体が付けたことにする。 */
export function session(
  sessionId: string,
  name = sessionId,
  startedAt = "2026-11-28T00:00:00.000Z",
  color = BLUE,
): AgentSessionPayload {
  return { sessionId, name, color, startedAt };
}

const encode = (text: Y.Text, index: number, assoc: number) =>
  toBase64(Y.encodeRelativePosition(Y.createRelativePositionFromTypeIndex(text, index, assoc)));

/**
 * 単体テスト用に、本体（`with_editor_core::document::DocumentState::apply_agent_edit`）と同じく、
 * `text`（正本の `Y.Text`）の `index` から `remove` 文字を消して `insert` を入れ、その記録を返す。
 * 範囲の始まりは後ろの文字に、終わりは前の文字に付ける。入れたテキストが空なら始まりと同じ 1 点。
 */
export function agentEdit(
  text: Y.Text,
  index: number,
  remove: number,
  insert: string,
  {
    sessionId = "s1",
    agentName = "claude-code",
    color,
    tool = "insert_text",
    at = "2026-11-28T00:05:00.000Z",
    external,
  }: Partial<Pick<AgentEditPayload, "agentName" | "color" | "tool" | "at" | "external">> & {
    sessionId?: string | null;
  } = {},
): AgentEditPayload {
  const deletedText = text.toString().slice(index, index + remove);
  text.doc!.transact(() => {
    if (remove > 0) text.delete(index, remove);
    if (insert) text.insert(index, insert);
  }, "agent");
  const start = encode(text, index, 0);
  const end = insert === "" ? start : encode(text, index + insert.length, -1);
  return {
    editId: external ? `ext-${nextEdit++}` : `edit-${nextEdit++}`,
    sessionId,
    agentName,
    // 本体はアプリの外の編集に灰色を付ける。
    color: color ?? (external ? "#4b5563" : BLUE),
    at,
    tool,
    ...(external === undefined ? {} : { external }),
    deletedText,
    insertedText: insert,
    start,
    end,
  };
}
