//! 受け入れテスト: `docs/spec/files.md` の「最近使った項目」の本体の側（FILE-197〜FILE-206・FILE-244）。
//!
//! OS のファイルを選ぶ画面・最近使った項目の項目・サイドバーで「開く」ことは、そのパスを文書の登録
//! （`with_editor_core::sync::DocumentWindows`）の `open` に渡し、開けたらそのパスを最近使った項目
//! （`with_editor_core::recent::RecentItems`）に `add` することに読み替える（`files.rs` と同じ読み替え）。「新規作成」は
//! `open_untitled` で、一覧には足さない。名称未設定の文書の最初の保存は `save_untitled`、「別名で保存…」は `save_as`、
//! 「名称変更…」は `rename` が成功したあとに新しいパスを `add` することとする（`src-tauri/src/files.rs` と同じ）。
//! 「開けなかった項目を一覧から消す」は `remove`、「メニューを消去」は `clear` とする。
//! サブメニューの項目の並びと文言は `RecentItems::entries` の `label`、「メニューを消去」が押せるかは一覧が空でないか
//! （`!is_empty()`）とする。アプリの起動は、アプリのデータのフォルダの `recent.json` を `RecentItems::load` で読むこと
//! とする。ダイアログの題名と本文は本体が作る `Notice` の値で確かめる。
//!
//! メニューの「ファイル」の並び・キー・押せるか（FILE-196）と、ネイティブのメニューに出ること・開く先のウィンドウは、
//! 画面の手順（`docs/manual-tests/files.md`）で確かめる。

use std::{fs, os::unix::fs::PermissionsExt, path::Path, path::PathBuf};

use serde_json::{Value, json};
use with_editor_core::{
    document::OpenError,
    recent::{RecentFile, RecentItems},
    sync::DocumentWindows,
};

use crate::support::{FakeWindow, TestServer, path_str};

/// アプリのデータのフォルダ（テストごとの一時フォルダの中）。
fn data_dir(server: &TestServer) -> PathBuf {
    server.dir().join("app-data")
}

/// アプリを起動したときの最近使った項目（`recent.json` を読む）。
fn launch(server: &TestServer) -> RecentItems {
    RecentItems::load(RecentFile::in_data_dir(&data_dir(server)))
}

fn record_path(server: &TestServer) -> PathBuf {
    data_dir(server).join("recent.json")
}

fn record(server: &TestServer) -> Value {
    serde_json::from_slice(&fs::read(record_path(server)).expect("recent.json がある"))
        .expect("recent.json が JSON")
}

fn record_paths(server: &TestServer) -> Vec<String> {
    record(server)["paths"]
        .as_array()
        .expect("paths が配列")
        .iter()
        .map(|path| path.as_str().expect("文字列").to_owned())
        .collect()
}

fn labels(recent: &RecentItems) -> Vec<String> {
    recent
        .entries()
        .into_iter()
        .map(|entry| entry.label)
        .collect()
}

fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).expect("パスがある")
}

/// 「開く…」・最近使った項目・サイドバーで `path` を開く。開けたら一覧に足す。
fn open(
    windows: &DocumentWindows,
    server: &TestServer,
    recent: &RecentItems,
    path: &Path,
) -> Result<with_editor_core::sync::OpenedWindow, OpenError> {
    let opened = windows.open(&server.registry, path)?;
    recent.add(path);
    Ok(opened)
}

/// 最近使った項目の項目 `path` を選ぶ。開けなければ一覧から消す。
fn choose(
    windows: &DocumentWindows,
    server: &TestServer,
    recent: &RecentItems,
    path: &Path,
) -> Result<with_editor_core::sync::OpenedWindow, OpenError> {
    let result = open(windows, server, recent, path);
    if result.is_err() {
        recent.remove(path);
    }
    result
}

#[tokio::test]
async fn file_197_items_are_newest_first_and_choosing_reopens_or_selects() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let b = server.write("b.md", "b\n")?;
    let windows = DocumentWindows::new();
    let recent = launch(&server);
    assert!(recent.is_empty(), "最初は空");

    let a_window = open(&windows, &server, &recent, &a)?;
    let b_window = open(&windows, &server, &recent, &b)?;

    assert_eq!(labels(&recent), ["b.md", "a.md"]);
    assert!(!recent.is_empty(), "「メニューを消去」は押せる");

    windows.close(&server.registry, &a_window.label);
    let reopened = choose(&windows, &server, &recent, &a)?;
    assert!(reopened.new, "a.md は新しいタブで開く");
    assert_ne!(reopened.label, a_window.label);
    assert_eq!(labels(&recent), ["a.md", "b.md"]);

    let selected = choose(&windows, &server, &recent, &b)?;
    assert!(!selected.new, "タブは増えない");
    assert_eq!(selected.label, b_window.label, "b.md のタブが選ばれる");
    assert_eq!(labels(&recent), ["b.md", "a.md"]);
    Ok(())
}

