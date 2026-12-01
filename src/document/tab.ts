import type { StateEffect } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import * as Y from "yjs";
import { type AgentEditsUi, createAgentEditsUi } from "../agent-edits/agent-edits";
import type { AgentEditsBackend } from "../agent-edits/backend";
import {
  AGENT_EDIT_MENU_EVENTS,
  type AgentEditCommand,
  type AgentEditMenuState,
  NO_AGENT_EDIT_MENU,
} from "../agent-edits/keyboard";
import type { AgentEdit } from "../agent-edits/store";
import { type CommentsBackend, MENU_ADD_COMMENT, type ShowEditorMenu } from "../comments/backend";
import { type CommentsUi, createCommentsUi } from "../comments/comments";
import type { ChatSelection } from "../chat/backend";
import { selectionOf } from "../chat/notify";
import { connectEditMenu, connectFindMenu, type WindowListen } from "../editor/edit-menu";
import { type EditorHandle, mountEditor } from "../editor/editor";
import { DEFAULT_EDITOR_DISPLAY, type EditorDisplay, sameDisplay } from "../editor/display";
import { isMarkdownDocument } from "../editor/markdown";
import type { PreviewBackend } from "../preview/backend";
import {
  createPreview,
  MENU_PREVIEW_ONLY,
  MENU_PREVIEW_SPLIT,
  nextPreviewMode,
  type Preview,
  type PreviewMode,
} from "../preview/preview";
import { editorScroller } from "../preview/scroll-sync";
import { type ShowContextMenu, TABLE_CONTEXT_MENU } from "../table/context-menu";
import { createTableView, type TableView } from "../table/grid";
import { cellAddress, delimiterForName } from "../table/table";
import type { PrintSource } from "./print";
import type { FileActions, TabSessionState, TabSessionView } from "./backend";
import {
  createEncodingStatus,
  DOCUMENT_REOPENED,
  type EncodingStatus,
  REOPENED_NOTICE_MS,
  reopenedMessage,
} from "./encoding";
import {
  cellLabel,
  createCursorStatus,
  createLineEndingStatus,
  cursorLabel,
  type LineEnding,
} from "./cursor-status";
import { createTabParts, type TabParts } from "./layout";
import {
  createDocumentSync,
  type DocumentWindowInfo,
  type MixedLineEndings,
  type SyncTransport,
} from "./sync";
import { t } from "../i18n";

/** 文書の内容を入れる `Y.Text` の名前（本体の `with_editor_core::document::CONTENT`）。 */
export const CONTENT = "content";

/** 同期できないときの帯（docs/spec/sync.md）。 */
export const SYNC_BANNER_ID = "sync";
export const SYNC_TROUBLE_MESSAGE = t("sync.trouble");

/** 保存できないときの帯（docs/spec/files.md の「保存」）。文言は本体が作る（`保存できません: {理由}`）。 */
export const SAVE_BANNER_ID = "save";

/** ファイルがなくなったときの帯（docs/spec/files.md の「ファイルがなくなったとき」）。 */
export const MISSING_BANNER_ID = "missing";
export const MISSING_MESSAGE = t("files.missing");
export const SAVE_IN_PLACE_LABEL = t("files.missing.saveInPlace");
export const SAVE_AS_LABEL = t("files.missing.saveAs");

/** アプリの外で文書の文字コードとして正しくない内容に変わったときの帯（docs/spec/files.md の「外部の変更」）。 */
export const INVALID_ENCODING_BANNER_ID = "invalid-encoding";
/** 文字コードの名前が `name` の文書の、文字コードとして正しくない内容の帯の文言。 */
export const invalidEncodingMessage = (name: string) =>
  t("files.external.invalidEncoding", { name });

/** アプリの外でテキストでない（バイナリの）内容に変わったときの帯（docs/spec/files.md の「外部の変更」）。 */
export const NOT_TEXT_BANNER_ID = "not-text";
export const NOT_TEXT_MESSAGE = t("files.external.notText");

/** 表で表示しているときに閉じない引用符があるときの帯（docs/spec/table.md の「形が正しくないとき」）。 */
export const UNCLOSED_QUOTE_BANNER_ID = "table-unclosed-quote";
export const unclosedQuoteMessage = (line: number) => t("table.unclosedQuote", { line });
export const SHOW_TEXT_LABEL = t("table.showText");

/** メニューの「表示」の「表で表示」「テキストで表示」で、本体が前にある文書のウィンドウに送るイベント（src-tauri/src/menu.rs）。 */
export const MENU_VIEW_TABLE = "menu-view-table";
export const MENU_VIEW_TEXT = "menu-view-text";

/** 表の文書のタブの中身の出し方。表の文書でなければ `null`。 */
export type ViewMode = "table" | "text";

/** 読んだファイルの LF と CRLF が混ざっていたときの帯（docs/spec/files.md の「改行コード」の「混ざっているとき」）。 */
export const MIXED_LINE_ENDINGS_BANNER_ID = "mixed-line-endings";
/** 数 `mixed` の、保存すると文書の改行コード `lineEnding` にそろう帯の文言。 */
export const mixedLineEndingsMessage = (mixed: MixedLineEndings, lineEnding: LineEnding) =>
  t("files.mixedLineEndings", { lf: mixed.lf, crlf: mixed.crlf, to: lineEnding });
export const DISMISS_LABEL = t("common.close");

/** 未保存の間にアプリの外でファイルが変わったときの帯（docs/spec/files.md の「未保存の変更があるとき」）。 */
export const EXTERNAL_CHANGE_BANNER_ID = "external-change";
export const EXTERNAL_CHANGE_MESSAGE = t("files.external.unsaved");
export const USE_DISK_LABEL = t("files.external.useDisk");
export const KEEP_MINE_LABEL = t("files.external.keepMine");

