import { Channel, invoke } from "@tauri-apps/api/core";
import type { ChatPanelState } from "../chat/backend";
import type { DocumentWindowInfo, SyncTransport } from "./sync";

/** 本体のコマンドの名前（src-tauri/src/commands/document.rs・src-tauri/src/commands/tabs.rs）。 */
export const DOCUMENT_SYNC_CONNECT = "document_sync_connect";
export const DOCUMENT_SYNC = "document_sync";
export const DOCUMENT_FLUSHED = "document_flushed";
export const DOCUMENT_UNSENT = "document_unsent";
export const DOCUMENT_SAVE_IN_PLACE = "document_save_in_place";
export const DOCUMENT_SAVE_AS = "document_save_as";
export const DOCUMENT_USE_DISK = "document_use_disk";
export const DOCUMENT_KEEP_MINE = "document_keep_mine";
export const DOCUMENT_DISMISS_LINE_ENDINGS = "document_dismiss_line_endings";
export const DOCUMENT_REOPEN = "document_reopen";
export const DOCUMENT_RENAME = "document_rename";
export const DOCUMENT_WINDOW_TABS = "document_window_tabs";
export const TAB_SELECT = "tab_select";
export const TAB_SELECT_NUMBER = "tab_select_number";
export const TAB_STEP = "tab_step";
export const TAB_CLOSE = "tab_close";
export const DOCUMENT_VIEW_MODE = "document_view_mode";
export const DOCUMENT_PREVIEW_MODE = "document_preview_mode";

/**
 * `document_sync` で、どの文書のメッセージかを渡すヘッダ（src-tauri/src/commands/document.rs の
 * `DOCUMENT_ID_HEADER`）。本文は生のバイト列なので、文書の ID は引数ではなくヘッダで渡す。
 */
export const DOCUMENT_ID_HEADER = "document-id";

/** 画面に出す 1 つのタブ（本体の `TabInfo`）。 */
export interface TabInfo {
  documentId: string;
  /** ファイル名。名称未設定の文書は `名称未設定` などの名前。 */
  name: string;
  /** 絶対パス。名称未設定の文書（docs/spec/files.md の「新しく作る」）は `null`。 */
  path: string | null;
  /** 未保存の印。 */
  dirty: boolean;
}

/** フォルダのウィンドウの開いたフォルダ（本体の `FolderInfo`。docs/spec/folders.md）。 */
export interface FolderInfo {
  /** シンボリックリンクを解いた先の絶対パス。 */
  path: string;
  /** フォルダの名前。 */
  name: string;
}

/** 文書のウィンドウのタブ（本体の `TabsPayload`。イベント `document-tabs` の中身）。 */
export interface TabsState {
  /** 本体が変えるたびに増やす番号。古い知らせを捨てるのに使う。 */
  revision: number;
  /** タブ。左から順。 */
  tabs: TabInfo[];
  /** 選んでいるタブの文書の ID。タブが 0 個のフォルダのウィンドウなら `null`。 */
  selected: string | null;
  /** フォルダのウィンドウなら、開いたフォルダ。ほかの文書のウィンドウでは `null`（省くこともある）。 */
  folder?: FolderInfo | null;
}

/** タブの操作を本体に頼む。並びと選んでいるタブは本体が持ち、変えたらイベント `document-tabs` で届く。 */
export interface TabsBackend {
  /** 今のウィンドウのタブ。 */
  current(): Promise<TabsState>;
  /** そのタブを選ぶ。 */
  select(documentId: string): Promise<void>;
  /** 左から `number` 番目（1〜8。9 はいちばん右）のタブを選ぶ。 */
  selectNumber(number: number): Promise<void>;
  /** 右（`forward`）・左のタブを選ぶ。端からは反対の端へ回る。 */
  step(forward: boolean): Promise<void>;
  /** そのタブを閉じる（「タブを閉じる」と同じ手順。書けなければ本体がダイアログを出す）。 */
  close(documentId: string): Promise<void>;
}

export const tauriTabsBackend: TabsBackend = {
  current: () => invoke<TabsState>(DOCUMENT_WINDOW_TABS),
  async select(documentId) {
    await invoke(TAB_SELECT, { documentId });
  },
  async selectNumber(number) {
    await invoke(TAB_SELECT_NUMBER, { number });
  },
  async step(forward) {
    await invoke(TAB_STEP, { forward });
  },
  async close(documentId) {
    await invoke(TAB_CLOSE, { documentId });
  },
};

