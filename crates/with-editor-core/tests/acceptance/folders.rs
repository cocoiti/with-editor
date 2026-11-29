//! 受け入れテスト: `docs/spec/folders.md` の本体の側。
//!
//! フォルダのウィンドウ・タブ・最後に前面にあった文書のウィンドウは本体の `with_editor_core::tabs::Tabs` が持ち、
//! サイドバーの中身の読み方・並べ方・監視は `with_editor_core::folders` が持つ。ここでは次のように読み替える。
//!
//! - 「フォルダを開く…」でフォルダを選ぶ: `folders::resolve` で開くフォルダを決め、`Tabs::open_folder` に置く。
//!   読めなければダイアログは `folders::open_error_notice`
//! - サイドバーの一覧: 開いたフォルダ・開いた行のフォルダの `folders::list`。題名は `folders::folder_window_title`
//! - サイドバーでファイルの行を押す: `DocumentWindows::open` で開き、`Tabs::place_in`（そのフォルダのウィンドウ）に置く
//! - 一覧の更新: `folders::FolderWatcher`（見えている開いたフォルダは `set_dirs`）が知らせたフォルダを読み直す
//! - ウィンドウが前面になる: `Tabs::focused`。Cmd+Q: すべてのウィンドウのタブの文書を対象にした閉じる確かめ
//!
//! 画面の側（木の見た目・読み上げ・キー操作・幅・強調・見える行だけを描くこと）は `src/folders/*.test.ts` と
//! `e2e/`、OS のフォルダを選ぶ画面・ダイアログ・メニューは `docs/manual-tests/folders.md` の手順で確かめる。

use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

use serde_json::json;
use with_editor_core::{
    closing::{Answer, Step},
    folders::{self, EntryKind, FolderWatcher},
    sync::DocumentWindows,
    tabs::{FolderPlacement, Placement, Tabs},
};

use crate::support::{
    Closer, FakeWindow, SharedTabs, TestServer, call, error_text, path_str, structured,
    watch_selection,
};

/// 「2 秒以内」。
const WITHIN: Duration = Duration::from_secs(2);

fn names(dir: &Path) -> Vec<String> {
    folders::list(dir)
        .expect("フォルダを読める")
        .into_iter()
        .map(|e| e.name)
        .collect()
}

/// `server` のフォルダの中にフォルダ `notes`（a.md・b.txt・c.json・.hidden.md・sub/・.git/）を作る。
fn notes(server: &TestServer) -> anyhow::Result<PathBuf> {
    let notes = server.dir().join("notes");
    fs::create_dir_all(notes.join("sub"))?;
    fs::create_dir_all(notes.join(".git"))?;
    for name in ["a.md", "b.txt", "c.json", ".hidden.md"] {
        fs::write(notes.join(name), format!("{name}\n"))?;
    }
    Ok(fs::canonicalize(notes)?)
}

/// 監視の知らせ（変わったフォルダ）が `want` を含むまで `timeout` 待つ。
fn changed_within(rx: &mpsc::Receiver<Vec<PathBuf>>, want: &Path, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(changed) if changed.iter().any(|p| p == want) => return true,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
    false
}

/// 監視が `dir` の変化を知らせ始めるまで待つ（FSEvents は監視を始めてから少し遅れて知らせ始めるので、
/// 始めた直後の変化は届かないことがある）。一覧に出ない隠しファイルを書き、その知らせが届いたら始まったとする。
/// 待ちは知らせが届くことの条件で待ち、固定の長さでは待たない。
fn wait_watching(rx: &mpsc::Receiver<Vec<PathBuf>>, dir: &Path) {
    let probe = dir.join(".watch-ready");
    for i in 0..50 {
        fs::write(&probe, i.to_string()).expect("確かめのファイルを書ける");
        if changed_within(rx, dir, Duration::from_millis(200)) {
            fs::remove_file(&probe).expect("確かめのファイルを消せる");
            return;
        }
    }
    panic!("監視が {} の変化を知らせ始めない", dir.display());
}

