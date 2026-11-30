import { t } from "../i18n";
/**
 * 名称変更の枠（docs/spec/files.md の「名称変更と移動」の「名称変更の枠」）。文書のウィンドウの中に出し、そのウィンドウ
 * だけをふさぐ（ウィンドウのモーダル）。名前を確かめて変えるのは本体（`document_rename`）で、変えられなかったときは
 * 本体が返した理由の文を入力欄の下に出す。
 */

/** 枠の題名（読み上げの名前にもする）。 */
export const RENAME_TITLE = t("files.rename.title");
/** 入力欄の読み上げの名前。 */
export const RENAME_NAME_LABEL = t("files.rename.name");
export const RENAME_CANCEL_LABEL = t("common.cancel");
export const RENAME_SUBMIT_LABEL = t("files.rename.submit");

export interface RenameDialogOptions {
  /** 枠を入れる要素（文書のウィンドウの枠）。枠が出ている間、ほかの子要素は操作できなくする。 */
  container: HTMLElement;
  /** 今のファイル名（入力欄の既定）。 */
  name: string;
  /** 入力した名前で名称変更を本体に頼む。変えた・同じ名前だったら `null`、変えなかったら理由の文。 */
  submit(name: string): Promise<string | null>;
  /** 枠を閉じたとき（名称変更したときも、取り消したときも）。 */
  onClose(): void;
}

export interface RenameDialog {
  readonly element: HTMLElement;
  readonly input: HTMLInputElement;
  /** 枠を閉じる（何も変えない）。 */
  close(): void;
}

/** ファイル名 `name` のうち、拡張子を除いた部分の長さ（拡張子のない名前・`.env` は名前の全体）。 */
export function stemLength(name: string): number {
  const dot = name.lastIndexOf(".");
  return dot > 0 && dot < name.length - 1 ? dot : name.length;
}

let nextId = 1;

/** 名称変更の枠を `container` の中に出し、入力欄にフォーカスを置いて拡張子を除いた部分を選ぶ。 */
export function openRenameDialog({
  container,
  name,
  submit,
  onClose,
}: RenameDialogOptions): RenameDialog {
  const id = nextId++;
  const backdrop = document.createElement("div");
  backdrop.className = "modal-backdrop";

  const form = document.createElement("form");
  form.className = "rename-dialog";
  form.setAttribute("role", "dialog");
  form.setAttribute("aria-modal", "true");
  const title = document.createElement("h2");
  title.className = "rename-dialog-title";
  title.id = `rename-dialog-title-${id}`;
  title.textContent = RENAME_TITLE;
  form.setAttribute("aria-labelledby", title.id);

  const input = document.createElement("input");
  input.type = "text";
  input.className = "rename-dialog-input";
  input.value = name;
  input.spellcheck = false;
  input.autocomplete = "off";
  input.setAttribute("aria-label", RENAME_NAME_LABEL);

  const error = document.createElement("p");
  error.className = "rename-dialog-error";
  error.setAttribute("role", "alert");
  error.id = `rename-dialog-error-${id}`;
  error.hidden = true;

  const buttons = document.createElement("div");
  buttons.className = "rename-dialog-buttons";
  const cancel = document.createElement("button");
  cancel.type = "button";
  cancel.textContent = RENAME_CANCEL_LABEL;
  const ok = document.createElement("button");
  ok.type = "submit";
  ok.className = "default-button";
  ok.textContent = RENAME_SUBMIT_LABEL;
  buttons.append(cancel, ok);

  form.append(title, input, error, buttons);
  backdrop.append(form);

  // 枠のほかは操作できなくする（タブの列・エディタ・帯・右の欄・プレビュー）。
  const inerted = [...container.children].filter((child) => !child.hasAttribute("inert"));
  inerted.forEach((child) => child.setAttribute("inert", ""));
  container.append(backdrop);

  let closed = false;
  let pending = false;
  const close = () => {
    if (closed) return;
    closed = true;
    backdrop.remove();
    inerted.forEach((child) => child.removeAttribute("inert"));
    onClose();
  };
  const showError = (message: string | null) => {
    error.textContent = message ?? "";
    error.hidden = message === null;
    if (message === null) input.removeAttribute("aria-describedby");
    else input.setAttribute("aria-describedby", error.id);
  };

  form.addEventListener("submit", (event) => {
    event.preventDefault();
    if (pending || closed) return;
    pending = true;
    submit(input.value)
      .then((message) => {
        if (closed) return;
        if (message === null) close();
        else showError(message);
      })
      .catch((reason: unknown) => {
        console.error("名称変更を本体に頼めません", reason);
      })
      .finally(() => {
        pending = false;
      });
  });
  input.addEventListener("input", () => showError(null));
  cancel.addEventListener("click", close);
  form.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      close();
      return;
    }
    if (event.key !== "Tab") return;
    // Tab のフォーカスは枠の中だけを回る。
    const focusable = [input, cancel, ok];
    const index = focusable.indexOf(document.activeElement as HTMLInputElement);
    const step = event.shiftKey ? -1 : 1;
    const next = focusable[(index + step + focusable.length) % focusable.length];
    event.preventDefault();
    next.focus();
  });

  input.focus();
  input.setSelectionRange(0, stemLength(name));
  return { element: form, input, close };
}
