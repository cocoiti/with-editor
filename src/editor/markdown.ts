import { markdown } from "@codemirror/lang-markdown";
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import type { Extension } from "@codemirror/state";
import { Tag, styleTags, tags } from "@lezer/highlight";

/** Markdown のハイライトを効かせる拡張子（大文字と小文字を区別しない）。docs/spec/editor.md の「表示」。 */
const MARKDOWN_FILE_NAME = /\.(md|markdown)$/i;

/** ファイル名の拡張子が `.md`・`.markdown` のとき true を返す。`.txt` などは false。 */
export function isMarkdownFileName(fileName: string): boolean {
  return MARKDOWN_FILE_NAME.test(fileName);
}

/** リンクの色（仮定）。 */
export const LINK_COLOR = "#2563eb";
/** リストの印の色。本文と違う色にする。 */
export const LIST_MARK_COLOR = "#d97706";
/** コードの薄い背景（仮定）。 */
export const CODE_BACKGROUND = "rgba(127,127,127,0.12)";
const MONOSPACE = "ui-monospace, Menlo, monospace";

/**
 * リストの印（`-`・`*`・`1.` など）だけに付ける印。
 * 既定ではリストの印は見出しの `#` などと同じ `processingInstruction` で、`tags.list` はリスト全体に付くため、別に作る。
 */
export const listMarkTag = Tag.define(tags.processingInstruction);

/** Markdown の書式の見え方（docs/spec/editor.md の「表示」）。大きさは本文に対する倍率（em）。 */
export const markdownHighlightStyle = HighlightStyle.define([
  { tag: tags.heading1, fontWeight: "bold", fontSize: "1.6em" },
  { tag: tags.heading2, fontWeight: "bold", fontSize: "1.4em" },
  { tag: tags.heading3, fontWeight: "bold", fontSize: "1.2em" },
  { tag: [tags.heading4, tags.heading5, tags.heading6], fontWeight: "bold", fontSize: "1em" },
  { tag: tags.strong, fontWeight: "bold" },
  { tag: tags.emphasis, fontStyle: "italic" },
  { tag: listMarkTag, color: LIST_MARK_COLOR },
  { tag: tags.monospace, fontFamily: MONOSPACE, backgroundColor: CODE_BACKGROUND },
  { tag: [tags.link, tags.url], color: LINK_COLOR, textDecoration: "underline" },
]);

/** Markdown の言語とハイライト。リストの印には `listMarkTag` を付け直す。 */
export function markdownSupport(): Extension {
  return [
    markdown({ extensions: { props: [styleTags({ ListMark: listMarkTag })] } }),
    syntaxHighlighting(markdownHighlightStyle),
  ];
}

/** ファイル名からハイライトの拡張を選ぶ。Markdown でなければ何も足さない。 */
export function languageForFileName(fileName: string): Extension {
  return isMarkdownFileName(fileName) ? markdownSupport() : [];
}
