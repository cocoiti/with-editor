import { createEditAnnouncer, createLiveRegion, type LiveRegion } from "../agent-edits/announcer";
import {
  type AgentEditsBackend,
  MENU_AGENT_EDITS,
  tauriAgentEditsBackend,
  tauriAgentEditTarget,
} from "../agent-edits/backend";
import {
  AGENT_EDIT_MENU_EVENTS,
  type AgentEditMenuState,
  agentEditShortcut,
  NO_AGENT_EDIT_MENU,
} from "../agent-edits/keyboard";
import {
  listenOnCurrentWindow,
  MENU_FIND,
  MENU_FIND_NEXT,
  MENU_FIND_PREVIOUS,
  MENU_FIND_REPLACE,
  MENU_REDO,
  MENU_UNDO,
  MENU_USE_SELECTION_FOR_FIND,
  type WindowListen,
} from "../editor/edit-menu";
import {
  type CommentsBackend,
  MENU_ADD_COMMENT,
  MENU_COMMENTS,
  type ShowEditorMenu,
  tauriCommentsBackend,
  tauriCommentTarget,
  tauriEditorContextMenu,
} from "../comments/backend";
import {
  type FileActions,
  MENU_RENAME,
  notifyFlushed,
  notifyUnsent,
  type TabInfo,
  type TabsBackend,
  type TabsState,
  type RightPane,
  type TabSessionState,
  tauriFileActions,
  tauriRenameDocument,
  tauriWindowSession,
  type WindowSessionBackend,
  tauriSyncTransport,
  tauriTabsBackend,
  tauriPreviewMenu,
  tauriViewMenu,
} from "./backend";
import {
  FOLDER_CHANGED,
  FOLDER_SIDEBAR,
  type FolderBackend,
  tauriFolderBackend,
} from "../folders/backend";
import { createFolderSidebar, type FolderSidebar } from "../folders/sidebar";
import { DROP_TARGET, dropTargetActive } from "../app/backend";
import {
  type ChatBackend,
  type ChatPanelState,
  MENU_CHAT,
  MENU_NOTIFY_AGENT,
  tauriChatBackend,
} from "../chat/backend";
import { NOTIFIED_MESSAGE, NOTIFY_NOTICE_MS, notifyFailedMessage } from "../chat/notify";
import { type ChatPanel, createChatPanel, DEFAULT_CHAT_PANEL } from "../chat/panel";
import {
  DEFAULT_EDITOR_DISPLAY,
  type EditorDisplay,
  type EditorDisplayBackend,
  loadEditorDisplay,
  tauriEditorDisplayBackend,
} from "../editor/display";
import { type PreviewBackend, tauriPreviewBackend } from "../preview/backend";
import { MENU_PREVIEW_ONLY, MENU_PREVIEW_SPLIT, type PreviewMode } from "../preview/preview";
import { type ShowContextMenu, TABLE_CONTEXT_MENU, tauriContextMenu } from "../table/context-menu";
import { createDocumentLayout, type DocumentLayout, type SideMode, type TabParts } from "./layout";
import type { SyncTransport } from "./sync";
import {
  type DocumentTab,
  MENU_VIEW_TABLE,
  MENU_VIEW_TEXT,
  mountDocumentTab,
  type ViewMode,
} from "./tab";
import { agentEditMark, createTabBar, type TabBar } from "./tab-bar";
import { nextPane, type Pane, paneShortcut } from "./panes";
import { openRenameDialog, type RenameDialog } from "./rename-dialog";
import { createPrintRoot, MENU_PRINT, tauriPrintWindow } from "./print";
import { createToast } from "./toast";
import { createNoticeLog, type NoticeLog } from "./notice-log";

export {
  CONTENT,
  DOCUMENT_FLUSH,
  DOCUMENT_FOLLOWED,
  DOCUMENT_IMPORTED,
  DOCUMENT_SAVE_STATUS,
  DISMISS_LABEL,
  EXTERNAL_CHANGE_BANNER_ID,
  EXTERNAL_CHANGE_MESSAGE,
  FOLLOWED_NOTICE_MS,
  followedMessage,
  IMPORTED_MESSAGE,
  IMPORTED_NOTICE_MS,
  INVALID_ENCODING_BANNER_ID,
  invalidEncodingMessage,
  RESTORED_MESSAGE,
  RESTORED_NOTICE_MS,
  MISSING_BANNER_ID,
  MISSING_MESSAGE,
  MIXED_LINE_ENDINGS_BANNER_ID,
  mixedLineEndingsMessage,
  NOT_TEXT_BANNER_ID,
  NOT_TEXT_MESSAGE,
  SAVE_AS_LABEL,
  SAVE_BANNER_ID,
  SAVE_IN_PLACE_LABEL,
  type SaveStatus,
  KEEP_MINE_LABEL,
  SYNC_BANNER_ID,
  SHOW_TEXT_LABEL,
  SYNC_TROUBLE_MESSAGE,
  UNCLOSED_QUOTE_BANNER_ID,
  unclosedQuoteMessage,
  type ViewMode,
  USE_DISK_LABEL,
} from "./tab";
export type { FileActions } from "./backend";

/** 本体がタブの並びと選んでいるタブを送るイベント（src-tauri/src/tabs.rs）。 */
export const DOCUMENT_TABS = "document-tabs";

/**
 * 選んでいるタブの文書にだけ届けるイベント（メニューの「取り消す」「やり直す」「表で表示」「テキストで表示」
 * 「プレビューを横に表示」「プレビューだけを表示」「コメントを追加」「検索」「エージェントの編集」の項目、表の行・列の
 * メニュー）。
 */
