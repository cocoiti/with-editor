import { errorMessage } from "../app/backend";
import type { ChatMessage } from "./backend";
import { canSend, counterText, countChars, MAX_TEXT_CHARS } from "./format";
import { InputHistory } from "./input-history";
import { isNotifyAgentKey } from "./notify";
import { t } from "../i18n";

/** 送る欄が空のときに出す文字。 */
export const PLACEHOLDER = t("chat.placeholder");
/** 送る欄・ボタンの読み上げの名前。 */
export const FIELD_LABEL = t("chat.field");
export const SEND_LABEL = t("chat.send");

/** 送れなかったときの文。 */
export function sendErrorText(reason: string): string {
  return t("common.sendFailed", { reason });
}

export interface ComposerOptions {
  /** 本体に送る。送れなければ本体の説明の文で失敗する。 */
  send(text: string): Promise<ChatMessage>;
  /** 欄の値が変わったときに呼ばれる。 */
  saveDraft?(text: string): void;
  /** 送れたときに呼ばれる（欄は送りを待つ前に空にしている）。 */
  onSent(message: ChatMessage): void;
}

export interface Composer {
  readonly element: HTMLElement;
  readonly field: HTMLTextAreaElement;
  /** 欄にフォーカスを置く。 */
  focus(): void;
  /** 欄の値を入れ直す（開き直したときの打ちかけの文字）。取り消しの履歴は空にする。 */
  setValue(text: string): void;
  /** メニューの「取り消す」「やり直す」。 */
  undo(): void;
  redo(): void;
}

/**
 * チャットの送る欄（docs/spec/chat.md の「送る欄」）: 複数行の入力欄と右の「送信」、右下の文字の数、下の送れなかった
 * ときの文。Enter・Cmd+Enter・「送信」で送り、Shift+Enter は改行、IME の変換中の Enter は変換の確定にする。
 */
export function createComposer({ send, saveDraft = () => {}, onSent }: ComposerOptions): Composer {
  const element = document.createElement("form");
  element.className = "chat-composer";

  const row = document.createElement("div");
  row.className = "chat-input-row";
  const wrap = document.createElement("div");
  wrap.className = "chat-input-wrap";
  const field = document.createElement("textarea");
  field.className = "chat-input";
  field.rows = 1;
  field.placeholder = PLACEHOLDER;
  field.setAttribute("aria-label", FIELD_LABEL);
  const counter = document.createElement("span");
  counter.className = "chat-counter";
  counter.hidden = true;
  wrap.append(field, counter);
  const button = document.createElement("button");
  button.type = "submit";
  button.className = "chat-send";
  button.textContent = SEND_LABEL;
  row.append(wrap, button);

  const error = document.createElement("p");
  error.className = "chat-send-error";
  error.setAttribute("role", "alert");
  error.hidden = true;
  element.append(row, error);

  let sending = false;

  const showError = (text: string | null) => {
    error.textContent = text ?? "";
    error.hidden = text == null;
  };

  /** 文字の数・「送信」を押せるか・欄の高さを今の値に合わせる。 */
  const refresh = () => {
    const text = field.value;
    button.disabled = !canSend(text);
    const count = counterText(text);
    counter.textContent = count ?? "";
    counter.hidden = count == null;
    counter.classList.toggle("over", countChars(text) > MAX_TEXT_CHARS);
    // 1 行から打った行の数に合わせて広げる（8 行の上限は CSS の max-height）。
    field.style.height = "auto";
    if (field.scrollHeight > 0) field.style.height = `${field.scrollHeight}px`;
  };

  const history = new InputHistory(field, () => {
    refresh();
    saveDraft(field.value);
  });

  const submit = async () => {
    const text = field.value;
    if (sending || !canSend(text)) return;
    sending = true;
    // 送りの応答を待つ前に欄を空にする。待っている間に打った文字を、応答のあとで消さない（#181）。
    field.value = "";
    history.reset();
    showError(null);
    refresh();
    saveDraft("");
    field.focus();
    try {
      const message = await send(text);
      onSent(message);
    } catch (e) {
      // 欄に送ろうとした文字を戻し、理由を出す（次に打ったときに消す）。待っている間に打ち始めていたらその文字を残す。
      if (field.value === "") {
        field.value = text;
        field.setSelectionRange(text.length, text.length);
        refresh();
        saveDraft(text);
      }
      showError(sendErrorText(errorMessage(e)));
    } finally {
      sending = false;
    }
  };

  field.addEventListener("input", () => {
    showError(null);
    refresh();
    saveDraft(field.value);
  });
  field.addEventListener("keydown", (event) => {
    if (event.key !== "Enter") return;
    // IME の変換中の Enter は変換の確定にする（WebKit は確定の Enter を keyCode 229 で送る）。
    if (event.isComposing || event.keyCode === 229) return;
    // Cmd+Shift+Enter はメニューの「エージェントに知らせる」に任せ、打ちかけの文字は送らない。
    if (isNotifyAgentKey(event)) return;
    // Shift+Enter は改行。Ctrl・Option との組み合わせは欄の既定に任せる。
    if ((event.shiftKey && !event.metaKey) || event.ctrlKey || event.altKey) return;
    // Enter・Cmd+Enter は送る。押せない状態なら何もしない（改行も入れない）。
    event.preventDefault();
    void submit();
  });
  element.addEventListener("submit", (event) => {
    event.preventDefault();
    void submit();
  });

  refresh();

  return {
    element,
    field,
    focus: () => field.focus(),
    setValue(text) {
      field.value = text;
      field.setSelectionRange(text.length, text.length);
      history.reset();
      refresh();
    },
    undo: () => history.undo(),
    redo: () => history.redo(),
  };
}
