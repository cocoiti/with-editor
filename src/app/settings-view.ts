import { type AppBackend, type ConnectionInfo, errorMessage } from "./backend";

/** 設定のウィンドウの中身。`update` で今のポート・トークンを出し直す。 */
export interface SettingsView {
  readonly element: HTMLElement;
  update(info: ConnectionInfo): void;
}

/**
 * 設定のウィンドウ（docs/spec/app.md の「設定のウィンドウ」）: ポートの欄と「保存」、今のトークンと
 * 「トークンを作り直す」。変更できなかったときは欄の下に理由の文を出し、欄は入れた値のままにする。
 */
export function createSettingsView(backend: AppBackend): SettingsView {
  const element = document.createElement("section");
  element.className = "settings";

  const form = document.createElement("form");
  form.className = "port-form";
  const label = document.createElement("label");
  label.htmlFor = "port-input";
  label.textContent = "ポート";
  const input = document.createElement("input");
  input.id = "port-input";
  input.name = "port";
  input.type = "text";
  input.inputMode = "numeric";
  input.autocomplete = "off";
  input.spellcheck = false;
  const save = document.createElement("button");
  save.type = "submit";
  // 既定のボタン（強調の色。docs/spec/editor.md の「色」）。
  save.className = "default-button";
  save.textContent = "保存";
  const error = document.createElement("p");
  error.className = "port-error";
  error.id = "port-error";
  error.setAttribute("role", "alert");
  error.hidden = true;
  input.setAttribute("aria-describedby", error.id);
  const fieldRow = document.createElement("div");
  fieldRow.className = "port-field";
  fieldRow.append(input, save);
  form.append(label, fieldRow, error);

  const tokenSection = document.createElement("div");
  tokenSection.className = "token-section";
  const tokenHeading = document.createElement("h2");
  tokenHeading.textContent = "トークン";
  const token = document.createElement("code");
  token.className = "settings-token";
  const regenerate = document.createElement("button");
  regenerate.type = "button";
  regenerate.className = "regenerate-token";
  regenerate.textContent = "トークンを作り直す";
  const tokenError = document.createElement("p");
  tokenError.className = "token-error";
  tokenError.setAttribute("role", "alert");
  tokenError.hidden = true;
  tokenSection.append(tokenHeading, token, regenerate, tokenError);

  element.append(form, tokenSection);

  const showError = (message: string | null) => {
    error.textContent = message ?? "";
    error.hidden = message == null;
    input.setAttribute("aria-invalid", String(message != null));
  };

  const update = (info: ConnectionInfo) => {
    token.textContent = info.token;
  };

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    try {
      const info = await backend.changePort(input.value);
      showError(null);
      input.value = String(info.port);
      update(info);
    } catch (e) {
      showError(errorMessage(e));
    }
  });

  regenerate.addEventListener("click", async () => {
    try {
      update(await backend.regenerateToken());
      tokenError.hidden = true;
    } catch (e) {
      tokenError.textContent = errorMessage(e);
      tokenError.hidden = false;
    }
  });

  let initialized = false;
  return {
    element,
    update(info) {
      update(info);
      // 欄は開いたときの今のポートにし、以後は人間の入力を上書きしない（変更できたときだけ書き換える）。
      if (!initialized) {
        input.value = String(info.port);
        initialized = true;
      }
    },
  };
}