fn watch(root: &Path) -> anyhow::Result<(FolderWatcher, mpsc::Receiver<Vec<PathBuf>>)> {
    let (tx, rx) = mpsc::channel();
    let watcher = FolderWatcher::start(root, folders::DEBOUNCE, move |changed| {
        let _ = tx.send(changed);
    })?;
    Ok((watcher, rx))
}

#[tokio::test]
async fn folder_001_open_folder_shows_a_folder_window_with_no_tabs_and_visible_entries()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let chosen = notes(&server)?;
    let mut tabs = Tabs::new();

    let folder = folders::resolve(&chosen)?;
    let placement = tabs.open_folder(&folder);

    let FolderPlacement::NewWindow { window } = placement else {
        panic!("新しいフォルダのウィンドウを作る: {placement:?}");
    };
    let opened = tabs.window(&window).expect("フォルダのウィンドウ");
    assert!(opened.tabs().is_empty());
    assert_eq!(opened.folder(), Some(folder.as_path()));
    assert_eq!(folders::FOLDER_WINDOW_SIZE, (1200.0, 800.0));
    assert_eq!(
        folders::folder_window_title(None, &folders::folder_name(&folder)),
        "notes"
    );
    assert_eq!(names(&folder), ["sub", "a.md", "b.txt", "c.json"]);
    server.stop().await
}

#[tokio::test]
async fn folder_002_clicking_a_row_opens_a_tab_in_the_folder_window_and_list_documents_shows_it()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let folder = notes(&server)?;
    let windows = DocumentWindows::new();
    let tabs = SharedTabs::default();
    watch_selection(&server, &tabs, &windows);
    let label = tabs
        .lock()
        .unwrap()
        .open_folder(&folder)
        .window()
        .to_owned();
    let client = server.connect().await?;

    let a = FakeWindow::open(&windows, &server, &folder.join("a.md"))?;
    let placed = tabs.lock().unwrap().place_in(Some(&label), &a.label);

    assert_eq!(
        placed,
        Placement::Added {
            window: label.clone()
        }
    );
    assert_eq!(
        tabs.lock().unwrap().window(&label).unwrap().selected(),
        Some(a.label.as_str())
    );
    let listed = structured(&call(&client, "list_documents", json!({})).await?);
    let documents = listed["documents"].as_array().unwrap();
    assert_eq!(documents.len(), 1);
    assert_eq!(documents[0]["name"], "a.md");
    assert_eq!(
        folders::folder_window_title(Some(("a.md", false)), "notes"),
        "a.md — notes"
    );
    a.type_at_end(&windows, "x")?;
    let dirty = windows.save_status(&a.label).unwrap().dirty;
    assert!(dirty);
    assert_eq!(
        folders::folder_window_title(Some(("a.md", dirty)), "notes"),
        "a.md ● — notes"
    );
    client.cancel().await?;
    server.stop().await
}

#[test]
fn folder_003_entries_are_folders_first_then_names_in_finder_order() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    for name in ["2.md", "10.md", "B.md", "a.md"] {
        fs::write(dir.path().join(name), "x")?;
    }
    assert_eq!(names(dir.path()), ["2.md", "10.md", "a.md", "B.md"]);
    fs::create_dir(dir.path().join("z"))?;
    assert_eq!(names(dir.path()), ["z", "2.md", "10.md", "a.md", "B.md"]);
    Ok(())
}

#[test]
fn folder_004_files_made_or_removed_in_visible_open_folders_are_reported_within_2_seconds()
-> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = fs::canonicalize(dir.path())?.join("notes");
    let sub = root.join("sub");
    fs::create_dir_all(&sub)?;
    let (watcher, rx) = watch(&root)?;
    watcher.set_dirs([sub.clone()]);
    wait_watching(&rx, &root);
    wait_watching(&rx, &sub);

    fs::write(root.join("new.md"), "x")?;
    assert!(changed_within(&rx, &root, WITHIN));
    assert!(names(&root).contains(&"new.md".to_owned()));
    fs::remove_file(root.join("new.md"))?;
    assert!(changed_within(&rx, &root, WITHIN));
    assert!(!names(&root).contains(&"new.md".to_owned()));
    fs::write(sub.join("new.md"), "x")?;
    assert!(changed_within(&rx, &sub, WITHIN));
    assert_eq!(names(&sub), ["new.md"]);
    Ok(())
}

