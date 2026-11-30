import en from "../locales/en.json";
import ja from "../locales/ja.json";

/**
 * 表示の言語（docs/spec/app.md の「表示の言語」）。人に見せる文言は、本体と同じ表（locales/ja.json・locales/en.json）
 * からキーで引く。言語は本体が起動のときに決め、ウィンドウを作るときに `window.__WITH_EDITOR_LANGUAGE__` に入れる
 * （crates/with-editor-core/src/i18n.rs の init_script）。入っていない（Vite だけで動かすテスト）ときは日本語。
 */
export type Language = "ja" | "en";

/** 表のキー。 */
export type MessageKey = keyof typeof ja;

/** 文言に差し込む値（`{名前}` を置き換える）。 */
export type MessageParams = Record<string, string | number>;

const TABLES: Record<Language, Record<MessageKey, string>> = { ja, en };

/** `value` を表示の言語として読む。`en` のときだけ英語にし、ほかは日本語にする。 */
export function parseLanguage(value: unknown): Language {
  return value === "en" ? "en" : "ja";
}

const current: Language = parseLanguage(
  (globalThis as { __WITH_EDITOR_LANGUAGE__?: unknown }).__WITH_EDITOR_LANGUAGE__,
);

/** 今の表示の言語。 */
export const language = (): Language => current;

/** `template` の `{名前}` を `params` の値に置き換える。`params` にない名前はそのまま残す。 */
export function fill(template: string, params: MessageParams = {}): string {
  return template.replace(/\{([A-Za-z0-9_]+)\}/g, (whole, name: string) =>
    Object.hasOwn(params, name) ? String(params[name]) : whole,
  );
}

/** `lang` の表で `key` の文言を引く。 */
export const lookup = (lang: Language, key: MessageKey, params?: MessageParams): string =>
  fill(TABLES[lang][key], params);

/** 今の言語で `key` の文言を引き、`{名前}` を `params` の値に置き換える。 */
export const t = (key: MessageKey, params?: MessageParams): string => lookup(current, key, params);
