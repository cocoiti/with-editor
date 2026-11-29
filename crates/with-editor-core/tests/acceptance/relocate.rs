//! 受け入れテスト: `docs/spec/files.md` の「名称変更と移動」の本体の側（FILE-170・FILE-172〜FILE-180・FILE-182・
//! FILE-183・FILE-184。FILE-181 は `recovery.rs`）。
//!
//! 人間の文書のウィンドウの代わりに yrs の `Doc`（[`FakeWindow`]）を同期の窓口につなぐ（`save_as.rs` と同じ読み替え）。
//! 名称変更の枠の入力欄に入れて Return を押すことは `DocumentWindows::rename` に入れた文字列を渡すことに、枠が閉じずに
//! 出る理由の文は返した `RenameError::message` に、枠が閉じることは `Ok` が返ることに読み替える。「移動…」のフォルダを
//! 選ぶ画面で選んだフォルダは `DocumentWindows::move_to` に渡すことに、ダイアログは本体が作る [`Notice`] の値に読み替える。
//! 題名は本体が知らせる保存の状態から `save::window_title` で作ったもの、帯は保存の状態とする。「別のプログラムが
//! 書き換える」はテストからファイルを書くこととする。
//!
//! 枠の見た目・既定の値と選択・Esc（FILE-171）、メニューの並びと押せるか（FILE-168・FILE-169）、フォルダを選ぶ画面と
//! その取り消し（FILE-179 の後半）、Cmd+Z（FILE-182 の人間の取り消し）、サイドバーの一覧（FILE-183）は、画面の単体
//! テスト・E2E と `docs/manual-tests/files.md` の手順で確かめる。別のボリュームへの移動（FILE-180）は、ボリュームを
//! 作れないので、別のボリュームのときの動かし方（`relocate::copy_then_remove`）を同じボリュームで呼んで確かめ、
//! 本当に別のボリュームへ動かすことは手順で確かめる。別のデバイスの書き込めるフォルダ（環境変数
//! `WITH_EDITOR_OTHER_VOLUME`、なければ `/dev/shm` など）が見つかる環境では、`move_to` でそこへ本当に動かす。
//! サイドバーの一覧（FILE-183）の本体の側は、開いたフォルダの監視（`folders::FolderWatcher`）の知らせ・`folders::list`・
//! 今の文書の行（`folders::relative_names`）・題名（`folders::folder_window_title`）に読み替える。

use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use serde_json::{Value, json};
use with_editor_core::{
    files::Notice,
    relocate::{self, MoveError, Relocated, RenameError},
    save::{Checked, SaveStatus, window_title},
    sync::{DocumentWindows, Relocation},
};

use crate::{
    agent_edits::revert_in_window,
    support::{
        Client, FakeWindow, TestServer, call, error_text, eventually, path_str, structured,
        without_versions_and_selection,
    },
};

/// 外部の変更が文書に入るまでの長さ（SPEC の「2 秒以内」）。
const WITHIN: Duration = Duration::from_secs(2);

/// 「3 秒待っても」の長さ。
const QUIET: Duration = Duration::from_secs(3);

/// 監視が始まるまで待つ長さ（FSEvents は監視を始めてから少し遅れて知らせ始める）。
const WATCH_STARTS: Duration = Duration::from_millis(300);

/// 本体が知らせた題名（ウィンドウのラベルごと）と、取り込みの知らせ。
#[derive(Clone, Default)]
struct Observed {
    titles: Arc<Mutex<Vec<(String, String)>>>,
    imported: Arc<Mutex<Vec<String>>>,
}

impl Observed {
    fn windows(&self) -> DocumentWindows {
        let titles = self.titles.clone();
        let imported = self.imported.clone();
        DocumentWindows::with_save_status_listener(Arc::new(
            move |label: &str, name: &str, status: &SaveStatus| {
                titles
                    .lock()
                    .unwrap()
                    .push((label.to_owned(), window_title(name, status.dirty)));
            },
        ))
        .with_imported_listener(Arc::new(move |label: &str| {
            imported.lock().unwrap().push(label.to_owned());
        }))
    }

