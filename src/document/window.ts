import {
  type AgentEditsBackend,
  MENU_AGENT_EDITS,
  tauriAgentEditsBackend,
} from "../agent-edits/backend";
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
import { openRenameDialog, type RenameDialog } from "./rename-dialog";
import { createPrintRoot, MENU_PRINT, tauriPrintWindow } from "./print";
import { createToast } from "./toast";

export {
  CONTENT,
  DOCUMENT_FLUSH,
  DOCUMENT_FOLLOWED,
  DOCUMENT_IMPORTED,
  DOCUMENT_SAVE_STATUS,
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
 * 「プレビューを横に表示」「プレビューだけを表示」「コメントを追加」「検索」の項目、表の行・列のメニュー）。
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
  /** 次の描画を待つ（印刷の中身を入れてから頼むまで）。単体テストでは模したものを渡す。 */
  requestFrame?: (callback: () => void) => unknown;
  /** 単体テストで時計を差し替える。 */
  setTimer?: (callback: () => void, ms: number) => unknown;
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
) {
  const handlers = new Map<string, Map<string, Set<(payload: unknown) => void>>>();
  const subscriptions = new Map<string, Promise<() => void>>();
  let stopped = false;
  const stops: (() => void)[] = [];
  const deliver = (event: string, payload: unknown) => {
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
    requestFrame = (callback) => window.requestAnimationFrame(callback),
    setTimer,
  }: DocumentWindowOptions = {},
): Promise<DocumentWindow> {
  // 起動のときに開き直したウィンドウなら、戻す表示の状態（docs/spec/app.md の「開き直す」）。
  const restoring = session.restore().catch(() => null);
  const layout: DocumentLayout = createDocumentLayout();
  root.append(layout.element);
  const toast = createToast(setTimer);
  layout.element.append(toast.element);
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
  const router = createEventRouter(
    listen,
    () => shown?.documentId ?? null,
    () => renameDialog !== null,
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
        .report({ tabs, rightPane, sidebarWidth: sidebar?.width ?? null })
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
      notify: (message, ms) => toast.show(message, ms),
      isSelected: () => shown?.documentId === documentId,
      // 選んでいないタブの文書に記録が増えたら、そのタブに印を出す（docs/spec/agent-edits.md の「選んでいないタブの印」）。
      // ウィンドウが前面にあるかに依らず、本体が選んでいるタブには出さない。
      onAgentEdit: (edit) => {
        if (wanted !== documentId) tabBar.setMark(documentId, agentEditMark(edit));
      },
      onViewModeChange: () => {
        if (shown?.documentId === documentId) {
          reportViewMode(shown);
          reportCommentTarget();
        }
        scheduleReport();
      },
      restore,
      onSessionChange: scheduleReport,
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
    tab.activate();
    reportViewMode(tab);
    reportCommentTarget();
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

  const onKeyDown = (event: KeyboardEvent) => {
    // 名称変更の枠が出ている間は、タブの列を操作できない。
    if (renameDialog) return;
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

  const [initial, restored] = await Promise.all([tabsBackend.current(), restoring]);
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
  const unlisten = await Promise.all([
    listen(DOCUMENT_TABS, (payload) => void enqueue(payload as TabsState)),
    listen(MENU_AGENT_EDITS, () => layout.toggleSide("agent-edits")),
    listen(MENU_COMMENTS, () => layout.toggleSide("comments")),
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
  // 読み込んでいる間に変わっていれば、新しい知らせのほうが先に当たり、古いものは捨てる。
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
    applyTabs: enqueue,
    destroy() {
      destroyed = true;
      renameDialog?.close();
      window.removeEventListener("keydown", onKeyDown, true);
      unlisten.forEach((stop) => stop());
      for (const entry of entries.values()) entry.tab?.destroy();
      entries.clear();
      router.destroy();
      sidebar?.destroy();
      printRoot.element.remove();
    },
  };
}
