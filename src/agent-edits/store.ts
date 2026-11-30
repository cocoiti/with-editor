import { fromBase64 } from "lib0/buffer";
import * as Y from "yjs";
import { type ColorAssigner, createColorAssigner, EXTERNAL_COLOR } from "./colors";
import { t } from "../i18n";

/** 本体が送る、エージェントの編集の記録（`with_editor_core::agent_edits::AgentEditPayload`）。 */
export interface AgentEditPayload {
  editId: string;
  /** 編集したセッション。セッションの外からの呼び出しなら `null`。 */
  sessionId: string | null;
  agentName: string;
  /** 編集を入れた時刻（RFC 3339）。 */
  at: string;
  tool: string;
  /** アプリの外の編集か（docs/spec/agent-edits.md の「アプリの外の編集」）。省略は `false`。 */
  external?: boolean;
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
export type AgentEditStatus = "未確認" | "確認済み" | "変更済み" | "取り消し済み";

/** 取り消せる状態か（docs/spec/agent-edits.md の「取り消し」）。 */
export const isRevertible = (status: AgentEditStatus): boolean =>
  status === "未確認" || status === "確認済み";

/** 画面で持つエージェントの編集。 */
export interface AgentEdit {
  readonly editId: string;
  readonly sessionId: string | null;
  readonly agentName: string;
  readonly at: Date;
  readonly tool: string;
  /** アプリの外の編集か。色は {@link EXTERNAL_COLOR} で、カーソルを出さない。 */
  readonly external: boolean;
  readonly deletedText: string;
  readonly insertedText: string;
  /** エージェントの色。 */
  readonly color: string;
  /** 受け取った順の番号（0 から）。大きいほど新しい。 */
  readonly order: number;
  readonly start: Y.RelativePosition;
  readonly end: Y.RelativePosition;
  /** 今の状態。`confirmed`・`reverted` と範囲のテキストから決まる。 */
  status: AgentEditStatus;
  /** 「確認済みにする」を押したか。範囲が変わっている間も覚えておき、戻ったら `確認済み` に戻す。 */
  confirmed: boolean;
  /** 取り消したか（人間の Cmd+Z で戻すと `false` に戻る）。 */
  reverted: boolean;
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
  /** カーソルを動かした編集の {@link AgentEdit.order}。大きいほど後で動いた。 */
  readonly order: number;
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
  /** `editId` の編集を取り消したか（取り消した・Cmd+Z で戻した・やり直した）を入れる。 */
  setReverted(editId: string, reverted: boolean): void;
  /** 接続中のエージェント。始まった順。 */
  connected(): ConnectedAgent[];
  /** エージェントの編集。新しい順。 */
  edits(): AgentEdit[];
  /** `未確認` の編集があるか。 */
  hasUnconfirmed(): boolean;
  /** 強調する編集（`未確認` か `変更済み` で、入れたテキストが空でないもの）。古い順。 */
  highlighted(): AgentEdit[];
  /** 編集の今の範囲。範囲をまだ辿れない（その編集の更新がまだ届いていない）ときは `null`。 */
  range(edit: AgentEdit): EditRange | null;
  /** 接続中のエージェントのカーソル。位置を辿れないものは除く。 */
  cursors(): AgentCursor[];
  /** 変わったら `listener` を呼ぶ。戻り値で呼ぶのをやめる。 */
  subscribe(listener: () => void): () => void;
  /**
   * 記録が増えたら、増えた編集ごとに `listener` を呼ぶ（選んでいないタブの印。docs/spec/agent-edits.md）。
   * 本体に初めてつないだときの今の状態（{@link AgentEditsStore.load} の 1 回目）と、その前に届いた分では呼ばない。
   * 戻り値で呼ぶのをやめる。
   */
  onEditAdded(listener: (edit: AgentEdit) => void): () => void;
}

type Pending =
  | { kind: "started"; session: AgentSessionPayload }
  | { kind: "ended"; session: AgentSessionPayload }
  | { kind: "edit"; edit: AgentEditPayload };

const decodePosition = (encoded: string) => Y.decodeRelativePosition(fromBase64(encoded));

/** 色の割り当ての鍵。セッションの外からの編集は名前ごとにまとめる。 */
const colorKey = (sessionId: string | null, name: string) => sessionId ?? `name:${name}`;

/**
 * 編集の今の状態（docs/spec/agent-edits.md の「状態」）。`text` は範囲のある `Y.Text` の今の内容。
 * 取り消した編集は比べない。消しただけの編集（範囲が 1 点）は `変更済み` にしない。
 */
function statusOf(edit: AgentEdit, range: EditRange | null, text: string | null): AgentEditStatus {
  if (edit.reverted) return "取り消し済み";
  const modified =
    edit.insertedText !== "" &&
    range !== null &&
    text !== null &&
    text.slice(range.from, range.to) !== edit.insertedText;
  if (modified) return "変更済み";
  return edit.confirmed ? "確認済み" : "未確認";
}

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
  const addedListeners = new Set<(edit: AgentEdit) => void>();
  /** 1 回目の load のあとに増えた編集。changed のあとに知らせる。 */
  const added: AgentEdit[] = [];
  const announce = () => {
    for (const edit of added.splice(0)) addedListeners.forEach((listener) => listener(edit));
  };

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
    const external = payload.external === true;
    const edit: AgentEdit = {
      editId: payload.editId,
      sessionId: payload.sessionId,
      // アプリの外の編集の名前とツールは、本体が言語によらず日本語で送るので、画面の言語の言葉にする。
      agentName: external ? t("agentEdits.external.name") : payload.agentName,
      at: new Date(payload.at),
      tool: external ? t("agentEdits.external.tool") : payload.tool,
      external,
      deletedText: payload.deletedText,
      insertedText: payload.insertedText,
      // アプリの外の編集は色の並びの割り当てに数えない。
      color: external
        ? EXTERNAL_COLOR
        : colors.colorFor(colorKey(payload.sessionId, payload.agentName)),
      order: edits.length,
      start: decodePosition(payload.start),
      end: decodePosition(payload.end),
      status: "未確認",
      confirmed: false,
      reverted: false,
    };
    edits.push(edit);
    if (loaded) added.push(edit);
    if (!external && edit.sessionId !== null && !ended.has(edit.sessionId)) {
      lastEdit.set(edit.sessionId, edit);
    }
    return true;
  };
  const apply = (event: Pending) => {
    if (event.kind === "started") return start(event.session);
    if (event.kind === "ended") return end(event.session);
    return add(event.edit);
  };
  const resolve = (position: Y.RelativePosition) =>
    Y.createAbsolutePositionFromRelativePosition(position, doc);
  const range = (edit: AgentEdit): EditRange | null => {
    const from = resolve(edit.start)?.index ?? null;
    const to = resolve(edit.end)?.index ?? null;
    if (from === null || to === null) return null;
    return { from, to: Math.max(from, to) };
  };
  /** 状態を範囲のテキストと比べて決め直す。変わったものがあれば true。 */
  const restate = () => {
    const contents = new Map<Y.AbstractType<unknown>, string>();
    const contentOf = (edit: AgentEdit) => {
      const type = resolve(edit.start)?.type;
      if (!type) return null;
      if (!contents.has(type)) contents.set(type, type.toString());
      return contents.get(type)!;
    };
    let any = false;
    for (const edit of edits) {
      const compare = !edit.reverted && edit.insertedText !== "";
      const status = statusOf(edit, compare ? range(edit) : null, compare ? contentOf(edit) : null);
      if (status !== edit.status) {
        edit.status = status;
        any = true;
      }
    }
    return any;
  };
  const receive = (event: Pending) => {
    if (!loaded) {
      pending.push(event);
      return;
    }
    if (apply(event)) {
      restate();
      changed();
      announce();
    }
  };
  // 比べるのは文書が変わるたびで、変更の出どころに依らない。
  doc.on("afterTransaction", () => {
    if (edits.length > 0 && restate()) changed();
  });

  return {
    load(snapshot) {
      const byStart = [...snapshot.sessions].sort(
        (a, b) => Date.parse(a.startedAt) - Date.parse(b.startedAt),
      );
      byStart.forEach(start);
      snapshot.edits.forEach(add);
      pending.splice(0).forEach(apply);
      loaded = true;
      restate();
      changed();
      announce();
    },
    sessionStarted: (session) => receive({ kind: "started", session }),
    sessionEnded: (session) => receive({ kind: "ended", session }),
    editAdded: (edit) => receive({ kind: "edit", edit }),
    confirm(editId) {
      const edit = edits.find((e) => e.editId === editId);
      if (edit?.status !== "未確認") return;
      edit.confirmed = true;
      restate();
      changed();
    },
    confirmAll() {
      const unconfirmed = edits.filter((e) => e.status === "未確認");
      if (unconfirmed.length === 0) return;
      unconfirmed.forEach((e) => (e.confirmed = true));
      restate();
      changed();
    },
    setReverted(editId, reverted) {
      const edit = edits.find((e) => e.editId === editId);
      if (!edit || edit.reverted === reverted) return;
      edit.reverted = reverted;
      restate();
      changed();
    },
    connected: () => [...sessions.values()],
    edits: () => [...edits].reverse(),
    hasUnconfirmed: () => edits.some((e) => e.status === "未確認"),
    highlighted: () =>
      edits.filter(
        (e) => (e.status === "未確認" || e.status === "変更済み") && e.insertedText !== "",
      ),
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
          order: edit.order,
        });
      }
      return cursors;
    },
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    onEditAdded(listener) {
      addedListeners.add(listener);
      return () => addedListeners.delete(listener);
    },
  };
}
