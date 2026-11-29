import { describe, expect, it } from "vitest";
import { FolderTree, joinPath, pathsTo } from "./tree";

const file = (name: string) => ({ name, kind: "file" as const });
const folder = (name: string) => ({ name, kind: "folder" as const });

describe("FolderTree", () => {
  it("開いた行のフォルダの子だけを、親のすぐ下に 1 段深くして並べる", () => {
    const tree = new FolderTree("/x/notes");
    tree.setEntries("/x/notes", [folder("sub"), file("a.md")]);
    tree.setEntries("/x/notes/sub", [folder("sub2"), file("b.md")]);
    expect(tree.rows().map((r) => r.path)).toEqual(["/x/notes/sub", "/x/notes/a.md"]);

    tree.setExpanded("/x/notes/sub", true);
    const rows = tree.rows();
    expect(rows.map((r) => [r.path, r.level])).toEqual([
      ["/x/notes/sub", 1],
      ["/x/notes/sub/sub2", 2],
      ["/x/notes/sub/b.md", 2],
      ["/x/notes/a.md", 1],
    ]);
    expect(rows[0]).toMatchObject({ kind: "folder", expanded: true, parent: "/x/notes" });
    expect(rows[1]).toMatchObject({ kind: "folder", expanded: false, parent: "/x/notes/sub" });
    expect(tree.visibleExpanded()).toEqual(["/x/notes/sub"]);
  });

  it("親を閉じて開き直しても中のフォルダの開閉の状態を保ち、閉じている間は見えている開いたフォルダに入れない", () => {
    const tree = new FolderTree("/r");
    tree.setEntries("/r", [folder("a")]);
    tree.setEntries("/r/a", [folder("b")]);
    tree.setEntries("/r/a/b", [file("c.md")]);
    tree.setExpanded("/r/a", true);
    tree.setExpanded("/r/a/b", true);
    expect(tree.visibleExpanded()).toEqual(["/r/a", "/r/a/b"]);

    tree.setExpanded("/r/a", false);
    expect(tree.rows().map((r) => r.path)).toEqual(["/r/a"]);
    expect(tree.visibleExpanded()).toEqual([]);
    expect(tree.isExpanded("/r/a/b")).toBe(true);

    tree.setExpanded("/r/a", true);
    expect(tree.rows().map((r) => r.path)).toEqual(["/r/a", "/r/a/b", "/r/a/b/c.md"]);
  });

  it("読めない中のフォルダは子の代わりに開けませんの行を 1 つ出す", () => {
    const tree = new FolderTree("/r");
    tree.setEntries("/r", [folder("locked"), file("a.md")]);
    tree.setExpanded("/r/locked", true);
    tree.setError("/r/locked");
    expect(tree.rows().map((r) => [r.kind, r.level])).toEqual([
      ["folder", 1],
      ["error", 2],
      ["file", 1],
    ]);
  });

  it("忘れると中のフォルダはすべて閉じた行から始める", () => {
    const tree = new FolderTree("/r");
    tree.setEntries("/r", [folder("a")]);
    tree.setExpanded("/r/a", true);
    tree.reset();
    expect(tree.rows()).toEqual([]);
    tree.setEntries("/r", [folder("a")]);
    expect(tree.isExpanded("/r/a")).toBe(false);
  });
});

describe("pathsTo", () => {
  it("開いたフォルダの中の文書なら親のフォルダから順のパス、外なら null", () => {
    expect(pathsTo("/x/notes", "/x/notes/sub/deep.md")).toEqual([
      "/x/notes/sub",
      "/x/notes/sub/deep.md",
    ]);
    expect(pathsTo("/x/notes", "/x/notes/a.md")).toEqual(["/x/notes/a.md"]);
    expect(pathsTo("/x/notes", "/x/notes2/a.md")).toBeNull();
    expect(pathsTo("/x/notes", "/tmp/out.md")).toBeNull();
    expect(pathsTo("/", "/a.md")).toEqual(["/a.md"]);
    expect(joinPath("/", "a")).toBe("/a");
  });
});