/**
 * 閉じる・保存・終了の前に、文書のまだ送っていない変更を送り切ったことを本体に知らせる（src-tauri/src/closing.rs）。
 * `complete` が偽なら、送れなかった変更が残っている（docs/spec/sync.md）。
 */
export async function notifyFlushed(documentId: string, complete = true): Promise<void> {
  await invoke(DOCUMENT_FLUSHED, { documentId, complete });
}

/** 同期が途切れて、まだ本体へ送れていない変更があるか（未保存の印を出し続けるか）を本体に知らせる（docs/spec/sync.md）。 */
export async function notifyUnsent(documentId: string, unsent: boolean): Promise<void> {
  await invoke(DOCUMENT_UNSENT, { documentId, unsent });
}

/**
 * 呼んだウィンドウの選んでいるタブの出し方（`"table"`・`"text"`、表の文書でなければ `null`）を本体に知らせる。
 * 本体は、前にある文書のウィンドウのものでメニューの「表示」の「表で表示」「テキストで表示」のチェックと押せるかを
 * 決める（docs/spec/table.md の「表の表示とテキストの表示の切り替え」）。
 */
export async function tauriViewMenu(mode: "table" | "text" | null): Promise<void> {
  await invoke(DOCUMENT_VIEW_MODE, { mode });
}

/**
 * 呼んだウィンドウの選んでいるタブのプレビューの出し方（`"editor"`・`"split"`・`"only"`、Markdown の文書でなければ
 * `null`）を本体に知らせる。本体は、前にある文書のウィンドウのものでメニューの「表示」の「プレビューを横に表示」
 * 「プレビューだけを表示」のチェックと押せるかを決める（docs/spec/preview.md の「配置と切り替え」）。
 */
export async function tauriPreviewMenu(mode: "editor" | "split" | "only" | null): Promise<void> {
  await invoke(DOCUMENT_PREVIEW_MODE, { mode });
}

/**
 * 帯のボタン（「元の場所に保存」「別の場所に保存」「ディスクの内容にする」「自分の内容を残す」「閉じる」）と、下端の欄の
 * 文字コードの要素で本体に頼むこと。
 */
export interface FileActions {
  saveInPlace(): Promise<void>;
  saveAs(): Promise<void>;
  useDisk(): Promise<void>;
  keepMine(): Promise<void>;
  /** 改行コードが混ざっていることの帯の「閉じる」（帯を消す。文書・ファイルは変えない）。 */
  dismissLineEndings(): Promise<void>;
  /** 文字コードの名前が `encoding` の文字コードで開き直す（確かめ・知らせは本体が出す）。 */
  reopen(encoding: string): Promise<void>;
}

/**
 * 文書の帯のボタンを本体に頼む（docs/spec/files.md の「ファイルがなくなったとき」の「元の場所に保存」「別の場所に保存」と、
 * 「未保存の変更があるとき」の「ディスクの内容にする」「自分の内容を残す」と、「文字コード」の「開き直す」）。
 */
export function tauriFileActions(documentId: string): FileActions {
  return {
    async saveInPlace() {
      await invoke(DOCUMENT_SAVE_IN_PLACE, { documentId });
    },
    async saveAs() {
      await invoke(DOCUMENT_SAVE_AS, { documentId });
    },
    async useDisk() {
      await invoke(DOCUMENT_USE_DISK, { documentId });
    },
    async keepMine() {
      await invoke(DOCUMENT_KEEP_MINE, { documentId });
    },
    async dismissLineEndings() {
      await invoke(DOCUMENT_DISMISS_LINE_ENDINGS, { documentId });
    },
    async reopen(encoding) {
      await invoke(DOCUMENT_REOPEN, { documentId, encoding });
    },
  };
}

/**
 * メニューの「名称変更…」を選んだら本体が前にある文書のウィンドウに送るイベント（src-tauri/src/menu.rs の
 * `MENU_RENAME`）。中身は `{ documentId }`。
 */
export const MENU_RENAME = "menu-rename";

/**
 * 文書 `documentId` のファイルの名前を `name` に変えるよう本体に頼む（名称変更の枠の「名称変更」。
 * docs/spec/files.md の「名称変更と移動」）。変えた・同じ名前だったら `null`、変えなかったら入力欄の下に出す理由の文。
 */