#[tokio::test]
async fn folder_005_choosing_the_same_folder_again_brings_the_existing_window_forward()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let folder = notes(&server)?;
    let link = server.dir().join("notes-link");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&folder, &link)?;
    let mut tabs = Tabs::new();
    let first = tabs
        .open_folder(&folders::resolve(&folder)?)
        .window()
        .to_owned();

    let again = tabs.open_folder(&folders::resolve(&folder)?);
    assert_eq!(
        again,
        FolderPlacement::Existing {
            window: first.clone()
        }
    );
    #[cfg(unix)]
    assert_eq!(
        tabs.open_folder(&folders::resolve(&link)?),
        FolderPlacement::Existing { window: first }
    );
    assert_eq!(tabs.windows().len(), 1);
    server.stop().await
}

#[tokio::test]
async fn folder_006_closing_every_tab_keeps_the_folder_window() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let folder = notes(&server)?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let label = tabs.open_folder(&folder).window().to_owned();
    let a = FakeWindow::open(&windows, &server, &folder.join("a.md"))?;
    let b = FakeWindow::open(&windows, &server, &folder.join("b.txt"))?;
    tabs.place_in(Some(&label), &a.label);
    tabs.place_in(Some(&label), &b.label);

    for document in [&a.label, &b.label] {
        assert_eq!(
            Closer::new(&windows, &server.registry, &[document]).next(),
            Step::Close
        );
        let closed = tabs.close(document).expect("タブがある");
        assert!(!closed.window_closed);
    }

    let window = tabs.window(&label).expect("ウィンドウは残る");
    assert_eq!(window.selected(), None);
    assert_eq!(folders::folder_window_title(None, "notes"), "notes");
    assert!(!tabs.is_empty(), "開始ウィンドウは出さない");
    // Cmd+W はウィンドウを閉じる（タブがないので確かめずに閉じる）。
    assert_eq!(
        Closer::new(&windows, &server.registry, &[]).next(),
        Step::Close
    );
    assert!(tabs.remove_window(&label).is_empty());
    assert!(
        tabs.is_empty(),
        "ほかに文書のウィンドウがなければ開始ウィンドウを出す"
    );
    server.stop().await
}

#[cfg(unix)]
#[test]
fn folder_031_a_folder_that_cannot_be_read_is_not_opened_and_the_dialog_names_it()
-> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir()?;
    let locked = dir.path().join("locked");
    fs::create_dir(&locked)?;
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000))?;
    let result = folders::resolve(&locked);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755))?;
    // root で流すと権限があっても読めるので、読めたときは確かめられない。
    let Err(e) = result else {
        return Ok(());
    };
    let notice = folders::open_error_notice(&locked, &e);
    assert_eq!(notice.title, "フォルダ“locked”を開けませんでした。");
    assert_eq!(notice.body, "読み込む権限がありません。");
    Ok(())
}

#[tokio::test]
async fn folder_011_files_only_shown_in_the_sidebar_are_not_open_for_agents() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let folder = notes(&server)?;
    let windows = DocumentWindows::new();
    let tabs = SharedTabs::default();
    watch_selection(&server, &tabs, &windows);
    tabs.lock().unwrap().open_folder(&folder);
    let client = server.connect().await?;
    assert!(names(&folder).contains(&"b.txt".to_owned()));

    let text = error_text(
        &call(
            &client,
            "read_document",
            json!({"path": path_str(&folder.join("b.txt"))}),
        )
        .await?,
    );
    assert!(text.starts_with("NOT_OPEN: "), "{text}");
    let listed = structured(&call(&client, "list_documents", json!({})).await?);
    assert_eq!(listed["documents"], json!([]));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn folder_015_cmd_o_in_a_folder_window_opens_outside_files_in_that_window()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let folder = notes(&server)?;
    let outside = server.write("out.md", "out\n")?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let label = tabs.open_folder(&folder).window().to_owned();

    let out = FakeWindow::open(&windows, &server, &outside)?;
    assert_eq!(
        tabs.place(&out.label),
        Placement::Added {
            window: label.clone()
        }
    );
    assert_eq!(
        folders::folder_window_title(Some(("out.md", false)), "notes"),
        "out.md — notes"
    );
    let path = windows.document(&out.label).unwrap().path().unwrap();
    assert_eq!(
        folders::relative_names(&folder, &path),
        None,
        "どの行も強調しない"
    );
    server.stop().await
}

