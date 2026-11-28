import { fromBase64 } from "lib0/buffer";
import * as Y from "yjs";
import { type ColorAssigner, createColorAssigner } from "./colors";

/** 本体が送る、エージェントの編集の記録（`with_editor_core::agent_edits::AgentEditPayload`）。 */
export interface AgentEditPayload {
  editId: string;
  /** 編集したセッション。セッションの外からの呼び出しなら `null`。 */
  sessionId: string | null;
  agentName: string;
  /** 編集を入れた時刻（RFC 3339）。 */
  at: string;
  tool: string;
  deletedText: string;
  insertedText: string;
  /** 範囲の始まり・終わり（Yjs の `RelativePosition` の符号化を base64 にしたもの）。 */
  start: string;
  end: string;
}

/** 本体が送る、接続中のセッション（`with_editor_core::agent_edits::AgentSessionPayload`）。 */
export interface AgentSessionPayload {
  sessionId: string;
  name: string;
  /** 始まった時刻（RFC 3339）。 */
  startedAt: string;
}

/** 文書のウィンドウが本体につないだときに受け取るもの（src-tauri/src/commands/agent_edits.rs）。 */
export interface AgentEditsSnapshot {
  /** 接続中のセッション。始まった順。 */
  sessions: AgentSessionPayload[];
  /** その文書の今までの記録。受け取った順。 */
  edits: AgentEditPayload[];
}

/** エージェントの編集の状態（docs/spec/agent-edits.md の「状態」）。 */
export type AgentEditStatus = "未確認" | "確認済み";

/** 画面で持つエージェントの編集。 */
export interface AgentEdit {
  readonly editId: string;
  readonly sessionId: string | null;
  readonly agentName: string;
  readonly at: Date;
  readonly tool: string;
  readonly deletedText: string;
  readonly insertedText: string;
  /** エージェントの色。 */
  readonly color: string;
  /** 受け取った順の番号（0 から）。大きいほど新しい。 */
  readonly order: number;
  readonly start: Y.RelativePosition;
  readonly end: Y.RelativePosition;
  status: AgentEditStatus;
}

/** 接続中のエージェント。 */
export interface ConnectedAgent {
  readonly sessionId: string;
  readonly name: string;
  readonly color: string;
}

/** エージェントのカーソル。 */
export interface AgentCursor {
  readonly sessionId: string;
  readonly name: string;
  readonly color: string;
  /** 位置（`Y.Text` の位置。エディタの位置と同じ）。 */
  readonly pos: number;
  /** 消しただけの編集の位置（後ろに入った文字の前に留まる）か。 */
  readonly point: boolean;
}

/** 範囲（`Y.Text` の位置）。 */
export interface EditRange {
  from: number;
  to: number;
}

/**
 * 1 つの文書のウィンドウの、接続中のエージェント・エージェントの編集・カーソル（docs/spec/agent-edits.md）。
 * 本体につないだときの {@link AgentEditsStore.load} より前に届いたイベントは、load のあとに順に入れる
 * （開く前に始まっていたセッションに先に色を割り当てるため）。
 */
export interface AgentEditsStore {
  /** 本体につないだときの今の状態を入れる。2 回目からは（つなぎ直し）、まだ知らないものだけを足す。 */
  load(snapshot: AgentEditsSnapshot): void;
  sessionStarted(session: AgentSessionPayload): void;
  sessionEnded(session: AgentSessionPayload): void;
  editAdded(edit: AgentEditPayload): void;
  /** `editId` の `未確認` の編集を `確認済み` にする。 */
  confirm(editId: string): void;
  /** `未確認` の編集をすべて `確認済み` にする。 */
  confirmAll(): void;
  /** 接続中のエージェント。始まった順。 */
  connected(): ConnectedAgent[];
  /** エージェントの編集。新しい順。 */
  edits(): AgentEdit[];
  /** `未確認` の編集があるか。 */
  hasUnconfirmed(): boolean;
  /** 強調する編集（`未確認` で、入れたテキストが空でないもの）。古い順。 */
  highlighted(): AgentEdit[];
  /** 編集の今の範囲。範囲をまだ辿れない（その編集の更新がまだ届いていない）ときは `null`。 */
  range(edit: AgentEdit): EditRange | null;
  /** 接続中のエージェントのカーソル。位置を辿れないものは除く。 */
  cursors(): AgentCursor[];
  /** 変わったら `listener` を呼ぶ。戻り値で呼ぶのをやめる。 */
  subscribe(listener: () => void): () => void;
}

