import { editAnnouncement, editsAnnouncement } from "./keyboard";
import type { AgentEdit } from "./store";

/** 編集が入ってから読ませるまでの間（ms。docs/spec/agent-edits.md の「読み上げ」）。 */
export const EDIT_ANNOUNCE_DELAY_MS = 2000;

/** 文書のウィンドウに 1 つ置く、見えない読み上げの要素（`role="status"`・`aria-live="polite"`）。 */
export interface LiveRegion {
  readonly element: HTMLElement;
  /** `message` を読ませる。同じ文を続けて入れても読まれるよう、中身を一度空にしてから入れる。 */
  say(message: string): void;
}

export function createLiveRegion(): LiveRegion {
  const element = document.createElement("div");
  element.className = "visually-hidden agent-edits-live";
  element.setAttribute("role", "status");
  element.setAttribute("aria-live", "polite");
  return {
    element,
    say(message) {
      element.replaceChildren();
      element.append(document.createTextNode(message));
    },
  };
}

export interface EditAnnouncerOptions {
  say(message: string): void;
  /** 時計（単体テストで差し替える）。 */
  setTimer?: (callback: () => void, ms: number) => unknown;
  /** 編集の範囲の始まり（消しただけなら消した位置）の行（1 から）。範囲を辿れなければ `null`。 */
  lineOf(documentId: string, edit: AgentEdit): number | null;
}

/** 選んでいるタブの文書に入ったエージェントの編集を、まとめて 1 回だけ読ませる。 */
export interface EditAnnouncer {
  /** 選んでいるタブの文書 `documentId` に編集 `edit` が入った。 */
  added(documentId: string, edit: AgentEdit): void;
  /** 選んでいるタブが変わった。待っていた分は読ませずに捨てる。 */
  reset(): void;
}

/**
 * 最初の編集から {@link EDIT_ANNOUNCE_DELAY_MS} 待ち、その間に入った編集が 1 件なら `{名前} が {行} 行目を編集しました`、
 * 2 件以上なら `エージェントの編集が {n} 件入りました` を読ませる。読ませたあとに入った編集からは、また待ち始める。
 */
export function createEditAnnouncer({
  say,
  setTimer = (callback, ms) => window.setTimeout(callback, ms),
  lineOf,
}: EditAnnouncerOptions): EditAnnouncer {
  let pending: { documentId: string; edits: AgentEdit[] } | null = null;
  /** 待ち始めるたびに増やす。捨てた待ちの時計が鳴っても読ませない。 */
  let generation = 0;
  const fire = (at: number) => {
    if (at !== generation || !pending) return;
    const { documentId, edits } = pending;
    pending = null;
    const line = edits.length === 1 ? lineOf(documentId, edits[0]) : null;
    say(
      edits.length === 1 && line !== null
        ? editAnnouncement(edits[0].agentName, line)
        : editsAnnouncement(edits.length),
    );
  };
  return {
    added(documentId, edit) {
      if (pending && pending.documentId !== documentId) pending = null;
      if (!pending) {
        pending = { documentId, edits: [] };
        generation += 1;
        const at = generation;
        setTimer(() => fire(at), EDIT_ANNOUNCE_DELAY_MS);
      }
      pending.edits.push(edit);
    },
    reset() {
      pending = null;
      generation += 1;
    },
  };
}
