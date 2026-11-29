//! 受け入れテスト: `docs/spec/files.md` の「外部の変更」「ファイルがなくなったとき」の本体の側。
//!
//! 人間の文書のウィンドウの代わりに yrs の `Doc`（[`FakeWindow`]）を同期の窓口につなぐ（`files.rs` と同じ読み替え）。
//! 「別のプログラムが書き換える」はテストからファイルを書くこと、「知らせが出る」は本体が取り込んだことを知らせること
//! （`DocumentWindows::with_imported_listener`）、「帯が出る」は本体が知らせる保存の状態（`missing`・`invalid_encoding`・
//! `not_text`・`error`）に読み替える。「Cmd+S」と帯の「元の場所に保存」は `DocumentWindows::save`、「別の場所に保存」で決めた
//! パスは `DocumentWindows::save_as` に渡すこと、「Cmd+W」は閉じる確かめを [`Closer`] で進めること、ダイアログは
//! 本体が作る値で確かめる。タブ・題名の `●` は保存の状態の `dirty` とする。
//!
//! 未保存の変更があるときの外部の変更と上書きの確かめ（FILE-079・FILE-081・FILE-084・FILE-092〜FILE-103）は、ファイルを監視せずに開き
//! （`DocumentWindows::without_watching`）、「監視の知らせが届く」を `DocumentWindows::check_file` を呼ぶことに、
//! 「知らせを読む前（200 ms でまとめている間）」を呼ぶ前に差し替えて、実時間で待たずに確かめる。「帯が出る」は保存の
//! 状態の `external_change`、帯の「ディスクの内容にする」「自分の内容を残す」は `DocumentWindows::use_disk`・
//! `keep_mine`、「シートが出る」は保存が `Saved::NeedsConfirmation` を返すこと（閉じるときは `Step::Overwrite`）、
//! シートの「上書き保存」「キャンセル」は `DocumentWindows::overwrite`・`cancel_overwrite` に読み替える。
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
        Checked, MISSING_MESSAGE, OverwriteAnswer, SaveStatus, Saved, invalid_encoding_message,
        overwrite_confirmation, window_title,
    },
    sync::DocumentWindows,
};

use crate::support::{
    Client, Closer, FakeWindow, TestServer, call, eventually, path_str, structured,
    without_versions_and_selection,
};

/// UTF-8 の文書で、文字コードとして正しくない内容の帯の文言。
const UTF8_INVALID: &str =
    "アプリの外で UTF-8 として正しくない内容に変わったため、取り込みませんでした";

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
    Ok(without_versions_and_selection(
        structured(&call(client, "list_documents", json!({})).await?)["documents"].clone(),
    ))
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

    assert!(eventually(WITHIN, || observed.status().invalid_encoding.is_some()).await);
    assert_eq!(
        observed
            .status()
            .invalid_encoding
            .as_deref()
            .map(invalid_encoding_message),
        Some(UTF8_INVALID.to_owned())
    );
    assert_eq!(observed.imports(), 0);
    tokio::time::sleep(WITHIN).await;
    assert_eq!(fs::read(&a)?, SJIS);
    assert_eq!(observed.imports(), 0);
    assert!(observed.status().invalid_encoding.is_some());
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
    assert!(eventually(WITHIN, || observed.status().invalid_encoding.is_some()).await);

    window.type_at_end(&windows, "字")?;
    tokio::time::sleep(QUIET).await;
    assert_eq!(fs::read(&a)?, SJIS);

    windows.save(&window.label)?;

    assert_eq!(read_utf8(&a).as_deref(), Some("本文\n字"));
    assert!(!observed.status().invalid_encoding.is_some());
    server.stop().await
}

/// PNG の画像の中身（シグネチャと IHDR の長さ。`00` を含む）。
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0";

/// 文書のエージェントの編集の記録（アプリの外の編集を含む）の件数。
fn agent_edit_count(windows: &DocumentWindows, label: &str) -> usize {
    windows
        .document(label)
        .expect("文書")
        .agent_edits_and_subscribe()
        .0
        .len()
}

/// `a.md`（`本文\n`）をファイルを監視せずに開き、別のプログラムが PNG の中身に書き換えて監視の知らせが届き、
/// テキストでない内容の帯が出た状態（FILE-127 の途中まで）。監視の知らせは `check_file` を呼ぶことにして、実時間で
/// 待たない（監視から 2 秒以内に帯が出ることは [`file_127_file_130_watched_binary_content_shows_the_banner_within_2_seconds`]）。
async fn rewritten_to_png() -> anyhow::Result<(
    TestServer,
    std::path::PathBuf,
    Observed,
    DocumentWindows,
    FakeWindow,
)> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "本文\n")?;
    let observed = Observed::default();
    let windows = observed.unwatched_windows();
    let window = FakeWindow::open(&windows, &server, &a)?;

    replace_externally(&a, PNG)?;

    assert_eq!(windows.check_file(&window.label), Some(Checked::NotText));
    assert!(observed.status().not_text, "{:?}", observed.status());
    Ok((server, a, observed, windows, window))
}

