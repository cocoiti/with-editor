import { describe, expect, it, vi } from "vitest";
import type { FolderBackend, FolderEntry, FolderListError } from "./backend";
import {
  CANNOT_OPEN_ROW,
  createFolderSidebar,
  type FolderSidebar,
  MISSING_FOLDER_MESSAGE,
  SIDEBAR_DEFAULT_WIDTH,
} from "./sidebar";

const ROOT = "/x/notes";

/** パスごとの中身（`FolderListError` なら読めない）を持つ、模したフォルダ。 */
function fakeFolders(initial: Record<string, FolderEntry[] | FolderListError>) {
  const folders = new Map(Object.entries(initial));
  const watched: string[][] = [];
  const backend: FolderBackend = {
    list: vi.fn(async (path: string) => {
      const found = folders.get(path);
      if (found === undefined) throw { notFound: true, message: "No such file or directory" };
      if (!Array.isArray(found)) throw found;
      return found;
    }),
    watch: vi.fn(async (paths: string[]) => {
      watched.push(paths);
    }),
    openFile: vi.fn(async () => {}),
  };
  return { backend, folders, watched };
}

const f = (name: string): FolderEntry => ({ name, kind: "file" });
const d = (name: string): FolderEntry => ({ name, kind: "folder" });

const settle = async () => {
  for (let i = 0; i < 10; i += 1) await Promise.resolve();
};

async function mount(initial: Record<string, FolderEntry[] | FolderListError>) {
  const fake = fakeFolders(initial);
  const sidebar = createFolderSidebar({
    folder: { path: ROOT, name: "notes" },
    backend: fake.backend,
  });
  document.body.append(sidebar.element);
  await sidebar.ready;
  return { ...fake, sidebar };
}

const items = (sidebar: FolderSidebar) => [
  ...sidebar.tree.querySelectorAll<HTMLElement>('[role="treeitem"]'),
];
const names = (sidebar: FolderSidebar) =>
  items(sidebar).map((el) => el.querySelector(".folder-row-name")!.textContent);
const row = (sidebar: FolderSidebar, name: string) =>
  items(sidebar).find((el) => el.querySelector(".folder-row-name")!.textContent === name)!;
const key = (sidebar: FolderSidebar, k: string, init: KeyboardEventInit = {}) =>
  sidebar.tree.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, ...init }));