/** 外部の変更を取り込んだときの知らせ（docs/spec/files.md の「外部の変更」）。 */
export const IMPORTED_MESSAGE = t("files.external.imported");
export const IMPORTED_NOTICE_MS = 3000;

/**
 * アプリの外で名前・場所が変わったファイルを追いかけたときの知らせ（docs/spec/files.md の「名前の変更・移動を追いかける」）。
 * 同時に内容を取り込んだときも、この知らせだけを出す。
 */
export const followedMessage = (name: string) => t("files.followed", { name });
export const FOLLOWED_NOTICE_MS = 3000;

/** 控えから復元した文書を開いたときの知らせ（docs/spec/files.md の「復元」）。 */
export const RESTORED_MESSAGE = t("files.recovery.restored");
export const RESTORED_NOTICE_MS = 3000;

/** 本体が外部の変更を取り込んだことを知らせるイベント（src-tauri/src/closing.rs）。 */
export const DOCUMENT_IMPORTED = "document-imported";

/** 本体がアプリの外での名前・場所の変更を追いかけたことを知らせるイベント（src-tauri/src/lib.rs）。中身の `name` は新しいファイル名。 */
export const DOCUMENT_FOLLOWED = "document-followed";

/** 閉じる・保存・終了の前に、本体が送り切らせるイベント（src-tauri/src/closing.rs）。 */
export const DOCUMENT_FLUSH = "document-flush";

/** 本体が保存の状態を送るイベント（src-tauri/src/closing.rs）。 */
export const DOCUMENT_SAVE_STATUS = "document-save-status";

/** 本体の保存の状態（`with_editor_core::save::SaveStatus`）。題名・タブの未保存の印は本体が付ける。 */
export interface SaveStatus {
  dirty: boolean;
  /** 帯の文言（`保存できません: {理由}`）。書けていれば `null`。 */
  error: string | null;
  /** ファイルがなくなっている。 */
  missing?: boolean;
  /** アプリの外で文書の文字コードとして正しくない内容に変わったときの、その文字コードの名前。 */
  invalidEncoding?: string | null;
  /** アプリの外でテキストでない内容に変わった。 */
  notText?: boolean;
  /** 未保存の間にアプリの外でファイルが変わった（外部の変更の帯）。 */
  externalChange?: boolean;
  /** 文書の文字コードの名前（下端の欄の文字コードの要素）。 */
  encoding?: string;
  /** 文書の文字コードが BOM 付きか。 */
  bom?: boolean;
  /** 保存するときに書く改行コード（下端の欄の改行コードの要素）。 */
  lineEnding?: LineEnding;
  /** 読んだファイルの LF と CRLF が混ざっていたときの、その数（改行コードが混ざっていることの帯）。 */
  mixedLineEndings?: MixedLineEndings | null;
}

export interface DocumentTabOptions {
  /** 本体の文書の ID。 */
  documentId: string;
  transport: SyncTransport;
  /** このタブの文書あてのイベント（src/document/window.ts が振り分けたもの）を受け取る。 */
  listen: WindowListen;
  /** 送り切ったことを本体に知らせる。`complete` が偽なら、送れなかった変更が残っている。 */
  flushed: (complete: boolean) => Promise<void>;
  /** 同期が途切れてまだ本体へ送れていない変更があるか（未保存の印を出し続けるか）を本体に知らせる。 */
  unsent?: (unsent: boolean) => Promise<void>;
  /** 帯のボタンで本体に頼む。 */
  fileActions: FileActions;
  /** エージェントの編集の見え方のために本体とやりとりする。 */
  agentEdits: AgentEditsBackend;
  /** コメントのスレッドについて本体とやりとりする。 */
  comments: CommentsBackend;
  /** エディタのコンテキストメニューを出す。選ばれた「コメントを追加」はイベント `menu-add-comment` で届く。 */
  editorMenu?: ShowEditorMenu;
  /** 右の欄を「コメント」にして出す（このタブを選んでいるときだけ効く）。 */
  revealComments?(): void;
  /** 「コメントを追加」できるか（{@link DocumentTab.canAddComment}）が変わったかもしれないとき。 */
  onCommentTargetChange?(): void;
  /** 表の行の番号・列の見出しのメニューを出す。選ばれた項目はイベント `table-context-menu` で届く。 */
  contextMenu?: ShowContextMenu;
  /** プレビューのリンクと手元の画像のために本体とやりとりする。 */
  previewBackend?: PreviewBackend;
  /** 知らせを出す（外部の変更の取り込みは選んでいるタブのときだけ、復元は本体が知らせたときに呼ぶ）。 */
  notify(message: string, ms: number): void;
  /** このタブを選んでいるか。 */
  isSelected(): boolean;
  /** この文書のエージェントの編集の記録が増えた（選んでいないタブの印と読み上げ。docs/spec/agent-edits.md）。 */
  onAgentEdit?(edit: AgentEdit): void;
  /** 読み上げの要素に文を入れる（docs/spec/agent-edits.md の「読み上げ」）。 */
  announce?(message: string): void;
  /** メニューの「エージェントの編集」の項目を押せるか（{@link DocumentTab.agentEditMenuState}）が変わったかもしれないとき。 */
  onAgentEditTargetChange?(): void;
  /**
   * 表で表示かテキストで表示か（{@link DocumentTab.viewMode}）、またはプレビューの出し方・出せるか
   * （{@link DocumentTab.previewMode}）が変わったとき。
   */
  onViewModeChange?(): void;
  /**
   * 起動のときにウィンドウを開き直したタブなら、戻す表示の状態（docs/spec/app.md の「開き直す」）。出し方は開いたらすぐ、
   * カーソルとスクロールの位置は正本の内容が初めて届いたら当てる。
   */
  restore?: Omit<TabSessionState, "documentId">;
  /** カーソル・スクロールの位置が変わったとき（ウィンドウの記録に書く。{@link DocumentTab.sessionState}）。 */
  onSessionChange?(): void;
  /** 本文の文字の種類と大きさ・行の折り返しの設定（docs/spec/editor.md の「表示」）。既定は設定の既定値。 */
  display?: EditorDisplay;
  /** 単体テストで時計を差し替える。 */
  setTimer?: (callback: () => void, ms: number) => unknown;
}

