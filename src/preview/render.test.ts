import { describe, expect, it } from "vitest";
import {
  MAX_DIAGRAMS,
  PLANTUML_UNSUPPORTED_MESSAGE,
  TOO_MANY_DIAGRAMS_MESSAGE,
} from "./diagrams/language";
import {
  createMarkdownRenderer,
  createSlugger,
  DIAGRAM_CLASS,
  DIAGRAM_NOTE_CLASS,
  elementIndexForLine,
  EMPTY_MESSAGE,
  headingSlug,
  IMAGE_ALT_CLASS,
  IMAGE_FRAME_CLASS,
  IMAGE_PATH_ATTRIBUTE,
  IMAGE_REASON_CLASS,
  lineAt,
  lineStarts,
  mapOffset,
  MAX_PREVIEW_LENGTH,
  renderPreview,
  LINE_END_ATTRIBUTE,
  LINE_START_ATTRIBUTE,
  TOO_LARGE_MESSAGE,
} from "./render";

const md = createMarkdownRenderer();

/** `source` を描いた要素。 */
function rendered(source: string): HTMLElement {
  const result = renderPreview(md, source);
  if (result.kind !== "html") throw new Error(`描けません: ${result.message}`);
  const el = document.createElement("div");
  el.innerHTML = result.html;
  return el;
}

