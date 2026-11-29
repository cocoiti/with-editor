import type { Page } from "@playwright/test";
import type { FakeTabs } from "./fake-tabs";
import { emitEvent, type IpcHandlers } from "./mock-ipc";

/** 本体が返すフォルダの 1 件（並べ方・隠すものは本体が決めるので、画面には並べた後のものを渡す）。 */
export interface FolderEntry {
  name: string;
  kind: "file" | "folder";
}

/** 本体が返す、フォルダを読めなかったときの失敗。 */
export interface FolderListError {
  notFound: boolean;
  message: string;
}

export const file = (name: string): FolderEntry => ({ name, kind: "file" });
export const folder = (name: string): FolderEntry => ({ name, kind: "folder" });

/**
 * フォルダのウィンドウの本体のうち、サイドバーの側（docs/spec/folders.md の「サイドバー」「一覧の更新」）を
 * Node の側で模したもの。タブの並びと文書は {@link FakeTabs} が持ち、ここは次を持つ。
 *
 * - フォルダのパスごとの中身（`folder_list`）。読めないフォルダは {@link FolderListError} を投げる
 * - 見えている開いたフォルダ（`folder_watch` で画面から届いたもの）
 * - サイドバーでファイルを開く（`folder_open_file`）: すでにタブで開いているパスならそのタブを選び、なければ
 *   新しいタブにする（docs/spec/folders.md の「開く先」）
 * - 監視の知らせ（イベント `folder-changed`、変わったフォルダの `paths`）・メニューの「サイドバーを隠す」
 *   （イベント `folder-sidebar` の `visible`）
 */
export class FakeFolder {
  private readonly dirs = new Map<string, FolderEntry[] | FolderListError>();
  private page: Page | null = null;
  /** 画面が読んだフォルダ（呼んだ順）。 */
  readonly listed: string[] = [];
  /** 画面がサイドバーから開いたファイル（呼んだ順）。 */
  readonly opened: string[] = [];
  /** 画面が知らせた見えている開いたフォルダ（知らせた順）。 */
  readonly watched: string[][] = [];

  constructor(
    readonly tabs: FakeTabs,
    readonly root: string,
    readonly name: string,
    entries: Record<string, FolderEntry[] | FolderListError>,
  ) {
    tabs.folder = { path: root, name };
    for (const [path, list] of Object.entries(entries)) this.dirs.set(path, list);
  }

  /** `relative`（開いたフォルダから `/` でつないだもの。空なら開いたフォルダ）の絶対パス。 */
  path(relative = ""): string {
    return relative === "" ? this.root : `${this.root}/${relative}`;
  }

  /** フォルダ `path` の中身を変える（`null` ならフォルダがなくなる）。知らせは {@link changed} で送る。 */
  set(path: string, entries: FolderEntry[] | FolderListError | null): void {
    if (entries === null) this.dirs.delete(path);
    else this.dirs.set(path, entries);
  }

  /** 監視でフォルダ `paths` が変わったと知らせる。 */
  async changed(...paths: string[]): Promise<void> {
    await this.tabs.sent();
    await emitEvent(this.requirePage(), "folder-changed", { paths });
  }

  /** メニューの「サイドバーを隠す」「サイドバーを表示」（Ctrl+Cmd+S）。 */
  async toggleSidebar(visible: boolean): Promise<void> {
    await emitEvent(this.requirePage(), "folder-sidebar", { visible });
  }

  /** `page` を、このフォルダのウィンドウとしてつなぐ（`page.goto` の前に呼ぶ）。 */
  async attach(page: Page, extra: IpcHandlers = {}): Promise<void> {
    this.page = page;
    await page.exposeFunction("__fakeFolder", (cmd: string, args: unknown) =>
      this.handle(cmd, args),
    );
    const call = (cmd: string) =>
      new Function(
        `return async (args) => {
          const r = await window.__fakeFolder(${JSON.stringify(cmd)}, args === undefined ? null : args);
          if (r.error !== undefined) throw r.error;
          return r.value;
        }`,
      )();
    await this.tabs.attach(page, {
      folder_list: call("list"),
      folder_watch: call("watch"),
      folder_open_file: call("open"),
      ...extra,
    });
  }

  private requirePage(): Page {
    if (!this.page) throw new Error("ページにつないでいない");
    return this.page;
  }

  private async handle(cmd: string, args: unknown): Promise<{ value?: unknown; error?: unknown }> {
    const a = (args ?? {}) as Record<string, unknown>;
    switch (cmd) {
      case "list": {
        const path = String(a.path);
        this.listed.push(path);
        const found = this.dirs.get(path);
        if (found === undefined) {
          return { error: { notFound: true, message: "No such file or directory (os error 2)" } };
        }
        if (!Array.isArray(found)) return { error: found };
        return { value: found };
      }
      case "watch":
        this.watched.push((a.paths as string[]) ?? []);
        return { value: null };
      case "open": {
        const path = String(a.path);
        this.opened.push(path);
        const existing = this.tabs.idOfPath(path);
        if (existing) await this.tabs.select(existing);
        else {
          const name = path.slice(path.lastIndexOf("/") + 1);
          await this.tabs.open({ name, path, content: `${name} の本文\n` });
        }
        return { value: null };
      }
      default:
        return { error: `模していないコマンド: ${cmd}` };
    }
  }
}
