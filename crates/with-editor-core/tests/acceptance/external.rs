//! 受け入れテスト: `docs/spec/files.md` の「外部の変更」「ファイルがなくなったとき」の本体の側。
//!
//! 人間の文書のウィンドウの代わりに yrs の `Doc`（[`FakeWindow`]）を同期の窓口につなぐ（`files.rs` と同じ読み替え）。
//! 「別のプログラムが書き換える」はテストからファイルを書くこと、「知らせが出る」は本体が取り込んだことを知らせること
//! （`DocumentWindows::with_imported_listener`）、「帯が出る」は本体が知らせる保存の状態（`missing`・`not_utf8`・
//! `error`）に読み替える。「Cmd+S」と帯の「元の場所に保存」は `DocumentWindows::save`、「別の場所に保存」で決めた
//! パスは `DocumentWindows::save_as` に渡すこと、「Cmd+W」は閉じる確かめを [`Closer`] で進めること、ダイアログは
//! 本体が作る値で確かめる。タブ・題名の `●` は保存の状態の `dirty` とする。
//!
//! 未保存の変更があるときの外部の変更と上書きの確かめ（FILE-075〜FILE-084）は、ファイルを監視せずに開き
//! （`DocumentWindows::without_watching`）、「監視の知らせが届く」を `DocumentWindows::check_file` を呼ぶことに、
//! 「知らせを読む前（200 ms でまとめている間）」を呼ぶ前に差し替えて、実時間で待たずに確かめる。「帯が出る」は保存の
//! 状態の `external_change`、帯の「ディスクの内容にする」「自分の内容を残す」は `DocumentWindows::use_disk`・
//! `keep_mine`、「シートが出る」は保存が `Saved::NeedsConfirmation` を返すこと（閉じるときは `Step::Overwrite`）、
//! シートの「上書き保存」は `DocumentWindows::overwrite` に読み替える。
//!
//! 画面の側（知らせが右下に出て 3 秒で消える FILE-042・帯とボタン・EDIT-005 の取り消し）は `e2e/` で、
//! OS の保存先の画面（FILE-049 の取り消し）と、ダイアログ・上書きの確かめのシートが OS の画面に出ることは
//! `docs/manual-tests/files.md` の手順で確かめる。

use std::{
    fs,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use serde_json::{Value, json};
use with_editor_core::{
    closing::{Answer, Step},
    files::{Notice, SaveAsError},
    save::{
        Checked, MISSING_MESSAGE, OverwriteAnswer, SaveStatus, Saved, overwrite_confirmation,
        window_title,
    },
    sync::DocumentWindows,
};

use crate::support::{
    Client, Closer, FakeWindow, TestServer, call, eventually, path_str, structured,
};

/// 外部の変更が文書に入るまでの長さ（SPEC の「2 秒以内」）。
const WITHIN: Duration = Duration::from_secs(2);

/// 「3 秒待っても」の長さ。
const QUIET: Duration = Duration::from_secs(3);

/// 監視が始まるまで待つ長さ（FSEvents は監視を始めてから少し遅れて知らせ始める）。
const WATCH_STARTS: Duration = Duration::from_millis(300);

/// 本体が知らせたことの記録: 題名の移り変わり・最後の保存の状態・取り込みの知らせの回数。
#[derive(Clone, Default)]
struct Observed {
    titles: Arc<Mutex<Vec<String>>>,
    status: Arc<Mutex<SaveStatus>>,
    imports: Arc<AtomicUsize>,
}

impl Observed {
    fn windows(&self) -> DocumentWindows {
        let titles = self.titles.clone();
        let last = self.status.clone();
        let imports = self.imports.clone();
        DocumentWindows::with_save_status_listener(Arc::new(
            move |_label: &str, name: &str, status: &SaveStatus| {
                titles
                    .lock()
                    .unwrap()
                    .push(window_title(name, status.dirty));
                *last.lock().unwrap() = status.clone();
            },
        ))
        .with_imported_listener(Arc::new(move |_label: &str| {
            imports.fetch_add(1, Ordering::SeqCst);
        }))
    }

    /// [`Self::windows`] と同じ。ただしファイルを監視しない（監視の知らせは `check_file` を呼ぶことにする）。
    fn unwatched_windows(&self) -> DocumentWindows {
        self.windows().without_watching()
    }

    fn title(&self) -> Option<String> {
        self.titles.lock().unwrap().last().cloned()
    }

    fn status(&self) -> SaveStatus {
        self.status.lock().unwrap().clone()
    }

    fn imports(&self) -> usize {
        self.imports.load(Ordering::SeqCst)
    }
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).expect("ファイルを読める")
}