const TO_SELECTED_TAB = new Set([
  MENU_UNDO,
  MENU_REDO,
  MENU_FIND,
  MENU_FIND_REPLACE,
  MENU_FIND_NEXT,
  MENU_FIND_PREVIOUS,
  MENU_USE_SELECTION_FOR_FIND,
  MENU_VIEW_TABLE,
  MENU_VIEW_TEXT,
  MENU_PREVIEW_SPLIT,
  MENU_PREVIEW_ONLY,
  TABLE_CONTEXT_MENU,
  MENU_ADD_COMMENT,
  ...AGENT_EDIT_MENU_EVENTS.map(([event]) => event),
]);

export interface DocumentWindowOptions {
  /** 文書の同期の相手。単体テストでは模したものを渡す。 */
  transport?: (documentId: string) => SyncTransport;
  /** 本体からこのウィンドウへのイベントを受け取る。単体テストでは模したものを渡す。 */
  listen?: WindowListen;
  /** 文書を送り切ったこと（`complete` が偽なら、送れなかった変更が残っていること）を本体に知らせる。単体テストでは模したものを渡す。 */
  flushed?: (documentId: string, complete: boolean) => Promise<void>;
  /** 同期が途切れてまだ本体へ送れていない変更があるかを本体に知らせる。単体テストでは模したものを渡す。 */
  unsent?: (documentId: string, unsent: boolean) => Promise<void>;
  /** 帯のボタンで本体に頼む。単体テストでは模したものを渡す。 */
  fileActions?: (documentId: string) => FileActions;
  /** エージェントの編集の見え方のために本体とやりとりする。単体テストでは模したものを渡す。 */
  agentEdits?: (documentId: string) => AgentEditsBackend;
  /** コメントのスレッドについて本体とやりとりする。単体テストでは模したものを渡す。 */
  comments?: (documentId: string) => CommentsBackend;
  /**
   * 選んでいるタブで「コメントを追加」を押せるかを本体に知らせ、メニューの「編集」の「コメントを追加」を合わせて
   * もらう。単体テストでは模したものを渡す。
   */
  commentTarget?: (enabled: boolean) => Promise<void>;
  /**
   * 選んでいるタブでメニューの「編集」の「エージェントの編集」の項目を押せるかを本体に知らせ、メニューを合わせてもらう。
   * 単体テストでは模したものを渡す。
   */
  agentEditTarget?: (target: AgentEditMenuState) => Promise<void>;
  /** エディタのコンテキストメニューを出す。単体テストでは模したものを渡す。 */
  editorMenu?: ShowEditorMenu;
  /** タブの操作を本体に頼む。単体テストでは模したものを渡す。 */
  tabs?: TabsBackend;
  /**
   * 選んでいるタブの出し方（表の文書でなければ `null`）を本体に知らせ、メニューの「表で表示」「テキストで表示」の
   * チェックと押せるかを合わせてもらう。単体テストでは模したものを渡す。
   */
  viewMenu?: (mode: ViewMode | null) => Promise<void>;
  /**
   * 選んでいるタブのプレビューの出し方（Markdown の文書でなければ `null`）を本体に知らせ、メニューの
   * 「プレビューを横に表示」「プレビューだけを表示」のチェックと押せるかを合わせてもらう。単体テストでは模したものを渡す。
   */
  previewMenu?: (mode: PreviewMode | null) => Promise<void>;
  /** 表の行の番号・列の見出しのメニューを出す。単体テストでは模したものを渡す。 */
  contextMenu?: ShowContextMenu;
  /** プレビューのリンクと手元の画像のために本体とやりとりする。単体テストでは模したものを渡す。 */
  previewBackend?: (documentId: string) => PreviewBackend;
  /** フォルダのウィンドウのサイドバーのために本体とやりとりする。単体テストでは模したものを渡す。 */
  folders?: FolderBackend;
  /**
   * 名称変更の枠の「名称変更」で、文書のファイルの名前を変えるよう本体に頼む。変えた・同じ名前だったら `null`、
   * 変えなかったら理由の文。単体テストでは模したものを渡す。
   */
  renameDocument?: (documentId: string, name: string) => Promise<string | null>;
  /** ウィンドウの記録（docs/spec/app.md の「ウィンドウの復元」）のために本体とやりとりする。単体テストでは模したものを渡す。 */
  session?: WindowSessionBackend;
  /** 印刷の中身を整えたあと、このウィンドウを印刷するよう本体に頼む。単体テストでは模したものを渡す。 */
  print?: () => Promise<void>;
  /** エディタの表示の設定（文字の種類と大きさ・行の折り返し）を本体から読み、変わったら受け取る。単体テストでは模したものを渡す。 */
  editorDisplay?: EditorDisplayBackend;
  /** チャットの欄（docs/spec/chat.md の「チャットの欄」）の本体とのやりとり。単体テストでは模したものを渡す。 */
  chat?: ChatBackend;
  /** 次の描画を待つ（印刷の中身を入れてから頼むまで）。単体テストでは模したものを渡す。 */
  requestFrame?: (callback: () => void) => unknown;
  /** 単体テストで時計を差し替える。 */
  setTimer?: (callback: () => void, ms: number) => unknown;
  /** 単体テストで今の時刻（通知の一覧の行の時刻）を差し替える。 */
  now?: () => Date;
  /** 単体テストで視差効果を減らす設定（通知のフェード）を差し替える。 */
  reducedMotion?: () => boolean;
}

/**
 * 選んでいるタブの部品を通して見た、文書のウィンドウの枠。`banners`・`editor`・`showBanner`・`hideBanner` は
 * 選んでいるタブのもの、ほかはウィンドウのもの。
 */