export function tauriRenameDocument(documentId: string, name: string): Promise<string | null> {
  return invoke<string | null>(DOCUMENT_RENAME, { documentId, name });
}

/** 本体から Channel で届いたもの（生のバイト列は ArrayBuffer、模したものは配列のこともある）をバイト列にする。 */
export function toBytes(message: ArrayBuffer | ArrayLike<number>): Uint8Array {
  return message instanceof ArrayBuffer ? new Uint8Array(message) : Uint8Array.from(message);
}

/**
 * Tauri の IPC で本体の同期の窓口と、文書 `documentId` についてやりとりする。画面→本体はコマンドの本文にバイト列を
 * そのまま入れ、本体→画面は Tauri の Channel でバイト列のまま受け取る（docs/adr/2026-11-28-window-sync-over-ipc.md）。
 * どの文書かは文書の ID で指す（docs/adr/2026-12-01-agent-color-by-name.md）。
 */
export function tauriSyncTransport(documentId: string): SyncTransport {
  return {
    connect(onMessage) {
      const channel = new Channel<ArrayBuffer | number[]>((message) => onMessage(toBytes(message)));
      return invoke<DocumentWindowInfo>(DOCUMENT_SYNC_CONNECT, { documentId, channel });
    },
    async send(message) {
      await invoke(DOCUMENT_SYNC, message, { headers: { [DOCUMENT_ID_HEADER]: documentId } });
    },
  };
}

/** 本体のコマンドの名前（src-tauri/src/commands/relaunch.rs）。 */
export const WINDOW_SESSION_STATE = "window_session_state";
export const WINDOW_RESTORE_STATE = "window_restore_state";

/**
 * タブの中身の出し方（本体の `with_editor_core::relaunch::TabView`）。Markdown の文書は `"editor"`・`"split"`・
 * `"preview"`、表の文書は `"table"`・`"text"`、それ以外の文書は `"editor"`。
 */
export type TabSessionView = "editor" | "split" | "preview" | "table" | "text";

/** ウィンドウの記録に書く・開き直したときに戻す、1 つのタブの表示の状態（docs/spec/app.md の「ウィンドウの記録」）。 */
export interface TabSessionState {
  documentId: string;
  /** カーソルの行と列（どちらも 1 から。列は行の先頭からの文字の数に 1 を足したもの）。 */
  cursorLine: number;
  cursorColumn: number;
  /** エディタの見えている範囲の一番上の行（1 から）。 */
  topLine: number;
  view: TabSessionView;
}

/** 右の欄に出している方（本体の `RightPane`）。隠していれば `null`。 */
export type RightPane = "agentEdits" | "comments" | null;

/** 画面が本体に知らせる、文書のウィンドウの表示の状態。 */
export interface WindowSessionState {
  tabs: TabSessionState[];
  rightPane: RightPane;
  /** フォルダのウィンドウのサイドバーの幅（px）。フォルダのウィンドウでなければ `null`。 */
  sidebarWidth: number | null;
  /** チャットの欄の出す・隠すと覚えている幅（docs/spec/chat.md の「覚えておく状態」）。 */
  chatPanel: ChatPanelState;
}

/** 起動のときに開き直したウィンドウで、画面に戻す表示の状態（本体の `WindowRestore`）。 */
export interface WindowRestoreState {
  tabs: TabSessionState[];
  rightPane: RightPane;
  sidebarWidth: number | null;
  /** 開く行のフォルダの絶対パス。 */
  expanded: string[];
  /** チャットの欄。記録にない・形が違うときは `null`（設定ファイルの値にする）。 */
  chatPanel: ChatPanelState | null;
}

/** ウィンドウの記録のために本体とやりとりする。単体テストでは模したものを渡す。 */
export interface WindowSessionBackend {
  /** このウィンドウの今の表示の状態を知らせる（本体が 1 秒後に記録に書く）。 */
  report(state: WindowSessionState): Promise<void>;
  /** このウィンドウを開き直したなら、戻す表示の状態（1 回だけ）。開き直したのでなければ `null`。 */
  restore(): Promise<WindowRestoreState | null>;
}

export const tauriWindowSession: WindowSessionBackend = {
  async report(state) {
    await invoke(WINDOW_SESSION_STATE, { ...state });
  },
  restore: () => invoke<WindowRestoreState | null>(WINDOW_RESTORE_STATE),
};