/// 別のプログラムの書き方（同じフォルダの一時ファイルに書いてから置き換える）で書く。
fn replace_externally(path: &Path, content: &[u8]) -> anyhow::Result<()> {
    let temp = path.with_file_name(".external.tmp");
    fs::write(&temp, content)?;
    fs::rename(&temp, path)?;
    Ok(())
}

/// 「日本語」を Shift_JIS で書いたもの。
const SJIS: &[u8] = b"\x93\xfa\x96\x7b\x8c\xea\n";

async fn read_document(client: &Client, path: &Path) -> anyhow::Result<Value> {
    Ok(structured(
        &call(client, "read_document", json!({"path": path_str(path)})).await?,
    ))
}

async fn list_documents(client: &Client) -> anyhow::Result<Value> {
    Ok(structured(&call(client, "list_documents", json!({})).await?)["documents"].clone())
}

/// ファイルがなくなったことを本体が知るまで待つ。
async fn wait_missing(observed: &Observed) -> bool {
    eventually(WITHIN, || observed.status().missing).await
}

#[tokio::test]
async fn file_007_external_rewrite_of_line_2_is_imported_and_notified() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n二\n三\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    tokio::time::sleep(WATCH_STARTS).await;

    fs::write(&a, "一\n変更済み\n三\n")?;

    assert!(
        eventually(WITHIN, || {
            window.process(&windows).unwrap();
            window.content() == "一\n変更済み\n三\n"
        })
        .await
    );
    assert_eq!(observed.imports(), 1);
    server.stop().await
}

#[tokio::test]
async fn file_070_external_change_without_unsaved_changes_leaves_no_mark() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n二\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    tokio::time::sleep(WATCH_STARTS).await;

    fs::write(&a, "一\n変更済み\n")?;

    assert!(eventually(WITHIN, || observed.imports() == 1).await);
    window.process(&windows)?;
    assert_eq!(window.content(), "一\n変更済み\n");
    assert!(!windows.save_status(&window.label).unwrap().dirty);
    assert!(
        observed.titles.lock().unwrap().iter().all(|t| t == "a.md"),
        "題名に ● が出ない: {:?}",
        observed.titles.lock().unwrap()
    );
    let mut closer = Closer::new(&windows, &server.registry, &[&window.label]);
    assert_eq!(closer.next(), Step::Close, "ダイアログを出さずに閉じる");
    server.stop().await
}

#[tokio::test]
async fn file_009_own_cmd_s_is_not_imported() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    tokio::time::sleep(WATCH_STARTS).await;

    window.type_at_end(&windows, "追記")?;
    windows.save(&window.label)?;
    assert_eq!(read(&a), "一\n追記");
    // 書いたことによるファイルの変化を知り、読んで確かめるまで待つ。
    tokio::time::sleep(Duration::from_millis(600)).await;

    assert_eq!(observed.imports(), 0);
    window.process(&windows)?;
    assert_eq!(window.content(), "一\n追記");
    assert_eq!(
        windows.document(&window.label).unwrap().content(),
        "一\n追記"
    );
    server.stop().await
}

#[tokio::test]
async fn file_010_deleted_file_is_not_created_until_save_in_place() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    tokio::time::sleep(WATCH_STARTS).await;

    fs::remove_file(&a)?;
    assert!(wait_missing(&observed).await);
    window.type_at_end(&windows, "追記")?;
    tokio::time::sleep(WITHIN).await;
    assert!(!a.exists());

    windows.save(&window.label)?;

    assert_eq!(read(&a), "一\n追記");
    assert!(!observed.status().missing);
    server.stop().await
}

