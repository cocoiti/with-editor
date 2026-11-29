//! 受け入れテスト: `docs/spec/files.md` の「ほかの開く手段」「複数を開くとき」と、`docs/spec/app.md` の「起動と終了」・
//! `docs/spec/folders.md` の「フォルダを開く」のうち、ファイル・フォルダを渡されて開くことの本体の側。
//!
//! 「開く…」で選んだファイル・macOS から開くように頼まれたファイル（Finder・Dock・`open -a`）・ウィンドウにドロップした
//! ファイルは、どれもそのパスを渡された順に `opening::open_paths` に渡すことに読み替える。開く先は、「開く…」と macOS
//! からの頼みでは開き始めた時点の最後に前面にあった文書のウィンドウ（`Tabs::last_focused`）、ドロップではドロップした
//! ウィンドウとする。タブを置くのは `Tabs::place_in`（文書のウィンドウがないときは `Tabs::place_in_new_window`）、
//! フォルダのウィンドウを開くのは `Tabs::open_folder` とし（[`TabsPresenter`]）、開き終えたら最後に開けたファイルの
//! タブを `Tabs::select` で選んでそのウィンドウを前に出す（`Tabs::focused`）ことを「前に出る」とする
//! （`src-tauri/src/opening.rs` と同じ）。最近使った項目は、開けた文書のパスを開いた順に `RecentItems::add` すること、
//! 起動の途中に届いた頼みは `opening::LaunchRequests` に控えることとする。ダイアログは本体が作る `Notice` の値で
//! 確かめる。
//!
//! OS のファイルを選ぶ画面での複数選択の操作・Finder・Dock・`open -a`・ドロップの操作と、ウィンドウの出入り・開始
//! ウィンドウ・書類の種類の登録（FILE-211〜FILE-213・APP-086・APP-087・APP-109・FOLDER-030 のアプリの側）と、ダイアログを
//! シートで出すかアプリのダイアログで出すか（FILE-256・FILE-257・APP-109）は
//! `docs/manual-tests/files.md` の手順で、ドロップの枠（FILE-215）は `src/document/layout.test.ts`・`src/app.test.ts` で確かめる。

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};
use with_editor_core::{
    opening::{self, LaunchRequests, OpenedPaths, Presenter},
    recent::{RecentFile, RecentItems},
    sync::{DocumentWindows, OpenedWindow},
    tabs::Tabs,
};

use crate::support::{Client, TestServer, call, structured};

/// PNG の画像の中身（シグネチャと IHDR の長さ。`00` を含む）。
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0";

/// アプリのウィンドウの代わりに、本体のタブの並びにタブとフォルダのウィンドウを置く。
struct TabsPresenter<'a> {
    tabs: &'a mut Tabs,
}

impl Presenter for TabsPresenter<'_> {
    fn present(&mut self, opened: &OpenedWindow, window: Option<&str>) -> Result<String, String> {
        let placement = match window {
            Some(window) => self.tabs.place_in(Some(window), &opened.label),
            None => self.tabs.place_in_new_window(&opened.label),
        };
        Ok(placement.window().to_owned())
    }

    fn open_folder(&mut self, folder: &Path) -> io::Result<()> {
        self.tabs.open_folder(folder);
        Ok(())
    }
}

/// `paths` を一度に開き、開き終えたら最後に開けたファイルのタブを選んでそのウィンドウを前に出す。`target` は開く先の
/// ウィンドウ（ドロップしたウィンドウ）。`None` なら最後に前面にあった文書のウィンドウ。
fn open(
    windows: &DocumentWindows,
    server: &TestServer,
    tabs: &mut Tabs,
    paths: &[PathBuf],
    target: Option<&str>,
) -> OpenedPaths {
    let target = target
        .map(str::to_owned)
        .or_else(|| tabs.last_focused().map(str::to_owned));
    let opened = opening::open_paths(
        windows,
        &server.registry,
        paths,
        target.as_deref(),
        &mut TabsPresenter { tabs },
    );
    if let Some(last) = &opened.last
        && let Some(window) = tabs.select(last)
    {
        tabs.focused(&window);
    }
    opened
}

