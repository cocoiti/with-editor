import { describe, expect, it } from "vitest";
import {
  classifyImage,
  classifyLink,
  displaySrc,
  imageKey,
  imageMimeType,
  imageProblemFromCode,
  imageProblemMessage,
  MAX_IMAGE_SIZE,
  schemeOf,
} from "./links";

describe("classifyLink", () => {
  it("# だけのリンクは見出しへ、http・https・mailto は既定のアプリへ、スキームのないものはファイルへ", () => {
    expect(classifyLink("#%E7%9B%AE%E7%9A%84")).toEqual({ kind: "heading", id: "目的" });
    expect(classifyLink("#%zz")).toEqual({ kind: "heading", id: "%zz" });
    expect(classifyLink("https://example.com")).toEqual({
      kind: "external",
      url: "https://example.com",
    });
    expect(classifyLink("HTTP://example.com").kind).toBe("external");
    expect(classifyLink("mailto:a@example.com").kind).toBe("external");
    expect(classifyLink("b.md#目的")).toEqual({ kind: "file", path: "b.md#目的" });
    expect(classifyLink("../notes")).toEqual({ kind: "file", path: "../notes" });
  });

  it("それ以外のスキームは開けない種類とし、スキームは小文字にする（PREVIEW-032）", () => {
    expect(classifyLink("ftp://example.com")).toEqual({ kind: "unsupported", scheme: "ftp" });
    expect(classifyLink("VSCode:open")).toEqual({ kind: "unsupported", scheme: "vscode" });
    expect(classifyLink("tel:123")).toEqual({ kind: "unsupported", scheme: "tel" });
  });
});

describe("schemeOf", () => {
  it("英字で始まりコロンまでが英字・数字・+・-・. の先頭をスキームとする", () => {
    expect(schemeOf("a+b-c.d:x")).toBe("a+b-c.d");
    expect(schemeOf("1a:b")).toBeNull();
    expect(schemeOf("a b:c")).toBeNull();
    expect(schemeOf("/abs")).toBeNull();
  });
});

describe("classifyImage", () => {
  it("スキームのないものは手元の画像、http・https は外部の画像、ほかは出せない種類（PREVIEW-027）", () => {
    expect(classifyImage("img/b.png")).toEqual({ kind: "local", path: "img/b.png" });
    expect(classifyImage("https://example.com/a.png")).toEqual({
      kind: "problem",
      problem: "external",
    });
    expect(classifyImage("http://example.com/a.png")).toEqual({
      kind: "problem",
      problem: "external",
    });
    expect(classifyImage("ftp://example.com/a.png")).toEqual({
      kind: "problem",
      problem: "unsupported",
    });
    expect(classifyImage("")).toEqual({ kind: "problem", problem: "unsupported" });
  });

  it("data: の画像は 20 MB の文字数まで出す", () => {
    const head = "data:image/png;base64,";
    expect(classifyImage(`${head}AAAA`)).toEqual({ kind: "data", src: `${head}AAAA` });
    expect(classifyImage(head + "A".repeat(MAX_IMAGE_SIZE - head.length)).kind).toBe("data");
    expect(classifyImage(head + "A".repeat(MAX_IMAGE_SIZE - head.length + 1))).toEqual({
      kind: "problem",
      problem: "tooLarge",
    });
  });
});

describe("imageProblemMessage", () => {
  it("理由ごとの文に書いたままの行き先を付ける（PREVIEW-026・PREVIEW-028）", () => {
    expect(imageProblemMessage("notFound", "none.png")).toBe("画像が見つかりません: none.png");
    expect(imageProblemMessage("unsupported", "../.ssh/id_rsa")).toBe(
      "この種類の画像は出せません: ../.ssh/id_rsa",
    );
    expect(imageProblemMessage("tooLarge", "big.png")).toBe(
      "画像が大きすぎます（20 MB まで）: big.png",
    );
    expect(imageProblemMessage("unreadable", "a.png")).toBe("画像を読み込めません: a.png");
  });

  it("本体の理由の名前を理由にし、知らない名前は読めないとする", () => {
    expect(imageProblemFromCode("notFound")).toBe("notFound");
    expect(imageProblemFromCode("tooLarge")).toBe("tooLarge");
    expect(imageProblemFromCode("unsupported")).toBe("unsupported");
    expect(imageProblemFromCode("文書 doc-1 はありません")).toBe("unreadable");
    expect(imageProblemFromCode(undefined)).toBe("unreadable");
  });

  it("100 文字を超える行き先は 100 文字目までに … を付ける", () => {
    expect(displaySrc("a".repeat(100))).toBe("a".repeat(100));
    expect(displaySrc("🙂".repeat(101))).toBe(`${"🙂".repeat(100)}…`);
  });
});

describe("imageKey", () => {
  it("? と # から後ろを除く", () => {
    expect(imageKey("b.png?v=1")).toBe("b.png");
    expect(imageKey("b.png#x")).toBe("b.png");
    expect(imageKey("img%20c/b.png")).toBe("img%20c/b.png");
  });
});

describe("imageMimeType", () => {
  it("先頭のバイト列で PNG・JPEG・GIF・WebP を見分け、ほかは SVG とする", () => {
    expect(imageMimeType(Uint8Array.of(0x89, 0x50, 0x4e, 0x47, 0x0d))).toBe("image/png");
    expect(imageMimeType(Uint8Array.of(0xff, 0xd8, 0xff, 0xe0))).toBe("image/jpeg");
    expect(imageMimeType(new TextEncoder().encode("GIF89a"))).toBe("image/gif");
    expect(imageMimeType(new TextEncoder().encode("RIFF\0\0\0\0WEBPVP8 "))).toBe("image/webp");
    expect(
      imageMimeType(new TextEncoder().encode("<svg xmlns='http://www.w3.org/2000/svg'/>")),
    ).toBe("image/svg+xml");
  });
});
