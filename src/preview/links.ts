import { t } from "../i18n";
/**
 * プレビューの中のリンクと画像の行き先の分け方と、知らせ・枠の文（docs/spec/preview.md の「リンクと画像」）。
 * ファイルのパスの解き方と確かめは本体（crates/with-editor-core/src/preview.rs）がする。
 */

/** 既定のアプリで開くリンクのスキーム。 */
export const EXTERNAL_LINK_SCHEMES: readonly string[] = ["http", "https", "mailto"];

/** 出す手元の画像・`data:` の画像の大きさの上限（20 MB。`data:` は `src` の文字数）。 */
export const MAX_IMAGE_SIZE = 20 * 1024 * 1024;

/** リンクの知らせを出す長さ。 */
export const LINK_NOTICE_MS = 3000;

/** 知らせの文。 */
export const cannotOpenLinkMessage = (href: string) => t("preview.link.cannotOpen", { href });
export const linkNotFoundMessage = (path: string) => t("preview.link.notFound", { path });
export const notOpenableMessage = (name: string) => t("preview.link.notOpenable", { name });
export const unsupportedSchemeMessage = (scheme: string) =>
  t("preview.link.unsupportedScheme", { scheme });

/** 出せない画像の枠の 2 行目の文の `{src}` に出す長さ（文字）。 */
export const IMAGE_SRC_DISPLAY_LENGTH = 100;

/** 画像の行き先を枠に出す形にする。100 文字を超えるときは 100 文字目までに `…` を付ける。 */
export function displaySrc(src: string): string {
  const chars = Array.from(src);
  return chars.length > IMAGE_SRC_DISPLAY_LENGTH
    ? `${chars.slice(0, IMAGE_SRC_DISPLAY_LENGTH).join("")}…`
    : src;
}

/** 画像を出せない理由。 */
export type ImageProblem = "external" | "notFound" | "unsupported" | "tooLarge" | "unreadable";

/** 出せない画像の枠の 2 行目の文。 */
export function imageProblemMessage(problem: ImageProblem, src: string): string {
  const shown = displaySrc(src);
  switch (problem) {
    case "external":
      return t("preview.image.external", { src: shown });
    case "notFound":
      return t("preview.image.notFound", { src: shown });
    case "unsupported":
      return t("preview.image.unsupported", { src: shown });
    case "tooLarge":
      return t("preview.image.tooLarge", { src: shown });
    case "unreadable":
      return t("preview.image.unreadable", { src: shown });
  }
}

/** 本体が返す、手元の画像を出せない理由の名前（`with_editor_core::preview::ImageError::code`）を理由にする。知らない名前は読めないとする。 */
export function imageProblemFromCode(code: unknown): ImageProblem {
  return code === "notFound" || code === "unsupported" || code === "tooLarge" ? code : "unreadable";
}

const SCHEME = /^([A-Za-z][A-Za-z0-9+.-]*):/;

/** 行き先の先頭のスキーム（小文字）。なければ `null`（ファイルのパス）。 */
export function schemeOf(target: string): string | null {
  const match = SCHEME.exec(target);
  return match ? match[1].toLowerCase() : null;
}

/** リンクの行き先の分け方。 */
export type LinkTarget =
  | { kind: "heading"; id: string }
  | { kind: "external"; url: string }
  | { kind: "file"; path: string }
  | { kind: "unsupported"; scheme: string };

/** `#` から後ろを id にする。パーセントの符号は戻す（戻せなければそのまま）。 */
function headingId(fragment: string): string {
  try {
    return decodeURIComponent(fragment);
  } catch {
    return fragment;
  }
}

/** リンクの行き先（書いたままの文字）を分ける。 */
export function classifyLink(target: string): LinkTarget {
  if (target.startsWith("#")) return { kind: "heading", id: headingId(target.slice(1)) };
  const scheme = schemeOf(target);
  if (scheme === null) return { kind: "file", path: target };
  if (EXTERNAL_LINK_SCHEMES.includes(scheme)) return { kind: "external", url: target };
  return { kind: "unsupported", scheme };
}

/** 画像の行き先の分け方。 */
export type ImageTarget =
  | { kind: "local"; path: string }
  | { kind: "data"; src: string }
  | { kind: "problem"; problem: ImageProblem };

const DATA_IMAGE = /^data:image\/(gif|png|jpeg|webp);/i;

/** 画像の行き先（書いたままの文字）を分ける。 */
export function classifyImage(src: string): ImageTarget {
  const scheme = schemeOf(src);
  if (scheme === null) {
    // 行き先のない画像（`![a]()`）は文書のフォルダを指すので出さない。
    return src === "" ? { kind: "problem", problem: "unsupported" } : { kind: "local", path: src };
  }
  if (scheme === "http" || scheme === "https") return { kind: "problem", problem: "external" };
  if (scheme === "data" && DATA_IMAGE.test(src)) {
    return src.length > MAX_IMAGE_SIZE
      ? { kind: "problem", problem: "tooLarge" }
      : { kind: "data", src };
  }
  return { kind: "problem", problem: "unsupported" };
}

/**
 * 手元の画像を同じタブの中で読み直さないための鍵。`?`・`#` から後ろは本体が無視するので除く
 * （同じファイルでも書き方の違う行き先は別に読む）。
 */
export function imageKey(path: string): string {
  const end = path.search(/[?#]/);
  return end === -1 ? path : path.slice(0, end);
}

/**
 * 画像の中身の種類。PNG・JPEG・GIF・WebP は先頭のバイト列で決め、どれでもなければ SVG とする（本体は画像の拡張子の
 * ファイルしか渡さない）。SVG は種類を付けないと `img` で出せない。
 */
export function imageMimeType(bytes: Uint8Array): string {
  const starts = (...sig: number[]) => sig.every((b, i) => bytes[i] === b);
  if (starts(0x89, 0x50, 0x4e, 0x47)) return "image/png";
  if (starts(0xff, 0xd8, 0xff)) return "image/jpeg";
  if (starts(0x47, 0x49, 0x46, 0x38)) return "image/gif";
  if (starts(0x52, 0x49, 0x46, 0x46) && bytes[8] === 0x57 && bytes[9] === 0x45) return "image/webp";
  return "image/svg+xml";
}
