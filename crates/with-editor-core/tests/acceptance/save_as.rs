//! 受け入れテスト: `docs/spec/files.md` の「別名で保存と複製」の本体の側（FILE-154〜FILE-157・FILE-159〜FILE-161・
//! FILE-163〜FILE-166）。
//!
//! 人間の文書のウィンドウの代わりに yrs の `Doc`（[`FakeWindow`]）を同期の窓口につなぐ（`files.rs`・`external.rs` と同じ
//! 読み替え）。メニューの「別名で保存…」（Cmd+Shift+S）の保存先の画面で決めたパスは `DocumentWindows::save_as` に、
//! 「複製…」の画面で決めたパスは `DocumentWindows::duplicate` に渡すことに読み替える。画面を出す前に送り切らせること
//! （`src-tauri/src/closing.rs` の `flush_then`）は、テストでは打った変更を正本に送り終えてから呼ぶことにする。
//! 「複製…」の名前の欄の既定は `files::copy_name`、新しいタブの置き場所は元の文書のタブを選んでから
//! `Tabs::place_in` に置くこと（`src-tauri/src/files.rs` の `duplicate` と同じ）に読み替える。題名は本体が知らせる保存の
//! 状態から `save::window_title` で作ったもの、タブの `●` は保存の状態の `dirty`、ダイアログは本体が作る [`Notice`] の
//! 値、帯は保存の状態とする。「別のプログラムが書き換える」はテストからファイルを書くこととする。
//!
//! 保存先の画面がシートで出ること・名前の欄と場所の既定が OS の画面に入ること・画面の取り消し（FILE-160）・
//! メニューの並びと押せるか（FILE-158・FILE-162・APP-071）・Cmd+Z（FILE-159 の人間の取り消し）は
//! `docs/manual-tests/files.md` の手順で確かめる。

