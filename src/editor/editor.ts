import { defaultKeymap } from "@codemirror/commands";
import { Compartment, EditorState, type Extension, type StateCommand } from "@codemirror/state";
import { EditorView, drawSelection, dropCursor, keymap } from "@codemirror/view";
import { yCollab, yUndoManagerKeymap } from "y-codemirror.next";
import * as Y from "yjs";
import {
  DEFAULT_EDITOR_DISPLAY,
  type EditorDisplay,
  editorFontTheme,
  editorWrapping,
} from "./display";
import { editorLineNumbers } from "./line-numbers";
import { languageForFileName } from "./markdown";
import { editorSearch } from "./search";
import { createAppearanceTheme } from "./theme";

/** 続けて打った文字を 1 回の取り消しにまとめる間隔（ms）。0.5 秒以上あいたら区切る（docs/spec/editor.md）。 */
export const UNDO_CAPTURE_TIMEOUT_MS = 500;

export interface EditorOptions {
  /** 文書の内容。エディタはこの `Y.Text`（名前 `content`）につなぎ、内容は常にここにある。 */
  ytext: Y.Text;
  /** 文書のファイル名。拡張子でハイライトの有無を決める。 */
  fileName: string;
  /** 名称未設定の文書（docs/spec/files.md の「新しく作る」）か。名称未設定の文書は Markdown としてハイライトする。 */
  untitled?: boolean;
  /** ほかの領域の拡張（docs/spec/agent-edits.md の強調・カーソルなど）。 */
  extensions?: Extension[];
  /** 本文の文字の種類と大きさ・行の折り返し（docs/spec/editor.md の「表示」）。既定は設定の既定値。 */
  display?: EditorDisplay;
}

export interface EditorHandle {
  readonly view: EditorView;
  /** 人間の取り消しの履歴（エージェントの編集の取り消しもここに積む。docs/spec/agent-edits.md）。 */
  readonly undoManager: Y.UndoManager;
  /** 人間の編集を 1 つ戻す。戻すものがなければ false。 */
  undo(): boolean;
  /** 戻した人間の編集を 1 つやり直す。やり直すものがなければ false。 */
  redo(): boolean;
  /** 文書のファイル名が変わった（「別の場所に保存」・最初の保存）。拡張子でハイライトの有無を決め直す。 */
  setFileName(fileName: string, untitled?: boolean): void;
  /** 本文の文字の種類と大きさ・行の折り返しを当て直す。カーソルと選択は変えない。 */
  setDisplay(display: EditorDisplay): void;
  /** エディタと人間の取り消しの履歴を捨てる。 */
  destroy(): void;
}

/**
 * Tab: カーソルの位置にタブの文字を 1 つ入れる（選択があれば選択をタブの文字に置き換える）。フォーカスをエディタの外へ
 * 移さない（docs/spec/editor.md の「入力」。エディタから出るには F6）。
 */
export const insertTabCharacter: StateCommand = ({ state, dispatch }) => {
  dispatch(
    state.update(state.replaceSelection("\t"), { scrollIntoView: true, userEvent: "input.type" }),
  );
  return true;
};

/**
 * 人間の取り消しの履歴。追う出どころは、このエディタの入力（`yCollab` が付ける出どころ）だけにする。
 * Yjs の既定は出どころのない更新（`null`）も追うので、空の集合から始める。
 * `yCollab` がエディタの出どころを、`Y.UndoManager` が自身（取り消し・やり直しの更新）を足す。
 */
export function createHumanUndoManager(ytext: Y.Text): Y.UndoManager {
  return new Y.UndoManager(ytext, {
    captureTimeout: UNDO_CAPTURE_TIMEOUT_MS,
    trackedOrigins: new Set(),
  });
}

/**
 * 文書のウィンドウのエディタを root の中に作る（docs/spec/editor.md）。
 * Markdown のハイライト・行番号・文字の種類と大きさ・折り返し（設定に従う）・検索と置換と、人間の編集だけを戻す取り消しを持つ。
 * CodeMirror の `history()` は使わず、取り消しは `Y.UndoManager` で行う。
 */
export function mountEditor(
  root: HTMLElement,
  {
    ytext,
    fileName,
    untitled = false,
    extensions = [],
    display = DEFAULT_EDITOR_DISPLAY,
  }: EditorOptions,
): EditorHandle {
  const undoManager = createHumanUndoManager(ytext);
  const appearance = createAppearanceTheme();
  const language = new Compartment();
  const font = new Compartment();
  const wrapping = new Compartment();
  const state = EditorState.create({
    doc: ytext.toString(),
    extensions: [
      editorLineNumbers(),
      drawSelection(),
      dropCursor(),
      wrapping.of(editorWrapping(display)),
      language.of(languageForFileName(fileName, untitled)),
      editorSearch({ stopCapturing: () => undoManager.stopCapturing() }),
      keymap.of([...yUndoManagerKeymap, { key: "Tab", run: insertTabCharacter }, ...defaultKeymap]),
      yCollab(ytext, null, { undoManager }),
      appearance.extension,
      font.of(editorFontTheme(display)),
      ...extensions,
    ],
  });
  const view = new EditorView({ state, parent: root });
  const detachAppearance = appearance.attach(view);

  return {
    view,
    undoManager,
    undo: () => undoManager.undo() != null,
    redo: () => undoManager.redo() != null,
    setFileName(name, untitledName = false) {
      view.dispatch({ effects: language.reconfigure(languageForFileName(name, untitledName)) });
    },
    setDisplay(next) {
      view.dispatch({
        effects: [
          font.reconfigure(editorFontTheme(next)),
          wrapping.reconfigure(editorWrapping(next)),
        ],
      });
    },
    destroy() {
      detachAppearance();
      view.destroy();
      undoManager.clear();
      undoManager.destroy();
    },
  };
}