#[tokio::test]
async fn file_041_replacing_through_a_temp_file_is_imported_within_2_seconds() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n二\n三\n")?;
    let windows = Observed::default().windows();
    FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    tokio::time::sleep(WATCH_STARTS).await;

    replace_externally(&a, "一\n変更済み\n三\n".as_bytes())?;

    let deadline = tokio::time::Instant::now() + WITHIN;
    loop {
        let content = read_document(&client, &a).await?["content"].clone();
        if content == "1\t一\n2\t変更済み\n3\t三" {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "{content}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_043_shift_jis_content_is_not_imported_nor_overwritten() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "本文\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    tokio::time::sleep(WATCH_STARTS).await;

    fs::write(&a, SJIS)?;

    assert!(eventually(WITHIN, || observed.status().not_utf8).await);
    assert_eq!(observed.imports(), 0);
    tokio::time::sleep(WITHIN).await;
    assert_eq!(fs::read(&a)?, SJIS);
    assert_eq!(observed.imports(), 0);
    assert!(observed.status().not_utf8);
    window.process(&windows)?;
    assert_eq!(window.content(), "本文\n");
    server.stop().await
}

#[tokio::test]
async fn file_071_typing_after_shift_jis_keeps_the_file_until_cmd_s() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "本文\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    tokio::time::sleep(WATCH_STARTS).await;
    fs::write(&a, SJIS)?;
    assert!(eventually(WITHIN, || observed.status().not_utf8).await);

    window.type_at_end(&windows, "字")?;
    tokio::time::sleep(QUIET).await;
    assert_eq!(fs::read(&a)?, SJIS);

    windows.save(&window.label)?;

    assert_eq!(read_utf8(&a).as_deref(), Some("本文\n字"));
    assert!(!observed.status().not_utf8);
    server.stop().await
}

/// UTF-8 として読めればその内容。
fn read_utf8(path: &Path) -> Option<String> {
    String::from_utf8(fs::read(path).ok()?).ok()
}

#[tokio::test]
async fn file_046_agent_reads_and_writes_while_missing_and_title_keeps_dirty_mark()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    tokio::time::sleep(WATCH_STARTS).await;
    fs::remove_file(&a)?;
    assert!(wait_missing(&observed).await);

    let read = read_document(&client, &a).await?;
    let inserted = call(
        &client,
        "insert_text",
        json!({"path": path_str(&a), "after": "一\n", "text": "二\n"}),
    )
    .await?;

    assert_eq!(read["content"], "1\t一");
    structured(&inserted);
    assert!(eventually(WITHIN, || observed.title().as_deref() == Some("a.md ●")).await);
    assert!(observed.status().missing);
    tokio::time::sleep(WITHIN).await;
    assert_eq!(observed.title().as_deref(), Some("a.md ●"));
    assert!(!a.exists());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_047_save_in_place_without_the_folder_shows_both_banners() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    fs::create_dir(server.dir().join("x"))?;
    let a = server.write("x/a.md", "一\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    tokio::time::sleep(WATCH_STARTS).await;
    fs::remove_dir_all(server.dir().join("x"))?;
    assert!(wait_missing(&observed).await);

    let error = windows.save(&window.label).unwrap_err();

    let status = observed.status();
    assert!(status.missing);
    assert_eq!(status.error, Some(error.message()));
    assert!(error.message().starts_with("保存できません: "), "{error}");
    server.stop().await
}

#[tokio::test]
async fn file_072_save_as_moves_the_document_and_later_edits_wait_for_cmd_s() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    fs::create_dir(server.dir().join("x"))?;
    fs::create_dir(server.dir().join("y"))?;
    let a = server.write("x/a.md", "一\n")?;
    let b = server.dir().join("y/b.md");
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    tokio::time::sleep(WATCH_STARTS).await;
    fs::remove_file(&a)?;
    assert!(wait_missing(&observed).await);
    window.type_at_end(&windows, "二\n")?;

    windows.save_as(&server.registry, &window.label, &b)?;

    assert_eq!(read(&b), "一\n二\n");
    assert_eq!(observed.title().as_deref(), Some("b.md"));
    assert_eq!(
        list_documents(&client).await?,
        json!([{"path": path_str(&b), "name": "b.md", "lineCount": 2, "kind": "text", "unsaved": false}])
    );
    assert_eq!(observed.status(), SaveStatus::default());
    let old = call(&client, "read_document", json!({"path": path_str(&a)})).await?;
    assert_eq!(old.is_error, Some(true));

    window.type_at_end(&windows, "三\n")?;
    tokio::time::sleep(QUIET).await;
    assert_eq!(read(&b), "一\n二\n");
    windows.save(&window.label)?;
    assert_eq!(read(&b), "一\n二\n三\n");
    assert!(!a.exists());

    tokio::time::sleep(WATCH_STARTS).await;
    replace_externally(&b, "外\n".as_bytes())?;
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
async fn file_050_save_as_an_open_document_shows_a_dialog_and_changes_nothing() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let b = server.write("b.md", "b\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    FakeWindow::open(&windows, &server, &b)?;
    tokio::time::sleep(WATCH_STARTS).await;
    fs::remove_file(&a)?;
    assert!(
        eventually(WITHIN, || windows
            .save_status(&window.label)
            .unwrap()
            .missing)
        .await
    );

    let error = windows
        .save_as(&server.registry, &window.label, &b)
        .unwrap_err();

    assert!(matches!(error, SaveAsError::AlreadyOpen { .. }));
    assert_eq!(
        error.notice(),
        Some(Notice {
            title: "保存できません",
            body: "すでに開いている文書です".into(),
        })
    );
    assert_eq!(read(&b), "b\n");
    assert_eq!(windows.document(&window.label).unwrap().path(), a);
    assert!(windows.save_status(&window.label).unwrap().missing);
    server.stop().await
}