use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use serde_json::{Value, json};
use with_editor_core::{
    files::{DuplicateError, Notice, SaveAsError, copy_name},
    save::{Checked, SaveStatus, Saved, window_title},
    sync::DocumentWindows,
    tabs::Tabs,
    text::Charset,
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

/// 本体が知らせた題名（ウィンドウのラベルごとの最後のもの）と保存の状態。
#[derive(Clone, Default)]
struct Observed {
    titles: Arc<Mutex<Vec<(String, String)>>>,
    statuses: Arc<Mutex<Vec<(String, SaveStatus)>>>,
}

impl Observed {
    fn windows(&self) -> DocumentWindows {
        let titles = self.titles.clone();
        let statuses = self.statuses.clone();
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

async fn list_documents(client: &Client) -> anyhow::Result<Value> {
    Ok(without_versions_and_selection(
        structured(&call(client, "list_documents", json!({})).await?)["documents"].clone(),
    ))
}

/// 文書 `label` の、MCP の `list_documents` の行。
async fn listed(client: &Client, label: &str) -> anyhow::Result<Value> {
    let documents = list_documents(client).await?;
    Ok(documents
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["documentId"] == label))
        .cloned()
        .unwrap_or(Value::Null))
}

#[tokio::test]
async fn file_154_save_as_moves_the_unsaved_document_to_the_new_path() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    fs::create_dir(server.dir().join("x"))?;
    fs::create_dir(server.dir().join("y"))?;
    let a = server.write("x/a.md", "一\n")?;
    let b = server.dir().join("y/b.md");
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    window.type_at_end(&windows, "追記")?;
    assert_eq!(observed.title(&window.label).as_deref(), Some("a.md ●"));

    let saved = windows.save_as(&server.registry, &window.label, &b)?;

    assert_eq!(saved, Saved::Written);
    assert_eq!(read(&b), "一\n追記");
    assert_eq!(read(&a), "一\n");
    assert_eq!(observed.title(&window.label).as_deref(), Some("b.md"));
    assert_eq!(
        list_documents(&client).await?,
        json!([{"documentId": "doc-1", "path": path_str(&fs::canonicalize(&b)?), "name": "b.md", "lineCount": 2, "kind": "text", "unsaved": false}])
    );
    let old = call(&client, "read_document", json!({"path": path_str(&a)})).await?;
    assert!(error_text(&old).starts_with("NOT_OPEN: "));

    // 監視の先が新しいパスに変わる。
    tokio::time::sleep(WATCH_STARTS).await;
    fs::write(&a, "元の外\n")?;
    tokio::time::sleep(QUIET).await;
    window.process(&windows)?;
    assert_eq!(window.content(), "一\n追記");
    fs::write(&b, "外\n")?;
    assert!(
        eventually(WITHIN, || {
            window.process(&windows).unwrap();
            window.content() == "外\n"
        })
        .await
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_155_choosing_an_open_document_shows_a_dialog_and_changes_nothing()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let b = server.write("b.md", "b\n")?;
    let windows = DocumentWindows::new().without_watching();
    let window = FakeWindow::open(&windows, &server, &a)?;
    FakeWindow::open(&windows, &server, &b)?;
    window.type_at_end(&windows, "x")?;

    let error = windows
        .save_as(&server.registry, &window.label, &b)
        .unwrap_err();

    assert!(matches!(error, SaveAsError::AlreadyOpen { .. }));
    assert_eq!(
        error.notice(),
        Some(Notice {
            title: "保存できません".into(),
            body: "すでに開いている文書です".into(),
        })
    );
    assert_eq!(read(&b), "b\n");
    assert_eq!(
        windows.document(&window.label).unwrap().path().unwrap(),
        fs::canonicalize(&a)?
    );
    assert!(windows.save_status(&window.label).unwrap().dirty);

    let error = windows
        .duplicate(&server.registry, &window.label, &b)
        .unwrap_err();

    assert!(matches!(error, DuplicateError::AlreadyOpen { .. }));
    assert_eq!(
        error.notice(),
        Notice {
            title: "作れません".into(),
            body: "すでに開いている文書です".into(),
        }
    );
    assert_eq!(read(&b), "b\n");
    assert_eq!(server.registry.list().len(), 2, "タブは増えない");
    server.stop().await
}

#[tokio::test]
async fn file_156_save_as_and_duplicate_keep_the_line_ending_bom_and_encoding() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.dir().join("a.md");
    fs::write(&a, b"\xEF\xBB\xBFa\r\nb\r\n")?;
    let c = server.dir().join("c.md");
    let windows = DocumentWindows::new().without_watching();
    let window = FakeWindow::open(&windows, &server, &a)?;

    windows.save_as(&server.registry, &window.label, &c)?;

    assert_eq!(fs::read(&c)?, b"\xEF\xBB\xBFa\r\nb\r\n");

    // Shift_JIS の文書（短い本文は推測では Shift_JIS にならないので、開き直して Shift_JIS にする）。
    let sjis = server.dir().join("sjis.txt");
    let bytes = b"\x93\xfa\x96\x7b\x8c\xea\n";
    fs::write(&sjis, bytes)?;
    let sjis_window = FakeWindow::open(&windows, &server, &sjis)?;
    windows.reopen(&sjis_window.label, Charset::SHIFT_JIS)?;
    let copy = server.dir().join(copy_name("sjis.txt"));
    assert_eq!(copy.file_name().unwrap(), "sjis のコピー.txt");

    let opened = windows
        .duplicate(&server.registry, &sjis_window.label, &copy)?
        .expect("複製した文書");

    assert_eq!(fs::read(&copy)?, bytes);
    assert_eq!(
        windows.save_status(&opened.label).unwrap().encoding,
        "Shift_JIS"
    );
    assert_eq!(opened.document.content(), "日本語\n");
    server.stop().await
}

#[tokio::test]
async fn file_157_duplicate_opens_the_current_text_right_of_the_original_tab() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let other = server.write("z.md", "z\n")?;
    let observed = Observed::default();
    let windows = observed.windows().without_watching();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let z = FakeWindow::open(&windows, &server, &other)?;
    let mut tabs = Tabs::new();
    tabs.place(&window.label);
    tabs.place(&z.label);
    let client = server.connect().await?;
    window.type_at_end(&windows, "追記")?;

    // 名前の欄の既定は `a のコピー.md`、場所は a.md のフォルダ（src-tauri/src/files.rs が今のファイルのフォルダを渡す）。
    let name = copy_name(&windows.document(&window.label).unwrap().name());
    assert_eq!(name, "a のコピー.md");
    let copy = a.parent().unwrap().join(&name);
    let opened = windows
        .duplicate(&server.registry, &window.label, &copy)?
        .expect("複製した文書");
    let owner = tabs.select(&window.label);
    tabs.place_in(owner.as_deref(), &opened.label);

    assert_eq!(read(&copy), "一\n追記");
    let tab_window = &tabs.windows()[0];
    assert_eq!(
        tab_window.tabs(),
        [window.label.clone(), opened.label.clone(), z.label.clone()]
    );
    assert_eq!(tab_window.selected(), Some(opened.label.as_str()));
    assert!(!windows.save_status(&opened.label).unwrap().dirty);
    assert!(windows.save_status(&window.label).unwrap().dirty);
    assert_eq!(observed.title(&window.label).as_deref(), Some("a.md ●"));
    assert_eq!(read(&a), "一\n");
    assert_ne!(opened.label, window.label);
    let row = listed(&client, &opened.label).await?;
    assert_eq!(row["name"], "a のコピー.md");
    assert_eq!(row["unsaved"], false);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_159_save_as_keeps_agent_edits_and_reverting_them_still_works() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let b = server.dir().join("b.md");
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

    windows.save_as(&server.registry, &window.label, &b)?;

    // 編集の一覧と強調（つなぎ直したウィンドウが受け取る記録も）は残る。
    assert_eq!(document.lock().agent_edits().len(), 1);
    let (records, _) = document.agent_edits_and_subscribe();
    assert_eq!(records.len(), 1);
    // その編集の「取り消す」で `エージェント` が消える。
    revert_in_window(&window, &windows, &payload)?;
    window.process(&windows)?;
    assert_eq!(window.content(), "一\n人間");
    client.cancel().await?;
    server.stop().await
}