#[tokio::test]
async fn folder_016_a_document_open_in_another_window_selects_that_tab() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let folder = notes(&server)?;
    let windows = DocumentWindows::new();
    let tabs = SharedTabs::default();
    watch_selection(&server, &tabs, &windows);
    let a = FakeWindow::open(&windows, &server, &folder.join("a.md"))?;
    let other = tabs.lock().unwrap().place(&a.label).window().to_owned();
    let label = tabs
        .lock()
        .unwrap()
        .open_folder(&folder)
        .window()
        .to_owned();
    let client = server.connect().await?;

    // サイドバーで a.md を押す（同じパスなので開き直さず、同じ文書になる）。
    let opened = windows.open(&server.registry, folder.join("a.md"))?;
    assert_eq!(opened.label, a.label);
    let placed = tabs.lock().unwrap().place_in(Some(&label), &opened.label);

    assert_eq!(placed, Placement::Selected { window: other });
    assert!(
        tabs.lock()
            .unwrap()
            .window(&label)
            .unwrap()
            .tabs()
            .is_empty()
    );
    let listed = structured(&call(&client, "list_documents", json!({})).await?);
    assert_eq!(listed["documents"].as_array().unwrap().len(), 1);
    client.cancel().await?;
    server.stop().await
}

#[cfg(unix)]
#[test]
fn folder_019_symbolic_links_are_shown_as_their_targets_and_broken_ones_are_hidden()
-> anyhow::Result<()> {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir()?;
    let root = fs::canonicalize(dir.path())?;
    fs::create_dir(root.join("real"))?;
    fs::write(root.join("real.md"), "x")?;
    symlink(root.join("real"), root.join("link-dir"))?;
    symlink(root.join("real.md"), root.join("link.md"))?;
    symlink(root.join("none.md"), root.join("broken.md"))?;
    symlink(&root, root.join("loop"))?;

    let entries = folders::list(&root)?;
    let kind = |name: &str| entries.iter().find(|e| e.name == name).map(|e| e.kind);
    assert_eq!(kind("link-dir"), Some(EntryKind::Folder));
    assert_eq!(kind("loop"), Some(EntryKind::Folder));
    assert_eq!(kind("link.md"), Some(EntryKind::File));
    assert_eq!(kind("broken.md"), None);
    // loop を開くと親のフォルダの中身が 1 段だけ出る（中のフォルダは開くまで読まない）。
    assert_eq!(names(&root.join("loop")), names(&root));
    Ok(())
}

#[cfg(unix)]
#[test]
fn folder_020_an_unreadable_inner_folder_cannot_be_listed() -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir()?;
    let locked = dir.path().join("locked");
    fs::create_dir(&locked)?;
    fs::write(locked.join("a.md"), "x")?;
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000))?;
    let listed = folders::list(&locked);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755))?;
    if listed.is_ok() {
        // root で流すと権限があっても読める。
        return Ok(());
    }
    assert_eq!(names(dir.path()), ["locked"]);
    Ok(())
}

#[test]
fn folder_021_the_opened_folder_disappearing_and_coming_back_is_reported() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = fs::canonicalize(dir.path())?.join("notes");
    fs::create_dir(&root)?;
    fs::write(root.join("a.md"), "x")?;
    let (_watcher, rx) = watch(&root)?;
    wait_watching(&rx, &root);

    fs::remove_dir_all(&root)?;
    assert!(changed_within(&rx, &root, WITHIN));
    assert_eq!(
        folders::list(&root).unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
    fs::create_dir(&root)?;
    assert!(changed_within(&rx, &root, WITHIN));
    assert!(folders::list(&root)?.is_empty());
    // 戻ってきたフォルダの中の変化も知らせる。
    fs::write(root.join("b.md"), "x")?;
    assert!(changed_within(&rx, &root, WITHIN));
    Ok(())
}