#[tokio::test]
async fn file_127_binary_content_is_not_imported_nor_overwritten_and_text_again_clears_the_banner()
-> anyhow::Result<()> {
    let (server, a, observed, windows, window) = rewritten_to_png().await?;

    let status = observed.status();
    assert_eq!(
        status.invalid_encoding, None,
        "文字コードとして正しくない内容の帯は出ない: {status:?}"
    );
    assert!(!status.dirty, "{status:?}");
    assert_eq!(observed.imports(), 0, "取り込みの知らせは出ない");
    assert_eq!(agent_edit_count(&windows, &window.label), 0);
    window.process(&windows)?;
    assert_eq!(window.content(), "本文\n");
    // そのあと（2 秒たって監視の知らせがまた届いても）アプリは上書きせず、ファイルは PNG のまま。
    assert_eq!(windows.check_file(&window.label), Some(Checked::NotText));
    assert_eq!(fs::read(&a)?, PNG);
    assert!(observed.status().not_text);
    assert_eq!(observed.imports(), 0);

    // 別のプログラムが元のテキストに戻すと、帯が消え、文書は変わらない。
    replace_externally(&a, "本文\n".as_bytes())?;
    windows.check_file(&window.label);

    let status = observed.status();
    assert!(!status.not_text, "帯が消える: {status:?}");
    assert!(
        status.invalid_encoding.is_none() && !status.external_change && !status.dirty,
        "{status:?}"
    );
    window.process(&windows)?;
    assert_eq!(window.content(), "本文\n");
    assert_eq!(observed.imports(), 0);
    assert_eq!(agent_edit_count(&windows, &window.label), 0);
    assert_eq!(read(&a), "本文\n");
    server.stop().await
}

#[tokio::test]
async fn file_128_typing_and_cmd_s_while_binary_writes_the_app_content() -> anyhow::Result<()> {
    let (server, a, observed, windows, window) = rewritten_to_png().await?;

    window.type_at_end(&windows, "字")?;
    assert_eq!(fs::read(&a)?, PNG, "打っただけでは書かない");
    windows.save(&window.label)?;

    assert_eq!(read_utf8(&a).as_deref(), Some("本文\n字"));
    let status = observed.status();
    assert!(!status.not_text, "帯が消える: {status:?}");
    assert!(!status.dirty, "{status:?}");
    server.stop().await
}

#[tokio::test]
async fn file_129_shift_jis_after_binary_shows_only_the_invalid_encoding_banner()
-> anyhow::Result<()> {
    let (server, a, observed, windows, window) = rewritten_to_png().await?;

    replace_externally(&a, SJIS)?;

    assert_eq!(
        windows.check_file(&window.label),
        Some(Checked::InvalidEncoding)
    );
    let status = observed.status();
    assert_eq!(
        status
            .invalid_encoding
            .as_deref()
            .map(invalid_encoding_message),
        Some(UTF8_INVALID.to_owned()),
        "文字コードとして正しくない内容の帯が出る: {status:?}"
    );
    assert!(
        !status.not_text,
        "テキストでない内容の帯は消える: {status:?}"
    );
    window.process(&windows)?;
    assert_eq!(window.content(), "本文\n");
    assert_eq!(fs::read(&a)?, SJIS);
    server.stop().await
}

#[tokio::test]
async fn file_130_file_back_as_binary_clears_missing_and_shows_the_not_text_banner()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "本文\n")?;
    let observed = Observed::default();
    let windows = observed.unwatched_windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    fs::remove_file(&a)?;
    assert_eq!(windows.check_file(&window.label), Some(Checked::Missing));
    assert!(observed.status().missing);

    fs::write(&a, PNG)?;

    assert_eq!(windows.check_file(&window.label), Some(Checked::NotText));
    let status = observed.status();
    assert!(status.not_text, "テキストでない内容の帯が出る: {status:?}");
    assert!(
        !status.missing,
        "ファイルが見つかりません の帯が消える: {status:?}"
    );
    window.process(&windows)?;
    assert_eq!(window.content(), "本文\n");
    assert_eq!(observed.imports(), 0);
    assert_eq!(fs::read(&a)?, PNG);
    server.stop().await
}

/// FILE-127・FILE-130 を、`check_file` に差し替えずに本当の監視の知らせで確かめる（監視から帯までの道筋）。
/// 待つのは帯が出る・消えるまで（条件で待つ）。
#[tokio::test]
async fn file_127_file_130_watched_binary_content_shows_the_banner_within_2_seconds()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "本文\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    tokio::time::sleep(WATCH_STARTS).await;

    // FILE-127: 2 秒以内にテキストでない内容の帯が出て、文書は変わらない。
    replace_externally(&a, PNG)?;
    assert!(
        eventually(WITHIN, || observed.status().not_text).await,
        "帯が出る: {:?}",
        observed.status()
    );
    window.process(&windows)?;
    assert_eq!(window.content(), "本文\n");
    assert_eq!(observed.imports(), 0);
    assert_eq!(fs::read(&a)?, PNG);

    // 元のテキストに戻すと帯が消える。
    replace_externally(&a, "本文\n".as_bytes())?;
    assert!(
        eventually(WITHIN, || !observed.status().not_text).await,
        "帯が消える: {:?}",
        observed.status()
    );
    window.process(&windows)?;
    assert_eq!(window.content(), "本文\n");
    assert_eq!(observed.imports(), 0);

    // FILE-130: 消してから同じパスに PNG の中身で作ると、ファイルが見つかりません の帯が消えてテキストでない内容の帯が出る。
    fs::remove_file(&a)?;
    assert!(wait_missing(&observed).await);
    fs::write(&a, PNG)?;
    assert!(
        eventually(WITHIN, || {
            let status = observed.status();
            status.not_text && !status.missing
        })
        .await,
        "{:?}",
        observed.status()
    );
    window.process(&windows)?;
    assert_eq!(window.content(), "本文\n");
    assert_eq!(observed.imports(), 0);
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
        json!([{"documentId": "doc-1", "path": path_str(&b), "name": "b.md", "lineCount": 2, "kind": "text", "unsaved": false}])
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
            title: "保存できません".into(),
            body: "すでに開いている文書です".into(),
        })
    );
    assert_eq!(read(&b), "b\n");
    assert_eq!(windows.document(&window.label).unwrap().path().unwrap(), a);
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