#[cfg(unix)]
#[tokio::test]
async fn file_161_unwritable_folder_shows_the_banner_or_the_dialog_and_changes_nothing()
-> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let ro = server.dir().join("ro");
    fs::create_dir(&ro)?;
    fs::set_permissions(&ro, fs::Permissions::from_mode(0o555))?;
    if fs::write(ro.join(".probe"), "").is_ok() {
        // 権限を無視できる（root など）ときは確かめられない。
        return server.stop().await;
    }
    let observed = Observed::default();
    let windows = observed.windows().without_watching();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    window.type_at_end(&windows, "x")?;

    let error = windows
        .save_as(&server.registry, &window.label, ro.join("b.md"))
        .unwrap_err();

    assert!(matches!(error, SaveAsError::Save(_)));
    assert_eq!(error.notice(), None, "ダイアログではなく帯で知らせる");
    let status = windows.save_status(&window.label).unwrap();
    assert_eq!(
        status.error.as_deref(),
        Some("保存できません: 書き込みの権限がありません")
    );
    assert!(!ro.join("b.md").exists());
    assert_eq!(observed.title(&window.label).as_deref(), Some("a.md ●"));
    assert_eq!(
        listed(&client, &window.label).await?["path"],
        path_str(&fs::canonicalize(&a)?)
    );

    // 帯を消してから「複製…」を確かめる（保存で書けたら帯は消える）。
    windows.save(&window.label)?;
    window.type_at_end(&windows, "y")?;
    let error = windows
        .duplicate(&server.registry, &window.label, ro.join("b.md"))
        .unwrap_err();

    assert_eq!(
        error.notice(),
        Notice {
            title: "作れません".into(),
            body: "作れません: 書き込みの権限がありません".into(),
        }
    );
    assert_eq!(server.registry.list().len(), 1, "タブは開かない");
    assert!(!ro.join("b.md").exists());
    let status = windows.save_status(&window.label).unwrap();
    assert!(status.dirty, "● は残る");
    assert_eq!(status.error, None);
    fs::set_permissions(&ro, fs::Permissions::from_mode(0o755))?;
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_163_kind_follows_the_new_extension_and_copy_names_follow_finder() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.write("a.md", "x,y\n")?;
    let windows = DocumentWindows::new().without_watching();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;

    windows.save_as(&server.registry, &window.label, server.dir().join("b.csv"))?;

    assert_eq!(listed(&client, &window.label).await?["kind"], "table");

    assert_eq!(copy_name("data.tar.gz"), "data.tar のコピー.gz");
    let makefile = server.write("Makefile", "all:\n")?;
    let make = FakeWindow::open(&windows, &server, &makefile)?;
    let name = copy_name("Makefile");
    assert_eq!(name, "Makefile のコピー");
    let opened = windows
        .duplicate(&server.registry, &make.label, server.dir().join(&name))?
        .expect("複製した文書");
    assert_eq!(opened.document.name(), "Makefile のコピー");
    assert_eq!(read(&server.dir().join("Makefile のコピー")), "all:\n");
    assert!(!server.dir().join("Makefile のコピー.md").exists());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_164_replacing_an_unopened_file_and_an_existing_md_for_a_name_without_extension()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "本文\n")?;
    let c = server.write("c.md", "前の中身\n")?;
    let memo = server.write("memo.md", "メモ\n")?;
    let observed = Observed::default();
    let windows = observed.windows().without_watching();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let b = server.write("b.md", "b\n")?;
    let other = FakeWindow::open(&windows, &server, &b)?;

    // OS の置き換えの確かめで置き換えると決めた。
    windows.save_as(&server.registry, &window.label, &c)?;

    assert_eq!(read(&c), "本文\n");
    assert_eq!(observed.title(&window.label).as_deref(), Some("c.md"));

    let error = windows
        .save_as(&server.registry, &other.label, server.dir().join("memo"))
        .unwrap_err();

    assert_eq!(
        error.notice(),
        Some(Notice {
            title: "保存できません".into(),
            body: "memo.md は既にあります".into(),
        })
    );
    assert_eq!(read(&memo), "メモ\n");
    assert_eq!(
        windows.document(&other.label).unwrap().path().unwrap(),
        fs::canonicalize(&b)?
    );
    server.stop().await
}

