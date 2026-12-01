import {
  DEFAULT_EDITOR_DISPLAY,
  type EditorDisplay,
  type EditorDisplayBackend,
} from "../editor/display";
import type { AppBackend, ConnectionInfo } from "./backend";

/** 単体テスト用の接続情報。 */
export function connectionInfo(port = 39217, token = "a".repeat(64)): ConnectionInfo {
  const url = `http://127.0.0.1:${port}/mcp`;
  return {
    port,
    token,
    url,
    command: `claude mcp add --transport http with-editor ${url} --header "Authorization: Bearer ${token}"`,
    eventsCommand: `curl -N -H "Authorization: Bearer ${token}" http://127.0.0.1:${port}/events | grep --line-buffered "^data: "`,
    status: { state: "listening", port },
    statusMessage: `待ち受け中（127.0.0.1:${port}）`,
    saveError: null,
    migrationError: null,
  };
}

/**
 * 本体を模したもの。`emit` で接続情報が変わったことを送る。`fileDialogs` に出させた画面（開く・新規作成・フォルダを開く）が
 * 入る。`dropTarget` でファイルをドラッグしてウィンドウの上に入れた・出したことを送る。`answerRegenerate` で、トークンを
 * 作り直す前の確かめで選ぶボタン（既定は「作り直す」）を決める。
 */
export function fakeBackend(initial = connectionInfo()) {
  let info = initial;
  const handlers = new Set<(info: ConnectionInfo) => void>();
  const emit = (next: ConnectionInfo) => {
    info = next;
    handlers.forEach((h) => h(next));
  };
  const fileDialogs: ("open" | "new" | "folder")[] = [];
  const dropHandlers = new Set<(active: boolean) => void>();
  const dropTarget = (active: boolean) => dropHandlers.forEach((h) => h(active));
  let regenerate = true;
  const answerRegenerate = (confirm: boolean) => {
    regenerate = confirm;
  };
  const backend: AppBackend = {
    connectionInfo: async () => info,
    changePort: async (input) => {
      const trimmed = input.trim();
      const port = /^\d+$/.test(trimmed) ? Number(trimmed) : NaN;
      if (!(port >= 1024 && port <= 65535)) {
        throw "1024〜65535 の整数を入力してください";
      }
      emit(connectionInfo(port, info.token));
      return info;
    },
    regenerateToken: async () => {
      if (!regenerate) return null;
      emit(connectionInfo(info.port, "b".repeat(64)));
      return info;
    },
    onConnectionInfo: async (handler) => {
      handlers.add(handler);
      return () => handlers.delete(handler);
    },
    openFile: async () => {
      fileDialogs.push("open");
    },
    newFile: async () => {
      fileDialogs.push("new");
    },
    openFolder: async () => {
      fileDialogs.push("folder");
    },
    onDropTarget: async (handler) => {
      dropHandlers.add(handler);
      return () => dropHandlers.delete(handler);
    },
  };
  return { backend, emit, current: () => info, fileDialogs, dropTarget, answerRegenerate };
}

/**
 * 本体のエディタの表示の設定を模したもの。本体と同じく、大きさの欄の入力を確かめ、増減は 9〜36 で止め、変わったら
 * `onChange` の受け取り口に送る。`calls` に頼まれた変更が入る。
 */
export function fakeEditorDisplayBackend(initial: EditorDisplay = DEFAULT_EDITOR_DISPLAY) {
  let display = initial;
  const handlers = new Set<(display: EditorDisplay) => void>();
  const calls: string[] = [];
  const change = (next: EditorDisplay) => {
    const same =
      next.editorFontFamily === display.editorFontFamily &&
      next.editorFontSize === display.editorFontSize &&
      next.lineWrapping === display.lineWrapping;
    if (!same) {
      display = next;
      handlers.forEach((h) => h(next));
    }
    return display;
  };
  const backend: EditorDisplayBackend = {
    get: async () => display,
    onChange: async (handler) => {
      handlers.add(handler);
      return () => handlers.delete(handler);
    },
    setFontFamily: async (family) => {
      calls.push(`family:${family}`);
      return change({ ...display, editorFontFamily: family });
    },
    setFontSize: async (input) => {
      calls.push(`size:${input}`);
      const trimmed = input.trim();
      const size = /^\d+$/.test(trimmed) ? Number(trimmed) : NaN;
      if (!(size >= 9 && size <= 36)) throw "9〜36 の整数を入力してください";
      return change({ ...display, editorFontSize: size });
    },
    stepFontSize: async (delta) => {
      calls.push(`step:${delta}`);
      return change({
        ...display,
        editorFontSize: Math.min(36, Math.max(9, display.editorFontSize + delta)),
      });
    },
  };
  return { backend, current: () => display, emit: change, calls };
}