/** 文書のウィンドウの 1 つのタブの文書。 */
export interface DocumentTab {
  readonly documentId: string;
  readonly doc: Y.Doc;
  /** 文書のウィンドウの枠に入れる部品。 */
  readonly parts: TabParts;
  readonly info: DocumentWindowInfo;
  readonly editor: EditorHandle;
  readonly agentEdits: AgentEditsUi;
  readonly comments: CommentsUi;
  /** 下端の欄の文字コードの要素（docs/spec/app.md の「ウィンドウ」）。 */
  readonly encoding: EncodingStatus;
  /** 今の選択に「コメントを追加」できるか（文字を選んでいて、表で表示していない）。 */
  canAddComment(): boolean;
  /**
   * メニューの「編集」の「エージェントの編集」の項目を押せるか。表で表示している・「プレビューだけ」のときは
   * どれも押せない（docs/spec/agent-edits.md の「メニューとキー」）。
   */
  agentEditMenuState(): AgentEditMenuState;
  /** メニューの「エージェントの編集」の項目をエディタのカーソルに効かせる（押せないときは何もしない）。 */
  runAgentEdit(command: AgentEditCommand): void;
  /**
   * 「エージェントに知らせる」で送る、エディタで選んでいる範囲（docs/spec/chat.md の「選んでいる範囲」）。範囲を選んで
   * いない・表で表示している・「プレビューだけ」のときは null。選択範囲もフォーカスも変えない。
   */
  notifySelection(): ChatSelection | null;
  /** F6 で移る「エディタ」の欄（表で表示しているなら表、「プレビューだけ」なら `null`。docs/spec/app.md の「欄を移る」）。 */
  readonly editorPane: HTMLElement | null;
  /** F6 で移る「プレビュー」の欄（プレビューを出していなければ `null`）。 */
  readonly previewPane: HTMLElement | null;
  /** 表の文書なら、表で表示かテキストで表示か。表の文書でなければ `null`。 */
  readonly viewMode: ViewMode | null;
  /** 表の文書の表（表の文書になったことがなければ `null`）。 */
  readonly table: TableView | null;
  /** 表で表示・テキストで表示にする。表の文書でなければ何もしない。 */
  setViewMode(mode: ViewMode): void;
  /** Markdown の文書なら、プレビューの出し方（docs/spec/preview.md）。Markdown の文書でなければ `null`。 */
  readonly previewMode: PreviewMode | null;
  /** プレビューの欄と境目。 */
  readonly preview: Preview;
  /** プレビューの出し方を変える。Markdown の文書でなければ何もしない。 */
  setPreviewMode(mode: PreviewMode): void;
  /**
   * 文書のファイル名が変わった（「別の場所に保存」・名称未設定の文書の最初の保存）。表の文書かどうかと、ハイライトを
   * 決め直す。`untitled` は名称未設定の文書（パスのない文書）か。
   */
  rename(name: string, untitled?: boolean): void;
  /**
   * 印刷する中身（docs/spec/editor.md の「プリント」）。表で表示しているなら表、「プレビューだけ」ならプレビューの欄、
   * ほかは画面の本文全体のソース。
   */
  printSource(): PrintSource;
  /**
   * ウィンドウの記録に書く表示の状態（docs/spec/app.md の「ウィンドウの記録」）。見えている範囲の一番上の行は、
   * 選んでいない間は最後に選んでいたときのもの。
   */
  sessionState(): TabSessionState;
  /** 本体から正本の内容が初めて届いたら解決する。 */
  readonly synced: Promise<void>;
  /** 枠から外す前に呼ぶ。スクロールの位置を覚え、外している間に入った変更に合わせて位置をずらし続ける。 */
  deactivate(): void;
  /** 枠に入れたあとに呼ぶ。覚えたスクロールの位置に戻し、エディタにフォーカスを置く。 */
  activate(): void;
  /** エディタ（表で表示しているなら表、プレビューだけならプレビューの欄）にフォーカスを戻す（名称変更の枠を閉じたとき）。 */
  focus(): void;
  /**
   * 本文の文字の種類と大きさ・行の折り返しの設定を当て直す（docs/spec/editor.md の「文字の種類と大きさ」「折り返し」）。
   * カーソルと選択は変えない。文字が変わったときはエディタの一番上に見えている行を保ち、折り返しが変わったときは
   * カーソルが見える位置までスクロールする（選んでいないタブは、次に選んだときに）。
   */
  setDisplay(display: EditorDisplay): void;
  destroy(): void;
}

/**
 * 1 つのタブの文書を作る。本体の正本と同期を始め（docs/spec/sync.md）、エディタ（docs/spec/editor.md）と
 * メニューの「取り消す」「やり直す」をつなぎ、右の欄・下端の欄・エディタにエージェントの編集の見え方
 * （docs/spec/agent-edits.md）を入れる。取り消しの履歴・検索の欄・カーソル・帯はこのタブが持つ。
 * 画面の `Y.Doc` の client ID は Yjs の既定の乱数にする（本体とは別）。
 */