describe("renderPreview", () => {
  it("見出し・太字・リンクを描く（PREVIEW-001）", () => {
    const el = rendered("# 見出し\n\n**強調** と [リンク](https://example.com)\n");
    expect(el.querySelector("h1")?.textContent).toBe("見出し");
    expect(el.querySelector("strong")?.textContent).toBe("強調");
    const link = el.querySelector("a")!;
    expect(link.textContent).toBe("リンク");
    expect(link.getAttribute("href")).toBe("https://example.com");
    expect(link.title).toBe("https://example.com");
  });

  it("HTML のタグは解釈せず文字のまま出す（PREVIEW-006）", () => {
    const el = rendered(
      '<script>window.__x = 1</script>\n\n<img src=x onerror="window.__y = 1">\n',
    );
    expect(el.querySelector("script")).toBeNull();
    expect(el.querySelector("img")).toBeNull();
    expect(el.textContent).toContain("<script>window.__x = 1</script>");
    expect(el.textContent).toContain('<img src=x onerror="window.__y = 1">');
  });

  it("GitHub の表・取り消し線・押せないタスクリストを描く（PREVIEW-009）", () => {
    const el = rendered("| a | b |\n|---|---|\n| 1 | 2 |\n\n~~消す~~\n\n- [x] 済み\n- [ ] まだ\n");
    const table = el.querySelector("table")!;
    expect(table.querySelectorAll("thead tr")).toHaveLength(1);
    expect(table.querySelectorAll("tbody tr")).toHaveLength(1);
    expect(table.querySelectorAll("th")).toHaveLength(2);
    expect(el.querySelector("s")?.textContent).toBe("消す");
    const items = Array.from(el.querySelectorAll("li"));
    expect(items.map((li) => li.textContent?.trim())).toEqual(["済み", "まだ"]);
    const boxes = items.map((li) => li.querySelector<HTMLInputElement>("input[type=checkbox]")!);
    expect(boxes.map((b) => b.checked)).toEqual([true, false]);
    expect(boxes.every((b) => b.disabled)).toBe(true);
  });

  it("裸の URL をリンクにし、引用符を飾りの文字にせず、段落の中の改行は空白にする", () => {
    const el = rendered('"引用" -- と https://example.com/a\n次の行\n');
    expect(el.querySelector("a")?.getAttribute("href")).toBe("https://example.com/a");
    expect(el.querySelector("p")?.textContent).toBe('"引用" -- と https://example.com/a\n次の行');
    expect(el.querySelector("br")).toBeNull();
  });

  it("見出しに GitHub と同じ規則で id を付け、同じものには -1 を付ける（PREVIEW-010）", () => {
    const el = rendered("## Hello, 世界!\n\n## Hello, 世界!\n");
    expect(Array.from(el.querySelectorAll("h2")).map((h) => h.id)).toEqual([
      "hello-世界",
      "hello-世界-1",
    ]);
  });

  it("手元の画像は読み込むまで 画像: {代替の文字} の枠にし、行き先は書いたままの文字で持つ（PREVIEW-025）", () => {
    const el = rendered('![図](img/b.png)\n\n![図2](img%20c/b.png "題")\n');
    const frames = Array.from(el.querySelectorAll<HTMLElement>(`.${IMAGE_FRAME_CLASS}`));
    expect(frames.map((f) => f.textContent)).toEqual(["画像: 図", "画像: 図2"]);
    expect(frames.map((f) => f.getAttribute(IMAGE_PATH_ATTRIBUTE))).toEqual([
      "img/b.png",
      "img%20c/b.png",
    ]);
    expect(frames[1].dataset.alt).toBe("図2");
    expect(frames[1].dataset.title).toBe("題");
    expect(el.querySelector("img")).toBeNull();
  });

  it("外部の画像は読み込まず、代替の文字と理由の枠にする（PREVIEW-027）", () => {
    const el = rendered("![外](https://example.com/a.png)\n\n[危ない](javascript:alert(1))\n");
    expect(el.querySelector("img")).toBeNull();
    const frame = el.querySelector(`.${IMAGE_FRAME_CLASS}`)!;
    expect(frame.querySelector(`.${IMAGE_ALT_CLASS}`)?.textContent).toBe("外");
    expect(frame.querySelector(`.${IMAGE_REASON_CLASS}`)?.textContent).toBe(
      "外部の画像は読み込みません: https://example.com/a.png",
    );
    expect(frame.hasAttribute(IMAGE_PATH_ATTRIBUTE)).toBe(false);
    expect(el.querySelector("a")).toBeNull();
    expect(el.textContent).toContain("[危ない](javascript:alert(1))");
  });

  it("代替の文字が空なら枠の 1 行目を出さず、ほかのスキームの画像は出せない種類にする", () => {
    const el = rendered("![](ftp://example.com/a.png)\n");
    const frame = el.querySelector(`.${IMAGE_FRAME_CLASS}`)!;
    expect(frame.querySelector(`.${IMAGE_ALT_CLASS}`)).toBeNull();
    expect(frame.textContent).toBe("この種類の画像は出せません: ftp://example.com/a.png");
  });

  it("100 文字を超える行き先は 100 文字目までに … を付けて出す", () => {
    const url = `https://example.com/${"あ".repeat(100)}.png`;
    const el = rendered(`![a](${url})\n`);
    expect(el.querySelector(`.${IMAGE_REASON_CLASS}`)?.textContent).toBe(
      `外部の画像は読み込みません: ${Array.from(url).slice(0, 100).join("")}…`,
    );
  });

  it("data: の画像は img で出し、代替の文字とタイトルを付ける", () => {
    const el = rendered(
      '![点](data:image/png;base64,AAAA "題")\n\n![x](data:image/svg+xml,<svg>)\n',
    );
    const img = el.querySelector("img")!;
    expect(img.getAttribute("src")).toBe("data:image/png;base64,AAAA");
    expect(img.alt).toBe("点");
    expect(img.title).toBe("題");
    expect(el.querySelectorAll("img")).toHaveLength(1);
  });

  it("リンクのツールチップは書いたままの行き先にする", () => {
    const el = rendered("[次](b.md#目的) [空白](<my file.md>)\n");
    const [next, spaced] = Array.from(el.querySelectorAll("a"));
    expect(next.title).toBe("b.md#目的");
    expect(next.getAttribute("href")).toBe("b.md#目的");
    expect(spaced.title).toBe("my file.md");
  });

  it("vbscript:・file:・画像でない data: もリンクにせず、data:image/png はリンクにする", () => {
    const el = rendered(
      "[a](vbscript:x) [b](file:///etc/passwd) [c](data:text/html;base64,AAAA) [d](data:image/png;base64,AAAA)\n",
    );
    expect(Array.from(el.querySelectorAll("a")).map((a) => a.textContent)).toEqual(["d"]);
  });

  it("ブロックの要素に元の行の範囲 [始め, 終わり) を付ける", () => {
    const el = rendered("# a\n\n段落\nの 2 行目\n\n- 項目\n");
    const range = (selector: string) => {
      const target = el.querySelector(selector);
      return [target?.getAttribute(LINE_START_ATTRIBUTE), target?.getAttribute(LINE_END_ATTRIBUTE)];
    };
    expect(range("h1")).toEqual(["0", "1"]);
    expect(range("p")).toEqual(["2", "4"]);
    expect(range("li")).toEqual(["5", "6"]);
  });

  it("空・空白と改行だけの文書は文言にする（PREVIEW-012）", () => {
    expect(renderPreview(md, "")).toEqual({ kind: "message", message: EMPTY_MESSAGE });
    expect(renderPreview(md, " \n\n\t\n")).toEqual({ kind: "message", message: EMPTY_MESSAGE });
  });

  it("100 万文字を超えると描かない（PREVIEW-015）", () => {
    expect(renderPreview(md, "a".repeat(MAX_PREVIEW_LENGTH + 1))).toEqual({
      kind: "message",
      message: TOO_LARGE_MESSAGE,
    });
    expect(renderPreview(md, "a".repeat(MAX_PREVIEW_LENGTH)).kind).toBe("html");
  });
});