/// 文書のウィンドウ `label` のタブの文書の名前（左から）。
fn tab_names(windows: &DocumentWindows, tabs: &Tabs, label: &str) -> Vec<String> {
    tabs.window(label)
        .expect("ウィンドウがある")
        .tabs()
        .iter()
        .map(|id| windows.document(id).expect("文書がある").name())
        .collect()
}

/// 文書のウィンドウ `label` の選んでいるタブの文書の名前。
fn selected_name(windows: &DocumentWindows, tabs: &Tabs, label: &str) -> String {
    let id = tabs
        .window(label)
        .and_then(|w| w.selected())
        .expect("選んでいるタブがある");
    windows.document(id).expect("文書がある").name()
}

/// `name` の文書を新しい文書のウィンドウに開き、そのウィンドウのラベルを返す（前に出る）。
fn open_in_new_window(
    windows: &DocumentWindows,
    server: &TestServer,
    tabs: &mut Tabs,
    path: &Path,
) -> anyhow::Result<String> {
    let opened = windows.open(&server.registry, path)?;
    Ok(tabs.place_in_new_window(&opened.label).window().to_owned())
}

async fn document_names(client: &Client) -> anyhow::Result<Vec<String>> {
    let documents: Value =
        structured(&call(client, "list_documents", json!({})).await?)["documents"].clone();
    Ok(documents
        .as_array()
        .expect("documents が配列")
        .iter()
        .map(|d| d["name"].as_str().expect("name が文字列").to_owned())
        .collect())
}

fn png(server: &TestServer, name: &str) -> anyhow::Result<PathBuf> {
    let path = server.dir().join(name);
    fs::write(&path, PNG)?;
    Ok(path)
}

#[cfg(unix)]
#[tokio::test]
async fn file_021_symlink_dropped_or_opened_from_finder_selects_the_open_tab() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a")?;
    let link = server.dir().join("link.md");
    std::os::unix::fs::symlink(&a, &link)?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let client = server.connect().await?;
    let window = open_in_new_window(&windows, &server, &mut tabs, &a)?;

    let opened = open(&windows, &server, &mut tabs, &[link], None);

    assert!(opened.notice().is_none());
    assert_eq!(tabs.windows().len(), 1);
    assert_eq!(tab_names(&windows, &tabs, &window), ["a.md"]);
    assert_eq!(tabs.last_focused(), Some(window.as_str()));
    assert_eq!(document_names(&client).await?, ["a.md"]);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_207_choosing_two_files_opens_both_tabs_in_one_window_in_name_order()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a")?;
    let b = server.write("b.md", "b")?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let client = server.connect().await?;

    // 選んだ順（b.md・a.md）ではなく、画面が返す名前の順に渡される。
    let opened = open(&windows, &server, &mut tabs, &[a, b], None);

    assert!(opened.notice().is_none());
    assert_eq!(tabs.windows().len(), 1);
    let window = tabs.windows()[0].label().to_owned();
    assert_eq!(tab_names(&windows, &tabs, &window), ["a.md", "b.md"]);
    assert_eq!(selected_name(&windows, &tabs, &window), "b.md");
    assert_eq!(document_names(&client).await?.len(), 2);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_208_open_paths_keep_their_tab_and_the_rest_go_to_the_last_focused_window()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a")?;
    let b = server.write("b.md", "b")?;
    let c = server.write("c.md", "c")?;
    let d = server.write("d.md", "d")?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let w1 = open_in_new_window(&windows, &server, &mut tabs, &a)?;
    let w2 = open_in_new_window(&windows, &server, &mut tabs, &b)?;
    assert_eq!(tabs.last_focused(), Some(w2.as_str()));

    open(&windows, &server, &mut tabs, &[a.clone(), c], None);

    assert_eq!(tab_names(&windows, &tabs, &w1), ["a.md"]);
    assert_eq!(tab_names(&windows, &tabs, &w2), ["b.md", "c.md"]);
    assert_eq!(selected_name(&windows, &tabs, &w2), "c.md");
    assert_eq!(tabs.last_focused(), Some(w2.as_str()));

    // `d.md`（開いていない）・`a.md` の順に渡すと、W2 に `d.md` のタブができ、W1 の `a.md` が選ばれて前に出る。
    open(&windows, &server, &mut tabs, &[d, a], None);

    assert_eq!(tab_names(&windows, &tabs, &w2), ["b.md", "c.md", "d.md"]);
    assert_eq!(tab_names(&windows, &tabs, &w1), ["a.md"]);
    assert_eq!(selected_name(&windows, &tabs, &w1), "a.md");
    assert_eq!(tabs.last_focused(), Some(w1.as_str()));
    server.stop().await
}