export interface DocumentWindowLayout extends Omit<TabParts, "side" | "comments" | "statusBar"> {
  readonly element: HTMLElement;
  readonly tabBar: HTMLElement;
  readonly side: HTMLElement;
  readonly switcher: HTMLElement;
  readonly statusBar: HTMLElement;
  readonly sideMode: SideMode;
  setSideVisible(visible: boolean): void;
  setSideMode(mode: SideMode): void;
}

export interface DocumentWindow {
  readonly layout: DocumentWindowLayout;
  readonly tabBar: TabBar;
  /** フォルダのウィンドウのサイドバー。フォルダのウィンドウでなければ `null`。 */
  readonly sidebar: FolderSidebar | null;
  /** タブの文書。左から順（作りかけのものは入らない）。 */
  readonly tabs: readonly DocumentTab[];
  /** 選んでいるタブの文書（タブが 0 個のフォルダのウィンドウでは読めない）。 */
  readonly selected: DocumentTab;
  /** 選んでいるタブの文書の `Y.Doc`・情報・エディタ。 */
  readonly doc: DocumentTab["doc"];
  readonly info: DocumentTab["info"];
  readonly editor: DocumentTab["editor"];
  /**
   * 最初に選んでいたタブの文書に、本体から正本の内容が初めて届いたら解決する（フォルダのウィンドウでは、サイドバーが
   * 開いたフォルダの中身を初めて読み終えるのも待つ）。
   */
  readonly synced: Promise<void>;
  /** 出ている名称変更の枠（docs/spec/files.md の「名称変更の枠」）。出ていなければ `null`。 */
  readonly renameDialog: RenameDialog | null;
  /** 印刷の中身を入れる要素（`@media print` でだけ出る）。 */
  readonly printRoot: HTMLElement;
  /** 見えない読み上げの要素（docs/spec/agent-edits.md の「読み上げ」）。 */
  readonly liveRegion: HTMLElement;
  /** 通知の一覧（docs/spec/app.md の「通知」の「通知の一覧」）。 */
  readonly noticeLog: NoticeLog;
  /** ウィンドウの右端のチャットの欄（docs/spec/chat.md の「チャットの欄」）。 */
  readonly chatPanel: ChatPanel;
  /** 本体から届いたタブの並び（`document-tabs` と同じ）を当て、選んでいるタブを出し終えたら解決する。 */
  applyTabs(state: TabsState): Promise<void>;
  destroy(): void;
}

/** 表示の状態が変わってから本体に知らせるまでの間（ms）。続けて変わっても、この間に 1 回だけ知らせる。 */
export const SESSION_REPORT_MS = 200;

/** 右の欄の中身（画面の名前）と、本体の名前。 */
const RIGHT_PANES: readonly (readonly [SideMode, Exclude<RightPane, null>])[] = [
  ["agent-edits", "agentEdits"],
  ["comments", "comments"],
];

/** ペイロードが特定の文書あてなら、その文書の ID。 */
function documentIdOf(payload: unknown): string | null {
  if (typeof payload !== "object" || payload === null) return null;
  const id = (payload as { documentId?: unknown }).documentId;
  return typeof id === "string" ? id : null;
}

/**
 * このウィンドウあてのイベントを、タブの文書ごとに振り分ける。ペイロードに `documentId` がある
 * イベントはその文書のタブだけに、「取り消す」「やり直す」は選んでいるタブだけに、ほか（セッションの変化など）は
 * すべてのタブに届ける。イベントごとに本体からは 1 回だけ受け取る。
 */
function createEventRouter(
  listen: WindowListen,
  selected: () => string | null,
  blocked: () => boolean,
  intercept: (event: string) => boolean,
) {
  const handlers = new Map<string, Map<string, Set<(payload: unknown) => void>>>();
  const subscriptions = new Map<string, Promise<() => void>>();
  let stopped = false;
  const stops: (() => void)[] = [];
  const deliver = (event: string, payload: unknown) => {
    // フォーカスがチャットの欄の送る欄にあるときの「取り消す」「やり直す」は、送る欄に効かせて文書には届けない。
    if (intercept(event)) return;
    const byDocument = handlers.get(event);
    if (!byDocument) return;
    // 名称変更の枠が出ている間は、選んでいるタブの文書を操作するメニューの項目を効かせない。
    if (TO_SELECTED_TAB.has(event) && blocked()) return;
    const target = TO_SELECTED_TAB.has(event) ? selected() : documentIdOf(payload);
    for (const [documentId, set] of byDocument) {
      if (target !== null && documentId !== target) continue;
      for (const handler of [...set]) handler(payload);
    }
  };
  return {
    /** 文書 `documentId` のタブが使う受け取り口。 */
    forDocument(documentId: string): WindowListen {
      return async (event, handler) => {
        let byDocument = handlers.get(event);
        if (!byDocument) {
          byDocument = new Map();
          handlers.set(event, byDocument);
        }
        let set = byDocument.get(documentId);
        if (!set) {
          set = new Set();
          byDocument.set(documentId, set);
        }
        set.add(handler);
        let subscription = subscriptions.get(event);
        if (!subscription) {
          subscription = listen(event, (payload) => deliver(event, payload));
          subscriptions.set(event, subscription);
          void subscription.then((stop) => (stopped ? stop() : stops.push(stop)));
        }
        await subscription;
        return () => {
          set.delete(handler);
          if (set.size === 0) byDocument.delete(documentId);
        };
      };
    },
    destroy() {
      stopped = true;
      stops.splice(0).forEach((stop) => stop());
      subscriptions.clear();
      handlers.clear();
    },
  };
}