#[tokio::test]
async fn file_073_recreated_file_is_imported_and_later_edits_wait_for_cmd_s() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    tokio::time::sleep(WATCH_STARTS).await;
    fs::remove_file(&a)?;
    assert!(wait_missing(&observed).await);

    fs::write(&a, "作り直した\n")?;

    assert!(
        eventually(WITHIN, || {
            window.process(&windows).unwrap();
            window.content() == "作り直した\n"
        })
        .await
    );
    assert!(eventually(WITHIN, || !observed.status().missing).await);
    window.type_at_end(&windows, "追記")?;
    tokio::time::sleep(QUIET).await;
    assert_eq!(read(&a), "作り直した\n");
    windows.save(&window.label)?;
    assert_eq!(read(&a), "作り直した\n追記");
    server.stop().await
}

#[tokio::test]
async fn file_091_recreated_file_diff_is_an_external_agent_edit() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n二\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    tokio::time::sleep(WATCH_STARTS).await;
    fs::remove_file(&a)?;
    assert!(wait_missing(&observed).await);

    fs::write(&a, "一\n作り直した\n")?;

    assert!(
        eventually(WITHIN, || {
            window.process(&windows).unwrap();
            window.content() == "一\n作り直した\n"
        })
        .await
    );
    {
        let document = server.registry.find(&a).unwrap();
        let state = document.lock();
        let [edit] = state.agent_edits() else {
            panic!("アプリの外の編集が 1 件: {:?}", state.agent_edits());
        };
        assert_eq!(edit.editor.name, "アプリの外");
        assert_eq!(edit.editor.session_id, None);
        assert_eq!(edit.tool.as_str(), "ファイルの変更");
        assert_eq!(edit.inserted, "作り直した");
        assert!(edit.id.starts_with("ext-"));
    }
    server.stop().await
}

#[tokio::test]
async fn file_052_closing_while_missing_asks_and_closes_without_creating() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    tokio::time::sleep(WATCH_STARTS).await;
    fs::remove_file(&a)?;
    assert!(wait_missing(&observed).await);

    // Cmd+W: 確かめのダイアログに数えず、書かずに、閉じられないときのダイアログを出す。
    window.type_at_end(&windows, "追記")?;
    let mut closer = Closer::new(&windows, &server.registry, &[&window.label]);
    let Step::CannotClose { dialog, .. } = closer.next() else {
        panic!("閉じられないときのダイアログが出る");
    };
    assert_eq!(
        (
            dialog.title,
            dialog.body.as_str(),
            dialog.discard,
            dialog.cancel
        ),
        (
            "閉じられません",
            MISSING_MESSAGE,
            "保存せずに閉じる",
            "キャンセル"
        )
    );
    // キャンセル: 閉じない。
    closer.cannot_close(false);
    assert_eq!(closer.next(), Step::Cancelled);
    assert!(observed.status().missing);
    assert_eq!(list_documents(&client).await?.as_array().unwrap().len(), 1);

    // もう一度 Cmd+W から「保存せずに閉じる」。
    let mut closer = Closer::new(&windows, &server.registry, &[&window.label]);
    assert!(matches!(closer.next(), Step::CannotClose { .. }));
    closer.cannot_close(true);
    assert_eq!(closer.next(), Step::Close);

    assert!(!a.exists());
    assert_eq!(list_documents(&client).await?, json!([]));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_053_changes_after_closing_are_ignored() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    tokio::time::sleep(WATCH_STARTS).await;
    assert_eq!(
        Closer::new(&windows, &server.registry, &[&window.label]).next(),
        Step::Close
    );

    fs::write(&a, "閉じたあとの変更\n")?;
    tokio::time::sleep(WITHIN).await;

    assert_eq!(observed.imports(), 0);
    assert!(windows.is_empty());
    assert_eq!(list_documents(&client).await?, json!([]));
    client.cancel().await?;
    server.stop().await
}

