/** 図の色のテーマ。macOS の外観がライトなら `default`、ダークなら `dark`（docs/spec/preview.md の「図」）。 */
export type DiagramTheme = "default" | "dark";

/** 図を描いた結果。描けたら SVG の文字列、描けなければ欄に出す失敗の理由の文。 */
export type DiagramResult =
  | { ok: true; svg: string }
  | {
      ok: false;
      message: string;
      /** 描き手を読み込めないなど、同じコードでも次は描けるかもしれない失敗。結果を使い回さない。 */
      transient?: boolean;
    };

/**
 * コードブロックの言語ごとの図の描き手（docs/adr/2026-11-29-diagram-preview-bundled-mermaid.md）。
 * 後で PlantUML などの描き手を足すときは、この形のものを足す。
 */
export interface DiagramRenderer {
  /** 描く言語（小文字）。 */
  readonly languages: readonly string[];
  /** `source` を `theme` の色で描く。投げずに結果で失敗を返す。 */
  render(source: string, theme: DiagramTheme): Promise<DiagramResult>;
  /** 読み込みに失敗していたら、次の `render` でもう一度読み込む（プレビューを出し直したとき）。 */
  retry?(): void;
}