type Pending =
  | { kind: "started"; session: AgentSessionPayload }
  | { kind: "ended"; session: AgentSessionPayload }
  | { kind: "edit"; edit: AgentEditPayload };

const decodePosition = (encoded: string) => Y.decodeRelativePosition(fromBase64(encoded));

/** 色の割り当ての鍵。セッションの外からの編集は名前ごとにまとめる。 */
const colorKey = (sessionId: string | null, name: string) => sessionId ?? `name:${name}`;

export function createAgentEditsStore(
  doc: Y.Doc,
  colors: ColorAssigner = createColorAssigner(),
): AgentEditsStore {
  let loaded = false;
  const pending: Pending[] = [];
  const sessions = new Map<string, ConnectedAgent>();
  const ended = new Set<string>();
  const edits: AgentEdit[] = [];
  const editIds = new Set<string>();
  /** セッションの最後の編集。 */
  const lastEdit = new Map<string, AgentEdit>();
  const listeners = new Set<() => void>();
  const changed = () => listeners.forEach((listener) => listener());

  const start = (session: AgentSessionPayload) => {
    if (sessions.has(session.sessionId) || ended.has(session.sessionId)) return false;
    sessions.set(session.sessionId, {
      sessionId: session.sessionId,
      name: session.name,
      color: colors.colorFor(session.sessionId),
    });
    return true;
  };
  const end = (session: AgentSessionPayload) => {
    ended.add(session.sessionId);
    lastEdit.delete(session.sessionId);
    return sessions.delete(session.sessionId);
  };
  const add = (payload: AgentEditPayload) => {
    if (editIds.has(payload.editId)) return false;
    editIds.add(payload.editId);
    const edit: AgentEdit = {
      editId: payload.editId,
      sessionId: payload.sessionId,
      agentName: payload.agentName,
      at: new Date(payload.at),
      tool: payload.tool,
      deletedText: payload.deletedText,
      insertedText: payload.insertedText,
      color: colors.colorFor(colorKey(payload.sessionId, payload.agentName)),
      order: edits.length,
      start: decodePosition(payload.start),
      end: decodePosition(payload.end),
      status: "未確認",
    };
    edits.push(edit);
    if (edit.sessionId !== null && !ended.has(edit.sessionId)) lastEdit.set(edit.sessionId, edit);
    return true;
  };
  const apply = (event: Pending) => {
    if (event.kind === "started") return start(event.session);
    if (event.kind === "ended") return end(event.session);
    return add(event.edit);
  };
  const receive = (event: Pending) => {
    if (!loaded) {
      pending.push(event);
      return;
    }
    if (apply(event)) changed();
  };
  const resolve = (position: Y.RelativePosition) =>
    Y.createAbsolutePositionFromRelativePosition(position, doc)?.index ?? null;
  const range = (edit: AgentEdit): EditRange | null => {
    const from = resolve(edit.start);
    const to = resolve(edit.end);
    if (from === null || to === null) return null;
    return { from, to: Math.max(from, to) };
  };

  return {
    load(snapshot) {
      const byStart = [...snapshot.sessions].sort(
        (a, b) => Date.parse(a.startedAt) - Date.parse(b.startedAt),
      );
      byStart.forEach(start);
      snapshot.edits.forEach(add);
      loaded = true;
      pending.splice(0).forEach(apply);
      changed();
    },
    sessionStarted: (session) => receive({ kind: "started", session }),
    sessionEnded: (session) => receive({ kind: "ended", session }),
    editAdded: (edit) => receive({ kind: "edit", edit }),
    confirm(editId) {
      const edit = edits.find((e) => e.editId === editId);
      if (edit?.status !== "未確認") return;
      edit.status = "確認済み";
      changed();
    },
    confirmAll() {
      const unconfirmed = edits.filter((e) => e.status === "未確認");
      if (unconfirmed.length === 0) return;
      unconfirmed.forEach((e) => (e.status = "確認済み"));
      changed();
    },
    connected: () => [...sessions.values()],
    edits: () => [...edits].reverse(),
    hasUnconfirmed: () => edits.some((e) => e.status === "未確認"),
    highlighted: () => edits.filter((e) => e.status === "未確認" && e.insertedText !== ""),
    range,
    cursors() {
      const cursors: AgentCursor[] = [];
      for (const [sessionId, edit] of lastEdit) {
        const session = sessions.get(sessionId);
        const at = range(edit);
        if (!session || !at) continue;
        const point = edit.insertedText === "";
        cursors.push({
          sessionId,
          name: session.name,
          color: session.color,
          pos: point ? at.from : at.to,
          point,
        });
      }
      return cursors;
    },
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}