#[tokio::test]
async fn file_253_a_file_and_a_png_open_the_file_and_show_one_dialog() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let c = server.write("c.md", "c")?;
    let d = png(&server, "d.png")?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let client = server.connect().await?;

    let opened = open(&windows, &server, &mut tabs, &[c, d.clone()], None);

    assert_eq!(document_names(&client).await?, ["c.md"]);
    let notice = opened.notice().expect("ダイアログが出る");
    assert_eq!(notice.title, "一部の書類を開けませんでした。");
    assert_eq!(notice.body, "“d.png”: テキストのファイルではありません。");

    // `d.png` だけなら「開く」と同じダイアログ。
    let only = open(&windows, &server, &mut tabs, &[d], None);

    let notice = only.notice().expect("ダイアログが出る");
    assert_eq!(notice.title, "書類“d.png”を開けませんでした。");
    assert_eq!(notice.body, "テキストのファイルではありません。");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_254_failures_are_listed_in_order_and_more_than_ten_end_with_the_rest_count()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let x = png(&server, "x.png")?;
    let y = png(&server, "y.png")?;
    let a = server.write("a.md", "a")?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();

    let opened = open(&windows, &server, &mut tabs, &[x, y, a], None);

    assert_eq!(opened.documents.len(), 1);
    let notice = opened.notice().expect("ダイアログが出る");
    assert_eq!(notice.title, "一部の書類を開けませんでした。");
    assert_eq!(
        notice.body.lines().collect::<Vec<_>>(),
        [
            "“x.png”: テキストのファイルではありません。",
            "“y.png”: テキストのファイルではありません。",
        ]
    );

    let mut images = Vec::new();
    for i in 1..=12 {
        images.push(png(&server, &format!("{i:02}.png"))?);
    }
    let mut only_images = Tabs::new();
    let opened = open(&windows, &server, &mut only_images, &images, None);

    let notice = opened.notice().expect("ダイアログが出る");
    assert_eq!(notice.title, "書類を開けませんでした。");
    let lines: Vec<&str> = notice.body.lines().collect();
    assert_eq!(lines.len(), 11);
    for (i, line) in lines.iter().take(10).enumerate() {
        assert_eq!(
            *line,
            format!("“{:02}.png”: テキストのファイルではありません。", i + 1)
        );
    }
    assert_eq!(lines[10], "ほか 2 個");
    assert!(only_images.is_empty());
    server.stop().await
}

#[tokio::test]
async fn file_211_open_a_while_running_adds_a_tab_to_the_last_focused_window() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a")?;
    let b = server.write("b.md", "b")?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let w = open_in_new_window(&windows, &server, &mut tabs, &a)?;

    open(&windows, &server, &mut tabs, std::slice::from_ref(&b), None);

    assert_eq!(tab_names(&windows, &tabs, &w), ["a.md", "b.md"]);
    assert_eq!(selected_name(&windows, &tabs, &w), "b.md");
    assert_eq!(tabs.last_focused(), Some(w.as_str()));

    // 文書のウィンドウがないときは、新しい文書のウィンドウが開く。
    let other = DocumentWindows::new();
    let mut start_only = Tabs::new();
    open(&other, &server, &mut start_only, &[b], None);

    assert_eq!(start_only.windows().len(), 1);
    let label = start_only.windows()[0].label().to_owned();
    assert_eq!(tab_names(&other, &start_only, &label), ["b.md"]);
    server.stop().await
}

