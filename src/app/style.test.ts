import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";

const css = readFileSync(join(import.meta.dirname, "style.css"), "utf8");

/** `@supports (color: -apple-system-label) { … }` の中身と、それを除いた残り。 */
function splitSupports(source: string): { inside: string; outside: string } {
  const head = "@supports (color: -apple-system-label) {";
  const start = source.indexOf(head);
  expect(start).toBeGreaterThanOrEqual(0);
  let depth = 0;
  let end = start + head.length - 1;
  for (; end < source.length; end++) {
    if (source[end] === "{") depth++;
    if (source[end] === "}" && --depth === 0) break;
  }
  return {
    inside: source.slice(start + head.length, end),
    outside: source.slice(0, start) + source.slice(end + 1),
  };
}

/** コメントを除いた CSS。 */
const withoutComments = (source: string) => source.replace(/\/\*[\s\S]*?\*\//g, "");

describe("画面の色（docs/spec/editor.md の「色」）", () => {
  it("システムの色は @supports の中でだけ変数に入れる", () => {
    const { inside, outside } = splitSupports(withoutComments(css));
    expect(outside).not.toMatch(/-apple-system-/);
    for (const name of [
      "--fg: -apple-system-label",
      "--bg: -apple-system-text-background",
      "--secondary-label: -apple-system-secondary-label",
      "--link: -apple-system-blue",
      "--accent: -apple-system-control-accent",
      "--border: -apple-system-separator",
      "--system-red: -apple-system-red",
      "--selection: -apple-system-selected-text-background",
      "--selection-unemphasized: -apple-system-unemphasized-selected-text-background",
    ]) {
      expect(inside).toContain(name);
    }
  });

  it("システムの色を使えないときの既定の値は今の色にする", () => {
    const { outside } = splitSupports(withoutComments(css));
    expect(outside).toMatch(/--link: #2563eb;/);
    expect(outside).toMatch(/--accent: #2563eb;/);
    expect(outside).toMatch(/--accent-highlight: rgba\(37, 99, 235, 0\.15\);/);
    expect(outside).toMatch(/--bg: #ffffff;/);
    expect(outside).toMatch(/--fg: #1f2328;/);
    expect(outside).toMatch(/--bg: #0d1117;/);
    expect(outside).toMatch(/--fg: #e6edf3;/);
    // 選択の背景はエディタの既定の色にするので、システムの色を使えないときは定めない。
    expect(outside).not.toMatch(/--selection/);
  });

  it("強調の色とリンクの色は変数の 1 か所にまとめ、規則に直接書かない", () => {
    const rules = withoutComments(css).replace(/:root\s*\{[^}]*\}/g, "");
    const printStart = rules.indexOf("@media print");
    const screen = rules.slice(0, printStart);
    expect(screen).not.toMatch(/#2563eb|rgba\(37, 99, 235/i);
  });
});
