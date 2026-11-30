import { t } from "../../i18n";
/** 1 つの文書で図に描くコードブロックの数（docs/spec/preview.md の「図の数の上限」）。 */
export const MAX_DIAGRAMS = 50;
/** 図に描くコードの長さ（UTF-16 の単位）。これを超えたら描かない。 */
export const MAX_DIAGRAM_SOURCE_LENGTH = 50_000;
/** 失敗の理由の文の長さ。超えたらここまでに `…` を付ける。 */
export const MAX_ERROR_LENGTH = 300;

/** 図に描かず、対応していないと添える言語（docs/spec/preview.md の「図」）。 */
export const UNSUPPORTED_DIAGRAM_LANGUAGES: readonly string[] = ["plantuml", "puml"];

/** プレビューに出す文言。 */
export const DIAGRAM_LABEL = t("preview.diagram");
export const DIAGRAM_FAILED_MESSAGE = t("preview.diagram.failed");
export const DIAGRAM_LOAD_FAILED_MESSAGE = t("preview.diagram.loadFailed");
export const DIAGRAM_TOO_LARGE_MESSAGE = t("preview.diagram.tooLarge");
export const TOO_MANY_DIAGRAMS_MESSAGE = t("preview.diagram.tooMany");
export const PLANTUML_UNSUPPORTED_MESSAGE = t("preview.diagram.plantuml");

/** フェンスのコードブロックの情報の文字列から言語（最初の語を小文字にしたもの）を取る。なければ空。 */
export function fenceLanguage(info: string): string {
  return (info.trim().split(/\s+/)[0] ?? "").toLowerCase();
}

/** 失敗の理由の文の 1 行目を {@link MAX_ERROR_LENGTH} 文字までにする。空なら {@link DIAGRAM_FAILED_MESSAGE}。 */
export function errorSummary(message: string): string {
  const line =
    message
      .trim()
      .split(/\r\n?|\n/)[0]
      ?.trim() ?? "";
  if (!line) return DIAGRAM_FAILED_MESSAGE;
  const chars = Array.from(line);
  return chars.length > MAX_ERROR_LENGTH ? `${chars.slice(0, MAX_ERROR_LENGTH).join("")}…` : line;
}
