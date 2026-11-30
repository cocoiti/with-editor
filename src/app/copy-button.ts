import { t } from "../i18n";
/** 「コピー」のボタンの文言（docs/spec/app.md の「接続情報」）。 */
export const COPY_LABEL = t("app.copy");
export const COPIED_LABEL = t("app.copied");
export const COPY_FAILED_LABEL = t("app.copyFailed");
/** 「コピーしました」「コピーできません」を出しておく時間（ms）。 */
export const COPY_FEEDBACK_MS = 2000;

/** クリップボードに文字を書く。書けなければ失敗する。 */
export type ClipboardWriter = (text: string) => Promise<void>;

/** WebView のクリップボード（`navigator.clipboard`）に書く。使えないときは失敗する。 */
export const writeToClipboard: ClipboardWriter = async (text) => {
  if (!navigator.clipboard?.writeText) {
    throw new Error("クリップボードを使えない");
  }
  await navigator.clipboard.writeText(text);
};

/**
 * 押すと `value()` をそのままクリップボードに書くボタンを作る。
 * 書けたら 2 秒だけ「コピーしました」、書けなかったら 2 秒だけ「コピーできません」にし、「コピー」に戻す。
 */
export function createCopyButton(
  value: () => string,
  writeText: ClipboardWriter = writeToClipboard,
): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "copy-button";
  button.textContent = COPY_LABEL;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const show = (label: string) => {
    clearTimeout(timer);
    button.textContent = label;
    timer = setTimeout(() => {
      button.textContent = COPY_LABEL;
    }, COPY_FEEDBACK_MS);
  };

  button.addEventListener("click", async () => {
    try {
      await writeText(value());
      show(COPIED_LABEL);
    } catch {
      show(COPY_FAILED_LABEL);
    }
  });
  return button;
}
