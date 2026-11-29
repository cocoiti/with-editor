//! 受け入れテスト: `docs/spec/files.md` の「名前の変更・移動を追いかける」の本体の側（FILE-217〜FILE-232）。
//!
//! 人間の文書のウィンドウの代わりに yrs の `Doc`（[`FakeWindow`]）を同期の窓口につなぐ（`external.rs` と同じ読み替え）。
//! 「別のプログラムが名前を変える・動かす」はテストからファイルの名前を変える・動かすこと、題名は本体が知らせる保存の
//! 状態から `save::window_title` で作ったもの、帯は保存の状態、ウィンドウの右下の知らせは本体が追いかけたこと
//! （`DocumentWindows::with_followed_listener`）・取り込んだこと（`with_imported_listener`）を知らせることと、その文言
//! （`follow::followed_message`）に読み替える。最近使った項目の置き換え（FILE-230）は、アプリ（`src-tauri/src/lib.rs`）と
//! 同じく追いかけた知らせで `RecentItems::replace` を呼ぶことに、サイドバー（FILE-231）は `relocate.rs` の FILE-183 と
//! 同じく開いたフォルダの監視の知らせ・`folders::list`・`folders::relative_names`・`folders::folder_window_title` に
//! 読み替える。ゴミ箱（FILE-219）は、一時フォルダをホームのフォルダとし、その `.Trash` に動かす。
//!
//! 「2 秒以内」の条件（FILE-217・FILE-218・FILE-220・FILE-221・FILE-223・FILE-225・FILE-226・FILE-231・FILE-232）は
//! ファイルを監視して確かめる。そのほかは監視せずに開き（`DocumentWindows::without_watching`）、「監視の知らせが届く」を
//! `DocumentWindows::check_file` を呼ぶことに差し替え、控え（FILE-229）は時計を差し替えて確かめる。
//!
//! ファイルの手がかりは macOS では NSURL のブックマーク、CI の Linux ではその代わりの inode で探す手がかり
//! （`support::follow`）。別のボリュームへの移動（FILE-227）は、別のボリュームへの `mv` と同じく写してから元を消す
//! ことで確かめ、本当に別のボリュームへ動かすこと・Finder での名前の変更とゴミ箱・知らせが 3 秒で消えること・Cmd+Z
//! （FILE-228 の人間の取り消し）は画面の単体テストと `docs/manual-tests/files.md` の手順で確かめる。

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use serde_json::{Value, json};
use with_editor_core::{
    clock::ManualClock,
    follow::followed_message,
    recent::{RecentFile, RecentItems},
    recovery::{Backups, RecoveryDir},
    save::{Checked, SaveStatus, Saved, window_title},
    sync::DocumentWindows,
};

use crate::{
    agent_edits::revert_in_window,
    support::{
        Client, FakeWindow, TestServer, call, error_text, eventually, follow, path_str, structured,
        without_versions_and_selection,
    },
};

/// 追いかけ終える・取り込むまでの長さ（SPEC の「2 秒以内」）。
const WITHIN: Duration = Duration::from_secs(2);

/// 「起きない」ことを確かめるときに待つ長さ。
const QUIET: Duration = Duration::from_secs(3);

/// 監視が始まるまで待つ長さ（FSEvents は監視を始めてから少し遅れて知らせ始める）。
const WATCH_STARTS: Duration = Duration::from_millis(300);

/// 本体が知らせたこと: 題名（ウィンドウのラベルごと）・最後の保存の状態・取り込みと追いかけの知らせ。
#[derive(Clone, Default)]
struct Observed {
    titles: Arc<Mutex<Vec<(String, String)>>>,
    statuses: Arc<Mutex<Vec<(String, SaveStatus)>>>,
    imported: Arc<Mutex<Vec<String>>>,
    /// 追いかけたときにウィンドウの右下に出す知らせ（ラベルと文言）。
    followed: Arc<Mutex<Vec<(String, String)>>>,
}