#[tokio::test]
async fn file_214_dropping_on_a_window_opens_the_file_in_that_window() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a")?;
    let b = server.write("b.md", "b")?;
    let c = server.write("c.md", "c")?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let client = server.connect().await?;
    let w1 = open_in_new_window(&windows, &server, &mut tabs, &a)?;
    let w2 = open_in_new_window(&windows, &server, &mut tabs, &b)?;
    assert_eq!(tabs.last_focused(), Some(w2.as_str()));

    open(
        &windows,
        &server,
        &mut tabs,
        std::slice::from_ref(&c),
        Some(&w1),
    );

    assert_eq!(tab_names(&windows, &tabs, &w1), ["a.md", "c.md"]);
    assert_eq!(selected_name(&windows, &tabs, &w1), "c.md");
    assert_eq!(tab_names(&windows, &tabs, &w2), ["b.md"]);
    assert_eq!(tabs.last_focused(), Some(w1.as_str()));
    assert!(document_names(&client).await?.contains(&"c.md".to_owned()));

    // 開始ウィンドウだけのとき（文書のウィンドウがない）にドロップすると、新しい文書のウィンドウが開く。
    let other = DocumentWindows::new();
    let mut start_only = Tabs::new();
    open(&other, &server, &mut start_only, &[c], None);

    assert_eq!(start_only.windows().len(), 1);
    let label = start_only.windows()[0].label().to_owned();
    assert_eq!(tab_names(&other, &start_only, &label), ["c.md"]);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_216_files_opened_at_once_are_added_to_recent_items_in_order() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let p = server.write("p.md", "p")?;
    let q = server.write("q.md", "q")?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let recent = RecentItems::load(RecentFile::in_data_dir(&server.dir().join("app-data")));

    let opened = open(&windows, &server, &mut tabs, &[p, q], None);
    for document in &opened.documents {
        recent.add(document.path().unwrap());
    }

    let labels: Vec<String> = recent.entries().into_iter().map(|e| e.label).collect();
    assert_eq!(labels, ["q.md", "p.md"]);
    server.stop().await
}

#[tokio::test]
async fn app_109_launched_with_a_file_opens_it_after_the_launch_and_a_png_leaves_no_window()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a")?;
    let image = png(&server, "a.png")?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let client = server.connect().await?;
    let launch = LaunchRequests::default();

    // 起動の途中に届いた頼みは控え、ファイルを渡されて起動したとして開始ウィンドウを出さない。
    assert_eq!(launch.request(vec![a]), None);
    assert!(launch.has_pending());
    let opened = open(&windows, &server, &mut tabs, &launch.finish(), None);

    assert!(opened.notice().is_none());
    assert_eq!(document_names(&client).await?, ["a.md"]);

    // `a.png` だけを渡されたときは `書類“a.png”を開けませんでした。` のダイアログが出て、文書のウィンドウは 1 つもない
    // （開始ウィンドウを出す）。
    let other = DocumentWindows::new();
    let mut none = Tabs::new();
    let launch = LaunchRequests::default();
    assert_eq!(launch.request(vec![image]), None);
    let opened = open(&other, &server, &mut none, &launch.finish(), None);

    let notice = opened.notice().expect("ダイアログが出る");
    assert_eq!(notice.title, "書類“a.png”を開けませんでした。");
    assert_eq!(notice.body, "テキストのファイルではありません。");
    assert!(none.is_empty());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn app_086_file_given_at_launch_goes_after_the_reopened_window() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let x = server.write("x.md", "x")?;
    let a = server.write("a.md", "a")?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    // 前回のウィンドウ（`x.md`）を開き直してから、渡された `a.md` を開く。
    let x_doc = windows.open(&server.registry, &x)?;
    let reopened = tabs
        .restore_window(vec![x_doc.label.clone()], 0, None)
        .expect("開き直したウィンドウ");

    open(&windows, &server, &mut tabs, &[a], None);

    assert_eq!(tabs.windows().len(), 1);
    assert_eq!(tab_names(&windows, &tabs, &reopened), ["x.md", "a.md"]);
    assert_eq!(selected_name(&windows, &tabs, &reopened), "a.md");

    // 渡されたファイルが開き直したタブのパスなら、タブを増やさずそのタブを選ぶ。
    let other = DocumentWindows::new();
    let mut again = Tabs::new();
    let x_doc = other.open(&server.registry, &x)?;
    let reopened = again
        .restore_window(vec![x_doc.label.clone()], 0, None)
        .expect("開き直したウィンドウ");

    open(&other, &server, &mut again, &[x], None);

    assert_eq!(tab_names(&other, &again, &reopened), ["x.md"]);
    assert_eq!(selected_name(&other, &again, &reopened), "x.md");
    server.stop().await
}

