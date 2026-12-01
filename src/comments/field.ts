import { canSubmit, counterText, countChars, MAX_TEXT_CHARS } from "./format";
import { isNotifyAgentKey } from "../chat/notify";

let nextId = 1;
/** 読み上げの説明（`aria-describedby`）でつなぐ要素の ID。 */
const uniqueId = (prefix: string) => `${prefix}-${nextId++}`;

export interface CommentFieldOptions {
  /** 読み上げの名前と、入力が空のときに出す文字。 */
  label: string;
  /**
   * 付ける・送るキー。`"enter"` は Enter で送って Shift+Enter で改行（返信の欄）、`"mod-enter"` は Cmd+Enter で
   * 付けて Enter・Shift+Enter で改行（新しいスレッドの入力欄）。どちらも IME の変換中のキーは変換の確定にする。
   */
  submitOn: "enter" | "mod-enter";
  /** 付けるボタンの文字（なければボタンを出さない）。 */
  submitLabel?: string;
  /** やめるボタンの文字（なければボタンを出さない）。 */
  cancelLabel?: string;
  /** 付ける・送る。失敗したら欄の下に出す文を、成功したら `null` を返す（成功したら欄を空にする）。 */
  submit(text: string): Promise<string | null>;
  /** Esc か、やめるボタンを押した。 */
  cancel?(): void;
}

export interface CommentField {
  readonly element: HTMLElement;
  readonly field: HTMLTextAreaElement;
  readonly submitButton: HTMLButtonElement | null;
  /** 欄の下にエラーの文を出す（`null` で消す）。 */
  showError(text: string | null): void;
  /** 欄を空にし、エラーを消す。 */
  clear(): void;
  focus(): void;
}

/**
 * コメントの入力欄（docs/spec/comments.md の「付ける」「右の欄のコメント」）: 複数行の入力欄、4500 文字を超えたら
 * 下に出す `{n} / 5000`（5000 文字を超えたら赤）、下のエラーの文。前後の空白を除いて空か 5000 文字を超えたら
 * 付けない。文字の数とエラーの文は欄の説明（`aria-describedby`）にし、エラーは出たときに読み上げる。
 */
export function createCommentField({
  label,
  submitOn,
  submitLabel,
  cancelLabel,
  submit,
  cancel,
}: CommentFieldOptions): CommentField {
  const element = document.createElement("div");
  element.className = "comment-field";
  const field = document.createElement("textarea");
  field.className = "comment-input";
  field.rows = 2;
  field.placeholder = label;
  field.setAttribute("aria-label", label);
  const counter = document.createElement("span");
  counter.className = "comment-counter";
  counter.id = uniqueId("comment-counter");
  counter.hidden = true;
  const error = document.createElement("p");
  error.className = "comment-error";
  error.id = uniqueId("comment-error");
  error.setAttribute("role", "alert");
  error.hidden = true;
  field.setAttribute("aria-describedby", `${counter.id} ${error.id}`);
  element.append(field, counter, error);

  let submitButton: HTMLButtonElement | null = null;
  if (submitLabel || cancelLabel) {
    const buttons = document.createElement("div");
    buttons.className = "comment-field-buttons";
    if (submitLabel) {
      submitButton = document.createElement("button");
      submitButton.type = "button";
      submitButton.className = "comment-submit";
      submitButton.textContent = submitLabel;
      submitButton.addEventListener("click", () => void run());
      buttons.append(submitButton);
    }
    if (cancelLabel) {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "comment-cancel";
      button.textContent = cancelLabel;
      button.addEventListener("click", () => cancel?.());
      buttons.append(button);
    }
    element.append(buttons);
  }

  let busy = false;

  const showError = (text: string | null) => {
    error.textContent = text ?? "";
    error.hidden = text == null;
  };

  /** 文字の数と、付けるボタンを押せるかを今の値に合わせる。 */
  const refresh = () => {
    const text = field.value;
    const count = counterText(text);
    counter.textContent = count ?? "";
    counter.hidden = count == null;
    counter.classList.toggle("over", countChars(text) > MAX_TEXT_CHARS);
    if (submitButton) submitButton.disabled = !canSubmit(text);
  };

  const run = async () => {
    const text = field.value;
    if (busy || !canSubmit(text)) return;
    busy = true;
    try {
      const failure = await submit(text);
      if (failure == null) {
        field.value = "";
        showError(null);
        refresh();
      } else {
        // 入力は残し、次に打ったときに消す。
        showError(failure);
      }
    } finally {
      busy = false;
    }
  };

  field.addEventListener("input", () => {
    showError(null);
    refresh();
  });
  field.addEventListener("keydown", (event) => {
    // IME の変換中のキーは変換の確定・取り消しにする（WebKit は確定の Enter を keyCode 229 で送る）。
    if (event.isComposing || event.keyCode === 229) return;
    if (event.key === "Escape") {
      if (!cancel) return;
      event.preventDefault();
      event.stopPropagation();
      cancel();
      return;
    }
    if (event.key !== "Enter") return;
    // Cmd+Shift+Enter はメニューの「エージェントに知らせる」に任せる（付けない・送らない）。
    if (isNotifyAgentKey(event)) return;
    if (submitOn === "mod-enter") {
      if (!event.metaKey || event.ctrlKey || event.altKey) return;
    } else if (event.shiftKey || event.ctrlKey || event.altKey) {
      // Shift+Enter は改行。Ctrl・Option との組み合わせは欄の既定に任せる。
      return;
    }
    // 押せない状態なら何もしない（改行も入れない）。
    event.preventDefault();
    void run();
  });

  refresh();

  return {
    element,
    field,
    submitButton,
    showError,
    clear() {
      field.value = "";
      showError(null);
      refresh();
    },
    focus: () => field.focus(),
  };
}
