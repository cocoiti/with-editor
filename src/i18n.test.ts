import { describe, expect, it } from "vitest";
import en from "../locales/en.json";
import ja from "../locales/ja.json";
import { fill, language, lookup, parseLanguage, t } from "./i18n";

describe("表示の言語", () => {
  it("本体が言語を入れていないときは日本語", () => {
    expect(language()).toBe("ja");
    expect(t("app.copy")).toBe("コピー");
  });

  it("en だけを英語として読み、ほかは日本語にする", () => {
    expect(parseLanguage("en")).toBe("en");
    expect(parseLanguage("ja")).toBe("ja");
    expect(parseLanguage("fr")).toBe("ja");
    expect(parseLanguage(undefined)).toBe("ja");
  });

  it("英語の表から引く", () => {
    expect(lookup("en", "app.copy")).toBe("Copy");
    expect(lookup("en", "document.cursor.position", { line: 3, column: 7 })).toBe(
      "Line 3, Column 7",
    );
  });

  it("{名前} を差し込み、差し込んだ値の中は置き換えない", () => {
    expect(fill("{a}・{b}・{c}", { a: "{b}", b: 2 })).toBe("{b}・2・{c}");
  });

  it("英語と日本語の表は同じキーを持ち、どの値も空でない", () => {
    expect(Object.keys(en).sort()).toEqual(Object.keys(ja).sort());
    for (const table of [en, ja]) {
      for (const value of Object.values(table)) expect(value.trim()).not.toBe("");
    }
  });
});