export async function mountDocumentTab({
  documentId,
  transport,
  listen,
  flushed,
  unsent,
  fileActions,
  agentEdits,
  comments,
  editorMenu,
  revealComments,
  onCommentTargetChange,
  contextMenu,
  previewBackend,
  notify,
  isSelected,
  onAgentEdit,
  announce,
  onAgentEditTargetChange,
  onViewModeChange,
  restore,
  onSessionChange,
  display: initialDisplay = DEFAULT_EDITOR_DISPLAY,
  setTimer,
}: DocumentTabOptions): Promise<DocumentTab> {
  let display = initialDisplay;
  const parts = createTabParts();
  const doc = new Y.Doc();
  const ytext = doc.getText(CONTENT);
  let markSynced: () => void = () => {};
  const synced = new Promise<void>((resolve) => {
    markSynced = resolve;
  });
  const ask = (action: () => Promise<void>) => () => {
    action().catch((error: unknown) => console.error("保存を本体に頼めません", error));
  };
  /** 文言と、左から並べるボタン（押したら本体に頼む）の帯の中身。 */
  const bannerWithButtons = (
    message: string,
    buttons: readonly (readonly [string, () => Promise<void>])[],
  ) => {
    const content = document.createDocumentFragment();
    const text = document.createElement("span");
    text.textContent = message;
    content.append(text);
    for (const [label, action] of buttons) {
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = label;
      button.addEventListener("click", ask(action));
      content.append(button);
    }
    return content;
  };
  /** ボタンのある帯を、出すときだけ作る（ボタンを押している間に作り直さない）。 */
  const toggleButtonBanner = (id: string, shown: boolean | undefined, create: () => Node) => {
    if (!shown) parts.hideBanner(id);
    else if (!parts.banners.querySelector(`[data-banner="${id}"]`))
      parts.showBanner(id, create(), "warning");
  };
  // 下端の欄の文字コードの要素。選んだ文字コードで開き直すのは本体に頼む（docs/spec/files.md の「開き直す」）。
  const encodingStatus = createEncodingStatus({
    onChoose: (name) => ask(() => fileActions.reopen(name))(),
  });
  // 下端の欄の行と列の要素と改行コードの要素（docs/spec/app.md の「ウィンドウ」）。
  const cursorStatus = createCursorStatus();
  const lineEndingStatus = createLineEndingStatus();
  /** 名称未設定の文書（パスがない。docs/spec/files.md の「新しく作る」）か。最初の保存で偽になる。 */
  let untitled = false;
  /** `ファイルが見つかりません` の帯が出ているか。 */
  let missingNow = false;
  // 読み直すファイルがない文書（帯が出ている文書・名称未設定の文書）は開き直せない。
  const updateEncodingEnabled = () => encodingStatus.setEnabled(!missingNow && !untitled);
  const showStatus = ({
    error,
    missing,
    invalidEncoding,
    notText,
    externalChange,
    encoding,
    bom,
    lineEnding,
    mixedLineEndings,
  }: {
    error?: string | null;
    missing?: boolean;
    invalidEncoding?: string | null;
    notText?: boolean;
    externalChange?: boolean;
    encoding?: string;
    bom?: boolean;
    lineEnding?: LineEnding;
    mixedLineEndings?: MixedLineEndings | null;
  }) => {
    encodingStatus.set(encoding ?? "UTF-8", bom ?? false);
    lineEndingStatus.set(lineEnding);
    missingNow = missing ?? false;
    updateEncodingEnabled();
    if (error) parts.showBanner(SAVE_BANNER_ID, error, "error");
    else parts.hideBanner(SAVE_BANNER_ID);
    toggleButtonBanner(MISSING_BANNER_ID, missing, () =>
      bannerWithButtons(MISSING_MESSAGE, [
        [SAVE_IN_PLACE_LABEL, fileActions.saveInPlace],
        [SAVE_AS_LABEL, fileActions.saveAs],
      ]),
    );
    if (invalidEncoding)
      parts.showBanner(
        INVALID_ENCODING_BANNER_ID,
        invalidEncodingMessage(invalidEncoding),
        "warning",
      );
    else parts.hideBanner(INVALID_ENCODING_BANNER_ID);
    if (notText) parts.showBanner(NOT_TEXT_BANNER_ID, NOT_TEXT_MESSAGE, "warning");
    else parts.hideBanner(NOT_TEXT_BANNER_ID);
    toggleButtonBanner(EXTERNAL_CHANGE_BANNER_ID, externalChange, () =>
      bannerWithButtons(EXTERNAL_CHANGE_MESSAGE, [
        [USE_DISK_LABEL, fileActions.useDisk],
        [KEEP_MINE_LABEL, fileActions.keepMine],
      ]),
    );
    showMixedLineEndings(
      mixedLineEndings ? mixedLineEndingsMessage(mixedLineEndings, lineEnding ?? "LF") : null,
    );
  };
  /** 改行コードが混ざっていることの帯。文言が変わったときだけ作り直す（数え直して数が変わったとき）。 */
  const showMixedLineEndings = (message: string | null) => {
    const shown = parts.banners.querySelector<HTMLElement>(
      `[data-banner="${MIXED_LINE_ENDINGS_BANNER_ID}"]`,
    );
    if (message === null) parts.hideBanner(MIXED_LINE_ENDINGS_BANNER_ID);
    else if (shown?.querySelector("span")?.textContent !== message)
      parts.showBanner(
        MIXED_LINE_ENDINGS_BANNER_ID,
        bannerWithButtons(message, [[DISMISS_LABEL, fileActions.dismissLineEndings]]),
        "warning",
      );
  };
  const sync = createDocumentSync(doc, transport, {
    setTimer,
    onSynced: () => markSynced(),
    // つなぎ直したときも、本体の今の状態に合わせる。
    onConnected: (connected) => {
      untitled = connected.path === null;
      showStatus({ ...connected, error: connected.saveError });
    },
    onTrouble: (troubled) => {
      if (troubled) parts.showBanner(SYNC_BANNER_ID, SYNC_TROUBLE_MESSAGE, "error");
      else parts.hideBanner(SYNC_BANNER_ID);
    },
    onUnsent: (pending) => {
      unsent?.(pending).catch((error: unknown) =>
        console.error("送れていない変更があることを本体に知らせられません", error),
      );
    },
  });

  const info = await sync.start();
  // 本体は、復元した文書のうち選ぶタブの文書が初めてつないだときだけ `restored` を付ける。
  if (info.restored) notify(RESTORED_MESSAGE, RESTORED_NOTICE_MS);
  let tableView: TableView | null = null;
  let mode: ViewMode | null = null;
  /** プレビューだけを表示しているか（プレビューを作ったら決まる）。 */
  let previewHidesEditor = () => false;
  const agentEditsUi = createAgentEditsUi(parts, doc, {
    listen,
    backend: agentEdits,
    announce,
    focusEditor: () => focusTab(),
    selectRange: (from) => {
      // プレビューだけを表示しているときは、隠れたエディタのカーソル・選択範囲を変えない
      // （docs/spec/preview.md の「プレビューだけ」）。
      if (mode !== "table" && previewHidesEditor()) return true;
      // 表で表示しているときは、一覧の行を押すと範囲の始まりを含むセルを選ぶ。
      if (mode !== "table" || !tableView) return false;
      tableView.selectAt(from);
      tableView.activate();
      return true;
    },
  });
  const stopAgentEdits = agentEditsUi.store.onEditAdded((edit) => onAgentEdit?.(edit));
  const stopAgentEditTarget = agentEditsUi.store.subscribe(() => onAgentEditTargetChange?.());
  // 接続中のエージェント（残りの幅）の右に、行と列・改行コード・文字コードの順に置く。
  parts.statusBar.append(cursorStatus.element, lineEndingStatus.element, encodingStatus.element);
  const commentsUi = createCommentsUi(parts.comments, doc, ytext, {
    listen,
    backend: comments,
    reveal: () => {
      if (isSelected()) revealComments?.();
    },
    // 表で表示・プレビューだけを表示しているときは、エディタを隠している。
    isEditorHidden: () => mode === "table" || previewHidesEditor(),
    flush: () => sync.flush(),
  });
  /**
   * 行と列の要素を出し直す。表で表示しているなら選んでいるセルの番地、「プレビューだけ」なら出さず、
   * ほかはエディタのカーソル（選択の終わり）の行と列。
   */
  const showCursor = () => {
    if (mode === "table" && tableView) {
      const { row, column } = tableView.selected;
      cursorStatus.set(cellLabel(cellAddress(row, column)));
    } else if (previewHidesEditor()) cursorStatus.set(null);
    else if (editorView) {
      const { anchor, head } = editorView.state.selection.main;
      cursorStatus.set(cursorLabel(editorView.state.doc, anchor, head));
    }
  };
  let editorView: EditorView | null = null;
  // 選んでいない間のスクロールの位置。変更が入るたびに位置をずらす（docs/spec/sync.md の SYNC-012）。
  let scroll: StateEffect<unknown> | null = null;
  /** 開き直したタブを選んでいない間の、選んだときにエディタの一番上に来るようにする行の先頭の位置。 */
  let restoreTopAt: number | null = null;
  const editor = mountEditor(parts.editor, {
    ytext,
    fileName: info.name,
    untitled: info.path === null,
    display,
    extensions: [
      // コメントの強調はエージェントの編集の強調より内側に描く（docs/spec/comments.md の「範囲の強調」）。
      commentsUi.extension,
      agentEditsUi.extension,
      EditorView.updateListener.of((update) => {
        if (scroll && update.docChanged) scroll = scroll.map(update.changes) ?? null;
        if (restoreTopAt !== null && update.docChanged)
          restoreTopAt = update.changes.mapPos(restoreTopAt);
        if (update.selectionSet || update.docChanged) {
          onCommentTargetChange?.();
          onAgentEditTargetChange?.();
          showCursor();
        }
        if (update.selectionSet) onSessionChange?.();
      }),
      // 右クリック（Control+クリック）では選択を変えず、macOS の標準のコンテキストメニューを出す
      // （docs/spec/comments.md の「付ける」）。
      EditorView.domEventHandlers({
        mousedown(event) {
          if (event.button !== 2 && !(event.button === 0 && event.ctrlKey)) return false;
          event.preventDefault();
          return true;
        },
        contextmenu(event, view) {
          event.preventDefault();
          view.focus();
          editorMenu?.(commentsUi.canAdd()).catch((error: unknown) =>
            console.error("エディタのメニューを出せません", error),
          );
          return true;
        },
      }),
    ],
  });

  editorView = editor.view;
  const preview = createPreview({
    host: parts.editor,
    editor: editor.view.dom,
    ytext,
    setTimer,
    backend: previewBackend,
    notify: (message, ms) => {
      if (isSelected()) notify(message, ms);
    },
    editorScroller: editorScroller(editor.view),
  });
  let markdown = isMarkdownDocument(info.name, info.path === null);
  previewHidesEditor = () => preview.mode === "only";
  showCursor();
  /** 最後に選んでいたときの、見えている範囲の一番上の行（1 から）。 */
  let topLine = restore?.topLine ?? 1;
  const measureTopLine = () => {
    if (isSelected() && editor.view.dom.isConnected && editor.view.scrollDOM.clientHeight > 0)
      topLine = firstVisibleLine(editor.view);
    return topLine;
  };
  const onScroll = () => {
    measureTopLine();
    onSessionChange?.();
  };
  editor.view.scrollDOM.addEventListener("scroll", onScroll);
  /** エディタを出しているならエディタに、プレビューだけならプレビューの欄にフォーカスを置く。 */
  const focusContent = () => {
    if (preview.mode === "only") preview.pane.focus();
    else {
      placeDomSelection(editor.view);
      editor.view.focus();
    }
  };
  /** プレビューの出し方を変える（docs/spec/preview.md の「配置と切り替え」）。 */
  const setPreviewMode = (next: PreviewMode) => {
    if (!markdown || next === preview.mode) return;
    const editorWasHidden = preview.mode === "only";
    preview.setMode(next);
    showCursor();
    if (isSelected() && (editorWasHidden || next === "only")) focusContent();
    onViewModeChange?.();
  };
  /** メニューの「プレビューを横に表示」「プレビューだけを表示」。 */
  const choosePreview = (chosen: "split" | "only") => {
    if (!markdown) {
      // 本体がチェックを戻せるよう、今の出し方を知らせ直す。
      onViewModeChange?.();
      return;
    }
    setPreviewMode(nextPreviewMode(preview.mode, chosen));
  };

  const showUnclosedBanner = (line: number | null) => {
    if (line === null || mode !== "table") {
      parts.hideBanner(UNCLOSED_QUOTE_BANNER_ID);
      return;
    }
    const content = document.createDocumentFragment();
    const text = document.createElement("span");
    text.textContent = unclosedQuoteMessage(line);
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = SHOW_TEXT_LABEL;
    button.addEventListener("click", () => setViewMode("text"));
    content.append(text, button);
    parts.showBanner(UNCLOSED_QUOTE_BANNER_ID, content, "warning");
  };
  const ensureTable = (delimiter: NonNullable<ReturnType<typeof delimiterForName>>) => {
    if (tableView) {
      tableView.setDelimiter(delimiter);
      return tableView;
    }
    tableView = createTableView({
      ytext,
      delimiter,
      undoManager: editor.undoManager,
      notify: (message, ms) => {
        if (isSelected()) notify(message, ms);
      },
      onUnclosedQuoteChange: showUnclosedBanner,
      onSelectedChange: () => showCursor(),
      showContextMenu: contextMenu,
      agentEdits: {
        store: agentEditsUi.store,
        revert: agentEditsUi.revert,
        confirm: agentEditsUi.confirm,
      },
    });
    parts.editor.append(tableView.element);
    return tableView;
  };
  /** 表で表示とテキストで表示を切り替える（docs/spec/table.md の「表の表示とテキストの表示の切り替え」）。 */
  const switchTo = (next: ViewMode | null) => {
    const previous = mode;
    mode = next;
    const view = editor.view;
    if (next === "table" && tableView) {
      // テキストで表示から表で表示にしたら、カーソルのある位置を含むセルを選ぶ（開いたときは A1）。
      const offset = previous === "text" ? view.state.selection.main.head : undefined;
      // 表の後ろにテキストの行が透けないよう、テキストのエディタを隠す。CodeMirror の基本のテーマは `.cm-editor` に
      // `display: flex !important` を付けるので、important で隠す（docs/spec/table.md の「切り替え」）。
      view.dom.style.setProperty("display", "none", "important");
      tableView.show(offset);
      if (isSelected()) tableView.activate();
    } else {
      view.dom.style.removeProperty("display");
      if (tableView?.visible) {
        // 表で表示からテキストで表示にしたら、選んでいたセルのテキストの先頭にカーソルを置く。
        const offset = Math.min(tableView.selectedOffset(), view.state.doc.length);
        tableView.hide();
        view.dispatch({
          selection: { anchor: offset },
          effects: EditorView.scrollIntoView(offset, { y: "center" }),
        });
        if (isSelected()) view.focus();
      }
    }
    showUnclosedBanner(next === "table" ? (tableView?.table.unclosedQuoteLine ?? null) : null);
    showCursor();
    if (previous !== next) onViewModeChange?.();
  };
  function setViewMode(next: ViewMode) {
    if (mode === null) return;
    if (mode === next) {
      onViewModeChange?.();
      return;
    }
    switchTo(next);
  }
  let name = info.name;
  const initialDelimiter = delimiterForName(name);
  if (initialDelimiter) {
    ensureTable(initialDelimiter);
    switchTo("table");
  }
  // 開いた直後は正本の内容がまだ届いていないことがあるので、届いたら列の最初の幅を中身で決め直す
  // （docs/spec/table.md の「列の幅」）。
  void synced.then(() => tableView?.refitInitialWidths());
  // 開き直したタブは、終了のときの出し方にする。文書の種類に合わない出し方は無視する（docs/spec/app.md の「開き直す」）。
  if (restore?.view === "text" && mode === "table") switchTo("text");
  if (markdown && (restore?.view === "split" || restore?.view === "preview"))
    setPreviewMode(restore.view === "split" ? "split" : "only");
  const rename = (next: string, nextUntitled = false) => {
    if (next === name && nextUntitled === untitled) return;
    // 名称未設定の文書が最初の保存でパスを持ったら、相対パスの画像をそのフォルダで解き直す。
    if (untitled && !nextUntitled) preview.reloadImages();
    name = next;
    untitled = nextUntitled;
    updateEncodingEnabled();
    editor.setFileName(next, nextUntitled);
    const wasMarkdown = markdown;
    markdown = isMarkdownDocument(next, nextUntitled);
    if (wasMarkdown && !markdown) {
      // Markdown の文書でなくなったら「エディタだけ」に戻す。
      const editorWasHidden = preview.mode === "only";
      preview.setMode("editor");
      showCursor();
      if (editorWasHidden && isSelected()) focusContent();
    }
    if (wasMarkdown !== markdown) onViewModeChange?.();
    const delimiter = delimiterForName(next);
    if (delimiter) {
      const wasTable = mode !== null;
      ensureTable(delimiter);
      // 表の文書になったら表で表示にする。
      if (!wasTable) switchTo("table");
    } else if (mode !== null) {
      // 表の文書でなくなったらテキストで表示にする。
      switchTo(null);
    }
  };

  const [disconnectMenu, disconnectFind] = await Promise.all([
    connectEditMenu(
      {
        // 表で表示している間も、人間の編集だけを戻す（表の中で編集している間は入力欄の文字）。
        undo: () => {
          if (mode === "table" && tableView) tableView.undo();
          else editor.undo();
          return true;
        },
        redo: () => {
          if (mode === "table" && tableView) tableView.redo();
          else editor.redo();
          return true;
        },
      },
      listen,
    ),
    // 検索と置換は、テキストのエディタを出しているときだけ効く（docs/spec/editor.md の「検索」）。
    connectFindMenu(editor.view, () => mode !== "table" && !previewHidesEditor(), listen),
  ]);
  const disconnectAgentEdits = await agentEditsUi.connect(editor.view, {
    ytext,
    undoManager: editor.undoManager,
  });
  const disconnectComments = await commentsUi.connect(editor.view);
  const unlisten = await Promise.all([
    listen(DOCUMENT_FLUSH, () => {
      void sync
        .flush()
        .then(flushed)
        .catch((error: unknown) => console.error("送り切ったことを本体に知らせられません", error));
    }),
    listen(DOCUMENT_SAVE_STATUS, (payload) => showStatus(payload as SaveStatus)),
    listen(DOCUMENT_IMPORTED, () => {
      if (isSelected()) notify(IMPORTED_MESSAGE, IMPORTED_NOTICE_MS);
    }),
    listen(DOCUMENT_FOLLOWED, (payload) => {
      const name = (payload as { name?: unknown } | null)?.name;
      if (isSelected() && typeof name === "string")
        notify(followedMessage(name), FOLLOWED_NOTICE_MS);
    }),
    listen(DOCUMENT_REOPENED, (payload) => {
      const name = (payload as { displayName?: unknown } | null)?.displayName;
      if (isSelected() && typeof name === "string")
        notify(reopenedMessage(name), REOPENED_NOTICE_MS);
    }),
    listen(MENU_VIEW_TABLE, () => setViewMode("table")),
    listen(MENU_VIEW_TEXT, () => setViewMode("text")),
    listen(MENU_PREVIEW_SPLIT, () => choosePreview("split")),
    listen(MENU_PREVIEW_ONLY, () => choosePreview("only")),
    listen(MENU_ADD_COMMENT, () => commentsUi.startNew()),
    ...AGENT_EDIT_MENU_EVENTS.map(([event, command]) => listen(event, () => runAgentEdit(command))),
    listen(TABLE_CONTEXT_MENU, (payload) => {
      const id = (payload as { id?: unknown } | null)?.id;
      if (mode === "table" && typeof id === "string") tableView?.chooseContextMenuItem(id);
    }),
  ]);

  if (restore) {
    const { cursorLine, cursorColumn, topLine: top } = restore;
    void synced.then(() => {
      const view = editor.view;
      const { anchor, scrollTo } = restoredPosition(view.state.doc, cursorLine, cursorColumn, top);
      view.dispatch({ selection: { anchor } });
      if (isSelected() && view.dom.isConnected) scrollLineToTop(view, scrollTo);
      // 選んでいない間はエディタを枠から外しているので、選んだときにスクロールする。
      else restoreTopAt = scrollTo;
    });
  }

  /** エディタのカーソルが見えている（表で表示していない・「プレビューだけ」でない）か。 */
  const editorShown = () => mode !== "table" && !previewHidesEditor();
  function runAgentEdit(command: AgentEditCommand) {
    if (editorShown()) agentEditsUi.run(command);
  }
  /** エディタ（表で表示しているなら表、プレビューだけならプレビューの欄）にフォーカスを戻す。 */
  function focusTab() {
    if (mode === "table" && tableView) {
      // 今のスクロールの位置を覚えてから戻し、フォーカスだけを置く。
      tableView.deactivate();
      tableView.activate();
    } else focusContent();
  }

  const sessionView = (): TabSessionView => {
    if (mode !== null) return mode;
    if (!markdown) return "editor";
    if (preview.mode === "split") return "split";
    return preview.mode === "only" ? "preview" : "editor";
  };

  return {
    documentId,
    doc,
    parts,
    info,
    editor,
    agentEdits: agentEditsUi,
    comments: commentsUi,
    encoding: encodingStatus,
    canAddComment: () => commentsUi.canAdd(),
    agentEditMenuState: () => (editorShown() ? agentEditsUi.menuState() : NO_AGENT_EDIT_MENU),
    runAgentEdit,
    notifySelection: () => (editorShown() ? selectionOf(editor.view.state) : null),
    get editorPane() {
      if (mode === "table" && tableView) return tableView.element;
      return previewHidesEditor() ? null : editor.view.dom;
    },
    get previewPane() {
      return markdown && preview.mode !== "editor" ? preview.pane : null;
    },
    synced,
    get viewMode() {
      return mode;
    },
    get table() {
      return tableView;
    },
    setViewMode,
    get previewMode() {
      return markdown ? preview.mode : null;
    },
    preview,
    setPreviewMode,
    rename,
    printSource() {
      if (mode === "table" && tableView) return { kind: "table", table: tableView.table };
      if (markdown && preview.mode === "only")
        return {
          kind: "preview",
          pane: preview.pane,
          paintDiagrams: (copy) => preview.paintLightDiagrams(copy),
        };
      return { kind: "text", text: editor.view.state.doc.toString() };
    },
    sessionState() {
      const state = editor.view.state;
      const head = state.selection.main.head;
      const line = state.doc.lineAt(head);
      return {
        documentId,
        cursorLine: line.number,
        cursorColumn: [...line.text.slice(0, head - line.from)].length + 1,
        topLine: measureTopLine(),
        view: sessionView(),
      };
    },
    deactivate() {
      measureTopLine();
      encodingStatus.close();
      scroll = editor.view.scrollSnapshot();
      tableView?.deactivate();
      preview.deactivate();
    },
    activate() {
      const view = editor.view;
      view.requestMeasure();
      if (restoreTopAt !== null) {
        const at = restoreTopAt;
        restoreTopAt = null;
        scroll = null;
        scrollLineToTop(view, at);
      } else if (scroll) {
        const effect = scroll;
        scroll = null;
        view.dispatch({ effects: effect });
      }
      preview.activate();
      if (mode === "table" && tableView) tableView.activate();
      else focusContent();
    },
    focus: focusTab,
    setDisplay(next) {
      if (sameDisplay(next, display)) return;
      const wrapChanged = next.lineWrapping !== display.lineWrapping;
      display = next;
      const view = editor.view;
      const visible = isSelected() && view.dom.isConnected && view.scrollDOM.clientHeight > 0;
      const top = visible ? view.state.doc.line(firstVisibleLine(view)).from : null;
      editor.setDisplay(next);
      if (wrapChanged) {
        const effect = EditorView.scrollIntoView(view.state.selection.main.head);
        if (visible) view.dispatch({ effects: effect });
        else if (restoreTopAt === null) scroll = effect;
      } else if (top !== null) scrollLineToTop(view, top);
    },
    destroy() {
      editor.view.scrollDOM.removeEventListener("scroll", onScroll);
      disconnectMenu();
      disconnectFind();
      disconnectAgentEdits();
      stopAgentEdits();
      stopAgentEditTarget();
      disconnectComments();
      unlisten.forEach((stop) => stop());
      tableView?.destroy();
      preview.destroy();
      encodingStatus.destroy();
      sync.destroy();
      editor.destroy();
      doc.destroy();
    },
  };
}