    /// ウィンドウ `label` の最後の題名。
    fn title(&self, label: &str) -> Option<String> {
        self.titles
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|(l, _)| l == label)
            .map(|(_, t)| t.clone())
    }
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).expect("ファイルを読める")
}

/// 文書 `label` の、MCP の `list_documents` の行。
async fn listed(client: &Client, label: &str) -> anyhow::Result<Value> {
    let documents = without_versions_and_selection(
        structured(&call(client, "list_documents", json!({})).await?)["documents"].clone(),
    );
    Ok(documents
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["documentId"] == label))
        .cloned()
        .unwrap_or(Value::Null))
}

/// 権限を無視できる（root など）ときは `true`（書き込みの権限のないフォルダを確かめられない）。
#[cfg(unix)]
fn ignores_permissions(dir: &Path) -> bool {
    let probe = dir.join(".probe");
    let written = fs::write(&probe, "").is_ok();
    let _ = fs::remove_file(probe);
    written
}

#[tokio::test]
async fn file_170_rename_changes_only_the_name_and_keeps_the_unsaved_text() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    tokio::time::sleep(WATCH_STARTS).await;
    window.type_at_end(&windows, "追記")?;

    let renamed = windows.rename(&server.registry, &window.label, "b.md")?;

    assert_eq!(renamed, Relocation::Relocated(Relocated::Moved));
    let b = fs::canonicalize(server.dir())?.join("b.md");
    assert!(!a.exists());
    assert_eq!(read(&b), "一\n");
    assert_eq!(observed.title(&window.label).as_deref(), Some("b.md ●"));
    let row = listed(&client, &window.label).await?;
    assert_eq!(row["path"], path_str(&b));
    assert_eq!(row["name"], "b.md");
    assert_eq!(row["unsaved"], true);
    assert_eq!(row["documentId"], "doc-1");
    tokio::time::sleep(QUIET).await;
    window.process(&windows)?;
    let status = windows.save_status(&window.label).unwrap();
    assert!(!status.missing, "ファイルが見つかりません の帯は出ない");
    assert!(!status.external_change);
    assert!(status.dirty);
    assert!(
        observed.imported.lock().unwrap().is_empty(),
        "アプリの外での変更を取り込みました は出ない"
    );
    assert_eq!(window.content(), "一\n追記");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_172_existing_name_is_refused_case_only_change_and_the_same_name_close()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let c = server.write("c.md", "c\n")?;
    let observed = Observed::default();
    let windows = observed.windows().without_watching();
    let window = FakeWindow::open(&windows, &server, &a)?;

    let error = windows
        .rename(&server.registry, &window.label, "c.md")
        .unwrap_err();

    assert_eq!(
        error.message(),
        "“c.md” はすでにあります。別の名前にしてください。"
    );
    assert_eq!(read(&a), "a\n");
    assert_eq!(read(&c), "c\n");

    // 今のファイル名のまま Return を押すと、何もせずに枠を閉じる。
    assert_eq!(
        windows.rename(&server.registry, &window.label, "a.md")?,
        Relocation::Unchanged
    );
    assert_eq!(read(&a), "a\n");

    // 大文字・小文字だけを変える。
    assert_eq!(
        windows.rename(&server.registry, &window.label, "A.md")?,
        Relocation::Relocated(Relocated::Moved)
    );
    assert_eq!(observed.title(&window.label).as_deref(), Some("A.md"));
    assert_eq!(windows.document(&window.label).unwrap().name(), "A.md");
    assert_eq!(read(&server.dir().join("A.md")), "a\n");
    server.stop().await
}