#[tokio::test]
async fn file_165_save_as_from_the_menu_while_the_file_is_missing_works_like_the_banner()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    fs::create_dir(server.dir().join("x"))?;
    fs::create_dir(server.dir().join("y"))?;
    let a = server.write("x/a.md", "一\n")?;
    let b = server.dir().join("y/b.md");
    let observed = Observed::default();
    let windows = observed.windows().without_watching();
    let window = FakeWindow::open(&windows, &server, &a)?;
    fs::remove_file(&a)?;
    assert_eq!(windows.check_file(&window.label), Some(Checked::Missing));
    assert!(windows.save_status(&window.label).unwrap().missing);
    window.type_at_end(&windows, "二")?;

    windows.save_as(&server.registry, &window.label, &b)?;

    assert_eq!(read(&b), "一\n二");
    assert_eq!(observed.title(&window.label).as_deref(), Some("b.md"));
    assert!(!windows.save_status(&window.label).unwrap().missing);
    assert!(!a.exists());
    server.stop().await
}

#[tokio::test]
async fn file_166_save_as_with_the_external_change_banner_writes_without_asking()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n二\n三\n四\n五\n")?;
    let b = server.dir().join("b.md");
    let observed = Observed::default();
    let windows = observed.windows().without_watching();
    let window = FakeWindow::open(&windows, &server, &a)?;
    // 3 行目の末尾に `人間` と打つ（FILE-095）。
    window.send(&windows, &window.type_locally(5, "人間"))?;
    let theirs = "一\n二\n外の変更\n四\n五\n";
    fs::write(&a, theirs)?;
    assert_eq!(windows.check_file(&window.label), Some(Checked::Asked));
    assert!(windows.save_status(&window.label).unwrap().external_change);

    let saved = windows.save_as(&server.registry, &window.label, &b)?;

    assert_eq!(saved, Saved::Written, "上書きの確かめのシートは出ない");
    assert_eq!(read(&b), "一\n二\n三人間\n四\n五\n");
    let status = windows.save_status(&window.label).unwrap();
    assert!(!status.external_change);
    assert!(!status.dirty);
    assert_eq!(read(&a), theirs);
    server.stop().await
}

#[tokio::test]
async fn file_258_save_as_an_open_document_from_another_window_cannot_save() -> anyhow::Result<()> {
    // `a.md`・`b.md` を別々の文書のウィンドウに開き、`a.md` で「別名で保存…」に `b.md` を決める。シートで出ることは
    // `docs/manual-tests/files.md` の手順で確かめ、ここではダイアログの文と、何も変わらないことを見る。
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let b = server.write("b.md", "b\n")?;
    let windows = DocumentWindows::new().without_watching();
    let mut tabs = Tabs::new();
    let wa = FakeWindow::open(&windows, &server, &a)?;
    let wb = FakeWindow::open(&windows, &server, &b)?;
    tabs.place_in_new_window(&wa.label);
    tabs.place_in_new_window(&wb.label);
    assert_eq!(tabs.windows().len(), 2);

    let error = windows
        .save_as(&server.registry, &wa.label, &b)
        .unwrap_err();

    assert_eq!(
        error.notice(),
        Some(Notice::new("保存できません", "すでに開いている文書です"))
    );
    assert_eq!(read(&b), "b\n");
    assert_eq!(windows.document(&wb.label).unwrap().content(), "b\n");
    assert_eq!(
        windows.document(&wa.label).unwrap().path().unwrap(),
        fs::canonicalize(&a)?
    );
    server.stop().await
}
