// エージェントの色の並びと、名前のもとごとの割り当ては本体（crates/with-editor-core/src/session.rs）が持ち、
// 接続中のセッションと記録に色を載せて送る。どのウィンドウ・タブでも同じ色にするため、画面では割り当てない
// （docs/spec/agent-edits.md の「エージェントの色」、docs/adr/2026-12-01-agent-color-by-name.md）。

/** アプリの外の編集の色（docs/spec/agent-edits.md の「アプリの外の編集」）。並びの割り当てには数えない。 */
export const EXTERNAL_COLOR = "#4b5563";

/** 強調の背景の不透明度。 */
export const HIGHLIGHT_ALPHA = 0.18;

/**
 * 強調の背景の不透明度を、style.css の `--agent-highlight-alpha`（コントラストを上げる設定では 0.35。docs/spec/app.md の
 * 「アクセシビリティの設定」）から取る値。設定を変えたら、描き直さずに CSS だけで切り替わる。
 */
export const HIGHLIGHT_ALPHA_VAR = `var(--agent-highlight-alpha, ${HIGHLIGHT_ALPHA})`;

/** `#rrggbb` を不透明度 `alpha`（数か CSS の値）の `rgba(r, g, b, alpha)` にする。 */
export function withAlpha(hex: string, alpha: number | string): string {
  const n = Number.parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${alpha})`;
}

/** エージェントの色 `hex` の強調の背景（不透明度は {@link HIGHLIGHT_ALPHA_VAR}）。 */
export function highlightColor(hex: string): string {
  return withAlpha(hex, HIGHLIGHT_ALPHA_VAR);
}