#[tokio::test]
async fn file_198_only_the_last_ten_files_are_kept_newest_first() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let recent = launch(&server);
    let mut files = Vec::new();
    for n in 1..=12 {
        let path = server.write(&format!("f{n:02}.md"), "x\n")?;
        open(&windows, &server, &recent, &path)?;
        files.push(path);
    }

    let expected_labels: Vec<String> = (3..=12).rev().map(|n| format!("f{n:02}.md")).collect();
    assert_eq!(labels(&recent), expected_labels);
    let expected_paths: Vec<String> = files[2..]
        .iter()
        .rev()
        .map(|path| path_str(&canonical(path)))
        .collect();
    assert_eq!(record_paths(&server), expected_paths);
    Ok(())
}

#[tokio::test]
async fn file_199_same_names_get_the_parent_folders() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    for dir in ["x", "y", "p/notes", "q/notes"] {
        fs::create_dir_all(server.dir().join(dir))?;
    }
    let xa = server.write("x/a.md", "x\n")?;
    let ya = server.write("y/a.md", "y\n")?;
    let pa = server.write("p/notes/a.md", "p\n")?;
    let qa = server.write("q/notes/a.md", "q\n")?;

    let windows = DocumentWindows::new();
    let recent = RecentItems::in_memory();
    open(&windows, &server, &recent, &xa)?;
    open(&windows, &server, &recent, &ya)?;
    assert_eq!(labels(&recent), ["a.md — y", "a.md — x"]);

    let windows = DocumentWindows::new();
    let recent = RecentItems::in_memory();
    open(&windows, &server, &recent, &pa)?;
    open(&windows, &server, &recent, &qa)?;
    assert_eq!(labels(&recent), ["a.md — q/notes", "a.md — p/notes"]);
    Ok(())
}

#[tokio::test]
async fn file_200_choosing_a_deleted_or_binary_file_shows_the_dialog_and_drops_it()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let bin = server.write("bin.md", "text\n")?;
    let other = server.write("other.md", "o\n")?;
    let a_canonical = path_str(&canonical(&a));
    let bin_canonical = path_str(&canonical(&bin));

    // 前に開いて閉じた（一覧には残る）。
    let windows = DocumentWindows::new();
    let recent = launch(&server);
    for path in [&a, &bin, &other] {
        let opened = open(&windows, &server, &recent, path)?;
        windows.close(&server.registry, &opened.label);
    }
    assert_eq!(labels(&recent), ["other.md", "bin.md", "a.md"]);
    assert!(record_paths(&server).contains(&a_canonical));

    fs::remove_file(&a)?;
    let error = choose(&windows, &server, &recent, &a).unwrap_err();
    let notice = error.notice();
    assert_eq!(notice.title, "開けません");
    assert!(
        notice.body.starts_with("開けません: ") && notice.body.len() > "開けません: ".len(),
        "{}",
        notice.body
    );
    assert_eq!(labels(&recent), ["other.md", "bin.md"]);
    assert!(!record_paths(&server).contains(&a_canonical));

    fs::write(&bin, b"ab\x00cd")?;
    let error = choose(&windows, &server, &recent, &bin).unwrap_err();
    let notice = error.notice();
    assert_eq!(notice.title, "開けません");
    assert_eq!(notice.body, "テキストのファイルではないため開けません");
    assert_eq!(labels(&recent), ["other.md"]);
    assert!(!record_paths(&server).contains(&bin_canonical));
    Ok(())
}

#[tokio::test]
async fn file_201_clear_menu_empties_the_list_across_launches_but_keeps_tabs() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let windows = DocumentWindows::new();
    let recent = launch(&server);
    let opened = open(&windows, &server, &recent, &a)?;
    assert!(!recent.is_empty());

    recent.clear();

    assert!(recent.is_empty());
    let again = windows.open(&server.registry, &a)?;
    assert!(!again.new, "a.md のタブは閉じない");
    assert_eq!(again.label, opened.label);

    // 終了して起動し直す。
    drop(recent);
    let relaunched = launch(&server);
    assert!(
        relaunched.is_empty(),
        "押せない「メニューを消去」だけが出る"
    );
    assert!(relaunched.entries().is_empty());
    assert_eq!(record(&server)["paths"], json!([]));
    Ok(())
}

#[tokio::test]
async fn file_202_broken_records_start_empty_and_are_rewritten() -> anyhow::Result<()> {
    for broken in [
        "{x",
        r#"{"version": 2, "paths": []}"#,
        r#"{"version": 1, "paths": [1]}"#,
    ] {
        let server = TestServer::start().await?;
        let a = server.write("a.md", "a\n")?;
        fs::create_dir_all(data_dir(&server))?;
        fs::write(record_path(&server), broken)?;

        let recent = launch(&server);
        assert!(recent.is_empty(), "{broken}: 一覧は空");
        assert!(recent.entries().is_empty(), "{broken}");

        let windows = DocumentWindows::new();
        open(&windows, &server, &recent, &a)?;

        assert_eq!(
            record(&server),
            json!({"version": 1, "paths": [path_str(&canonical(&a))]}),
            "{broken}"
        );
        let mode = fs::metadata(record_path(&server))?.permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{broken}");
    }
    Ok(())
}

