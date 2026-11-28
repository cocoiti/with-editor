import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import * as Y from "yjs";

/**
 * Yjs と yrs の更新の互換（docs/design/concept.md 8 章「Yjs と yrs の違い」）。
 * 本体の単体テスト（crates/with-editor-core/src/sync.rs の `compat`）が書いた yrs の更新を Yjs に入れ、
 * 逆向きに Yjs の更新をここで書いて本体のテストが yrs に入れる。日本語・絵文字で UTF-16 の位置が合うことを確かめる。
 * 書き直すときは `WITH_EDITOR_UPDATE_FIXTURES=1` を付けて両方のテストを流す。
 */
const DIR = join(import.meta.dirname, "../../crates/with-editor-core/tests/fixtures/yjs-compat");

const BASE = "あ😀い\n";
/** yrs が「😀」の後ろ（UTF-16 で 3）に「Rust」を入れたあと。 */
const YRS_EDITED = "あ😀Rustい\n";
/** Yjs が「あ」の後ろ（UTF-16 で 1）に「JS」を入れたあと。 */
const YJS_EDITED = "あJS😀い\n";
const MERGED = "あJS😀Rustい\n";

const read = (name: string) => new Uint8Array(readFileSync(join(DIR, name)));

function newDoc(clientID: number) {
  const doc = new Y.Doc();
  doc.clientID = clientID;
  return doc;
}

describe("Yjs と yrs の更新の互換", () => {
  it("yrs が作った更新を Yjs に入れると、UTF-16 の位置どおりの内容になる", () => {
    const doc = newDoc(2);
    Y.applyUpdate(doc, read("yrs-base.bin"));
    expect(doc.getText("content").toString()).toBe(BASE);

    Y.applyUpdate(doc, read("yrs-edit.bin"));
    expect(doc.getText("content").toString()).toBe(YRS_EDITED);
  });

  it("Yjs の同時の編集と yrs の編集は、どちらの順でも同じ内容に収束する", () => {
    const doc = newDoc(2);
    Y.applyUpdate(doc, read("yrs-base.bin"));
    const before = Y.encodeStateVector(doc);
    doc.getText("content").insert(1, "JS");
    const edit = Y.encodeStateAsUpdate(doc, before);
    expect(doc.getText("content").toString()).toBe(YJS_EDITED);

    const path = join(DIR, "yjs-edit.bin");
    if (process.env.WITH_EDITOR_UPDATE_FIXTURES) {
      mkdirSync(DIR, { recursive: true });
      writeFileSync(path, edit);
    }
    expect(existsSync(path)).toBe(true);
    expect(read("yjs-edit.bin")).toEqual(edit);

    Y.applyUpdate(doc, read("yrs-edit.bin"));
    expect(doc.getText("content").toString()).toBe(MERGED);

    const other = newDoc(5);
    Y.applyUpdate(other, read("yrs-base.bin"));
    Y.applyUpdate(other, read("yrs-edit.bin"));
    Y.applyUpdate(other, edit);
    expect(other.getText("content").toString()).toBe(MERGED);
  });
});