// ---- 未保存の変更があるときの外部の変更と上書きの確かめ（FILE-075〜FILE-084） ----

/// 1 行目が空の 3 行の文書。人間が 1 行目に `人間` と打つ。
const ORIGINAL: &str = "\n二\n三\n";
/// 人間が打ったあとの文書。
const MINE: &str = "人間\n二\n三\n";
/// 別のプログラムが 3 行目を書き換えた内容。
const THEIRS: &str = "\n二\n外の変更\n";

/// 未保存の変更がある文書で外部の変更の帯が出ている状態（FILE-075）。
struct Asking {
    server: TestServer,
    path: std::path::PathBuf,
    observed: Observed,
    windows: DocumentWindows,
    window: FakeWindow,
}

impl Asking {
    /// `a.md` の 1 行目に `人間` と打つ。まだ別のプログラムは書き換えていない。
    async fn typed() -> anyhow::Result<Self> {
        let server = TestServer::start().await?;
        let path = server.write("a.md", ORIGINAL)?;
        let observed = Observed::default();
        let windows = observed.unwatched_windows();
        let window = FakeWindow::open(&windows, &server, &path)?;
        window.send(&windows, &window.type_locally(0, "人間"))?;
        Ok(Self {
            server,
            path,
            observed,
            windows,
            window,
        })
    }

    /// [`Self::typed`] のあと、別のプログラムが 3 行目を書き換え、監視の知らせが届く。
    async fn start() -> anyhow::Result<Self> {
        let asking = Self::typed().await?;
        fs::write(&asking.path, THEIRS)?;
        assert_eq!(
            asking.windows.check_file(&asking.window.label),
            Some(Checked::Asked)
        );
        Ok(asking)
    }

    fn label(&self) -> &str {
        &self.window.label
    }

    fn content(&self) -> String {
        self.window.process(&self.windows).unwrap();
        self.window.content()
    }

    /// 帯（外部の変更の帯）と `●` が出ている。
    fn assert_asking(&self) {
        let status = self.observed.status();
        assert!(status.external_change, "帯が出る: {status:?}");
        assert!(status.dirty, "● が出る");
        assert_eq!(self.observed.title().as_deref(), Some("a.md ●"));
    }
}

#[tokio::test]
async fn file_075_external_change_while_unsaved_shows_the_banner_and_keeps_the_document()
-> anyhow::Result<()> {
    let asking = Asking::start().await?;

    asking.assert_asking();
    assert_eq!(
        asking.content(),
        MINE,
        "1 行目は 人間 のまま、3 行目は元のまま"
    );
    assert_eq!(asking.observed.imports(), 0, "取り込みの知らせは出ない");
    assert_eq!(read(&asking.path), THEIRS);
    asking.server.stop().await
}

#[tokio::test]
async fn file_076_use_disk_makes_the_document_the_file_and_clears_banner_and_mark()
-> anyhow::Result<()> {
    let asking = Asking::start().await?;
    let modified = fs::metadata(&asking.path)?.modified()?;

    asking.windows.use_disk(asking.label());

    assert_eq!(asking.content(), THEIRS);
    assert_eq!(asking.observed.status(), SaveStatus::default());
    assert_eq!(asking.observed.title().as_deref(), Some("a.md"));
    assert_eq!(read(&asking.path), THEIRS);
    assert_eq!(fs::metadata(&asking.path)?.modified()?, modified);
    assert_eq!(asking.observed.imports(), 0);
    asking.server.stop().await
}

#[tokio::test]
async fn file_092_use_disk_does_not_add_agent_edits() -> anyhow::Result<()> {
    let asking = Asking::start().await?;
    let document = asking.server.registry.find(&asking.path).unwrap();
    let before = document.lock().agent_edits().len();

    asking.windows.use_disk(asking.label());

    assert_eq!(asking.content(), THEIRS);
    assert_eq!(document.lock().agent_edits().len(), before);
    asking.server.stop().await
}

