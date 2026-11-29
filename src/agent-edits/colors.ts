/** エージェントの色の並び（docs/spec/agent-edits.md の「エージェントの色」）。 */
export const AGENT_COLORS = [
  "#2563eb",
  "#dc2626",
  "#16a34a",
  "#9333ea",
  "#ea580c",
  "#0891b2",
  "#db2777",
  "#65a30d",
] as const;

/** アプリの外の編集の色（docs/spec/agent-edits.md の「アプリの外の編集」）。並びの割り当てには数えない。 */
export const EXTERNAL_COLOR = "#4b5563";

/** 強調の背景の不透明度。 */
export const HIGHLIGHT_ALPHA = 0.18;

/**
 * 文書（ウィンドウ）ごとの色の割り当て。初めて色を求められた順に、並びの 1 色目から割り当てる。
 * 9 番目は 1 色目に戻る。一度割り当てた色は変えず、終わったセッションの色も使い直さない。
 */
export interface ColorAssigner {
  /** `key`（セッション）の色。まだなければ次の色を割り当てる。 */
  colorFor(key: string): string;
}

export function createColorAssigner(colors: readonly string[] = AGENT_COLORS): ColorAssigner {
  const assigned = new Map<string, string>();
  return {
    colorFor(key) {
      let color = assigned.get(key);
      if (color === undefined) {
        color = colors[assigned.size % colors.length];
        assigned.set(key, color);
      }
      return color;
    },
  };
}

/** `#rrggbb` を不透明度 `alpha` の `rgba(r, g, b, alpha)` にする。 */
export function withAlpha(hex: string, alpha: number): string {
  const n = Number.parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${alpha})`;
}