#[tokio::test]
async fn app_087_file_given_at_launch_goes_after_the_restored_backup() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let b = server.write("b.md", "b")?;
    let a = server.write("a.md", "a")?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    // 「復元」で控えの `b.md` を開いてから（最後に前面にあった文書のウィンドウに置く）、渡された `a.md` を開く。
    let restored = windows.open(&server.registry, &b)?;
    tabs.place(&restored.label);

    open(&windows, &server, &mut tabs, &[a], None);

    assert_eq!(tabs.windows().len(), 1);
    let window = tabs.windows()[0].label().to_owned();
    assert_eq!(tab_names(&windows, &tabs, &window), ["b.md", "a.md"]);
    assert_eq!(selected_name(&windows, &tabs, &window), "a.md");
    server.stop().await
}

#[tokio::test]
async fn folder_030_a_dropped_folder_opens_its_own_folder_window_once() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a")?;
    let notes = server.dir().join("notes");
    fs::create_dir(&notes)?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let w = open_in_new_window(&windows, &server, &mut tabs, &a)?;

    let opened = open(
        &windows,
        &server,
        &mut tabs,
        std::slice::from_ref(&notes),
        Some(&w),
    );

    assert!(opened.notice().is_none());
    assert_eq!(tab_names(&windows, &tabs, &w), ["a.md"]);
    assert_eq!(tabs.windows().len(), 2);
    let folder = tabs
        .folder_window(&fs::canonicalize(&notes)?)
        .expect("notes のフォルダのウィンドウ")
        .to_owned();
    assert_ne!(folder, w);
    assert_eq!(tabs.last_focused(), Some(folder.as_str()));

    // すでに開いていれば増えない（`open -a with-editor notes` も同じ）。
    tabs.focused(&w);
    open(&windows, &server, &mut tabs, &[notes], None);

    assert_eq!(tabs.windows().len(), 2);
    server.stop().await
}