describe("headingSlug・createSlugger", () => {
  it("小文字にし、文字・数字・空白・-・_ 以外を除き、空白を - にする", () => {
    expect(headingSlug("Hello, 世界!")).toBe("hello-世界");
    expect(headingSlug("A  b_c-d.e")).toBe("a--b_c-de");
    expect(headingSlug("がぎ 123")).toBe("がぎ-123");
  });

  it("同じ id には後ろの見出しから順に -1・-2 を付ける", () => {
    const slug = createSlugger();
    expect(["a", "a", "a", "a-1"].map(slug)).toEqual(["a", "a-1", "a-2", "a-1-1"]);
  });
});

describe("lineStarts・lineAt・elementIndexForLine", () => {
  it("行の始まりと、位置を含む行", () => {
    const starts = lineStarts("ab\ncd\r\ne");
    expect(starts).toEqual([0, 3, 7]);
    expect([0, 2, 3, 6, 7, 8].map((o) => lineAt(starts, o))).toEqual([0, 0, 1, 1, 2, 2]);
  });

  it("その行の要素、なければ直前の要素を選ぶ。同じ行なら内側（後ろ）の要素", () => {
    const lines = [0, 2, 4, 4, 6];
    expect(elementIndexForLine(lines, 2)).toBe(1);
    expect(elementIndexForLine(lines, 3)).toBe(1);
    expect(elementIndexForLine(lines, 4)).toBe(3);
    expect(elementIndexForLine(lines, 100)).toBe(4);
    expect(elementIndexForLine([3], 1)).toBe(-1);
  });
});

describe("mapOffset", () => {
  it("前に入った文字の分だけ後ろに、前で消えた分だけ前にずらす", () => {
    expect(mapOffset(10, [{ insert: "abc" }])).toBe(13);
    expect(mapOffset(10, [{ retain: 10 }, { insert: "abc" }])).toBe(13);
    expect(mapOffset(10, [{ retain: 11 }, { insert: "abc" }])).toBe(10);
    expect(mapOffset(10, [{ retain: 2 }, { delete: 3 }])).toBe(7);
    expect(mapOffset(10, [{ retain: 8 }, { delete: 5 }])).toBe(8);
    expect(mapOffset(10, [{ retain: 10 }, { delete: 5 }])).toBe(10);
  });
});