/** Cmd+1〜Cmd+9（番号のタブ）・Cmd+Shift+]・Cmd+Shift+[（右・左のタブ）を本体への頼みにする。該当しなければ null。 */
export function tabShortcut(
  event: Pick<KeyboardEvent, "metaKey" | "ctrlKey" | "altKey" | "shiftKey" | "key" | "code">,
): { number: number } | { forward: boolean } | null {
  if (!event.metaKey || event.ctrlKey || event.altKey) return null;
  if (event.shiftKey) {
    if (event.code === "BracketRight" || event.key === "]" || event.key === "}")
      return { forward: true };
    if (event.code === "BracketLeft" || event.key === "[" || event.key === "{")
      return { forward: false };
    return null;
  }
  const digit = /^Digit([1-9])$/.exec(event.code)?.[1] ?? /^[1-9]$/.exec(event.key)?.[0];
  return digit ? { number: Number(digit) } : null;
}

/**
 * 文書のウィンドウを root の中に作る（docs/spec/app.md の「ウィンドウ」「タブ」）。上端にタブの列を出し、
 * タブの文書ごとに本体の正本と同期する（docs/spec/sync.md）。タブの並びと選んでいるタブは本体が持ち、イベント
 * `document-tabs` で届いたら、増えたタブの文書を作り、なくなったタブの文書を捨て、選んでいるタブの文書を枠に入れる。
 * 右の欄の出す・隠すと、「エージェントの編集」「コメント」のどちらを出すかはウィンドウごとに保つ。
 */
