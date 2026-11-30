import {
  DEFAULT_EDITOR_DISPLAY,
  EDITOR_FONT_FAMILIES,
  type EditorDisplay,
  type EditorDisplayBackend,
  type EditorFontFamily,
  tauriEditorDisplayBackend,
} from "../editor/display";
import { type AppBackend, type ConnectionInfo, errorMessage } from "./backend";
import { t } from "../i18n";

/**
 * 設定のウィンドウの中身。`update` で今のポート・トークンを、`updateDisplay` で今のエディタの文字の種類と大きさを
 * 出し直す。
 */
export interface SettingsView {
  readonly element: HTMLElement;
  update(info: ConnectionInfo): void;
  updateDisplay(display: EditorDisplay): void;
}

/**
 * 設定のウィンドウ（docs/spec/app.md の「設定のウィンドウ」）: ポートの欄と「保存」、エディタの「フォント」の
 * ポップアップと「大きさ」の欄（増減のボタンと `pt`）、今のトークンと「トークンを作り直す」。変更できなかったときは
 * 欄の下に理由の文を出し、欄は入れた値のままにする。フォントと大きさは「保存」を押さずに、決めたらすぐに保存する。
 */
export function createSettingsView(
  backend: AppBackend,
  editorDisplay: EditorDisplayBackend = tauriEditorDisplayBackend,
): SettingsView {
  const element = document.createElement("section");
  element.className = "settings";

  const form = document.createElement("form");
  form.className = "port-form";
  const label = document.createElement("label");
  label.htmlFor = "port-input";
  label.textContent = t("app.settings.port");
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
  save.textContent = t("app.settings.save");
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
  tokenHeading.textContent = t("app.settings.token");
  const token = document.createElement("code");
  token.className = "settings-token";
  const regenerate = document.createElement("button");
  regenerate.type = "button";
  regenerate.className = "regenerate-token";
  regenerate.textContent = t("app.settings.regenerateToken");
  const tokenError = document.createElement("p");
  tokenError.className = "token-error";
  tokenError.setAttribute("role", "alert");
  tokenError.hidden = true;
  tokenSection.append(tokenHeading, token, regenerate, tokenError);

  const display = createEditorDisplaySettings(editorDisplay);

  element.append(form, display.element, tokenSection);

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
      const info = await backend.regenerateToken();
      // 確かめで「キャンセル」を選んだときは何も変えない。
      if (info == null) return;
      update(info);
      tokenError.hidden = true;
    } catch (e) {
      tokenError.textContent = errorMessage(e);
      tokenError.hidden = false;
    }
  });

  let initialized = false;
  return {
    element,
    updateDisplay: display.update,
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

/**
 * 設定のウィンドウの「フォント」のポップアップと「大きさ」の欄（docs/spec/app.md の「設定のウィンドウ」）。
 * 大きさの欄は Enter とフォーカスが離れたときに確かめ、増減のボタンは 1 ずつ変える（9〜36 の端で本体が止める）。
 */
function createEditorDisplaySettings(backend: EditorDisplayBackend): {
  element: HTMLElement;
  update(display: EditorDisplay): void;
} {
  const element = document.createElement("div");
  element.className = "editor-display-settings";

  const fontRow = document.createElement("div");
  fontRow.className = "settings-row";
  const fontLabel = document.createElement("label");
  fontLabel.htmlFor = "editor-font-family";
  fontLabel.textContent = t("app.settings.font");
  const font = document.createElement("select");
  font.id = "editor-font-family";
  for (const [value, text] of EDITOR_FONT_FAMILIES) {
    const option = document.createElement("option");
    option.value = value;
    option.textContent = text;
    font.append(option);
  }
  fontRow.append(fontLabel, font);

  const sizeRow = document.createElement("div");
  sizeRow.className = "settings-row";
  const sizeLabel = document.createElement("label");
  sizeLabel.htmlFor = "editor-font-size";
  sizeLabel.textContent = t("app.settings.size");
  const size = document.createElement("input");
  size.id = "editor-font-size";
  size.type = "text";
  size.inputMode = "numeric";
  size.autocomplete = "off";
  size.spellcheck = false;
  // macOS のステッパー（上下の矢印の小さなボタン）。
  const stepper = document.createElement("div");
  stepper.className = "stepper";
  const stepButton = (label: string, delta: number) => {
    const button = document.createElement("button");
    button.type = "button";
    button.className = delta > 0 ? "stepper-up" : "stepper-down";
    button.setAttribute("aria-label", label);
    button.textContent = delta > 0 ? "▲" : "▼";
    button.addEventListener("click", () => {
      void apply(backend.stepFontSize(delta));
    });
    return button;
  };
  stepper.append(
    stepButton(t("app.settings.sizeUp"), 1),
    stepButton(t("app.settings.sizeDown"), -1),
  );
  const unit = document.createElement("span");
  unit.className = "font-size-unit";
  unit.textContent = "pt";
  const sizeField = document.createElement("div");
  sizeField.className = "font-size-field";
  sizeField.append(size, stepper, unit);
  const error = document.createElement("p");
  error.className = "font-size-error";
  error.id = "font-size-error";
  error.setAttribute("role", "alert");
  error.hidden = true;
  size.setAttribute("aria-describedby", error.id);
  sizeRow.append(sizeLabel, sizeField, error);

  element.append(fontRow, sizeRow);

  const showError = (message: string | null) => {
    error.textContent = message ?? "";
    error.hidden = message == null;
    size.setAttribute("aria-invalid", String(message != null));
  };
  /** 欄を本体の値で書き直す。メニューや Cmd++ からの変更でも、もう当てはまらない理由の文は消す。 */
  const update = (display: EditorDisplay) => {
    showError(null);
    font.value = display.editorFontFamily;
    size.value = String(display.editorFontSize);
  };
  /** 本体に頼んだ変更の結果を出す。断られたら理由の文を出し、欄は入れた値のままにする。 */
  const apply = async (request: Promise<EditorDisplay>) => {
    try {
      update(await request);
    } catch (e) {
      showError(errorMessage(e));
    }
  };

  font.addEventListener("change", () => {
    void apply(backend.setFontFamily(font.value as EditorFontFamily));
  });
  size.addEventListener("keydown", (event) => {
    if (event.key !== "Enter" || event.isComposing) return;
    event.preventDefault();
    void apply(backend.setFontSize(size.value));
  });
  size.addEventListener("blur", () => {
    void apply(backend.setFontSize(size.value));
  });

  update(DEFAULT_EDITOR_DISPLAY);
  return { element, update };
}
