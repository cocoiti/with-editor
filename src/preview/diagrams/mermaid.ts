import type { MermaidConfig } from "mermaid";
import {
  DIAGRAM_LOAD_FAILED_MESSAGE,
  DIAGRAM_TOO_LARGE_MESSAGE,
  errorSummary,
  MAX_DIAGRAM_SOURCE_LENGTH,
} from "./language";
import type { DiagramRenderer, DiagramResult, DiagramTheme } from "./types";

/** 使う mermaid の部分（単体テストで差し替える）。 */
export interface MermaidApi {
  initialize(config: MermaidConfig): void;
  render(id: string, text: string): Promise<{ svg: string }>;
}

/** 図の中の文字の書体（docs/spec/preview.md の「描き方」の本文と同じ）。 */
export const DIAGRAM_FONT_FAMILY = '-apple-system, BlinkMacSystemFont, "Hiragino Sans", sans-serif';

/**
 * mermaid の設定（docs/adr/2026-11-29-diagram-preview-bundled-mermaid.md）。図の文字の HTML を解釈せず、
 * `click` を働かせず、描けないときに mermaid のエラーの図を出さない。
 */
export function mermaidConfig(theme: DiagramTheme): MermaidConfig {
  return {
    startOnLoad: false,
    securityLevel: "strict",
    suppressErrorRendering: true,
    maxTextSize: MAX_DIAGRAM_SOURCE_LENGTH,
    theme,
    fontFamily: DIAGRAM_FONT_FAMILY,
  };
}

/** 同梱の mermaid を読み込む。Vite のコード分割で別のチャンクになり、初めて使うときだけ読む。 */
const loadBundled = async (): Promise<MermaidApi> => (await import("mermaid")).default;

/**
 * Mermaid の図の描き手。初めて描くときに mermaid を読み込み、描くのは 1 つずつ順に行う
 * （mermaid の設定は全体で 1 つなので、テーマを変えて描く間に別の図が割り込まないようにする）。
 * 読み込めなければ、{@link DiagramRenderer.retry} が呼ばれるまで読み込まずに失敗を返す。
 */
export function createMermaidRenderer(
  load: () => Promise<MermaidApi> = loadBundled,
  root: ParentNode = document,
): DiagramRenderer {
  let loading: Promise<MermaidApi> | null = null;
  let failed = false;
  let queue: Promise<unknown> = Promise.resolve();
  let count = 0;

  const draw = async (source: string, theme: DiagramTheme): Promise<DiagramResult> => {
    let api: MermaidApi;
    try {
      if (failed) throw new Error("前に読み込めなかった");
      loading ??= load();
      api = await loading;
    } catch (error) {
      if (!failed) console.error("Mermaid を読み込めません", error);
      failed = true;
      loading = null;
      return { ok: false, message: DIAGRAM_LOAD_FAILED_MESSAGE, transient: true };
    }
    count += 1;
    const id = `with-editor-mermaid-${count}`;
    try {
      api.initialize(mermaidConfig(theme));
      const { svg } = await api.render(id, source);
      return { ok: true, svg };
    } catch (error) {
      return {
        ok: false,
        message: errorSummary(error instanceof Error ? error.message : String(error)),
      };
    } finally {
      // 描くために mermaid が本文に足した一時の要素が残っていれば除く。
      for (const el of root.querySelectorAll(`#${id}, #d${id}, #i${id}`)) el.remove();
    }
  };

  return {
    languages: ["mermaid"],
    render(source, theme) {
      if (source.length > MAX_DIAGRAM_SOURCE_LENGTH) {
        return Promise.resolve({ ok: false, message: DIAGRAM_TOO_LARGE_MESSAGE });
      }
      const result = queue.then(() => draw(source, theme));
      queue = result;
      return result;
    },
    retry() {
      failed = false;
    },
  };
}