describe("図のコードブロック", () => {
  const diagramMd = createMarkdownRenderer(["mermaid"]);
  const render = (source: string) => {
    const result = renderPreview(diagramMd, source);
    if (result.kind !== "html") throw new Error(`描けません: ${result.message}`);
    const el = document.createElement("div");
    el.innerHTML = result.html;
    return { el, diagrams: result.diagrams };
  };

  it("言語が mermaid のフェンスは、大文字と小文字を区別せず図の要素で包み、コードを集める（PREVIEW-019）", () => {
    const { el, diagrams } = render(
      "```mermaid\ngraph TD\n  A-->B\n```\n\n```MerMaid  title\ngraph LR\n```\n",
    );
    const wrappers = el.querySelectorAll(`.${DIAGRAM_CLASS}`);
    expect(wrappers).toHaveLength(2);
    expect(wrappers[0].getAttribute(LINE_START_ATTRIBUTE)).toBe("0");
    expect(wrappers[0].getAttribute(LINE_END_ATTRIBUTE)).toBe("4");
    expect(wrappers[0].querySelector("pre code")?.textContent).toBe("graph TD\n  A-->B\n");
    expect(diagrams).toEqual([
      { language: "mermaid", source: "graph TD\n  A-->B\n" },
      { language: "mermaid", source: "graph LR\n" },
    ]);
  });

  it("インデントのコードブロックと言語のないフェンスは図にしない", () => {
    const { el, diagrams } = render(
      "    mermaid\n    graph TD\n\n```\ngraph TD\n```\n\n```dot\na\n```\n",
    );
    expect(el.querySelector(`.${DIAGRAM_CLASS}`)).toBeNull();
    expect(el.querySelectorAll("pre")).toHaveLength(3);
    expect(el.querySelector(`.${DIAGRAM_NOTE_CLASS}`)).toBeNull();
    expect(diagrams).toEqual([]);
  });

  it("PlantUML はコードのまま出し、対応していないと添える（PREVIEW-021）", () => {
    for (const lang of ["plantuml", "PUML"]) {
      const { el, diagrams } = render(`\`\`\`${lang}\n@startuml\nA -> B\n@enduml\n\`\`\`\n`);
      expect(el.querySelector("pre code")?.textContent).toBe("@startuml\nA -> B\n@enduml\n");
      const note = el.querySelector(`.${DIAGRAM_NOTE_CLASS}`);
      expect(note?.textContent).toBe(PLANTUML_UNSUPPORTED_MESSAGE);
      expect(note?.previousElementSibling?.tagName).toBe("PRE");
      expect(el.querySelector(`.${DIAGRAM_CLASS}`)).toBeNull();
      expect(diagrams).toEqual([]);
    }
  });

  it("図にするのは上から 50 個までで、51 個目からはコードのまま出して添える（PREVIEW-023）", () => {
    const source = Array.from(
      { length: 51 },
      (_, i) => `\`\`\`mermaid\ngraph TD\n  A${i + 1}-->B${i + 1}\n\`\`\`\n`,
    ).join("\n");
    const { el, diagrams } = render(source);
    expect(diagrams).toHaveLength(MAX_DIAGRAMS);
    expect(diagrams[49].source).toContain("A50-->B50");
    expect(el.querySelectorAll(`.${DIAGRAM_CLASS}`)).toHaveLength(50);
    const notes = el.querySelectorAll(`.${DIAGRAM_NOTE_CLASS}`);
    expect(notes).toHaveLength(1);
    expect(notes[0].textContent).toBe(TOO_MANY_DIAGRAMS_MESSAGE);
    expect(notes[0].previousElementSibling?.textContent).toContain("A51-->B51");
  });

  it("図の中のコードの HTML も文字のまま出す（PREVIEW-006）", () => {
    const { el } = render('```mermaid\ngraph TD\n  A["<img src=x onerror=alert(1)>"]\n```\n');
    expect(el.querySelector("img")).toBeNull();
    expect(el.querySelector("pre code")?.textContent).toContain("<img src=x");
  });
});