#[tokio::test]
async fn file_173_invalid_names_are_refused_and_surrounding_spaces_are_trimmed()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let windows = DocumentWindows::new().without_watching();
    let window = FakeWindow::open(&windows, &server, &a)?;

    for input in ["   ", "x/y.md", "a:b.md", ".."] {
        let error = windows
            .rename(&server.registry, &window.label, input)
            .unwrap_err();
        assert_eq!(error, RenameError::InvalidName, "{input:?}");
        assert_eq!(error.message(), "この名前は使えません");
        assert_eq!(read(&a), "a\n");
    }

    windows.rename(&server.registry, &window.label, " b.md ")?;

    assert_eq!(windows.document(&window.label).unwrap().name(), "b.md");
    assert_eq!(read(&server.dir().join("b.md")), "a\n");
    server.stop().await
}

#[tokio::test]
async fn file_174_the_new_extension_decides_the_kind_and_md_is_not_added() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "x,y\n")?;
    let b = server.write("b.md", "b\n")?;
    let windows = DocumentWindows::new().without_watching();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let other = FakeWindow::open(&windows, &server, &b)?;
    let client = server.connect().await?;

    windows.rename(&server.registry, &window.label, "a.csv")?;

    assert_eq!(listed(&client, &window.label).await?["kind"], "table");

    windows.rename(&server.registry, &other.label, "memo")?;

    assert_eq!(read(&server.dir().join("memo")), "b\n");
    assert!(!server.dir().join("memo.md").exists());
    assert_eq!(listed(&client, &other.label).await?["name"], "memo");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_175_the_old_path_is_not_open_and_watching_follows_the_new_path() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;

    windows.rename(&server.registry, &window.label, "b.md")?;
    let b = server.dir().join("b.md");

    let old = call(
        &client,
        "insert_text",
        json!({"path": path_str(&a), "at": "end", "text": "x"}),
    )
    .await?;
    assert!(error_text(&old).starts_with("NOT_OPEN: "), "{old:?}");
    let new = call(
        &client,
        "insert_text",
        json!({"path": path_str(&b), "at": "end", "text": "二\n"}),
    )
    .await?;
    structured(&new);
    window.process(&windows)?;
    assert_eq!(window.content(), "一\n二\n");
    windows.save(&window.label)?;

    tokio::time::sleep(WATCH_STARTS).await;
    fs::write(&b, "外\n")?;
    assert!(
        eventually(WITHIN, || {
            window.process(&windows).unwrap();
            window.content() == "外\n"
        })
        .await
    );
    fs::write(&a, "元の外\n")?;
    tokio::time::sleep(QUIET).await;
    window.process(&windows)?;
    assert_eq!(window.content(), "外\n");
    client.cancel().await?;
    server.stop().await
}

#[cfg(unix)]
#[tokio::test]
async fn file_176_rename_in_an_unwritable_folder_keeps_the_dialog_open() -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let server = TestServer::start().await?;
    fs::create_dir(server.dir().join("ro"))?;
    let a = server.write("ro/a.md", "a\n")?;
    let ro = server.dir().join("ro");
    fs::set_permissions(&ro, fs::Permissions::from_mode(0o555))?;
    if ignores_permissions(&ro) {
        fs::set_permissions(&ro, fs::Permissions::from_mode(0o755))?;
        return server.stop().await;
    }
    let observed = Observed::default();
    let windows = observed.windows().without_watching();
    let window = FakeWindow::open(&windows, &server, &a)?;
    window.type_at_end(&windows, "x")?;

    let error = windows
        .rename(&server.registry, &window.label, "b.md")
        .unwrap_err();

    fs::set_permissions(&ro, fs::Permissions::from_mode(0o755))?;
    assert_eq!(
        error.message(),
        "名称変更できません: 書き込みの権限がありません"
    );
    assert_eq!(read(&a), "a\n");
    assert!(!ro.join("b.md").exists());
    assert_eq!(windows.document(&window.label).unwrap().name(), "a.md");
    assert_eq!(observed.title(&window.label).as_deref(), Some("a.md ●"));
    server.stop().await
}