#[test]
fn folder_023_changes_in_closed_folders_are_read_when_opened() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = fs::canonicalize(dir.path())?.join("notes");
    let sub = root.join("sub");
    fs::create_dir_all(&sub)?;
    let (watcher, rx) = watch(&root)?;
    watcher.set_dirs([]);
    assert!(
        !watcher.watching().contains(&sub),
        "閉じている間は監視しない"
    );

    fs::write(sub.join("late.md"), "x")?;
    assert!(!changed_within(&rx, &sub, Duration::from_millis(600)));
    // 開いたときに読む。
    watcher.set_dirs([sub.clone()]);
    assert_eq!(names(&sub), ["late.md"]);
    Ok(())
}

#[tokio::test]
async fn folder_024_the_start_window_waits_until_the_folder_window_is_closed() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let folder = notes(&server)?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let folder_window = tabs.open_folder(&folder).window().to_owned();
    let other = server.write("x.md", "x\n")?;
    let x = FakeWindow::open(&windows, &server, &other)?;
    let document_window = tabs.place_in_new_window(&x.label).window().to_owned();

    tabs.remove_window(&document_window);
    assert!(
        !tabs.is_empty(),
        "フォルダのウィンドウが残っている間は開始ウィンドウを出さない"
    );
    tabs.remove_window(&folder_window);
    assert!(tabs.is_empty());
    server.stop().await
}

#[tokio::test]
async fn folder_027_quit_and_open_target_hold_across_two_folder_windows() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let p = server.dir().join("p");
    let q = server.dir().join("q");
    fs::create_dir_all(&p)?;
    fs::create_dir_all(&q)?;
    fs::write(p.join("a.md"), "a\n")?;
    fs::write(q.join("b.md"), "b\n")?;
    let (p, q) = (fs::canonicalize(p)?, fs::canonicalize(q)?);
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let wp = tabs.open_folder(&p).window().to_owned();
    let wq = tabs.open_folder(&q).window().to_owned();
    let a = FakeWindow::open(&windows, &server, &p.join("a.md"))?;
    let b = FakeWindow::open(&windows, &server, &q.join("b.md"))?;
    tabs.place_in(Some(&wp), &a.label);
    tabs.place_in(Some(&wq), &b.label);
    a.type_at_end(&windows, "A")?;
    b.type_at_end(&windows, "B")?;

    let documents = tabs.documents_front_to_back();
    let labels: Vec<&str> = documents.iter().map(String::as_str).collect();
    let mut closer = Closer::new(&windows, &server.registry, &labels);
    let Step::Confirm { dialog, .. } = closer.next() else {
        panic!("確かめのダイアログが出る");
    };
    assert_eq!(dialog.title, "保存していない変更のある文書が 2 個あります");
    closer.confirm(Answer::Cancel);
    assert_eq!(closer.next(), Step::Cancelled);
    assert_eq!(tabs.windows().len(), 2);

    // q を前面にしてから「チャット」のウィンドウを前に出して Cmd+O。
    tabs.focused(&wq);
    tabs.focused("chat");
    let c = FakeWindow::open(&windows, &server, &server.write("c.md", "c\n")?)?;
    assert_eq!(tabs.place(&c.label).window(), wq);
    server.stop().await
}