#[tokio::test]
async fn file_256_a_png_requested_by_macos_is_not_opened_with_or_without_a_document_window()
-> anyhow::Result<()> {
    // 開始ウィンドウだけ（文書のウィンドウがない）のときに macOS から `a.png` を頼まれる。シートかアプリのダイアログか
    // は `docs/manual-tests/files.md` の手順で確かめ、ここではダイアログの文と、タブもウィンドウもできないことを見る。
    let server = TestServer::start().await?;
    let image = png(&server, "a.png")?;
    let a = server.write("a.md", "a")?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let client = server.connect().await?;

    let opened = open(
        &windows,
        &server,
        &mut tabs,
        std::slice::from_ref(&image),
        None,
    );

    let notice = opened.notice().expect("ダイアログが出る");
    assert_eq!(notice.title, "書類“a.png”を開けませんでした。");
    assert_eq!(notice.body, "テキストのファイルではありません。");
    assert!(tabs.is_empty());
    assert!(document_names(&client).await?.is_empty());

    // `a.md` の文書のウィンドウがあるときも同じ文で、タブは増えない。
    let w = open_in_new_window(&windows, &server, &mut tabs, &a)?;
    let opened = open(&windows, &server, &mut tabs, &[image], None);

    let notice = opened.notice().expect("ダイアログが出る");
    assert_eq!(notice.title, "書類“a.png”を開けませんでした。");
    assert_eq!(notice.body, "テキストのファイルではありません。");
    assert_eq!(tab_names(&windows, &tabs, &w), ["a.md"]);
    assert_eq!(document_names(&client).await?, ["a.md"]);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_257_a_png_dropped_on_the_back_window_names_the_file_and_adds_no_tab()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a")?;
    let b = server.write("b.md", "b")?;
    let x = png(&server, "x.png")?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let wb = open_in_new_window(&windows, &server, &mut tabs, &b)?;
    let wa = open_in_new_window(&windows, &server, &mut tabs, &a)?;
    assert_eq!(tabs.last_focused(), Some(wa.as_str()), "a.md が前");

    // `b.md` のウィンドウにドロップする。
    let opened = open(&windows, &server, &mut tabs, &[x], Some(&wb));

    let notice = opened.notice().expect("ダイアログが出る");
    assert_eq!(notice.title, "書類“x.png”を開けませんでした。");
    assert_eq!(notice.body, "テキストのファイルではありません。");
    assert_eq!(tab_names(&windows, &tabs, &wb), ["b.md"]);
    assert_eq!(tab_names(&windows, &tabs, &wa), ["a.md"]);
    server.stop().await
}

/// まとめたダイアログの本文は `“{ファイル名}”: {理由}` で、理由は 1 つだけのときのダイアログの本文と同じ文になる
/// （`docs/spec/files.md` の「複数を開くとき」と「開けないときの文」の規則。FILE-253・FILE-254 の文言の組み立て）。
#[cfg(unix)]
#[tokio::test]
async fn opening_several_lists_each_reason_with_the_same_words_as_a_single_dialog()
-> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a")?;
    let gone = server.dir().join("gone.md");
    let odd = server.dir().join("odd.txt");
    fs::write(&odd, b"\xff\xfe\x41")?;
    let nul = server.dir().join("n.txt");
    fs::write(&nul, b"abc\0def\n")?;
    let noread = server.write("noread.md", "x")?;
    fs::set_permissions(&noread, fs::Permissions::from_mode(0o000))?;
    let readable = fs::read(&noread).is_ok();
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();

    let mut paths = vec![gone.clone(), a, odd.clone(), nul.clone()];
    if !readable {
        paths.push(noread.clone());
    }
    let opened = open(&windows, &server, &mut tabs, &paths, None);
    fs::set_permissions(&noread, fs::Permissions::from_mode(0o644))?;

    let notice = opened.notice().expect("ダイアログが出る");
    assert_eq!(notice.title, "一部の書類を開けませんでした。");
    let mut expected = vec![
        "“gone.md”: ファイルが見つかりません。",
        "“odd.txt”: 文字コードを判別できません。",
        "“n.txt”: テキストのファイルではありません。",
    ];
    if !readable {
        expected.push("“noread.md”: 読み込む権限がありません。");
    }
    assert_eq!(notice.body.lines().collect::<Vec<_>>(), expected);

    // 1 つずつ渡したときは、題名が `書類“{ファイル名}”を開けませんでした。`、本文がその理由になる。
    for (path, name, reason) in [
        (&gone, "gone.md", "ファイルが見つかりません。"),
        (&odd, "odd.txt", "文字コードを判別できません。"),
        (&nul, "n.txt", "テキストのファイルではありません。"),
    ] {
        let one = open(
            &windows,
            &server,
            &mut tabs,
            std::slice::from_ref(path),
            None,
        );
        let notice = one.notice().expect("ダイアログが出る");
        assert_eq!(notice.title, format!("書類“{name}”を開けませんでした。"));
        assert_eq!(notice.body, reason);
    }
    server.stop().await
}