#[tokio::test]
async fn file_177_move_changes_the_path_and_watching_follows_it() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    fs::create_dir(server.dir().join("x"))?;
    fs::create_dir(server.dir().join("y"))?;
    let a = server.write("x/a.md", "一\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;

    let moved = windows.move_to(&server.registry, &window.label, server.dir().join("y"))?;

    assert_eq!(moved, Relocation::Relocated(Relocated::Moved));
    let moved_to = fs::canonicalize(server.dir().join("y/a.md"))?;
    assert!(!a.exists());
    assert_eq!(read(&moved_to), "一\n");
    let row = listed(&client, &window.label).await?;
    assert_eq!(row["path"], path_str(&moved_to));
    assert_eq!(row["documentId"], "doc-1");

    tokio::time::sleep(WATCH_STARTS).await;
    fs::write(&moved_to, "外\n")?;
    assert!(
        eventually(WITHIN, || {
            window.process(&windows).unwrap();
            window.content() == "外\n"
        })
        .await
    );
    fs::write(&a, "元の外\n")?;
    tokio::time::sleep(QUIET).await;
    window.process(&windows)?;
    assert_eq!(window.content(), "外\n");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_178_move_to_a_folder_with_the_same_name_shows_a_dialog() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    fs::create_dir(server.dir().join("x"))?;
    fs::create_dir(server.dir().join("y"))?;
    let a = server.write("x/a.md", "x\n")?;
    let there = server.write("y/a.md", "y\n")?;
    let windows = DocumentWindows::new().without_watching();
    let window = FakeWindow::open(&windows, &server, &a)?;

    let error = windows
        .move_to(&server.registry, &window.label, server.dir().join("y"))
        .unwrap_err();

    assert_eq!(
        error.notice(),
        Notice {
            title: "移動できません".into(),
            body: "y に “a.md” がすでにあります".into(),
        }
    );
    assert_eq!(read(&a), "x\n");
    assert_eq!(read(&there), "y\n");
    assert_eq!(
        windows.document(&window.label).unwrap().path().unwrap(),
        fs::canonicalize(&a)?
    );
    server.stop().await
}

#[cfg(unix)]
#[tokio::test]
async fn file_179_move_to_an_unwritable_folder_or_the_same_folder_changes_nothing()
-> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let server = TestServer::start().await?;
    fs::create_dir(server.dir().join("x"))?;
    let ro = server.dir().join("ro");
    fs::create_dir(&ro)?;
    let a = server.write("x/a.md", "a\n")?;
    let windows = DocumentWindows::new().without_watching();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;

    // 今のファイルのフォルダを選んだときは何もしない。
    assert_eq!(
        windows.move_to(&server.registry, &window.label, server.dir().join("x"))?,
        Relocation::Unchanged
    );
    assert_eq!(read(&a), "a\n");

    fs::set_permissions(&ro, fs::Permissions::from_mode(0o555))?;
    if ignores_permissions(&ro) {
        fs::set_permissions(&ro, fs::Permissions::from_mode(0o755))?;
        client.cancel().await?;
        return server.stop().await;
    }
    let error = windows
        .move_to(&server.registry, &window.label, &ro)
        .unwrap_err();
    fs::set_permissions(&ro, fs::Permissions::from_mode(0o755))?;

    assert_eq!(
        error.notice(),
        Notice {
            title: "移動できません".into(),
            body: "移動できません: 書き込みの権限がありません".into(),
        }
    );
    assert!(matches!(error, MoveError::Io(_)));
    assert_eq!(read(&a), "a\n");
    assert!(!ro.join("a.md").exists());
    assert_eq!(
        listed(&client, &window.label).await?["path"],
        path_str(&fs::canonicalize(&a)?)
    );
    client.cancel().await?;
    server.stop().await
}