impl Observed {
    /// 監視して `root` の中で追いかける文書のウィンドウ。
    fn windows(&self, root: &Path) -> DocumentWindows {
        let (titles, statuses) = (self.titles.clone(), self.statuses.clone());
        let (imported, followed) = (self.imported.clone(), self.followed.clone());
        DocumentWindows::with_save_status_listener(Arc::new(
            move |label: &str, name: &str, status: &SaveStatus| {
                titles
                    .lock()
                    .unwrap()
                    .push((label.to_owned(), window_title(name, status.dirty)));
                statuses
                    .lock()
                    .unwrap()
                    .push((label.to_owned(), status.clone()));
            },
        ))
        .with_imported_listener(Arc::new(move |label: &str| {
            imported.lock().unwrap().push(label.to_owned());
        }))
        .with_followed_listener(Arc::new(move |label: &str, _from: &Path, to: &Path| {
            let name = to.file_name().unwrap().to_string_lossy().into_owned();
            followed
                .lock()
                .unwrap()
                .push((label.to_owned(), followed_message(&name)));
        }))
        .with_follow(Some(follow(root)))
    }

    fn title(&self, label: &str) -> Option<String> {
        last(&self.titles, label)
    }

    fn status(&self, label: &str) -> Option<SaveStatus> {
        last(&self.statuses, label)
    }

    fn missing(&self, label: &str) -> bool {
        self.status(label).is_some_and(|s| s.missing)
    }

    fn followed(&self) -> Vec<String> {
        self.followed
            .lock()
            .unwrap()
            .iter()
            .map(|(_, message)| message.clone())
            .collect()
    }

    fn imported(&self) -> usize {
        self.imported.lock().unwrap().len()
    }
}