#[tokio::test]
async fn file_077_keep_mine_clears_the_banner_and_cmd_s_writes_without_the_sheet()
-> anyhow::Result<()> {
    let asking = Asking::start().await?;

    asking.windows.keep_mine(asking.label());

    let status = asking.observed.status();
    assert!(!status.external_change, "帯が消える");
    assert!(status.dirty, "● が残る");
    assert_eq!(asking.content(), MINE);
    // Cmd+S: シートは出ずに書く。
    assert_eq!(asking.windows.save(asking.label())?, Saved::Written);
    assert_eq!(read(&asking.path), MINE);
    assert_eq!(asking.observed.status(), SaveStatus::default());
    asking.server.stop().await
}

#[tokio::test]
async fn file_078_cmd_s_while_the_banner_is_shown_asks_and_cancel_or_overwrite()
-> anyhow::Result<()> {
    let asking = Asking::start().await?;

    assert_eq!(
        asking.windows.save(asking.label())?,
        Saved::NeedsConfirmation
    );
    let dialog = overwrite_confirmation(&asking.windows.document(asking.label()).unwrap().name());
    assert_eq!(dialog.title, "“a.md” はアプリの外で変更されています");
    assert_eq!(
        dialog.body,
        "最後に読み込んでから、別のプログラムがこのファイルを変更しました。上書きすると、その変更は失われます。"
    );
    assert_eq!(
        (dialog.cancel, dialog.overwrite, dialog.use_disk),
        ("キャンセル", "上書き保存", "ディスクの内容にする")
    );
    // キャンセル: 何も書かず、帯と ● が残る。
    assert_eq!(read(&asking.path), THEIRS);
    asking.assert_asking();

    // もう一度 Cmd+S から「上書き保存」。
    assert_eq!(
        asking.windows.save(asking.label())?,
        Saved::NeedsConfirmation
    );
    asking.windows.overwrite(asking.label())?;

    assert_eq!(read(&asking.path), MINE);
    assert_eq!(asking.observed.status(), SaveStatus::default());
    assert_eq!(asking.observed.title().as_deref(), Some("a.md"));
    asking.server.stop().await
}

#[tokio::test]
async fn file_079_cmd_s_before_the_watch_notice_is_read_asks_the_same_sheet() -> anyhow::Result<()>
{
    let asking = Asking::typed().await?;
    fs::write(&asking.path, THEIRS)?;
    // 監視の知らせはまだ読んでいない（200 ms でまとめている間）。

    assert_eq!(
        asking.windows.save(asking.label())?,
        Saved::NeedsConfirmation
    );

    assert_eq!(read(&asking.path), THEIRS, "答えるまでファイルは変わらない");
    assert_eq!(asking.content(), MINE);
    assert_eq!(asking.observed.imports(), 0);
    // そのあと知らせが届いても、ファイルは変わらない。
    asking.windows.check_file(asking.label());
    assert_eq!(read(&asking.path), THEIRS);
    asking.assert_asking();
    asking.server.stop().await
}

#[tokio::test]
async fn file_080_file_back_to_the_original_clears_the_banner_and_keeps_the_mark()
-> anyhow::Result<()> {
    let asking = Asking::start().await?;

    fs::write(&asking.path, ORIGINAL)?;
    asking.windows.check_file(asking.label());

    let status = asking.observed.status();
    assert!(!status.external_change, "帯が消える");
    assert!(status.dirty, "● は残る");
    assert_eq!(asking.content(), MINE);
    asking.server.stop().await
}

#[tokio::test]
async fn file_081_file_rewritten_to_the_current_text_clears_the_mark_without_banner_or_notice()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let observed = Observed::default();
    let windows = observed.unwatched_windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    window.type_at_end(&windows, "x")?;
    assert_eq!(observed.title().as_deref(), Some("a.md ●"));

    fs::write(&a, "一\nx")?;
    windows.check_file(&window.label);

    assert_eq!(observed.status(), SaveStatus::default());
    assert_eq!(observed.title().as_deref(), Some("a.md"));
    assert_eq!(observed.imports(), 0);
    window.process(&windows)?;
    assert_eq!(window.content(), "一\nx");
    server.stop().await
}