// ---- 未保存の変更があるときの外部の変更と上書きの確かめ（FILE-079・FILE-081・FILE-084・FILE-092〜FILE-103） ----

/// 5 行の文書。
const ORIGINAL: &str = "一\n二\n三\n四\n五\n";
/// 人間が 3 行目の末尾に `人間` と打ったあとの文書（FILE-095）。
const MINE: &str = "一\n二\n三人間\n四\n五\n";
/// 別のプログラムが 3 行目を書き換えた内容（人間が打った行と重なる）。
const THEIRS: &str = "一\n二\n外の変更\n四\n五\n";
/// `ORIGINAL` の 3 行目の末尾（UTF-16 の位置）。
const END_OF_LINE_3: u32 = 5;

/// 未保存の変更がある文書で外部の変更の帯が出ている状態（FILE-095）。
struct Asking {
    server: TestServer,
    path: std::path::PathBuf,
    observed: Observed,
    windows: DocumentWindows,
    window: FakeWindow,
}

impl Asking {
    /// `a.md`（[`ORIGINAL`]）をファイルを監視せずに開く。まだ誰も変えていない。
    async fn open() -> anyhow::Result<Self> {
        let server = TestServer::start().await?;
        let path = server.write("a.md", ORIGINAL)?;
        let observed = Observed::default();
        let windows = observed.unwatched_windows();
        let window = FakeWindow::open(&windows, &server, &path)?;
        Ok(Self {
            server,
            path,
            observed,
            windows,
            window,
        })
    }