#[cfg(unix)]
#[tokio::test]
async fn file_180_moving_to_another_volume_copies_the_content_and_permissions() -> anyhow::Result<()>
{
    use std::os::unix::fs::PermissionsExt;

    let server = TestServer::start().await?;
    fs::create_dir(server.dir().join("x"))?;
    fs::create_dir(server.dir().join("v"))?;
    let a = server.write("x/a.md", "一\n二\n")?;
    fs::set_permissions(&a, fs::Permissions::from_mode(0o640))?;
    let to = server.dir().join("v/a.md");

    // 別のボリュームのときの動かし方。
    let relocated = relocate::copy_then_remove(&a, &to)?;

    assert_eq!(relocated, Relocated::Moved);
    assert_eq!(read(&to), "一\n二\n");
    assert_eq!(fs::metadata(&to)?.permissions().mode() & 0o777, 0o640);
    assert!(!a.exists());
    assert_eq!(
        fs::read_dir(server.dir().join("v"))?.count(),
        1,
        "一時ファイルは残らない"
    );
    server.stop().await
}

#[tokio::test]
async fn file_182_rename_keeps_agent_edits_and_comment_threads() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let windows = DocumentWindows::new().without_watching();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let document = windows.document(&window.label).expect("文書");
    let (_, mut events) = document.agent_edits_and_subscribe();
    let client = server.connect_as("claude-code").await?;
    let inserted = call(
        &client,
        "insert_text",
        json!({"path": path_str(&a), "at": "end", "text": "エージェント"}),
    )
    .await?;
    structured(&inserted);
    let payload = events.try_recv()?.payload();
    window.process(&windows)?;
    window.type_at_end(&windows, "人間")?;
    let added = call(
        &client,
        "add_comment",
        json!({"path": path_str(&a), "anchorText": "一", "text": "言い換えたい"}),
    )
    .await?;
    structured(&added);

    windows.rename(&server.registry, &window.label, "b.md")?;
    let b = fs::canonicalize(server.dir().join("b.md"))?;

    assert_eq!(document.lock().agent_edits().len(), 1);
    let threads = structured(
        &call(
            &client,
            "list_comments",
            json!({"path": path_str(&b), "includeResolved": true}),
        )
        .await?,
    )["threads"]
        .clone();
    assert_eq!(threads.as_array().map(Vec::len), Some(1));
    assert_eq!(threads[0]["path"], path_str(&b));
    revert_in_window(&window, &windows, &payload)?;
    window.process(&windows)?;
    assert_eq!(window.content(), "一\n人間");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_184_renaming_to_the_path_of_another_open_document_is_refused() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let b = server.write("b.md", "b\n")?;
    let windows = DocumentWindows::new().without_watching();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let other = FakeWindow::open(&windows, &server, &b)?;
    fs::remove_file(&b)?;
    assert_eq!(windows.check_file(&other.label), Some(Checked::Missing));

    let error = windows
        .rename(&server.registry, &window.label, "b.md")
        .unwrap_err();

    assert_eq!(error.message(), "すでに開いている文書です");
    assert_eq!(read(&a), "a\n");
    assert!(!b.exists());
    assert_eq!(windows.document(&window.label).unwrap().name(), "a.md");
    server.stop().await
}

/// 監視の知らせ（変わったフォルダ）が `want` を含むまで `timeout` 待つ。
fn changed_within(
    rx: &std::sync::mpsc::Receiver<Vec<std::path::PathBuf>>,
    want: &Path,
    timeout: Duration,
) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(changed) if changed.iter().any(|p| p == want) => return true,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
    false
}

/// 監視が `dir` の変化を知らせ始めるまで、一覧に出ない隠しファイルを書いて待つ（固定の長さでは待たない）。
fn wait_watching(rx: &std::sync::mpsc::Receiver<Vec<std::path::PathBuf>>, dir: &Path) {
    let probe = dir.join(".watch-ready");
    for i in 0..50 {
        fs::write(&probe, i.to_string()).expect("確かめのファイルを書ける");
        if changed_within(rx, dir, Duration::from_millis(200)) {
            fs::remove_file(&probe).expect("確かめのファイルを消せる");
            // 消したことの知らせを読み捨てる。
            let _ = changed_within(rx, dir, Duration::from_millis(400));
            return;
        }
    }
    panic!("監視が {} の変化を知らせ始めない", dir.display());
}

