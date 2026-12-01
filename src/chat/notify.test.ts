import { EditorSelection, EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import {
  isNotification,
  isNotifyAgentKey,
  notifiedText,
  notifyFailedMessage,
  selectionOf,
} from "./notify";
import type { ChatSelection } from "./backend";
import { agentMessage, humanMessage, openDocument } from "./test-support";

/** 中身 `doc` で、`anchor` から `head` まで選んだエディタの状態。 */
function state(doc: string, anchor: number, head = anchor) {
  return EditorState.create({
    doc,
    selection: EditorSelection.single(anchor, head),
    extensions: EditorState.allowMultipleSelections.of(true),
  });
}

const DOC = "一\n古い文\n三\n";
/** `古い文` の先頭（2 行目の先頭）。 */
const OLD = DOC.indexOf("古い文");

describe("selectionOf", () => {
  it("行と列を 1 から数え、end は最後の文字の直後にする（CHAT-038）", () => {
    expect(selectionOf(state(DOC, OLD, OLD + 3))).toEqual({
      startLine: 2,
      startColumn: 1,
      endLine: 2,
      endColumn: 4,
      text: "古い文",
    });
  });

  it("後ろ向きに選んだ複数行も、前の端を start にする（CHAT-039）", () => {
    const after = DOC.indexOf("三") + 1;
    expect(selectionOf(state(DOC, after, OLD))).toEqual({
      startLine: 2,
      startColumn: 1,
      endLine: 3,
      endColumn: 2,
      text: "古い文\n三",
    });
  });

  it("カーソルだけなら null（CHAT-039）", () => {
    expect(selectionOf(state(DOC, OLD))).toBeNull();
  });

  it("10000 文字までは文字を付け、10001 文字の行を全部選ぶと文字は null で位置だけ（CHAT-039）", () => {
    const exact = "あ".repeat(10000);
    expect(selectionOf(state(`${exact}\n`, 0, 10000))?.text).toBe(exact);
    const long = "あ".repeat(10001);
    expect(selectionOf(state(`${long}\n`, 0, 10001))).toEqual({
      startLine: 1,
      startColumn: 1,
      endLine: 1,
      endColumn: 10002,
      text: null,
    });
    // 10000 文字を超えても UTF-16 で 2 倍を超えるときは数えずに null。
    expect(selectionOf(state("あ".repeat(20001), 0, 20001))?.text).toBeNull();
  });

  it("列はコードポイントで数える（サロゲートペアは 1 文字）", () => {
    const doc = "😀a😀b\n";
    const from = doc.indexOf("a");
    const to = doc.indexOf("b") + 1;
    expect(selectionOf(state(doc, from, to))).toEqual({
      startLine: 1,
      startColumn: 2,
      endLine: 1,
      endColumn: 5,
      text: "a😀b",
    });
    // 10000 個の絵文字（UTF-16 で 20000 単位）は 10000 文字なので文字を付ける。
    const emoji = "😀".repeat(10000);
    expect(selectionOf(state(emoji, 0, emoji.length))?.text).toBe(emoji);
  });

  it("複数の選択範囲があるときは主の範囲で作る", () => {
    const s = EditorState.create({
      doc: DOC,
      selection: EditorSelection.create(
        [EditorSelection.range(0, 1), EditorSelection.range(OLD, OLD + 2)],
        1,
      ),
      extensions: EditorState.allowMultipleSelections.of(true),
    });
    expect(selectionOf(s)?.text).toBe("古い");
  });
});

describe("notifiedText", () => {
  const a = openDocument("a.md");
  const notification = (selection: ChatSelection | null) =>
    humanMessage("", { openDocuments: [a], focusedDocumentId: a.documentId, selection });

  it("1 行なら（n 行目を選択）、複数行なら（start〜end 行目を選択）、範囲がなければ名前だけ", () => {
    const range = (startLine: number, endLine: number) => ({
      startLine,
      startColumn: 1,
      endLine,
      endColumn: 2,
      text: "x",
    });
    expect(notifiedText(notification(range(2, 2)))).toBe("知らせました: a.md（2 行目を選択）");
    expect(notifiedText(notification(range(2, 3)))).toBe("知らせました: a.md（2〜3 行目を選択）");
    expect(notifiedText(notification(null))).toBe("知らせました: a.md");
  });

  it("本文なしのメッセージは文が空の人のメッセージだけ", () => {
    expect(isNotification(notification(null))).toBe(true);
    expect(isNotification(humanMessage("見て"))).toBe(false);
    expect(isNotification(agentMessage("x"))).toBe(false);
  });
});

describe("isNotifyAgentKey・notifyFailedMessage", () => {
  const key = (init: Partial<KeyboardEvent>) => ({
    key: "Enter",
    metaKey: false,
    ctrlKey: false,
    altKey: false,
    shiftKey: false,
    ...init,
  });

  it("Cmd+Shift+Enter だけ", () => {
    expect(isNotifyAgentKey(key({ metaKey: true, shiftKey: true }))).toBe(true);
    expect(isNotifyAgentKey(key({ metaKey: true }))).toBe(false);
    expect(isNotifyAgentKey(key({ shiftKey: true }))).toBe(false);
    expect(isNotifyAgentKey(key({ metaKey: true, shiftKey: true, altKey: true }))).toBe(false);
    expect(isNotifyAgentKey(key({ ctrlKey: true, shiftKey: true }))).toBe(false);
    expect(isNotifyAgentKey(key({ key: "a", metaKey: true, shiftKey: true }))).toBe(false);
  });

  it("本体の説明の文を理由にする（CHAT-041）", () => {
    expect(notifyFailedMessage("文書が開いていません。")).toBe(
      "知らせられませんでした: 文書が開いていません。",
    );
    expect(notifyFailedMessage(new Error("x"))).toBe("知らせられませんでした: x");
  });
});