/**
 * エディタの状態のカーソル（主な選択）を DOM の選択に置く。タブを選び直して {@link EditorView.focus} する前に呼ぶ。
 * 選んでいない間はエディタの DOM を外しているので、戻したときの focus でブラウザはカーソルをエディタの先頭に置く。
 * CodeMirror は外す前の DOM の選択を覚えていて、それがカーソルの位置と同じだと書き直さず、先頭に置かれた選択を
 * focus から 200ms のうちにしか打ち消さない。重いとその時間を過ぎ、カーソルが文書の先頭に移る（APP-038）。
 * focus の前にエディタの中に選択を置いておけば、ブラウザは選択を動かさない。
 */
function placeDomSelection(view: EditorView): void {
  const selection = view.dom.ownerDocument.getSelection();
  if (!selection) return;
  const { anchor, head } = view.state.selection.main;
  const from = view.domAtPos(anchor);
  const to = view.domAtPos(head);
  selection.setBaseAndExtent(from.node, from.offset, to.node, to.offset);
}

/** 一番上の行とみなすときに、前の行が上端に見えていても無視する高さ（px）。行の高さの小数の切り捨てを吸収する。 */
const TOP_LINE_SLACK = 1;

/**
 * エディタの見えている範囲の一番上の行（1 から）。上端から収まっている最初の行で、前の行が
 * {@link TOP_LINE_SLACK} 以下しか見えていないときは次の行を一番上とする（docs/spec/app.md の「開き直す」）。
 */