fn entry_names(dir: &Path) -> Vec<String> {
    with_editor_core::folders::list(dir)
        .expect("フォルダを読める")
        .into_iter()
        .map(|e| e.name)
        .collect()
}

#[tokio::test]
async fn file_183_renaming_in_an_open_folder_updates_the_sidebar_and_the_title()
-> anyhow::Result<()> {
    use with_editor_core::folders::{self, FolderWatcher};

    let server = TestServer::start().await?;
    fs::create_dir(server.dir().join("p"))?;
    let a = server.write("p/a.md", "一\n")?;
    let p = fs::canonicalize(server.dir().join("p"))?;
    let (tx, rx) = std::sync::mpsc::channel();
    let _watcher = FolderWatcher::start(&p, folders::DEBOUNCE, move |changed| {
        let _ = tx.send(changed);
    })?;
    wait_watching(&rx, &p);
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    assert_eq!(
        folders::relative_names(
            &p,
            &windows.document(&window.label).unwrap().path().unwrap()
        ),
        Some(vec!["a.md".to_owned()])
    );

    windows.rename(&server.registry, &window.label, "b.md")?;

    assert!(
        changed_within(&rx, &p, WITHIN),
        "2 秒以内に p の変化が知らされる"
    );
    let names = entry_names(&p);
    assert!(!names.contains(&"a.md".to_owned()), "{names:?}");
    assert!(names.contains(&"b.md".to_owned()), "{names:?}");
    let document = windows.document(&window.label).unwrap();
    // 今の文書の行は b.md の行。
    assert_eq!(
        folders::relative_names(&p, &document.path().unwrap()),
        Some(vec!["b.md".to_owned()])
    );
    let dirty = windows.save_status(&window.label).unwrap().dirty;
    assert_eq!(
        folders::folder_window_title(Some((&document.name(), dirty)), &folders::folder_name(&p)),
        "b.md — p"
    );
    server.stop().await
}

/// `dir` と別のデバイス（ボリューム）にある、書き込めるフォルダ。見つからなければ `None`。
#[cfg(unix)]
fn another_volume(dir: &Path) -> Option<tempfile::TempDir> {
    use std::os::unix::fs::MetadataExt;

    let here = fs::metadata(dir).ok()?.dev();
    let candidates = std::env::var("WITH_EDITOR_OTHER_VOLUME")
        .ok()
        .into_iter()
        .chain(["/dev/shm".to_owned(), "/run/user".to_owned()]);
    for candidate in candidates {
        let Ok(meta) = fs::metadata(&candidate) else {
            continue;
        };
        if meta.dev() == here {
            continue;
        }
        if let Ok(made) = tempfile::tempdir_in(&candidate) {
            return Some(made);
        }
    }
    None
}

#[cfg(unix)]
#[tokio::test]
async fn file_180_move_to_a_folder_on_another_device_copies_content_and_permissions()
-> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let server = TestServer::start().await?;
    let Some(volume) = another_volume(&server.dir()) else {
        // 別のボリュームを用意できない環境（手の確かめの手順で確かめる）。
        return server.stop().await;
    };
    fs::create_dir(server.dir().join("x"))?;
    let a = server.write("x/a.md", "一\n二\n")?;
    fs::set_permissions(&a, fs::Permissions::from_mode(0o640))?;
    let windows = DocumentWindows::new().without_watching();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    window.type_at_end(&windows, "追記")?;
    let v = fs::canonicalize(volume.path())?;

    windows.move_to(&server.registry, &window.label, &v)?;

    let moved_to = v.join("a.md");
    assert_eq!(read(&moved_to), "一\n二\n");
    assert_eq!(fs::metadata(&moved_to)?.permissions().mode() & 0o777, 0o640);
    assert!(!a.exists());
    assert_eq!(fs::read_dir(&v)?.count(), 1, "一時ファイルは残らない");
    let row = listed(&client, &window.label).await?;
    assert_eq!(row["path"], path_str(&moved_to));
    assert_eq!(row["unsaved"], true);
    client.cancel().await?;
    server.stop().await
}