#[tokio::test]
async fn folder_028_an_empty_folder_window_in_front_keeps_focused_and_becomes_the_open_target()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let folder = notes(&server)?;
    let windows = DocumentWindows::new();
    let tabs = SharedTabs::default();
    watch_selection(&server, &tabs, &windows);
    let a = FakeWindow::open(&windows, &server, &server.write("a.md", "a\n")?)?;
    let (document_window, folder_window) = {
        let mut tabs = tabs.lock().unwrap();
        let document_window = tabs.place(&a.label).window().to_owned();
        let folder_window = tabs.open_folder(&folder).window().to_owned();
        (document_window, folder_window)
    };
    let client = server.connect().await?;
    let focused = |listed: &serde_json::Value, name: &str| {
        listed["documents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["name"] == name)
            .map(|d| d["focused"].as_bool().unwrap())
    };

    tabs.lock().unwrap().focused(&document_window);
    tabs.lock().unwrap().focused(&folder_window);
    let listed = structured(&call(&client, "list_documents", json!({})).await?);
    assert_eq!(focused(&listed, "a.md"), Some(true));

    let b = FakeWindow::open(&windows, &server, &server.write("b.md", "b\n")?)?;
    assert_eq!(tabs.lock().unwrap().place(&b.label).window(), folder_window);
    let listed = structured(&call(&client, "list_documents", json!({})).await?);
    assert_eq!(focused(&listed, "b.md"), Some(true));
    assert_eq!(focused(&listed, "a.md"), Some(false));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn folder_010_a_document_inside_a_closed_folder_is_located_under_its_parent_rows()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let folder = notes(&server)?;
    fs::write(folder.join("sub").join("deep.md"), "deep\n")?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let label = tabs.open_folder(&folder).window().to_owned();
    let a = FakeWindow::open(&windows, &server, &folder.join("a.md"))?;
    let deep = FakeWindow::open(&windows, &server, &folder.join("sub").join("deep.md"))?;
    tabs.place_in(Some(&label), &a.label);
    tabs.place_in(Some(&label), &deep.label);

    // 今の文書の行は、開いたフォルダからたどった sub の中の deep.md（親の行は sub）。
    let path = windows.document(&deep.label).unwrap().path().unwrap();
    assert_eq!(
        folders::relative_names(&folder, &path),
        Some(vec!["sub".to_owned(), "deep.md".to_owned()])
    );
    assert!(names(&folder.join("sub")).contains(&"deep.md".to_owned()));
    server.stop().await
}

#[test]
fn folder_018_a_folder_with_10000_files_is_listed_within_1_second() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let many = fs::canonicalize(dir.path())?.join("many");
    fs::create_dir(&many)?;
    for i in 0..10_000 {
        fs::write(many.join(format!("f{i}.md")), "")?;
    }
    let started = Instant::now();
    let listed = folders::list(&many)?;
    let took = started.elapsed();
    assert_eq!(listed.len(), 10_000);
    assert!(took < Duration::from_secs(1), "{took:?}");
    Ok(())
}

#[tokio::test]
async fn folder_022_a_deleted_file_leaves_the_list_but_its_tab_stays_missing() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let folder = notes(&server)?;
    let windows = DocumentWindows::new().without_watching();
    let mut tabs = Tabs::new();
    let label = tabs.open_folder(&folder).window().to_owned();
    let a = FakeWindow::open(&windows, &server, &folder.join("a.md"))?;
    tabs.place_in(Some(&label), &a.label);
    let (_watcher, rx) = watch(&folder)?;
    wait_watching(&rx, &folder);

    fs::remove_file(folder.join("a.md"))?;
    assert!(changed_within(&rx, &folder, WITHIN));
    assert!(!names(&folder).contains(&"a.md".to_owned()));
    // タブには触れない（ファイルの監視の知らせが届くと、ファイルが見つかりませんの帯）。
    windows.check_file(&a.label);
    assert!(windows.save_status(&a.label).unwrap().missing);
    assert_eq!(
        tabs.window(&label).unwrap().selected(),
        Some(a.label.as_str())
    );
    server.stop().await
}

#[tokio::test]
async fn folder_032_a_binary_file_in_the_sidebar_is_not_opened() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let folder = notes(&server)?;
    fs::write(folder.join("img.png"), b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let label = tabs.open_folder(&folder).window().to_owned();
    assert!(names(&folder).contains(&"img.png".to_owned()));

    let error = windows
        .open(&server.registry, folder.join("img.png"))
        .unwrap_err();
    let notice = error.notice();
    assert_eq!(notice.title, "書類“img.png”を開けませんでした。");
    assert_eq!(notice.body, "テキストのファイルではありません。");
    assert!(windows.is_empty());
    assert!(tabs.window(&label).unwrap().tabs().is_empty());
    server.stop().await
}