#[tokio::test]
async fn file_082_agent_replace_text_succeeds_while_the_banner_is_shown() -> anyhow::Result<()> {
    let asking = Asking::start().await?;
    let client = asking.server.connect().await?;

    let replaced = call(
        &client,
        "replace_text",
        json!({"path": path_str(&asking.path), "oldText": "二", "newText": "エージェント"}),
    )
    .await?;
    structured(&replaced);

    let read = read_document(&client, &asking.path).await?;
    assert_eq!(read["content"], "1\t人間\n2\tエージェント\n3\t三");
    assert!(asking.observed.status().external_change, "帯は残る");
    client.cancel().await?;
    asking.server.stop().await
}

#[tokio::test]
async fn file_083_closing_with_save_while_the_banner_is_shown_asks_the_sheet() -> anyhow::Result<()>
{
    let asking = Asking::start().await?;
    let label = asking.label().to_owned();

    // Cmd+W から「保存」: シートが出る。「キャンセル」でタブは閉じない。
    let mut closer = Closer::new(&asking.windows, &asking.server.registry, &[&label]);
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::Save);
    assert_eq!(
        closer.next(),
        Step::Overwrite {
            document: label.clone(),
            dialog: overwrite_confirmation("a.md"),
        }
    );
    closer.overwrite(OverwriteAnswer::Cancel);
    assert_eq!(closer.next(), Step::Cancelled);
    assert!(asking.windows.document(&label).is_some(), "タブは閉じない");
    assert_eq!(read(&asking.path), THEIRS);

    // もう一度 Cmd+W から「保存」・「上書き保存」: 書いてから閉じる。
    let mut closer = Closer::new(&asking.windows, &asking.server.registry, &[&label]);
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::Save);
    assert!(matches!(closer.next(), Step::Overwrite { .. }));
    closer.overwrite(OverwriteAnswer::Overwrite);
    assert_eq!(read(&asking.path), MINE);
    assert_eq!(closer.next(), Step::Close);
    assert!(asking.windows.document(&label).is_none(), "タブが閉じる");
    asking.server.stop().await
}

#[tokio::test]
async fn file_084_cmd_s_of_a_clean_document_before_the_watch_notice_imports_without_the_sheet()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", ORIGINAL)?;
    let observed = Observed::default();
    let windows = observed.unwatched_windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    fs::write(&a, THEIRS)?;
    // 監視の知らせはまだ読んでいない（200 ms でまとめている間）。

    assert_eq!(
        windows.save(&window.label)?,
        Saved::Written,
        "シートは出ない"
    );

    window.process(&windows)?;
    assert_eq!(window.content(), THEIRS, "文書が別のプログラムの内容になる");
    assert_eq!(observed.imports(), 1, "取り込みの知らせが出る");
    assert_eq!(read(&a), THEIRS);
    assert_eq!(observed.status(), SaveStatus::default(), "● は出ない");
    assert_ne!(observed.title().as_deref(), Some("a.md ●"));
    server.stop().await
}

/// FILE-075・FILE-080 を、`check_file` に差し替えずに本当の監視の知らせで確かめる（監視から帯までの道筋）。
#[tokio::test]
async fn file_075_file_080_watched_external_change_while_unsaved_asks_within_2_seconds()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", ORIGINAL)?;
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    window.send(&windows, &window.type_locally(0, "人間"))?;
    tokio::time::sleep(WATCH_STARTS).await;

    // FILE-075: 2 秒以内に帯が出て、文書は変わらず、取り込みの知らせは出ない。
    replace_externally(&a, THEIRS.as_bytes())?;
    assert!(
        eventually(WITHIN, || observed.status().external_change).await,
        "帯が出る: {:?}",
        observed.status()
    );
    assert!(observed.status().dirty, "● が出る");
    window.process(&windows)?;
    assert_eq!(window.content(), MINE);
    assert_eq!(observed.imports(), 0);
    assert_eq!(read(&a), THEIRS);

    // FILE-080: 元の内容に戻すと、2 秒以内に帯が消え、文書は変わらず ● は残る。
    replace_externally(&a, ORIGINAL.as_bytes())?;
    assert!(
        eventually(WITHIN, || !observed.status().external_change).await,
        "帯が消える: {:?}",
        observed.status()
    );
    assert!(observed.status().dirty, "● は残る");
    window.process(&windows)?;
    assert_eq!(window.content(), MINE);
    assert_eq!(observed.imports(), 0);
    server.stop().await
}