function firstVisibleLine(view: EditorView): number {
  const height = view.scrollDOM.getBoundingClientRect().top - view.documentTop;
  const block = view.lineBlockAtHeight(height);
  const line = view.state.doc.lineAt(block.from).number;
  return block.bottom - height <= TOP_LINE_SLACK && line < view.state.doc.lines ? line + 1 : line;
}

/** {@link scrollLineToTop} で、行の上端をスクロールの欄の上端に合わせ直す測り直しの回数の上限。 */
const ALIGN_ROUNDS = 5;

/**
 * 位置 `pos` の行の上端を、エディタのスクロールの欄の上端に合わせる（開き直したタブの一番上の行。
 * docs/spec/app.md の「開き直す」）。行の上端は {@link firstVisibleLine} と同じく CodeMirror の高さの表で測る。
 * `EditorView.scrollIntoView` は使わない。行の箱ではなく文字の箱（行の高さより低い）を上端に合わせるうえ既定の余白
 * （5px）が付くので、前の行が数 px 見えたり記録の行の上端が数 px 隠れたりし、一番上の行の測り方とずれる（#128）。
 * スクロールしたあとに CodeMirror が行を描いて高さを測り直すと見積もりとの差の分だけ行がずれるので、測り直しのたびに
 * 残ったずれを直す（ずれが 0.5px 未満になるか、{@link ALIGN_ROUNDS} 回まで）。
 */