describe("createFolderSidebar", () => {
  it("開いたフォルダの名前を見出しにし、すぐ下の階層を tree の treeitem で本体の並びのまま出す（FOLDER-001・FOLDER-017）", async () => {
    const { sidebar } = await mount({ [ROOT]: [d("sub"), f("a.md"), f("b.txt"), f("c.json")] });

    expect(sidebar.element.querySelector(".folder-sidebar-title")!.textContent).toBe("notes");
    expect(sidebar.tree.getAttribute("role")).toBe("tree");
    expect(sidebar.tree.getAttribute("aria-label")).toBe("notes");
    expect(names(sidebar)).toEqual(["sub", "a.md", "b.txt", "c.json"]);
    const sub = row(sidebar, "sub");
    expect(sub.getAttribute("aria-level")).toBe("1");
    expect(sub.getAttribute("aria-expanded")).toBe("false");
    expect(sub.querySelector(".folder-row-twisty")!.textContent).toBe("▸");
    const a = row(sidebar, "a.md");
    expect(a.hasAttribute("aria-expanded")).toBe(false);
    expect(a.getAttribute("aria-selected")).toBe("false");
    expect(a.title).toBe("/x/notes/a.md");
    expect(a.style.paddingLeft).toBe("8px");
    expect(sidebar.width).toBe(SIDEBAR_DEFAULT_WIDTH);
    expect(sidebar.element.style.width).toBe("240px");
  });

  it("フォルダの行を押すと中身を読んで 16px 深く出し、閉じても中の開閉を保ち、見えている開いたフォルダを知らせる", async () => {
    const { sidebar, backend, watched } = await mount({
      [ROOT]: [d("sub"), f("a.md")],
      [`${ROOT}/sub`]: [d("sub2"), f("b.md")],
    });

    row(sidebar, "sub").click();
    await settle();
    expect(backend.list).toHaveBeenLastCalledWith(`${ROOT}/sub`);
    expect(names(sidebar)).toEqual(["sub", "sub2", "b.md", "a.md"]);
    const sub2 = row(sidebar, "sub2");
    expect(sub2.getAttribute("aria-level")).toBe("2");
    expect(sub2.getAttribute("aria-expanded")).toBe("false");
    expect(sub2.style.paddingLeft).toBe("24px");
    expect(row(sidebar, "sub").getAttribute("aria-expanded")).toBe("true");
    expect(watched.at(-1)).toEqual([`${ROOT}/sub`]);

    row(sidebar, "sub").click();
    await settle();
    expect(names(sidebar)).toEqual(["sub", "a.md"]);
    expect(watched.at(-1)).toEqual([]);
  });

  it("開いた中のフォルダが消えて戻ってきたら、中身を読み直して見えている開いたフォルダを知らせ直す", async () => {
    const { sidebar, folders, watched } = await mount({
      [ROOT]: [d("sub"), f("a.md")],
      [`${ROOT}/sub`]: [f("b.md")],
    });
    row(sidebar, "sub").click();
    await settle();
    expect(watched.at(-1)).toEqual([`${ROOT}/sub`]);

    // 別のプログラムが sub を消した（git checkout など）。
    folders.set(ROOT, [f("a.md")]);
    folders.delete(`${ROOT}/sub`);
    await sidebar.refresh([ROOT, `${ROOT}/sub`]);
    expect(names(sidebar)).toEqual(["a.md"]);
    expect(watched.at(-1)).toEqual([]);

    // 同じパスに sub を作り直した。開いた行のまま戻り、前の `開けません` ではなく今の中身を出す。
    folders.set(ROOT, [d("sub"), f("a.md")]);
    folders.set(`${ROOT}/sub`, [f("c.md")]);
    await sidebar.refresh([ROOT]);
    expect(names(sidebar)).toEqual(["sub", "c.md", "a.md"]);
    expect(sidebar.tree.querySelector(".folder-row-error")).toBeNull();
    expect(watched.at(-1)).toEqual([`${ROOT}/sub`]);

    // 見えている開いたフォルダが変わらない読み直しでは知らせ直さない。
    const count = watched.length;
    folders.set(`${ROOT}/sub`, [f("c.md"), f("d.md")]);
    await sidebar.refresh([`${ROOT}/sub`]);
    expect(names(sidebar)).toEqual(["sub", "c.md", "d.md", "a.md"]);
    expect(watched.length).toBe(count);
  });

  it("ファイルの行を押すと本体にタブで開いてもらう", async () => {
    const { sidebar, backend } = await mount({ [ROOT]: [f("a.md")] });
    row(sidebar, "a.md").click();
    expect(backend.openFile).toHaveBeenCalledWith(`${ROOT}/a.md`);
  });

  it("→ で開き ← で閉じ、↓ で次の行に移って Enter でタブで開く（FOLDER-008）", async () => {
    const { sidebar, backend } = await mount({
      [ROOT]: [d("sub"), f("a.md")],
      [`${ROOT}/sub`]: [f("b.md")],
    });
    sidebar.tree.focus();
    expect(sidebar.tree.getAttribute("aria-activedescendant")).toBe(row(sidebar, "sub").id);

    key(sidebar, "ArrowRight");
    await settle();
    expect(row(sidebar, "sub").getAttribute("aria-expanded")).toBe("true");
    key(sidebar, "ArrowRight");
    expect(sidebar.tree.getAttribute("aria-activedescendant")).toBe(row(sidebar, "b.md").id);
    key(sidebar, "ArrowLeft");
    expect(sidebar.tree.getAttribute("aria-activedescendant")).toBe(row(sidebar, "sub").id);
    key(sidebar, "ArrowLeft");
    await settle();
    expect(row(sidebar, "sub").getAttribute("aria-expanded")).toBe("false");
    key(sidebar, "ArrowLeft");
    expect(sidebar.tree.getAttribute("aria-activedescendant")).toBe(row(sidebar, "sub").id);

    key(sidebar, "ArrowDown");
    expect(row(sidebar, "a.md").hasAttribute("data-focused")).toBe(true);
    key(sidebar, "ArrowDown");
    expect(row(sidebar, "a.md").hasAttribute("data-focused")).toBe(true);
    key(sidebar, "Enter");
    expect(backend.openFile).toHaveBeenCalledWith(`${ROOT}/a.md`);
    key(sidebar, "Home");
    expect(row(sidebar, "sub").hasAttribute("data-focused")).toBe(true);
    key(sidebar, "End");
    expect(row(sidebar, "a.md").hasAttribute("data-focused")).toBe(true);
    key(sidebar, "ArrowDown", { metaKey: true });
    expect(backend.openFile).toHaveBeenCalledTimes(2);
  });

  it("今の文書の行を強調し、閉じた親のフォルダの行を開く。フォルダの外の文書・タブ 0 個ではどれも強調しない（FOLDER-010）", async () => {
    const { sidebar } = await mount({
      [ROOT]: [d("sub"), f("a.md")],
      [`${ROOT}/sub`]: [f("deep.md")],
    });

    await sidebar.setCurrent(`${ROOT}/sub/deep.md`, true);
    expect(row(sidebar, "sub").getAttribute("aria-expanded")).toBe("true");
    const deep = row(sidebar, "deep.md");
    expect(deep.getAttribute("aria-selected")).toBe("true");
    expect(deep.hasAttribute("data-current")).toBe(true);
    expect(row(sidebar, "a.md").getAttribute("aria-selected")).toBe("false");

    // 選び直していないときは閉じた親を開き直さない。
    row(sidebar, "sub").click();
    await settle();
    await sidebar.setCurrent(`${ROOT}/sub/deep.md`, false);
    expect(row(sidebar, "sub").getAttribute("aria-expanded")).toBe("false");

    await sidebar.setCurrent("/tmp/x/out.md", true);
    expect(items(sidebar).some((el) => el.getAttribute("aria-selected") === "true")).toBe(false);
    await sidebar.setCurrent(null, true);
    expect(items(sidebar).some((el) => el.getAttribute("aria-selected") === "true")).toBe(false);
  });

  it("変わったと知らされた見えている開いたフォルダだけを読み直し、開閉の状態を保つ（FOLDER-004・FOLDER-022）", async () => {
    const { sidebar, folders, backend } = await mount({
      [ROOT]: [d("closed"), d("sub"), f("a.md")],
      [`${ROOT}/sub`]: [f("b.md")],
    });
    row(sidebar, "sub").click();
    await settle();

    folders.set(`${ROOT}/sub`, [f("b.md"), f("new.md")]);
    folders.set(ROOT, [d("closed"), d("sub")]);
    vi.mocked(backend.list).mockClear();
    await sidebar.refresh([`${ROOT}/sub`, ROOT, `${ROOT}/closed`]);
    expect(
      vi
        .mocked(backend.list)
        .mock.calls.map((c) => c[0])
        .sort(),
    ).toEqual([ROOT, `${ROOT}/sub`]);
    expect(names(sidebar)).toEqual(["closed", "sub", "b.md", "new.md"]);
    expect(row(sidebar, "sub").getAttribute("aria-expanded")).toBe("true");
  });

  it("フォーカスの行が消えたら同じ階層の次の行に、なければ前の行に移す", async () => {
    const { sidebar, folders } = await mount({ [ROOT]: [f("a.md"), f("b.md"), f("c.md")] });
    sidebar.tree.focus();
    key(sidebar, "ArrowDown");
    folders.set(ROOT, [f("a.md"), f("c.md")]);
    await sidebar.refresh([ROOT]);
    expect(row(sidebar, "c.md").hasAttribute("data-focused")).toBe(true);
    folders.set(ROOT, [f("a.md")]);
    await sidebar.refresh([ROOT]);
    expect(row(sidebar, "a.md").hasAttribute("data-focused")).toBe(true);
  });

  it("読めない中のフォルダには灰色の開けませんの行を treeitem にせずに出す（FOLDER-020）", async () => {
    const { sidebar } = await mount({
      [ROOT]: [d("locked")],
      [`${ROOT}/locked`]: { notFound: false, message: "Permission denied" },
    });
    row(sidebar, "locked").click();
    await settle();
    const error = sidebar.tree.querySelector<HTMLElement>(".folder-row-error")!;
    expect(error.textContent).toBe(CANNOT_OPEN_ROW);
    expect(error.hasAttribute("role")).toBe(false);
    expect(items(sidebar)).toHaveLength(1);
  });

  it("開いたフォルダがなくなったらフォルダが見つかりませんを出し、戻ったら中のフォルダを閉じて出し直す（FOLDER-021）", async () => {
    const { sidebar, folders } = await mount({
      [ROOT]: [d("sub")],
      [`${ROOT}/sub`]: [f("b.md")],
    });
    row(sidebar, "sub").click();
    await settle();

    folders.delete(ROOT);
    await sidebar.refresh([ROOT]);
    const message = sidebar.element.querySelector<HTMLElement>(".folder-sidebar-message")!;
    expect(message.hidden).toBe(false);
    expect(message.textContent).toBe(MISSING_FOLDER_MESSAGE);
    expect(sidebar.tree.hidden).toBe(true);

    folders.set(ROOT, [d("sub"), f("a.md")]);
    await sidebar.refresh([ROOT]);
    expect(message.hidden).toBe(true);
    expect(names(sidebar)).toEqual(["sub", "a.md"]);
    expect(row(sidebar, "sub").getAttribute("aria-expanded")).toBe("false");
  });

  it("見える行だけを描く（FOLDER-018）", async () => {
    const many = Array.from({ length: 10_000 }, (_, i) => f(`${i}.md`));
    const { sidebar } = await mount({ [ROOT]: many });
    const spacer = sidebar.tree.querySelector<HTMLElement>(".folder-tree-spacer")!;
    expect(spacer.style.height).toBe(`${10_000 * 24}px`);
    expect(items(sidebar).length).toBeLessThan(100);
    expect(items(sidebar)[0].style.top).toBe("0px");
  });

  it("幅は 160〜480px に収め、境目は separator で今の幅を持つ（FOLDER-007）", async () => {
    const { sidebar } = await mount({ [ROOT]: [] });
    const separator = sidebar.separator;
    expect(separator.getAttribute("role")).toBe("separator");
    expect(separator.getAttribute("aria-orientation")).toBe("vertical");
    expect(separator.getAttribute("aria-valuemin")).toBe("160");
    expect(separator.getAttribute("aria-valuemax")).toBe("480");
    expect(separator.getAttribute("aria-valuenow")).toBe("240");
    sidebar.setWidth(100);
    expect(sidebar.width).toBe(160);
    sidebar.setWidth(600);
    expect(sidebar.width).toBe(480);
    expect(separator.getAttribute("aria-valuenow")).toBe("480");
    separator.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowLeft", bubbles: true }));
    expect(sidebar.width).toBe(464);

    sidebar.setVisible(false);
    expect(sidebar.element.hidden).toBe(true);
    sidebar.setVisible(true);
    expect(sidebar.width).toBe(464);
  });

  it("開き直したウィンドウでは、記録の幅と開いた行で出し、今はないフォルダは開かない（FOLDER-029）", async () => {
    const fake = fakeFolders({
      [ROOT]: [d("sub"), d("gone"), f("a.md")],
      [`${ROOT}/sub`]: [d("deep"), f("deep.md")],
      [`${ROOT}/sub/deep`]: [f("x.md")],
    });
    const widths: number[] = [];
    const sidebar = createFolderSidebar({
      folder: { path: ROOT, name: "notes" },
      backend: fake.backend,
      initialWidth: 300,
      // 深いものが先にあっても、浅いものから開く。外のパス・今はないフォルダは開かない。
      initialExpanded: [`${ROOT}/sub/deep`, `${ROOT}/sub`, `${ROOT}/gone`, "/elsewhere/x"],
      onWidthChange: (width) => widths.push(width),
    });
    document.body.append(sidebar.element);
    await sidebar.ready;

    expect(sidebar.width).toBe(300);
    expect(sidebar.element.style.width).toBe("300px");
    expect(names(sidebar)).toEqual(["sub", "deep", "x.md", "deep.md", "gone", "a.md"]);
    expect(row(sidebar, "gone").getAttribute("aria-expanded")).toBe("false");
    expect(fake.watched.at(-1)).toEqual([`${ROOT}/sub`, `${ROOT}/sub/deep`]);
    // 初めの幅は知らせず、変えたら知らせる。
    expect(widths).toEqual([]);
    sidebar.setWidth(1000);
    expect(widths).toEqual([480]);
    sidebar.setWidth(480);
    expect(widths).toEqual([480]);
    await settle();
    sidebar.destroy();
  });
});