export async function mountDocumentWindow(
  root: HTMLElement,
  {
    transport = tauriSyncTransport,
    listen = listenOnCurrentWindow,
    flushed = notifyFlushed,
    unsent = notifyUnsent,
    fileActions = tauriFileActions,
    agentEdits = tauriAgentEditsBackend,
    comments = tauriCommentsBackend,
    commentTarget = tauriCommentTarget,
    agentEditTarget = tauriAgentEditTarget,
    editorMenu = tauriEditorContextMenu,
    tabs: tabsBackend = tauriTabsBackend,
    viewMenu = tauriViewMenu,
    previewMenu = tauriPreviewMenu,
    contextMenu = tauriContextMenu,
    previewBackend = tauriPreviewBackend,
    folders = tauriFolderBackend,
    renameDocument = tauriRenameDocument,
    session = tauriWindowSession,
    print = tauriPrintWindow,
    editorDisplay = tauriEditorDisplayBackend,
    chat = tauriChatBackend,
    requestFrame = (callback) => window.requestAnimationFrame(callback),
    setTimer,
    now,
    reducedMotion,
  }: DocumentWindowOptions = {},
): Promise<DocumentWindow> {
  // 起動のときに開き直したウィンドウなら、戻す表示の状態（docs/spec/app.md の「開き直す」）。
  const restoring = session.restore().catch(() => null);
  const layout: DocumentLayout = createDocumentLayout();
  root.append(layout.element);
  const toast = createToast({ setTimer, reducedMotion });
  layout.element.append(toast.element);
  // 通知の一覧は、ウィンドウで実際に出した通知だけを覚える（docs/spec/app.md の「通知」）。
  const noticeLog = createNoticeLog({ now });
  layout.setNoticeButton(noticeLog.button);
  // 読み上げの要素（docs/spec/agent-edits.md の「読み上げ」）。ウィンドウに 1 つ置き、すべてのタブが使う。
  const live: LiveRegion = createLiveRegion();
  layout.element.append(live.element);
  // 印刷の中身（docs/spec/editor.md の「プリント」）。`@media print` では、文書のウィンドウの中でこれだけを出す。
  const printRoot = createPrintRoot();
  root.append(printRoot.element);
  const request = (action: Promise<void>) => {
    action.catch((error: unknown) => console.error("タブの操作を本体に頼めません", error));
  };
  const tabBar = createTabBar({
    onSelect: (documentId) => request(tabsBackend.select(documentId)),
    onClose: (documentId) => request(tabsBackend.close(documentId)),
  });
  layout.tabBar.append(tabBar.element);

  /** 作った（作っている）タブの文書。 */
  const entries = new Map<string, { promise: Promise<DocumentTab>; tab: DocumentTab | null }>();
  let order: TabInfo[] = [];
  /** 本体が選んでいるタブ。 */
  let wanted: string | null = null;
  /** 枠に入れているタブ。 */
  let shown: DocumentTab | null = null;
  let revision = -1;
  let destroyed = false;
  /** 出ている名称変更の枠と、その枠で名前を変える文書。 */
  let renameDialog: RenameDialog | null = null;
  let renaming: string | null = null;
  /** チャットの欄（設定ファイル・記録を読んだあとに作る）。 */
  let chatPanel: ChatPanel | null = null;
  /**
   * 通知を出し、ウィンドウの通知の一覧に覚える（docs/spec/app.md の「通知」）。タブが 2 つ以上あるときは、どの文書の
   * 通知かを一覧の行の頭に書く。
   */
  const showNotice = (message: string, ms: number, documentId: string) => {
    toast.show(message, ms);
    const name =
      order.length >= 2
        ? (order.find((info) => info.documentId === documentId)?.name ?? null)
        : null;
    noticeLog.add(message, name);
  };
  const router = createEventRouter(
    listen,
    () => shown?.documentId ?? null,
    () => renameDialog !== null,
    (event) => {
      if ((event !== MENU_UNDO && event !== MENU_REDO) || !chatPanel?.composerFocused())
        return false;
      if (event === MENU_UNDO) chatPanel.composer.undo();
      else chatPanel.composer.redo();
      return true;
    },
  );
  const reportViewMode = (tab: DocumentTab | null) => {
    viewMenu(tab?.viewMode ?? null).catch((error: unknown) =>
      console.error("表示の切り替えを本体に知らせられません", error),
    );
    previewMenu(tab?.previewMode ?? null).catch((error: unknown) =>
      console.error("プレビューの出し方を本体に知らせられません", error),
    );
  };
  /** 本体に知らせた「コメントを追加」を押せるか。 */
  let reportedTarget: boolean | null = null;
  const reportCommentTarget = () => {
    const enabled = shown?.canAddComment() ?? false;
    if (enabled === reportedTarget) return;
    reportedTarget = enabled;
    commentTarget(enabled).catch((error: unknown) =>
      console.error("コメントを追加できるかを本体に知らせられません", error),
    );
  };

  /** 本体に知らせた「エージェントの編集」の項目を押せるか。 */
  let reportedAgentEditTarget: string | null = null;
  const reportAgentEditTarget = () => {
    const target = shown?.agentEditMenuState() ?? NO_AGENT_EDIT_MENU;
    const key = JSON.stringify(target);
    if (key === reportedAgentEditTarget) return;
    reportedAgentEditTarget = key;
    agentEditTarget(target).catch((error: unknown) =>
      console.error("エージェントの編集の項目を押せるかを本体に知らせられません", error),
    );
  };
  // 選んでいるタブの文書に入った編集を読ませる（docs/spec/agent-edits.md の「読み上げ」）。
  const announcer = createEditAnnouncer({
    say: (message) => live.say(message),
    setTimer,
    lineOf: (documentId, edit) => entries.get(documentId)?.tab?.agentEdits.lineOf(edit) ?? null,
  });

  /**
   * エディタの表示の設定。アプリで 1 つで、変わったらすべてのタブ（選んでいないタブを含む）に開き直さずに当てる
   * （docs/spec/editor.md の「文字の種類と大きさ」「折り返し」）。
   */
  let display: EditorDisplay = DEFAULT_EDITOR_DISPLAY;
  /** 本体から設定の変化を受け取ったか（受け取っていれば、そのあとに読み終えた値では戻さない）。 */
  let displayReceived = false;
  const applyDisplay = (next: EditorDisplay) => {
    display = next;
    for (const entry of entries.values()) entry.tab?.setDisplay(next);
  };

  /** 開き直したタブの、まだ当てていない表示の状態。 */
  const restoreTabs = new Map<string, TabSessionState>();
  /** 表示の状態を本体に知らせるのを待っているか。 */
  let reportPending = false;
  const scheduleReport = () => {
    if (reportPending || destroyed) return;
    reportPending = true;
    (setTimer ?? ((callback, ms) => window.setTimeout(callback, ms)))(() => {
      reportPending = false;
      if (destroyed) return;
      const tabs = order
        .map((info) => entries.get(info.documentId)?.tab)
        .filter((tab): tab is DocumentTab => tab != null)
        .map((tab) => tab.sessionState());
      const rightPane = layout.side.hidden
        ? null
        : (RIGHT_PANES.find(([mode]) => mode === layout.sideMode)?.[1] ?? null);
      session
        .report({
          tabs,
          rightPane,
          sidebarWidth: sidebar?.width ?? null,
          chatPanel: chatPanel?.state ?? DEFAULT_CHAT_PANEL,
        })
        .catch((error: unknown) =>
          console.error("ウィンドウの表示の状態を本体に知らせられません", error),
        );
    }, SESSION_REPORT_MS);
  };
  layout.onSideChange(scheduleReport);

  const createTab = (documentId: string) => {
    const restore = restoreTabs.get(documentId);
    restoreTabs.delete(documentId);
    const promise = mountDocumentTab({
      documentId,
      transport: transport(documentId),
      listen: router.forDocument(documentId),
      flushed: (complete) => flushed(documentId, complete),
      unsent: (pending) => unsent(documentId, pending),
      fileActions: fileActions(documentId),
      agentEdits: agentEdits(documentId),
      comments: comments(documentId),
      editorMenu,
      revealComments: () => layout.showSide("comments"),
      onCommentTargetChange: () => {
        if (shown?.documentId === documentId) reportCommentTarget();
      },
      contextMenu,
      previewBackend: previewBackend(documentId),
      notify: (message, ms) => showNotice(message, ms, documentId),
      isSelected: () => shown?.documentId === documentId,
      // 選んでいないタブの文書に記録が増えたら、そのタブに印を出す（docs/spec/agent-edits.md の「選んでいないタブの印」）。
      // ウィンドウが前面にあるかに依らず、本体が選んでいるタブには出さない。
      onAgentEdit: (edit) => {
        if (wanted !== documentId) tabBar.setMark(documentId, agentEditMark(edit));
        else announcer.added(documentId, edit);
      },
      announce: (message) => live.say(message),
      onAgentEditTargetChange: () => {
        if (shown?.documentId === documentId) reportAgentEditTarget();
      },
      onViewModeChange: () => {
        if (shown?.documentId === documentId) {
          reportViewMode(shown);
          reportCommentTarget();
          reportAgentEditTarget();
        }
        scheduleReport();
      },
      restore,
      onSessionChange: scheduleReport,
      display,
      setTimer,
    });
    const entry = { promise, tab: null as DocumentTab | null };
    entries.set(documentId, entry);
    void promise.then(
      (tab) => {
        if (entries.get(documentId) !== entry || destroyed) {
          tab.destroy();
          return;
        }
        entry.tab = tab;
        // 作っている間にエディタの表示の設定が変わっていたら合わせる。
        tab.setDisplay(display);
        // 作っている間に「別の場所に保存」で名前が変わっていたら合わせる。
        const info = order.find((t) => t.documentId === documentId);
        if (info) tab.rename(info.name, info.path === null);
        scheduleReport();
      },
      (error: unknown) => console.error(`タブの文書 ${documentId} を開けません`, error),
    );
    return entry;
  };

  const show = (tab: DocumentTab) => {
    if (shown === tab) return;
    shown?.deactivate();
    layout.showTab(tab.parts);
    shown = tab;
    // タブを切り替えても通知の一覧の枠は閉じない（docs/spec/app.md の「通知」）。
    noticeLog.hold(() => tab.activate());
    reportViewMode(tab);
    reportCommentTarget();
    reportAgentEditTarget();
  };

  /** サイドバーに当てた、選んでいるタブの文書。 */
  let revealed: string | null | undefined;
  const updateSidebar = (state: TabsState) => {
    if (!sidebar) return;
    const path = order.find((tab) => tab.documentId === state.selected)?.path ?? null;
    const reveal = state.selected !== revealed;
    revealed = state.selected;
    sidebar
      .setCurrent(path, reveal)
      .catch((error: unknown) => console.error("サイドバーに今の文書を出せません", error));
  };

  const apply = async (state: TabsState) => {
    if (destroyed || state.revision < revision) return;
    revision = state.revision;
    order = state.tabs;
    // 待っている間にほかのタブを選んだら、待っていた分は読ませない。
    if (wanted !== state.selected) announcer.reset();
    wanted = state.selected;
    // タブを選んだら、そのタブの印を消す。
    if (state.selected !== null) tabBar.setMark(state.selected, null);
    tabBar.render(order, state.selected ?? "");
    updateSidebar(state);
    const ids = new Set(order.map((tab) => tab.documentId));
    for (const [documentId, entry] of entries) {
      if (ids.has(documentId)) continue;
      entries.delete(documentId);
      // 名前を変えようとしている文書のタブが閉じたら、枠も閉じる。
      if (renaming === documentId) renameDialog?.close();
      if (shown && shown.documentId === documentId) shown = null;
      entry.tab?.destroy();
    }
    for (const documentId of ids) {
      if (!entries.has(documentId)) createTab(documentId);
    }
    // 「別の場所に保存」で名前が変わったタブの文書は、表の文書かどうかを決め直す（docs/spec/table.md）。
    for (const info of order)
      entries.get(info.documentId)?.tab?.rename(info.name, info.path === null);
    if (state.selected === null) {
      // タブが 0 個のフォルダのウィンドウ（docs/spec/folders.md の「フォルダのウィンドウ」）。
      shown?.deactivate();
      shown = null;
      layout.showEmpty();
      reportViewMode(null);
      reportCommentTarget();
      reportAgentEditTarget();
      return;
    }
    const entry = entries.get(state.selected);
    if (!entry) return;
    const tab = await entry.promise;
    // 待っている間に別のタブが選ばれたり閉じたりしたら、そちらに任せる。
    if (destroyed || wanted !== state.selected || entries.get(state.selected) !== entry) return;
    show(tab);
  };

  // 本体から届いた順に当てる。
  let applying: Promise<void> = Promise.resolve();
  const enqueue = (state: TabsState) => {
    applying = applying
      .then(() => apply(state))
      .catch((error: unknown) => {
        console.error("タブを出せません", error);
      });
    return applying;
  };

  /** F6 で移る欄（docs/spec/app.md の「欄を移る（F6）」）。今の配置で出している欄だけを、この順に並べる。 */
  const panes = (): Pane[] => {
    const list: Pane[] = [];
    const add = (name: string, container: HTMLElement, target: HTMLElement | null | undefined) => {
      if (target) list.push({ name, container, focus: () => target.focus() });
    };
    /**
     * ふだんはフォーカスしない要素（タブ・ボタンのない帯）にフォーカスを置く。押したときにフォーカスを取らないよう、
     * フォーカスが離れたら tabindex を外す。
     */
    const addUnfocusable = (
      name: string,
      container: HTMLElement,
      target: HTMLElement | undefined,
    ) => {
      if (!target) return;
      list.push({
        name,
        container,
        focus: () => {
          if (!target.hasAttribute("tabindex")) {
            target.tabIndex = -1;
            target.addEventListener("blur", () => target.removeAttribute("tabindex"), {
              once: true,
            });
          }
          target.focus();
        },
      });
    };
    if (sidebar?.visible) add("sidebar", sidebar.element, sidebar.tree);
    const tab = shown;
    if (tab && wanted !== null) addUnfocusable("tabs", layout.tabBar, tabBar.tab(tab.documentId));
    if (tab) {
      const banner = tab.parts.banners.querySelector<HTMLElement>(".banner") ?? undefined;
      const button = banner?.querySelector<HTMLElement>("button");
      if (button) add("banners", tab.parts.banners, button);
      else addUnfocusable("banners", tab.parts.banners, banner);
      const editorPane = tab.editorPane;
      if (editorPane)
        list.push({ name: "editor", container: editorPane, focus: () => tab.focus() });
      const previewPane = tab.previewPane;
      if (previewPane) add("preview", previewPane, previewPane);
    }
    if (!layout.side.hidden)
      add(
        "side",
        layout.side,
        layout.switcher.querySelector<HTMLElement>('[role="tab"][aria-selected="true"]'),
      );
    if (chatPanel?.open) add("chat", chatPanel.element, chatPanel.composer.field);
    // 文字コードの要素がないとき（タブが 0 個のフォルダのウィンドウ）は、通知の一覧のボタン。
    add("status", layout.statusBar, tab ? tab.encoding.element : noticeLog.button);
    return list;
  };
  /** シート・ダイアログを出しているか（その間は F6 が効かない）。通知の一覧の枠は数えない。 */
  const dialogShown = () =>
    renameDialog !== null ||
    document.querySelector('dialog[open], [role="dialog"]:not(.notice-log-panel)') !== null;

  const onPaneKey = (event: KeyboardEvent) => {
    const forward = paneShortcut(event);
    if (forward === null || dialogShown()) return;
    event.preventDefault();
    event.stopPropagation();
    // 通知の一覧の枠を出しているときは、閉じてから、下端の欄から数えて次・前の欄に移す。
    let from = document.activeElement;
    if (noticeLog.panel) {
      noticeLog.close();
      from = noticeLog.button;
    }
    nextPane(panes(), from, forward)?.focus();
  };

  const onKeyDown = (event: KeyboardEvent) => {
    // 名称変更の枠が出ている間は、タブの列と選んでいるタブの文書を操作できない。
    if (renameDialog) return;
    const command = agentEditShortcut(event);
    if (command) {
      // メニューの項目を押せないときもここに届く。本文は変えない（Option+Delete・Cmd+Delete とは別のキー）。
      event.preventDefault();
      event.stopPropagation();
      shown?.runAgentEdit(command);
      return;
    }
    const shortcut = tabShortcut(event);
    if (!shortcut) return;
    event.preventDefault();
    event.stopPropagation();
    request(
      "number" in shortcut
        ? tabsBackend.selectNumber(shortcut.number)
        : tabsBackend.step(shortcut.forward),
    );
  };
  window.addEventListener("keydown", onKeyDown, true);

  /** メニューの「名称変更…」: 選んでいるタブの文書の名称変更の枠を出す（docs/spec/files.md の「名称変更の枠」）。 */
  const openRename = (documentId: string | null) => {
    const tab = shown;
    if (renameDialog || destroyed || !tab || (documentId !== null && documentId !== tab.documentId))
      return;
    const name = order.find((info) => info.documentId === tab.documentId)?.name ?? tab.info.name;
    renaming = tab.documentId;
    renameDialog = openRenameDialog({
      container: layout.element,
      name,
      submit: (next) => renameDocument(tab.documentId, next),
      onClose: () => {
        renameDialog = null;
        renaming = null;
        if (!destroyed && shown === tab) tab.focus();
      },
    });
  };

  /**
   * メニューの「プリント…」: 本体が送り切ったあと、選んでいるタブの今の出し方の中身を印刷の要素に入れ、描き終えてから（プレビューの図はライトのテーマで描き直してから）
   * 本体に印刷を頼む（docs/spec/editor.md の「プリント」）。ほかのタブあて・名称変更の枠が出ているときは何もしない。
   */
  const startPrint = (documentId: string | null) => {
    const tab = shown;
    if (renameDialog || destroyed || !tab || (documentId !== null && documentId !== tab.documentId))
      return;
    printRoot.show(tab.printSource(), () => {
      if (destroyed) return;
      requestFrame(() => {
        if (destroyed) return;
        print().catch((error: unknown) => console.error("印刷を本体に頼めません", error));
      });
    });
  };

  /**
   * メニューの「編集」の「エージェントに知らせる」（Cmd+Shift+Enter。docs/spec/chat.md の「エージェントに知らせる」）:
   * 選んでいるタブの文書と、そのエディタで今選んでいる範囲を本文なしのメッセージとして本体に送る。フォーカス・選択範囲・
   * 送る欄の打ちかけの文字は変えない。チャットの欄を出していれば履歴の一番下に足して一番下までスクロールし、隠して
   * いれば欄は出さずに通知を出す。本体がエラーを返したら、欄を出しているかに関わらず理由の通知を出す。
   */
  const notifyAgent = () => {
    const tab = shown;
    const panel = chatPanel;
    if (destroyed || !tab || !panel) return;
    const documentId = tab.documentId;
    // 押した時点の範囲で作る（本体が受け取るまでに本文が変わっても、押した時点の位置と文字を送る）。
    const selection = tab.notifySelection();
    chat.notify(documentId, selection).then(
      (message) => {
        if (destroyed) return;
        if (panel.open) panel.history.add(message, { own: true });
        else showNotice(NOTIFIED_MESSAGE, NOTIFY_NOTICE_MS, documentId);
      },
      (error: unknown) => {
        if (!destroyed) showNotice(notifyFailedMessage(error), NOTIFY_NOTICE_MS, documentId);
      },
    );
  };

  /**
   * メニューの「表示」の「エージェントの編集」: 一覧を出したら最初の行に（行がなければ動かさない）、右の欄を隠したら
   * エディタにフォーカスを移す（docs/spec/agent-edits.md の「編集の一覧」）。
   */
  const toggleAgentEdits = () => {
    layout.toggleSide("agent-edits");
    if (!shown) return;
    if (layout.side.hidden) shown.focus();
    else shown.agentEdits.focusList();
  };

  // 開き直したのではないウィンドウのチャットの欄は、設定ファイルの値で出す・隠す（docs/spec/chat.md の「覚えておく状態」）。
  const chatDefaults = chat.panelSettings().catch((): ChatPanelState => DEFAULT_CHAT_PANEL);
  const [initial, restored, chatDefault] = await Promise.all([
    tabsBackend.current(),
    restoring,
    chatDefaults,
  ]);
  for (const tab of restored?.tabs ?? []) restoreTabs.set(tab.documentId, tab);
  const restoredPane = RIGHT_PANES.find(([, name]) => name === restored?.rightPane)?.[0];
  if (restoredPane) layout.showSide(restoredPane);
  // フォルダのウィンドウなら、左端にサイドバーを置く（docs/spec/folders.md）。開き直したウィンドウでも出して開く。
  const sidebar = initial.folder
    ? createFolderSidebar({
        folder: initial.folder,
        backend: folders,
        initialWidth: restored?.sidebarWidth,
        initialExpanded: restored?.expanded,
        onWidthChange: scheduleReport,
      })
    : null;
  if (sidebar) layout.setSidebar(sidebar.element);
  chatPanel = createChatPanel({
    backend: chat,
    initial: restored?.chatPanel ?? chatDefault,
    setVisible: (element, width) => {
      layout.setChatPanel(element, width !== null);
      // 通知（.toast）はエディタの側の右下に重ねる（docs/spec/app.md の「通知」）。
      layout.element.style.setProperty("--chat-panel-width", `${width ?? 0}px`);
    },
    onChange: (state) => {
      // どのウィンドウでも、出した・隠した・幅を変え終えたら、新しいウィンドウに当てる値を書き換える。
      chat
        .setPanelSettings(state)
        .catch((error: unknown) => console.error("チャットの欄の状態を設定に書けません", error));
      scheduleReport();
    },
    // 隠したときにフォーカスが欄の中にあったら、エディタ（表・プレビューの欄）に戻す。タブが 0 個ならウィンドウ。
    restoreFocus: () => {
      if (shown) shown.focus();
      else (document.activeElement as HTMLElement | null)?.blur?.();
    },
  });
  const panel = chatPanel;
  // 欄にはサイドバーが入るので、サイドバーを作ってから受け取る。
  window.addEventListener("keydown", onPaneKey, true);
  const unlisten = await Promise.all([
    // 受け取れなくても（本体を模したテストなど）、ウィンドウは開いた時点の設定で出す。
    editorDisplay
      .onChange((next) => {
        displayReceived = true;
        applyDisplay(next);
      })
      .catch(() => () => {}),
    listen(DOCUMENT_TABS, (payload) => void enqueue(payload as TabsState)),
    listen(MENU_AGENT_EDITS, () => toggleAgentEdits()),
    listen(MENU_COMMENTS, () => layout.toggleSide("comments")),
    listen(MENU_CHAT, () => panel.toggle()),
    listen(MENU_NOTIFY_AGENT, () => notifyAgent()),
    listen(MENU_RENAME, (payload) => openRename(documentIdOf(payload))),
    listen(MENU_PRINT, (payload) => startPrint(documentIdOf(payload))),
    listen(DROP_TARGET, (payload) => layout.setDropTarget(dropTargetActive(payload))),
    ...(sidebar
      ? [
          listen(FOLDER_CHANGED, (payload) => {
            const paths = (payload as { paths?: unknown }).paths;
            if (!Array.isArray(paths)) return;
            sidebar
              .refresh(paths.filter((p): p is string => typeof p === "string"))
              .catch((error: unknown) => console.error("サイドバーを読み直せません", error));
          }),
          listen(FOLDER_SIDEBAR, (payload) => {
            sidebar.setVisible((payload as { visible?: unknown }).visible !== false);
          }),
        ]
      : []),
  ]);
  // 受け取り始めたあとに読む。読んでいる間に変わった通知のほうが新しければ、読んだ値では戻さない。
  const loadedDisplay = await loadEditorDisplay(editorDisplay);
  if (!displayReceived) applyDisplay(loadedDisplay);
  // 読み込んでいる間に変わっていれば、新しい通知のほうが先に当たり、古いものは捨てる。
  const latest = await tabsBackend.current();
  await enqueue(latest);
  const first = latest.selected === null ? undefined : entries.get(latest.selected);
  const synced = Promise.all([
    first ? first.promise.then((tab) => tab.synced) : Promise.resolve(),
    sidebar?.ready,
  ]).then(() => undefined);

  const selected = () => {
    if (!shown) throw new Error("選んでいるタブの文書がまだありません");
    return shown;
  };
  const windowLayout: DocumentWindowLayout = {
    element: layout.element,
    tabBar: layout.tabBar,
    side: layout.side,
    switcher: layout.switcher,
    statusBar: layout.statusBar,
    get sideMode() {
      return layout.sideMode;
    },
    get banners() {
      return selected().parts.banners;
    },
    get editor() {
      return selected().parts.editor;
    },
    showBanner: (id, content, kind) => selected().parts.showBanner(id, content, kind),
    hideBanner: (id) => selected().parts.hideBanner(id),
    setSideVisible: (visible) => layout.setSideVisible(visible),
    setSideMode: (mode) => layout.setSideMode(mode),
  };

  return {
    layout: windowLayout,
    tabBar,
    sidebar,
    get tabs() {
      return order
        .map((info) => entries.get(info.documentId)?.tab)
        .filter((tab): tab is DocumentTab => tab != null);
    },
    get selected() {
      return selected();
    },
    get doc() {
      return selected().doc;
    },
    get info() {
      return selected().info;
    },
    get editor() {
      return selected().editor;
    },
    synced,
    get renameDialog() {
      return renameDialog;
    },
    printRoot: printRoot.element,
    liveRegion: live.element,
    noticeLog,
    chatPanel: panel,
    applyTabs: enqueue,
    destroy() {
      destroyed = true;
      renameDialog?.close();
      noticeLog.destroy();
      panel.destroy();
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("keydown", onPaneKey, true);
      unlisten.forEach((stop) => stop());
      for (const entry of entries.values()) entry.tab?.destroy();
      entries.clear();
      router.destroy();
      sidebar?.destroy();
      printRoot.element.remove();
    },
  };
}