function scrollLineToTop(view: EditorView, pos: number): void {
  const align = (rounds: number) =>
    view.requestMeasure({
      key: scrollLineToTop,
      read: (v) => {
        const at = Math.min(pos, v.state.doc.length);
        const top = v.scrollDOM.getBoundingClientRect().top - v.documentTop;
        return v.lineBlockAt(at).top - top;
      },
      write: (offset, v) => {
        if (Math.abs(offset) < 0.5) return;
        v.scrollDOM.scrollTop += offset;
        if (rounds > 1) align(rounds - 1);
      },
    });
  align(ALIGN_ROUNDS);
}

/**
 * 開き直したタブのカーソルの位置と、エディタの一番上に来るようにする行の先頭の位置（docs/spec/app.md の「開き直す」）。
 * 行・列はどちらも 1 から（列は行の先頭からの文字の数に 1 を足したもの）。行が今の行の数を超えるときは最後の行に、
 * 列が行の長さを超えるときは行の終わりにする。
 */
export function restoredPosition(
  doc: { lines: number; line(n: number): { from: number; to: number; text: string } },
  cursorLine: number,
  cursorColumn: number,
  topLine: number,
): { anchor: number; scrollTo: number } {
  const clampLine = (n: number) => Math.min(doc.lines, Math.max(1, Math.floor(n) || 1));
  const line = doc.line(clampLine(cursorLine));
  const chars = [...line.text];
  const count = Math.min(chars.length, Math.max(0, Math.floor(cursorColumn) - 1 || 0));
  const anchor = line.from + chars.slice(0, count).join("").length;
  return { anchor, scrollTo: doc.line(clampLine(topLine)).from };
}