    /// `a.md` の 3 行目の末尾に `人間` と打つ。まだ別のプログラムは書き換えていない。
    async fn typed() -> anyhow::Result<Self> {
        let asking = Self::open().await?;
        asking.type_at(END_OF_LINE_3, "人間")?;
        Ok(asking)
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

    /// 人間が UTF-16 で `index` の位置に `text` と打ち、正本に届く。
    fn type_at(&self, index: u32, text: &str) -> anyhow::Result<()> {
        self.window
            .send(&self.windows, &self.window.type_locally(index, text))
    }

    /// 別のプログラムがファイルを `theirs` に書き換え、監視の知らせが届く。
    fn rewrite(&self, theirs: &str) -> Option<Checked> {
        fs::write(&self.path, theirs).expect("ファイルを書ける");
        self.windows.check_file(self.label())
    }

    fn label(&self) -> &str {
        &self.window.label
    }

    fn content(&self) -> String {
        self.window.process(&self.windows).unwrap();
        self.window.content()
    }

    /// 編集の一覧の件数。
    fn agent_edits(&self) -> usize {
        self.windows
            .document(self.label())
            .expect("文書")
            .lock()
            .agent_edits()
            .len()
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
async fn file_093_external_change_not_overlapping_unsaved_changes_is_imported_and_stays_unsaved()
-> anyhow::Result<()> {
    let asking = Asking::open().await?;
    let client = asking.server.connect().await?;
    asking.type_at(1, "人間")?;
    let theirs = "一\n二\n三\n外の変更\n五\n";

    assert_eq!(asking.rewrite(theirs), Some(Checked::Imported));

    assert_eq!(asking.content(), "一人間\n二\n三\n外の変更\n五\n");
    assert_eq!(asking.observed.imports(), 1, "取り込みの知らせが出る");
    let status = asking.observed.status();
    assert!(!status.external_change, "帯は出ない: {status:?}");
    assert!(status.dirty, "● は残る");
    assert_eq!(asking.observed.title().as_deref(), Some("a.md ●"));
    let read_back = read_document(&client, &asking.path).await?;
    assert_eq!(read_back["unsaved"], true);
    {
        let document = asking.windows.document(asking.label()).expect("文書");
        let state = document.lock();
        let [edit] = state.agent_edits() else {
            panic!("アプリの外の編集が 1 件: {:?}", state.agent_edits());
        };
        assert_eq!(edit.editor.name, EXTERNAL_NAME);
        assert_eq!(edit.inserted, "外の変更");
    }
    assert_eq!(
        read(&asking.path),
        theirs,
        "ファイルは別のプログラムの内容のまま"
    );
    client.cancel().await?;
    asking.server.stop().await
}

#[tokio::test]
async fn file_094_cmd_s_after_the_merge_writes_both_changes_without_the_sheet() -> anyhow::Result<()>
{
    let asking = Asking::open().await?;
    asking.type_at(1, "人間")?;
    assert_eq!(
        asking.rewrite("一\n二\n三\n外の変更\n五\n"),
        Some(Checked::Imported)
    );

    assert_eq!(
        asking.windows.save(asking.label())?,
        Saved::Written,
        "シートは出ない"
    );

    assert_eq!(read(&asking.path), "一人間\n二\n三\n外の変更\n五\n");
    assert_eq!(
        asking.observed.status(),
        SaveStatus::default(),
        "● が消える"
    );
    assert_eq!(asking.observed.title().as_deref(), Some("a.md"));
    asking.server.stop().await
}

#[tokio::test]
async fn file_095_external_change_of_the_same_line_shows_the_banner_and_keeps_the_document()
-> anyhow::Result<()> {
    let asking = Asking::start().await?;

    asking.assert_asking();
    assert_eq!(asking.content(), MINE, "3 行目は 三人間 のまま");
    assert_eq!(asking.observed.imports(), 0, "取り込みの知らせは出ない");
    assert_eq!(asking.agent_edits(), 0, "編集の一覧の件数は変わらない");
    assert_eq!(read(&asking.path), THEIRS);
    asking.server.stop().await
}

#[tokio::test]
async fn file_096_adjacent_lines_and_the_same_gap_overlap_and_a_line_apart_does_not()
-> anyhow::Result<()> {
    // 人間が 2 行目を書き換える。
    async fn rewrote_line_2() -> anyhow::Result<Asking> {
        let asking = Asking::open().await?;
        asking.window.delete_at(&asking.windows, 2, 1)?;
        asking.type_at(2, "人間")?;
        assert_eq!(asking.content(), "一\n人間\n三\n四\n五\n");
        Ok(asking)
    }

    // 隣の行（3 行目）: 帯が出て文書に入らない。
    let asking = rewrote_line_2().await?;
    assert_eq!(asking.rewrite("一\n二\n外\n四\n五\n"), Some(Checked::Asked));
    asking.assert_asking();
    assert_eq!(asking.content(), "一\n人間\n三\n四\n五\n");
    asking.server.stop().await?;

    // 1 行あけた行（4 行目）: 帯は出ずに取り込まれる。
    let asking = rewrote_line_2().await?;
    assert_eq!(
        asking.rewrite("一\n二\n三\n外\n五\n"),
        Some(Checked::Imported)
    );
    assert!(!asking.observed.status().external_change);
    assert_eq!(asking.content(), "一\n人間\n三\n外\n五\n");
    asking.server.stop().await?;

    // 両方が 2 行目と 3 行目の間に違う行を足す: 帯が出て文書に入らない。
    let asking = Asking::open().await?;
    asking.type_at(4, "人間\n")?;
    assert_eq!(
        asking.rewrite("一\n二\n外\n三\n四\n五\n"),
        Some(Checked::Asked)
    );
    asking.assert_asking();
    assert_eq!(asking.content(), "一\n二\n人間\n三\n四\n五\n");
    asking.server.stop().await
}

#[tokio::test]
async fn file_097_use_disk_makes_the_document_the_file_and_clears_banner_and_mark()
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
    let before = asking.agent_edits();

    asking.windows.use_disk(asking.label());

    assert_eq!(asking.content(), THEIRS);
    assert_eq!(asking.agent_edits(), before);
    asking.server.stop().await
}

#[tokio::test]
async fn file_098_keep_mine_clears_the_banner_and_cmd_s_writes_without_the_sheet()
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
async fn file_099_cmd_s_while_the_banner_is_shown_asks_and_cancel_or_overwrite()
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
    asking.windows.cancel_overwrite(asking.label());
    assert_eq!(read(&asking.path), THEIRS);
    asking.assert_asking();
    assert_eq!(asking.content(), MINE);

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
    // そのあと知らせが届いても、ファイルも文書も変わらない。
    asking.windows.check_file(asking.label());
    assert_eq!(read(&asking.path), THEIRS);
    assert_eq!(asking.content(), MINE);
    assert_eq!(asking.observed.imports(), 0);
    // キャンセル: 何も書かない。同じ行の変更なので帯が出る。
    asking.windows.cancel_overwrite(asking.label());
    assert_eq!(read(&asking.path), THEIRS);
    asking.assert_asking();
    asking.server.stop().await
}

#[tokio::test]
async fn file_100_file_back_to_the_original_clears_the_banner_and_keeps_the_mark()
-> anyhow::Result<()> {
    let asking = Asking::start().await?;

    asking.rewrite(ORIGINAL);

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
async fn file_101_agent_replace_text_succeeds_while_the_banner_is_shown() -> anyhow::Result<()> {
    let asking = Asking::start().await?;
    let client = asking.server.connect().await?;

    let replaced = call(
        &client,
        "replace_text",
        json!({"path": path_str(&asking.path), "oldText": "一", "newText": "壱"}),
    )
    .await?;
    structured(&replaced);

    let read = read_document(&client, &asking.path).await?;
    assert_eq!(read["content"], "1\t壱\n2\t二\n3\t三人間\n4\t四\n5\t五");
    assert!(asking.observed.status().external_change, "帯は残る");
    client.cancel().await?;
    asking.server.stop().await
}

#[tokio::test]
async fn file_102_closing_with_save_while_the_banner_is_shown_asks_the_sheet() -> anyhow::Result<()>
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

/// FILE-095・FILE-100 を、`check_file` に差し替えずに本当の監視の知らせで確かめる（監視から帯までの道筋）。
#[tokio::test]
async fn file_095_file_100_watched_external_change_of_the_same_line_asks_within_2_seconds()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", ORIGINAL)?;
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    window.send(&windows, &window.type_locally(END_OF_LINE_3, "人間"))?;
    tokio::time::sleep(WATCH_STARTS).await;

    // FILE-095: 2 秒以内に帯が出て、文書は変わらず、取り込みの知らせは出ない。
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

    // FILE-100: 元の内容に戻すと、2 秒以内に帯が消え、文書は変わらず ● は残る。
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

// ---- アプリの外の編集（docs/spec/agent-edits.md の「アプリの外の編集」。AGENT-032〜AGENT-037・MCP-035 の本体の側） ----
// ファイルを監視せずに開き、「別のプログラムが書き換えて監視の知らせが届く」をファイルを書いてから `check_file` を
// 呼ぶことに読み替える（実時間で待たない。監視から 2 秒以内に取り込むことは FILE-007・FILE-041・FILE-091 で確かめる）。
// 「一覧に出る」は文書の記録と、画面に送る記録（`Document::agent_edits_and_subscribe` の購読）に、画面の「取り消す」と
// Cmd+Z はウィンドウが送る人間の編集（`agent_edits.rs` の `revert_in_window`・`replace_in_window`）に、題名・タブの `●` は
// 保存の状態の `dirty` と題名に読み替える。色・強調・カーソル・浮かぶ枠の見え方は `e2e/agent-edits.spec.ts`。

use crate::agent_edits::{offset_in_window, replace_in_window, revert_in_window};
use with_editor_core::agent_edits::AgentEditPayload;

const EXTERNAL_NAME: &str = "アプリの外";
const EXTERNAL_TOOL: &str = "ファイルの変更";

/// 未保存の変更がない `name`（内容 `content`）を、ファイルを監視せずに開いたウィンドウ。
struct Clean {
    server: TestServer,
    path: std::path::PathBuf,
    observed: Observed,
    windows: DocumentWindows,
    window: FakeWindow,
    events: tokio::sync::broadcast::Receiver<with_editor_core::agent_edits::AgentEdit>,
}

impl Clean {
    async fn open(content: &str) -> anyhow::Result<Self> {
        let server = TestServer::start().await?;
        let path = server.write("a.md", content)?;
        let observed = Observed::default();
        let windows = observed.unwatched_windows();
        let window = FakeWindow::open(&windows, &server, &path)?;
        let (records, events) = windows
            .document(&window.label)
            .expect("文書")
            .agent_edits_and_subscribe();
        assert!(records.is_empty());
        Ok(Self {
            server,
            path,
            observed,
            windows,
            window,
            events,
        })
    }

    /// 別のプログラムがファイルを `theirs` に書き換え、監視の知らせが届いて本体が取り込む。
    fn rewrite(&self, theirs: &str) -> anyhow::Result<()> {
        fs::write(&self.path, theirs)?;
        assert_eq!(
            self.windows.check_file(&self.window.label),
            Some(Checked::Imported)
        );
        self.window.process(&self.windows)?;
        assert_eq!(self.window.content(), theirs);
        Ok(())
    }

    /// 画面に送った記録（届いた順）。
    fn sent(&mut self) -> Vec<AgentEditPayload> {
        let mut sent = Vec::new();
        while let Ok(edit) = self.events.try_recv() {
            sent.push(edit.payload());
        }
        sent
    }

    /// 文書の記録の件数。
    fn recorded(&self) -> usize {
        self.windows
            .document(&self.window.label)
            .expect("文書")
            .agent_edits_and_subscribe()
            .0
            .len()
    }

    /// 記録の範囲の始まりがある行（1 から数える）。
    fn start_line(&self, payload: &AgentEditPayload) -> usize {
        let start = offset_in_window(&self.window, &payload.start) as usize;
        let units: Vec<u16> = self.window.content().encode_utf16().collect();
        1 + units[..start]
            .iter()
            .filter(|&&u| u == u16::from(b'\n'))
            .count()
    }

    /// 記録の範囲のテキスト（ウィンドウの本文で）。
    fn range_text(&self, payload: &AgentEditPayload) -> String {
        let start = offset_in_window(&self.window, &payload.start) as usize;
        let end = offset_in_window(&self.window, &payload.end) as usize;
        let units: Vec<u16> = self.window.content().encode_utf16().collect();
        String::from_utf16(&units[start..end]).unwrap()
    }
}

/// アプリの外の編集の記録の形（名前・ツール名・セッションなし・`ext-` の editId・external）。
fn assert_external(payload: &AgentEditPayload) {
    assert_eq!(payload.agent_name, EXTERNAL_NAME);
    assert_eq!(payload.tool, EXTERNAL_TOOL);
    assert_eq!(payload.session_id, None, "セッションを持たない");
    assert!(payload.external, "{payload:?}");
    assert!(payload.edit_id.starts_with("ext-"), "{}", payload.edit_id);
}

fn numbered_lines(count: usize, changed: impl Fn(usize) -> bool) -> String {
    (1..=count)
        .map(|i| {
            if changed(i) {
                format!("変{i}\n")
            } else {
                format!("行{i}\n")
            }
        })
        .collect()
}

#[tokio::test]
async fn agent_032_clean_rewrite_of_line_2_is_one_external_agent_edit() -> anyhow::Result<()> {
    let before = std::time::SystemTime::now();
    let mut clean = Clean::open("一\n二\n三\n").await?;

    clean.rewrite("一\n変更済み\n三\n")?;

    let sent = clean.sent();
    let [payload] = sent.as_slice() else {
        panic!("アプリの外の編集が 1 件: {sent:?}");
    };
    assert_external(payload);
    assert_eq!(payload.inserted_text, "変更済み");
    assert_eq!(payload.deleted_text, "二");
    assert_eq!(clean.range_text(payload), "変更済み", "強調する範囲");
    assert_eq!(clean.recorded(), 1);
    // 状態は 未確認（範囲のテキストが入れたテキストと同じ）で、文書は未保存にならず、知らせは出る。
    assert!(!clean.observed.status().dirty);
    assert_eq!(clean.observed.imports(), 1);
    // AGENT-036 の時刻: 取り込んだ時刻。
    let at = clean
        .windows
        .document(&clean.window.label)
        .unwrap()
        .agent_edits_and_subscribe()
        .0[0]
        .at;
    assert!(before <= at && at <= std::time::SystemTime::now());
    // 下端の接続中の欄に出すセッションは増えない。
    assert!(clean.server.session_names().is_empty());
    clean.server.stop().await
}

#[tokio::test]
async fn agent_033_reverting_the_external_edit_makes_the_document_dirty_and_cmd_z_clears_it()
-> anyhow::Result<()> {
    let mut clean = Clean::open("一\n二\n三\n").await?;
    clean.rewrite("一\n変更済み\n三\n")?;
    let [payload] = clean.sent().try_into().expect("1 件");

    // 「取り消す」: 2 行目が 二 に戻り、題名とタブに ● が出る。記録は増えない。
    let (start, end) = revert_in_window(&clean.window, &clean.windows, &payload)?;
    assert_eq!(clean.window.content(), "一\n二\n三\n");
    assert!(clean.observed.status().dirty, "● が出る");
    assert_eq!(clean.observed.title().as_deref(), Some("a.md ●"));
    assert_eq!(clean.recorded(), 1);

    // Cmd+Z: 2 行目が 変更済み に戻り、● が消える（状態が 未確認 に戻ることは画面の Yjs の取り消しで決まるので
    // e2e/agent-edits.spec.ts で確かめる）。
    replace_in_window(&clean.window, &clean.windows, start, end, "変更済み")?;
    assert_eq!(clean.window.content(), "一\n変更済み\n三\n");
    assert!(!clean.observed.status().dirty, "● が消える");
    assert_eq!(clean.observed.title().as_deref(), Some("a.md"));
    assert_eq!(clean.recorded(), 1);
    assert_eq!(read(&clean.path), "一\n変更済み\n三\n");
    clean.server.stop().await
}

#[tokio::test]
async fn agent_034_lines_2_and_8_are_two_edits_and_reverting_line_8_restores_only_line_8()
-> anyhow::Result<()> {
    let mut clean = Clean::open(&numbered_lines(10, |_| false)).await?;
    let theirs = numbered_lines(10, |i| i == 2 || i == 8);

    clean.rewrite(&theirs)?;

    let sent = clean.sent();
    assert_eq!(sent.len(), 2, "{sent:?}");
    sent.iter().for_each(assert_external);
    // 文書の中の前から順に記録する（差分は文字の差分なので、範囲は書き換えた 1 文字 変）。
    assert_eq!(clean.start_line(&sent[0]), 2);
    assert_eq!(clean.start_line(&sent[1]), 8);
    assert_eq!(clean.range_text(&sent[0]), "変");
    assert_eq!(clean.range_text(&sent[1]), "変");
    assert_ne!(sent[0].edit_id, sent[1].edit_id);

    revert_in_window(&clean.window, &clean.windows, &sent[1])?;
    assert_eq!(clean.window.content(), numbered_lines(10, |i| i == 2));
    assert_eq!(clean.recorded(), 2);
    clean.server.stop().await
}

#[tokio::test]
async fn agent_034_two_distant_words_in_one_line_are_one_edit() -> anyhow::Result<()> {
    let mut clean = Clean::open("前の行\n春 夏 秋 冬\n後の行\n").await?;

    clean.rewrite("前の行\nはる 夏 秋 ふゆ\n後の行\n")?;

    let sent = clean.sent();
    let [payload] = sent.as_slice() else {
        panic!("アプリの外の編集が 1 件: {sent:?}");
    };
    assert_external(payload);
    // 範囲は最初の差分の始まりから最後の差分の終わりまで（間の変えていないテキストを含む）。
    assert_eq!(payload.inserted_text, "はる 夏 秋 ふゆ");
    assert_eq!(payload.deleted_text, "春 夏 秋 冬");
    assert_eq!(clean.range_text(payload), "はる 夏 秋 ふゆ");
    clean.server.stop().await
}

#[tokio::test]
async fn agent_035_25_changed_odd_lines_are_one_edit() -> anyhow::Result<()> {
    let mut clean = Clean::open(&numbered_lines(50, |_| false)).await?;
    let theirs = numbered_lines(50, |i| i % 2 == 1);

    clean.rewrite(&theirs)?;

    let sent = clean.sent();
    let [payload] = sent.as_slice() else {
        panic!("25 か所は 1 件: {} 件", sent.len());
    };
    assert_external(payload);
    // 取り込みの全体が 1 件: 範囲は 1 行目の 変 から 49 行目の 変 まで。
    let range = clean.range_text(payload);
    assert_eq!(clean.start_line(payload), 1);
    assert!(range.starts_with("変1\n行2\n"), "{range}");
    assert!(range.ends_with("行48\n変"), "{range}");
    clean.server.stop().await
}

#[tokio::test]
async fn agent_035_20_changed_odd_lines_are_20_edits() -> anyhow::Result<()> {
    let mut clean = Clean::open(&numbered_lines(50, |_| false)).await?;
    let theirs = numbered_lines(50, |i| i % 2 == 1 && i <= 39);

    clean.rewrite(&theirs)?;

    let sent = clean.sent();
    assert_eq!(sent.len(), 20);
    sent.iter().for_each(assert_external);
    let lines: Vec<usize> = sent.iter().map(|p| clean.start_line(p)).collect();
    let expected: Vec<usize> = (1..=39).step_by(2).collect();
    assert_eq!(lines, expected, "文書の中の前から順");
    assert!(sent.iter().all(|p| clean.range_text(p) == "変"));
    clean.server.stop().await
}

#[tokio::test]
async fn mcp_035_external_edit_ids_are_counted_apart_from_mcp_edit_ids() -> anyhow::Result<()> {
    let mut clean = Clean::open("一\n二\n三\n").await?;
    let b = clean.server.write("b.md", "甲\n乙\n")?;
    let b_window = FakeWindow::open(&clean.windows, &clean.server, &b)?;
    let client = clean.server.connect().await?;
    let insert =
        |path: &Path, text: &str| json!({"path": path_str(path), "at": "end", "text": text});

    clean.rewrite("一\n変更済み\n三\n")?;
    let first = structured(&call(&client, "insert_text", insert(&clean.path, "四\n")).await?);
    let second = structured(&call(&client, "insert_text", insert(&clean.path, "五\n")).await?);
    clean.window.process(&clean.windows)?;
    // 別の文書への取り込み（アプリの外の編集の番号は文書をまたいで数える）。
    fs::write(&b, "甲\n書き換え\n")?;
    assert_eq!(
        clean.windows.check_file(&b_window.label),
        Some(Checked::Imported)
    );
    let third = structured(&call(&client, "insert_text", insert(&b, "丙\n")).await?);

    // MCP の editId は今までどおり edit-1・edit-2…（アプリの外の編集で飛ばない）。
    assert_eq!(first["editId"], "edit-1");
    assert_eq!(second["editId"], "edit-2");
    assert_eq!(third["editId"], "edit-3");
    let sent = clean.sent();
    let ids: Vec<&str> = sent.iter().map(|p| p.edit_id.as_str()).collect();
    assert_eq!(ids, ["ext-1", "edit-1", "edit-2"]);
    let (b_records, _) = clean
        .windows
        .document(&b_window.label)
        .expect("文書")
        .agent_edits_and_subscribe();
    let b_ids: Vec<&str> = b_records.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(b_ids, ["ext-2", "edit-3"]);
    client.cancel().await?;
    clean.server.stop().await
}

#[tokio::test]
async fn mcp_087_document_id_stays_after_save_as_moves_the_document() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    fs::create_dir(server.dir().join("x"))?;
    fs::create_dir(server.dir().join("y"))?;
    let a = server.write("x/a.md", "一\n")?;
    let b = server.dir().join("y/b.md");
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    let before = list_documents(&client).await?;
    let d = before[0]["documentId"]
        .as_str()
        .expect("documentId は文字列")
        .to_owned();
    tokio::time::sleep(WATCH_STARTS).await;
    fs::remove_file(&a)?;
    assert!(wait_missing(&observed).await);

    windows.save_as(&server.registry, &window.label, &b)?;

    let read = structured(&call(&client, "read_document", json!({"documentId": d})).await?);
    assert_eq!(read["documentId"], json!(d));
    assert_eq!(read["path"], path_str(&b));
    let after = list_documents(&client).await?;
    let moved = after
        .as_array()
        .unwrap()
        .iter()
        .find(|document| document["path"] == path_str(&b))
        .expect("y/b.md が一覧にある");
    assert_eq!(moved["documentId"], json!(d));
    client.cancel().await?;
    server.stop().await
}

/// 「日本語\n二行目\n」を Shift_JIS で書いたもの。
const SJIS_TWO_LINES: &[u8] = b"\x93\xFA\x96\x7B\x8C\xEA\n\x93\xF1\x8D\x73\x96\xDA\n";

/// 本体が `path` の文書の `read_document` の `content` を `expected` にするまで待つ（SPEC の「2 秒以内」）。
async fn wait_content(client: &Client, path: &Path, expected: &str) -> anyhow::Result<bool> {
    let deadline = tokio::time::Instant::now() + WITHIN;
    loop {
        if read_document(client, path).await?["content"] == expected {
            return Ok(true);
        }
        if tokio::time::Instant::now() >= deadline {
            return Ok(false);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn file_138_shift_jis_external_change_is_read_in_shift_jis_and_imported() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let sjis = server.dir().join("sjis.txt");
    fs::write(&sjis, SJIS_TWO_LINES)?;
    let observed = Observed::default();
    let windows = observed.windows();
    FakeWindow::open(&windows, &server, &sjis)?;
    let client = server.connect().await?;
    tokio::time::sleep(WATCH_STARTS).await;

    // 「日本語\n変更済み\n」の Shift_JIS。
    fs::write(
        &sjis,
        b"\x93\xFA\x96\x7B\x8C\xEA\n\x95\xCF\x8D\x58\x8D\xCF\x82\xDD\n",
    )?;

    assert!(wait_content(&client, &sjis, "1\t日本語\n2\t変更済み").await?);
    assert!(eventually(WITHIN, || observed.imports() == 1).await);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_139_invalid_shift_jis_is_not_imported_and_shows_the_banner() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let sjis = server.dir().join("sjis.txt");
    fs::write(&sjis, SJIS_TWO_LINES)?;
    let observed = Observed::default();
    let windows = observed.unwatched_windows();
    let window = FakeWindow::open(&windows, &server, &sjis)?;

    replace_externally(&sjis, b"\x81\xFF\n")?;

    assert_eq!(
        windows.check_file(&window.label),
        Some(Checked::InvalidEncoding)
    );
    let status = observed.status();
    assert_eq!(
        status
            .invalid_encoding
            .as_deref()
            .map(invalid_encoding_message),
        Some(
            "アプリの外で Shift_JIS として正しくない内容に変わったため、取り込みませんでした"
                .to_owned()
        ),
        "{status:?}"
    );
    assert_eq!(observed.imports(), 0);
    window.process(&windows)?;
    assert_eq!(window.content(), "日本語\n二行目\n");
    assert_eq!(fs::read(&sjis)?, b"\x81\xFF\n");
    server.stop().await
}

#[tokio::test]
async fn file_142_shift_jis_file_back_after_missing_is_read_in_shift_jis() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let sjis = server.dir().join("sjis.txt");
    fs::write(&sjis, SJIS_TWO_LINES)?;
    let observed = Observed::default();
    let windows = observed.windows();
    FakeWindow::open(&windows, &server, &sjis)?;
    let client = server.connect().await?;
    tokio::time::sleep(WATCH_STARTS).await;
    fs::remove_file(&sjis)?;
    assert!(wait_missing(&observed).await);

    // 「変更済み\n」の Shift_JIS。推測し直さず、文書の文字コードで読む。
    fs::write(&sjis, b"\x95\xCF\x8D\x58\x8D\xCF\x82\xDD\n")?;

    assert!(wait_content(&client, &sjis, "1\t変更済み").await?);
    assert!(eventually(WITHIN, || !observed.status().missing).await);
    client.cancel().await?;
    server.stop().await
}

// ---- 選んでいないタブの印（AGENT-043 の本体の側） ----
// 画面は記録のイベントで印を出す（丸の色・ツールチップ・`●` との並びは `e2e/tabs.spec.ts`）。ここでは、取り込んだ
// アプリの外の編集のイベントが届くことと、未保存の変更と重ならない取り込みで未保存のまま（`●`）であることを確かめる。

#[tokio::test]
async fn agent_043_clean_import_sends_an_external_record_event_and_stays_saved()
-> anyhow::Result<()> {
    let mut clean = Clean::open("一\n二\n三\n").await?;

    clean.rewrite("一\n二\n変更済み\n")?;

    let sent = clean.sent();
    let [payload] = sent.as_slice() else {
        panic!("アプリの外の編集のイベントが 1 件: {sent:?}");
    };
    assert_external(payload);
    assert!(!clean.observed.status().dirty, "未保存にならない");
    clean.server.stop().await
}

#[tokio::test]
async fn agent_043_import_not_overlapping_unsaved_line_1_sends_an_external_record_event_and_keeps_the_dirty_mark()
-> anyhow::Result<()> {
    let asking = Asking::open().await?;
    let (_, mut events) = asking
        .windows
        .document(asking.label())
        .expect("文書")
        .agent_edits_and_subscribe();
    // 人間が 1 行目に打って未保存にする。
    asking.type_at(1, "人間")?;
    assert!(asking.observed.status().dirty);

    // 別のプログラムが 1 行目と重ならない 4 行目を書き換える。
    assert_eq!(
        asking.rewrite("一\n二\n三\n外の変更\n五\n"),
        Some(Checked::Imported)
    );

    let mut sent = Vec::new();
    while let Ok(edit) = events.try_recv() {
        sent.push(edit.payload());
    }
    let [payload] = sent.as_slice() else {
        panic!("アプリの外の編集のイベントが 1 件: {sent:?}");
    };
    assert_external(payload);
    assert_eq!(payload.inserted_text, "外の変更");
    let status = asking.observed.status();
    assert!(status.dirty, "● は残る: {status:?}");
    assert!(!status.external_change, "帯は出ない: {status:?}");
    asking.server.stop().await
}