fn last<T: Clone>(items: &Mutex<Vec<(String, T)>>, label: &str) -> Option<T> {
    items
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find(|(l, _)| l == label)
        .map(|(_, t)| t.clone())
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

/// `list_documents` で文書 `label` の `path` が `want` になるまで `WITHIN` 待つ。
async fn path_becomes(client: &Client, label: &str, want: &Path) -> anyhow::Result<bool> {
    let deadline = tokio::time::Instant::now() + WITHIN;
    loop {
        if listed(client, label).await?["path"] == path_str(want) {
            return Ok(true);
        }
        if tokio::time::Instant::now() >= deadline {
            return Ok(false);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// `read_document` の 2 行目が `want` になるまで `WITHIN` 待つ。
async fn line_2_becomes(client: &Client, path: &Path, want: &str) -> anyhow::Result<bool> {
    let deadline = tokio::time::Instant::now() + WITHIN;
    loop {
        let read =
            structured(&call(client, "read_document", json!({"path": path_str(path)})).await?);
        let content = read["content"].as_str().unwrap_or_default().to_owned();
        if content.lines().nth(1) == Some(&format!("2\t{want}")) {
            return Ok(true);
        }
        if tokio::time::Instant::now() >= deadline {
            return Ok(false);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// 監視しないで `root` の中で追いかける文書のウィンドウ。
fn unwatched(observed: &Observed, root: &Path) -> DocumentWindows {
    observed.windows(root).without_watching()
}

#[tokio::test]
async fn file_217_rename_in_the_same_folder_is_followed_within_2_seconds() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let observed = Observed::default();
    let windows = observed.windows(&server.dir());
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    let id = listed(&client, &window.label).await?["documentId"].clone();
    tokio::time::sleep(WATCH_STARTS).await;

    let b = server.dir().join("b.md");
    fs::rename(&a, &b)?;

    assert!(
        eventually(WITHIN, || observed.title(&window.label).as_deref()
            == Some("b.md"))
        .await
    );
    assert_eq!(
        observed.followed(),
        ["ファイルの名前または場所が変わりました: b.md"]
    );
    assert!(!observed.missing(&window.label));
    let row = listed(&client, &window.label).await?;
    assert_eq!(row["path"], path_str(&b));
    assert_eq!(row["name"], "b.md");
    assert_eq!(row["documentId"], id);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_218_move_to_another_folder_is_followed_and_the_old_path_is_not_open()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    fs::create_dir(server.dir().join("x"))?;
    fs::create_dir(server.dir().join("y"))?;
    let a = server.write("x/a.md", "一\n二\n三\n")?;
    let observed = Observed::default();
    let windows = observed.windows(&server.dir());
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    tokio::time::sleep(WATCH_STARTS).await;

    let moved = server.dir().join("y/a.md");
    fs::rename(&a, &moved)?;

    assert!(path_becomes(&client, &window.label, &moved).await?);
    let old = call(
        &client,
        "insert_text",
        json!({"path": path_str(&a), "at": "end", "text": "x"}),
    )
    .await?;
    assert!(error_text(&old).starts_with("NOT_OPEN: "), "{old:?}");
    tokio::time::sleep(WATCH_STARTS).await;
    fs::write(&moved, "一\n変更済み\n三\n")?;
    assert!(line_2_becomes(&client, &moved, "変更済み").await?);
    fs::write(&a, "作り直し\n")?;
    tokio::time::sleep(QUIET).await;
    assert_eq!(
        windows.document(&window.label).unwrap().content(),
        "一\n変更済み\n三\n"
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_219_moving_to_the_trash_is_not_followed() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let trash = server.dir().join(".Trash");
    fs::create_dir(&trash)?;
    let observed = Observed::default();
    let windows = unwatched(&observed, &server.dir());
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;

    fs::rename(&a, trash.join("a.md"))?;

    assert_eq!(windows.check_file(&window.label), Some(Checked::Missing));
    assert!(observed.missing(&window.label));
    assert_eq!(windows.document(&window.label).unwrap().name(), "a.md");
    assert_eq!(listed(&client, &window.label).await?["path"], path_str(&a));
    assert!(observed.followed().is_empty());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_220_the_new_extension_decides_the_kind() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let b = server.write("b.md", "x,y\n")?;
    let observed = Observed::default();
    let windows = observed.windows(&server.dir());
    let first = FakeWindow::open(&windows, &server, &a)?;
    let second = FakeWindow::open(&windows, &server, &b)?;
    let client = server.connect().await?;
    tokio::time::sleep(WATCH_STARTS).await;

    fs::rename(&a, server.dir().join("a.json"))?;
    fs::rename(&b, server.dir().join("b.csv"))?;

    assert!(
        eventually(WITHIN, || observed.title(&first.label).as_deref()
            == Some("a.json"))
        .await
    );
    assert_eq!(listed(&client, &first.label).await?["kind"], "text");
    assert!(
        eventually(WITHIN, || observed.title(&second.label).as_deref()
            == Some("b.csv"))
        .await
    );
    assert_eq!(listed(&client, &second.label).await?["kind"], "table");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_221_moving_aside_and_recreating_is_imported_not_followed() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n二\n三\n")?;
    let observed = Observed::default();
    let windows = observed.windows(&server.dir());
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    tokio::time::sleep(WATCH_STARTS).await;

    fs::rename(&a, server.dir().join("a.md~"))?;
    fs::write(&a, "一\n変更済み\n三\n")?;

    assert!(line_2_becomes(&client, &a, "変更済み").await?);
    assert!(eventually(WITHIN, || observed.imported() > 0).await);
    assert_eq!(windows.document(&window.label).unwrap().name(), "a.md");
    assert_eq!(listed(&client, &window.label).await?["path"], path_str(&a));
    tokio::time::sleep(WATCH_STARTS).await;
    assert!(observed.followed().is_empty());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_222_unsaved_changes_are_kept_and_saving_writes_the_new_path() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let observed = Observed::default();
    let windows = unwatched(&observed, &server.dir());
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    window.type_at_end(&windows, "追記")?;

    let b = server.dir().join("b.md");
    fs::rename(&a, &b)?;
    assert_eq!(windows.check_file(&window.label), Some(Checked::Followed));

    assert_eq!(observed.title(&window.label).as_deref(), Some("b.md ●"));
    assert_eq!(window.content(), "一\n追記");
    assert_eq!(listed(&client, &window.label).await?["unsaved"], true);

    // Cmd+S: 上書きの確かめを出さずに書く。
    assert_eq!(windows.save(&window.label)?, Saved::Written);

    assert_eq!(read(&b), "一\n追記");
    assert!(!a.exists());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_223_renamed_and_rewritten_is_imported_with_only_the_followed_notice()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n二\n三\n")?;
    let observed = Observed::default();
    let windows = observed.windows(&server.dir());
    let window = FakeWindow::open(&windows, &server, &a)?;
    tokio::time::sleep(WATCH_STARTS).await;

    let b = server.dir().join("b.md");
    fs::rename(&a, &b)?;
    fs::write(&b, "一\n変更済み\n三\n")?;

    assert!(
        eventually(WITHIN, || {
            window.process(&windows).unwrap();
            observed.title(&window.label).as_deref() == Some("b.md")
                && window.content() == "一\n変更済み\n三\n"
        })
        .await
    );
    assert!(!observed.status(&window.label).unwrap().dirty);
    tokio::time::sleep(WATCH_STARTS).await;
    assert_eq!(
        observed.followed(),
        ["ファイルの名前または場所が変わりました: b.md"]
    );
    assert_eq!(observed.imported(), 0, "取り込みの知らせは出さない");
    server.stop().await
}

#[tokio::test]
async fn file_224_the_path_of_another_open_document_is_not_followed() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let b = server.write("b.md", "b\n")?;
    let observed = Observed::default();
    let windows = unwatched(&observed, &server.dir());
    let first = FakeWindow::open(&windows, &server, &a)?;
    let second = FakeWindow::open(&windows, &server, &b)?;
    let client = server.connect().await?;
    fs::remove_file(&b)?;
    assert_eq!(windows.check_file(&second.label), Some(Checked::Missing));

    fs::rename(&a, &b)?;
    assert_eq!(windows.check_file(&first.label), Some(Checked::Missing));

    assert!(observed.missing(&first.label));
    assert_eq!(windows.document(&first.label).unwrap().name(), "a.md");
    assert_eq!(listed(&client, &first.label).await?["path"], path_str(&a));
    assert!(observed.followed().is_empty());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_225_renaming_the_folder_is_followed_and_later_changes_are_imported()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    fs::create_dir(server.dir().join("x"))?;
    let a = server.write("x/a.md", "一\n二\n")?;
    let observed = Observed::default();
    let windows = observed.windows(&server.dir());
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    tokio::time::sleep(WATCH_STARTS).await;

    fs::rename(server.dir().join("x"), server.dir().join("z"))?;

    let moved = server.dir().join("z/a.md");
    assert!(path_becomes(&client, &window.label, &moved).await?);
    assert!(!observed.missing(&window.label));
    tokio::time::sleep(WATCH_STARTS).await;
    fs::write(&moved, "一\n変更済み\n")?;
    assert!(line_2_becomes(&client, &moved, "変更済み").await?);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_226_renaming_twice_is_followed_twice() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let observed = Observed::default();
    let windows = observed.windows(&server.dir());
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    tokio::time::sleep(WATCH_STARTS).await;

    let b = server.dir().join("b.md");
    fs::rename(&a, &b)?;
    tokio::time::sleep(WITHIN).await;
    let c = server.dir().join("c.md");
    fs::rename(&b, &c)?;

    assert!(
        eventually(WITHIN, || observed.title(&window.label).as_deref()
            == Some("c.md"))
        .await
    );
    assert!(path_becomes(&client, &window.label, &c).await?);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_227_moving_where_it_cannot_be_followed_shows_the_banner_and_save_in_place_works()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let elsewhere = tempfile::tempdir()?;
    let observed = Observed::default();
    let windows = unwatched(&observed, &server.dir());
    let window = FakeWindow::open(&windows, &server, &a)?;

    // 別のボリュームへの `mv` と同じく、写してから元を消す。
    fs::copy(&a, elsewhere.path().join("a.md"))?;
    fs::remove_file(&a)?;
    assert_eq!(windows.check_file(&window.label), Some(Checked::Missing));

    assert!(observed.missing(&window.label));
    assert_eq!(observed.title(&window.label).as_deref(), Some("a.md"));

    // 帯の「元の場所に保存」。
    windows.save(&window.label)?;

    assert_eq!(read(&a), "一\n");
    assert!(!observed.missing(&window.label));
    server.stop().await
}

#[tokio::test]
async fn file_228_agent_edits_undo_and_comment_threads_are_kept() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let observed = Observed::default();
    let windows = unwatched(&observed, &server.dir());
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

    let b = server.dir().join("b.md");
    fs::rename(&a, &b)?;
    assert_eq!(windows.check_file(&window.label), Some(Checked::Followed));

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
    // 編集の一覧のその編集の「取り消す」。
    revert_in_window(&window, &windows, &payload)?;
    window.process(&windows)?;
    assert_eq!(window.content(), "一\n人間");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_229_the_old_backup_is_removed_and_the_new_path_is_backed_up() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let data = tempfile::tempdir()?;
    let recovery = RecoveryDir::in_data_dir(data.path());
    let clock = ManualClock::at("2026-11-30T10:00:00+09:00");
    let backups = Backups::start(recovery.clone(), Arc::new(clock.clone()))?;
    let observed = Observed::default();
    let windows = unwatched(&observed, &server.dir()).with_backups(backups.clone());
    let a = server.write("a.md", "一\n")?;
    let window = FakeWindow::open(&windows, &server, &a)?;
    let backup_of = |path: &Path| -> Option<Value> {
        let bytes = fs::read(recovery.file_for(path)?).ok()?;
        serde_json::from_slice(&bytes).ok()
    };
    window.type_at_end(&windows, "二")?;
    clock.advance(Duration::from_secs(2));
    assert!(eventually(QUIET, || backup_of(&a).is_some()).await);

    let b = server.dir().join("b.md");
    fs::rename(&a, &b)?;
    assert_eq!(windows.check_file(&window.label), Some(Checked::Followed));
    tokio::time::sleep(Duration::from_millis(100)).await;
    clock.advance(Duration::from_secs(3));

    assert!(eventually(QUIET, || backup_of(&a).is_none()).await);
    assert!(eventually(QUIET, || backup_of(&b).is_some()).await);
    assert_eq!(backup_of(&b).unwrap()["content"], "一\n二");
    backups.finish();
    server.stop().await
}

#[tokio::test]
async fn file_230_recent_items_replace_the_old_path_in_place() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let data = tempfile::tempdir()?;
    let file = RecentFile::in_data_dir(data.path());
    let recent = RecentItems::load(file.clone());
    let c = server.write("c.md", "c\n")?;
    let a = server.write("a.md", "a\n")?;
    // アプリと同じく、追いかけたら最近使った項目の元のパスを新しいパスに置き換える。
    let windows = unwatched(&Observed::default(), &server.dir()).with_followed_listener({
        let recent = recent.clone();
        Arc::new(move |_label: &str, from: &Path, to: &Path| recent.replace(from, to))
    });
    let opened = FakeWindow::open(&windows, &server, &c)?;
    recent.add(&c);
    FakeWindow::open(&windows, &server, &a)?;
    recent.add(&a);
    assert_eq!(recent.paths(), [a.clone(), c.clone()]);

    let d = server.dir().join("d.md");
    fs::rename(&c, &d)?;
    assert_eq!(windows.check_file(&opened.label), Some(Checked::Followed));

    assert_eq!(recent.paths(), [a.clone(), d.clone()]);
    let written: Value = serde_json::from_slice(&fs::read(file.path())?)?;
    assert_eq!(written["paths"], json!([path_str(&a), path_str(&d)]));
    server.stop().await
}

#[tokio::test]
async fn file_231_the_sidebar_highlights_the_new_name_and_the_title_follows() -> anyhow::Result<()>
{
    use with_editor_core::folders::{self, FolderWatcher};

    let server = TestServer::start().await?;
    fs::create_dir(server.dir().join("p"))?;
    let a = server.write("p/a.md", "一\n")?;
    let p = fs::canonicalize(server.dir().join("p"))?;
    let (tx, rx) = std::sync::mpsc::channel::<Vec<PathBuf>>();
    let _watcher = FolderWatcher::start(&p, folders::DEBOUNCE, move |changed| {
        let _ = tx.send(changed);
    })?;
    let observed = Observed::default();
    let windows = observed.windows(&server.dir());
    let window = FakeWindow::open(&windows, &server, &a)?;
    tokio::time::sleep(WATCH_STARTS).await;
    while rx.try_recv().is_ok() {}

    fs::rename(&a, p.join("b.md"))?;

    assert!(
        eventually(WITHIN, || observed.title(&window.label).as_deref()
            == Some("b.md"))
        .await
    );
    assert!(
        rx.recv_timeout(WITHIN)
            .is_ok_and(|changed| changed.contains(&p)),
        "2 秒以内に p の変化が知らされる"
    );
    let names: Vec<String> = folders::list(&p)?.into_iter().map(|e| e.name).collect();
    assert!(!names.contains(&"a.md".to_owned()), "{names:?}");
    assert!(names.contains(&"b.md".to_owned()), "{names:?}");
    let document = windows.document(&window.label).unwrap();
    assert_eq!(
        folders::relative_names(&p, &document.path().expect("パスがある")),
        Some(vec!["b.md".to_owned()])
    );
    let dirty = windows.save_status(&window.label).unwrap().dirty;
    assert_eq!(
        folders::folder_window_title(Some((&document.name(), dirty)), &folders::folder_name(&p)),
        "b.md — p"
    );
    server.stop().await
}

#[tokio::test]
async fn file_232_a_deleted_folder_that_comes_back_clears_the_banner() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let x = server.dir().join("x");
    fs::create_dir(&x)?;
    let a = server.write("x/a.md", "一\n")?;
    let observed = Observed::default();
    let windows = observed.windows(&server.dir());
    let window = FakeWindow::open(&windows, &server, &a)?;
    tokio::time::sleep(WATCH_STARTS).await;

    fs::remove_dir_all(&x)?;
    assert!(eventually(WITHIN, || observed.missing(&window.label)).await);
    // 監視を上のフォルダに張り直すまで待つ。
    tokio::time::sleep(WATCH_STARTS * 2).await;

    fs::create_dir(&x)?;
    fs::write(&a, "一\n")?;

    assert!(eventually(WITHIN, || !observed.missing(&window.label)).await);
    window.process(&windows)?;
    assert_eq!(window.content(), "一\n");
    assert_eq!(listed_path(&windows, &window.label), a);
    server.stop().await
}

fn listed_path(windows: &DocumentWindows, label: &str) -> PathBuf {
    windows
        .document(label)
        .expect("開いている")
        .path()
        .expect("パスがある")
}

#[tokio::test]
async fn file_041_replacing_through_a_temp_file_is_imported_not_followed() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n二\n三\n")?;
    let observed = Observed::default();
    let windows = observed.windows(&server.dir());
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    let id = listed(&client, &window.label).await?["documentId"].clone();
    tokio::time::sleep(WATCH_STARTS).await;

    // 同じフォルダの一時ファイルに書いてから a.md に置き換える。
    let temp = server.dir().join(".a.md.tmp");
    fs::write(&temp, "一\n変更済み\n三\n")?;
    fs::rename(&temp, &a)?;

    assert!(line_2_becomes(&client, &a, "変更済み").await?);
    let row = listed(&client, &window.label).await?;
    assert_eq!(row["path"], path_str(&a));
    assert_eq!(row["name"], "a.md");
    assert_eq!(row["documentId"], id);
    assert!(!observed.missing(&window.label));
    tokio::time::sleep(WATCH_STARTS).await;
    assert!(observed.followed().is_empty(), "置き換えは追いかけない");
    client.cancel().await?;
    server.stop().await
}
