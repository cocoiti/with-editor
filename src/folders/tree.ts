import type { FolderEntry } from "./backend";

/** サイドバーの一覧の 1 行（docs/spec/folders.md の「中身」）。 */
export type TreeRow =
  | {
      kind: "folder" | "file";
      /** 開いたフォルダからたどった絶対パス（シンボリックリンクは解かない）。 */
      path: string;
      name: string;
      /** 開いたフォルダのすぐ下の階層が 1。 */
      level: number;
      /** 親のフォルダのパス（すぐ下の階層は開いたフォルダ）。 */
      parent: string;
      /** フォルダの行が開いているか（ファイルの行は `false`）。 */
      expanded: boolean;
    }
  | {
      /** 読めない中のフォルダの子の代わりの `開けません` の行（押せない）。 */
      kind: "error";
      path: string;
      level: number;
      parent: string;
    };

/** 1 つのフォルダについて読んだもの。 */
type Children = { state: "loaded"; entries: FolderEntry[] } | { state: "error" };

/** フォルダ `parent` の中の `name` のパス。 */
export function joinPath(parent: string, name: string): string {
  return parent.endsWith("/") ? `${parent}${name}` : `${parent}/${name}`;
}

/**
 * 文書のパス `document`（シンボリックリンクを解いた先）が開いたフォルダ `root` の中なら、その行までのパス（親の
 * フォルダから順に、最後が文書の行）。外なら `null`。
 */
export function pathsTo(root: string, document: string): string[] | null {
  const prefix = root.endsWith("/") ? root : `${root}/`;
  if (!document.startsWith(prefix)) return null;
  const names = document.slice(prefix.length).split("/").filter(Boolean);
  if (names.length === 0) return null;
  const paths: string[] = [];
  let at = root;
  for (const name of names) {
    at = joinPath(at, name);
    paths.push(at);
  }
  return paths;
}

/**
 * サイドバーの一覧の木（docs/spec/folders.md の「中身」「操作」）。フォルダごとに読んだ中身と、開いた行のフォルダを
 * 持ち、見えている行を上から順に並べる。中のフォルダの開閉の状態は、親を閉じて開き直しても保つ。
 */
export class FolderTree {
  readonly root: string;
  private readonly children = new Map<string, Children>();
  private readonly expanded = new Set<string>();
  private cache: TreeRow[] | null = null;

  constructor(root: string) {
    this.root = root;
  }

  /** フォルダ `path` の中身を `entries` にする（読み直したとき）。 */
  setEntries(path: string, entries: FolderEntry[]): void {
    this.children.set(path, { state: "loaded", entries });
    this.cache = null;
  }

  /** フォルダ `path` を読めなかった（子の行の代わりに `開けません` を出す）。 */
  setError(path: string): void {
    this.children.set(path, { state: "error" });
    this.cache = null;
  }

  /** 読んだもの・開閉の状態をすべて忘れる（開いたフォルダが戻ってきたとき。中のフォルダはすべて閉じた行から）。 */
  reset(): void {
    this.children.clear();
    this.expanded.clear();
    this.cache = null;
  }

  isExpanded(path: string): boolean {
    return this.expanded.has(path);
  }

  /** フォルダの行 `path` を開いた・閉じた。 */
  setExpanded(path: string, expanded: boolean): void {
    if (expanded) this.expanded.add(path);
    else this.expanded.delete(path);
    this.cache = null;
  }

  /** 見えている開いたフォルダ（開いた行のフォルダのうち、親がすべて開いているもの）。開いたフォルダそのものは除く。 */
  visibleExpanded(): string[] {
    return this.rows()
      .filter((row) => row.kind === "folder" && row.expanded)
      .map((row) => row.path);
  }

  /** 見えている行を上から順に。 */
  rows(): TreeRow[] {
    if (this.cache) return this.cache;
    const rows: TreeRow[] = [];
    const walk = (parent: string, level: number) => {
      const children = this.children.get(parent);
      if (!children) return;
      if (children.state === "error") {
        rows.push({ kind: "error", path: joinPath(parent, ""), level, parent });
        return;
      }
      for (const entry of children.entries) {
        const path = joinPath(parent, entry.name);
        const expanded = entry.kind === "folder" && this.expanded.has(path);
        rows.push({ kind: entry.kind, path, name: entry.name, level, parent, expanded });
        if (expanded) walk(path, level + 1);
      }
    };
    walk(this.root, 1);
    this.cache = rows;
    return rows;
  }
}
