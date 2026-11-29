import { describe, expect, it } from "vitest";
import * as Y from "yjs";
import { type DeltaOp, firstChange, mapPosition, rangeDeleted } from "./delta";

/** `content` の `Y.Text` に `change` を当てたときの `delta`。 */
function deltaOf(content: string, change: (text: Y.Text) => void): DeltaOp[] {
  const doc = new Y.Doc();
  const text = doc.getText("content");
  text.insert(0, content);
  let delta: DeltaOp[] = [];
  text.observe((event) => {
    delta = event.delta as DeltaOp[];
  });
  doc.transact(() => change(text));
  return delta;
}

describe("mapPosition", () => {
  it("前に入った文字の分だけ後ろへずれ、ちょうどの位置は assoc で決める", () => {
    const delta = deltaOf("名前,数\nりんご,3\n", (t) => t.insert(0, "x,y\n"));
    expect(mapPosition(delta, 0)).toBe(4);
    expect(mapPosition(delta, 0, -1)).toBe(0);
    expect(mapPosition(delta, 5)).toBe(9);
  });

  it("消された範囲の中は消された所、後ろは消した分だけ前へ", () => {
    const delta = deltaOf("a\nb\nc\n", (t) => t.delete(2, 2));
    expect(mapPosition(delta, 1)).toBe(1);
    expect(mapPosition(delta, 3)).toBe(2);
    expect(mapPosition(delta, 4)).toBe(2);
  });
});

describe("rangeDeleted", () => {
  it("範囲のすべての文字が消されたときだけ真", () => {
    const delta = deltaOf("名前,数\nりんご,3\n", (t) => t.delete(5, 6));
    expect(rangeDeleted(delta, 5, 11)).toBe(true);
    expect(rangeDeleted(delta, 0, 5)).toBe(false);
    expect(rangeDeleted(delta, 4, 11)).toBe(false);
    expect(rangeDeleted(delta, 5, 5)).toBe(false);
  });
});

describe("firstChange", () => {
  it("変わった範囲の始まり", () => {
    expect(firstChange(deltaOf("abc", (t) => t.delete(1, 1)))).toBe(1);
    expect(firstChange(deltaOf("abc", (t) => t.insert(0, "x")))).toBe(0);
    expect(firstChange([{ retain: 3 }])).toBeNull();
  });
});