#[tokio::test]
async fn file_244_untitled_is_added_on_the_first_save_and_unopenable_ones_are_not()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let other = server.write("other.md", "o\n")?;
    let windows = DocumentWindows::new();
    let recent = launch(&server);
    open(&windows, &server, &recent, &other)?;

    // 「新規作成」で名称未設定の文書を開いても、一覧は変わらない。
    let before_new = record_paths(&server);
    let untitled = FakeWindow::open_untitled(&windows, &server.registry)?;
    assert_eq!(labels(&recent), ["other.md"]);
    assert_eq!(record_paths(&server), before_new);

    // その文書を最初の保存で n.md にすると、一覧の先頭に n.md が出る。
    untitled.type_at_end(&windows, "n\n")?;
    windows.save_untitled(&server.registry, &untitled.label, server.dir().join("n.md"))?;
    let saved = windows
        .document(&untitled.label)
        .unwrap()
        .path()
        .expect("最初の保存でパスを持つ");
    recent.add(&saved);
    assert_eq!(labels(&recent)[0], "n.md");

    // フォルダのウィンドウのサイドバーから p/s.md を開く。
    fs::create_dir(server.dir().join("p"))?;
    let s = server.write("p/s.md", "s\n")?;
    open(&windows, &server, &recent, &s)?;
    assert_eq!(labels(&recent)[0], "s.md");

    // 「開く…」で開けなかった bin.dat。
    let before = labels(&recent);
    let before_record = record_paths(&server);
    let bin = server.dir().join("bin.dat");
    fs::write(&bin, b"\x00\x01")?;
    let error = open(&windows, &server, &recent, &bin).unwrap_err();
    assert!(matches!(error, OpenError::Binary { .. }), "{error}");
    assert_eq!(labels(&recent), before);
    assert_eq!(record_paths(&server), before_record);
    Ok(())
}

#[tokio::test]
async fn file_204_save_as_and_rename_add_the_new_path_and_keep_the_old() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let windows = DocumentWindows::new();
    let recent = launch(&server);
    let window = FakeWindow::open(&windows, &server, &a)?;
    recent.add(&a);

    let b = server.dir().join("b.md");
    windows.save_as(&server.registry, &window.label, &b)?;
    recent.add(&b);
    assert_eq!(labels(&recent), ["b.md", "a.md"]);

    windows.rename(&server.registry, &window.label, "c.md")?;
    recent.add(canonical(&server.dir()).join("c.md"));
    assert_eq!(labels(&recent), ["c.md", "b.md", "a.md"]);
    let dir = canonical(&server.dir());
    assert_eq!(
        record_paths(&server),
        [
            path_str(&dir.join("c.md")),
            path_str(&dir.join("b.md")),
            path_str(&dir.join("a.md")),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn file_205_symlinks_are_recorded_as_their_target_once() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    fs::create_dir(server.dir().join("real"))?;
    let t = server.write("real/t.md", "t\n")?;
    let link = server.dir().join("l.md");
    std::os::unix::fs::symlink(&t, &link)?;
    let windows = DocumentWindows::new();
    let recent = launch(&server);

    open(&windows, &server, &recent, &link)?;

    assert_eq!(labels(&recent), ["t.md"]);
    assert_eq!(record_paths(&server)[0], path_str(&canonical(&t)));

    open(&windows, &server, &recent, &t)?;
    assert_eq!(labels(&recent), ["t.md"], "t.md は 1 つだけ");
    assert_eq!(record_paths(&server), [path_str(&canonical(&t))]);
    Ok(())
}

#[tokio::test]
async fn file_206_unwritable_data_folder_keeps_the_list_in_memory() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let b = server.write("b.md", "b\n")?;
    let locked = server.dir().join("locked");
    fs::create_dir(&locked)?;
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o500))?;
    // root で動くなどで書けてしまう環境では、この条件の前提が作れない。
    if fs::write(locked.join("probe"), "").is_ok() {
        eprintln!("書き込めないフォルダを作れないため確かめない");
        return Ok(());
    }
    let data = locked.join("app-data");
    let windows = DocumentWindows::new();
    let recent = RecentItems::load(RecentFile::in_data_dir(&data));

    let a_window = open(&windows, &server, &recent, &a)?;
    open(&windows, &server, &recent, &b)?;

    assert_eq!(labels(&recent), ["b.md", "a.md"]);
    assert!(!data.join("recent.json").exists());

    windows.close(&server.registry, &a_window.label);
    let reopened = choose(&windows, &server, &recent, &a)?;
    assert!(reopened.new, "a.md が開く");
    assert_eq!(labels(&recent), ["a.md", "b.md"]);

    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700))?;
    Ok(())
}
