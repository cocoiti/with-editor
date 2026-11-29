//! 受け入れテスト: `docs/spec/files.md` の「開く」「新しく作る」の本体の側。
//!
//! OS のファイルを選ぶ画面・保存先を決める画面で「選んだ」「決めた」は、そのパスを文書の登録
//! （`with_editor_core::sync::DocumentWindows`）の `open`・`create` に渡すことに読み替える。「ウィンドウ（タブ）が開く」は
//! 新しい文書の ID（`label`）が振られること、「増えず、既存のウィンドウが前に出る」は同じ ID が返ることに読み替える
//! （文書の ID をタブに置いてウィンドウを出す・前に出すのは `src-tauri/src/commands/document.rs`。タブの並びは
//! `with_editor_core::tabs::Tabs`）。ダイアログの題名と本文は本体が作る [`Notice`] の値で確かめる。
//!
//! FILE-024 は名前の欄に入れる既定の名前（`files::DEFAULT_NEW_FILE_NAME`）で確かめる。FILE-119（選ぶ画面に絞り込みを
//! 置かない）は、選ぶ画面で選べるファイル（`a.md`・`a.csv`・`a.json`・`a.png`・`Makefile`）がどれも開く処理まで届くこと
//! （`a.png` は中身で開けないと知らせる）を確かめる。FILE-016 の画面の側は `e2e/files.spec.ts` で、
//! 画面の側（FILE-015〜FILE-018・FILE-019 の画面・FILE-022・FILE-024・FILE-119 の OS の画面・APP-047 と、ダイアログが OS の画面に出ること）は
//! `docs/manual-tests/files.md` の手順で確かめる。
//!
//! 「改行コード」「保存」「閉じる」（FILE-005・FILE-006・FILE-030 の保存・FILE-036・FILE-037・FILE-061〜FILE-068・
//! APP-008 の本体の側）は、人間の文書のウィンドウの代わりに yrs の `Doc`（[`FakeWindow`]）を同期の窓口につないで
//! 確かめる。「人間が打つ」はその `Doc` に入れた変更を正本に送ること、「Cmd+Z」は打った文字を消して送ること、
//! 「Cmd+S」は `DocumentWindows::save`、「Cmd+W」「閉じるボタン」は閉じる確かめ（`closing::CloseFlow`。
//! `src-tauri/src/closing.rs` が進める）を [`Closer`] で進めること、ダイアログのボタンを押すのは
//! `Closer::confirm`・`Closer::cannot_close` に読み替える。ウィンドウの題名は、本体が知らせる保存の状態
//! （`DocumentWindows::with_save_status_listener`）から `save::window_title` で作ったもの、タブの `●` は保存の状態の
//! `dirty` とし、ダイアログの題名・本文・ボタンは本体の値で確かめる。
//! 画面の側（帯の文言・送り切ってから閉じる・タブの `●`）は `e2e/files.spec.ts`・`e2e/tabs.spec.ts` で、OS の
//! ダイアログ（シート・ボタンの並び・キー）・ウィンドウの題名・メニュー（FILE-085）は `docs/manual-tests/files.md` の
//! 手順で確かめる。

use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

use serde_json::{Value, json};
use with_editor_core::{
    closing::{Answer, Step},
    document::{LineEnding, OpenError},
    files::{CreateError, DEFAULT_NEW_FILE_NAME, Notice},
    save::{SaveStatus, window_title},
    sync::DocumentWindows,
    tabs::Tabs,
};

use crate::support::{
    Client, Closer, FakeWindow, TestServer, call, error_text, path_str, structured,
    without_versions_and_selection,
};

async fn list_documents(client: &Client) -> anyhow::Result<Value> {
    Ok(without_versions_and_selection(
        structured(&call(client, "list_documents", json!({})).await?)["documents"].clone(),
    ))
}

#[tokio::test]
async fn file_001_opening_a_md_shows_its_content() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "# 見出し\n本文\n")?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    let opened = windows.open(&server.registry, &a)?;

    assert!(opened.new);
    assert_eq!(opened.document.name(), "a.md");
    let read = structured(&call(&client, "read_document", json!({"path": path_str(&a)})).await?);
    assert_eq!(opened.document.content(), "# 見出し\n本文\n");
    assert_eq!(read["content"], "1\t# 見出し\n2\t本文");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_002_opening_an_open_file_again_returns_its_window() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a")?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    let first = windows.open(&server.registry, &a)?;
    let again = windows.open(&server.registry, &a)?;

    assert!(!again.new);
    assert_eq!(again.label, first.label);
    assert_eq!(list_documents(&client).await?.as_array().unwrap().len(), 1);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_012_new_md_is_created_empty_and_opened() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let new = server.dir().join("new.md");
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    let created = windows.create(&server.registry, &new)?;

    assert!(created.new);
    assert_eq!(created.document.name(), "new.md");
    assert_eq!(fs::read(&new)?, b"");
    assert_eq!(
        list_documents(&client).await?,
        json!([{"documentId": "doc-1", "path": path_str(&new), "name": "new.md", "lineCount": 1, "kind": "text", "unsaved": false}])
    );
    client.cancel().await?;
    server.stop().await
}

/// タブの区別のフォルダの名前（`a.md — x`）は画面が出す（`src/document/tab-bar.ts`・`e2e/`）。ここでは 1 つの
/// ウィンドウのタブになることと、題名の元になるファイル名が `a.md` のままであることを確かめる。
#[tokio::test]
async fn app_043_same_name_in_different_folders_opens_two_tabs_in_one_window_titled_a_md()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    fs::create_dir(server.dir().join("x"))?;
    fs::create_dir(server.dir().join("y"))?;
    let x = server.write("x/a.md", "x")?;
    let y = server.write("y/a.md", "y")?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let client = server.connect().await?;

    let first = windows.open(&server.registry, &x)?;
    let first_window = tabs.place(&first.label);
    let second = windows.open(&server.registry, &y)?;
    let second_window = tabs.place(&second.label);

    assert!(first.new && second.new);
    assert_ne!(first.label, second.label);
    assert_eq!(first_window.window(), second_window.window());
    let window = tabs.window(first_window.window()).unwrap();
    assert_eq!(window.tabs(), [first.label.clone(), second.label.clone()]);
    assert_eq!(window.selected().unwrap(), second.label);
    assert_eq!(first.document.name(), "a.md");
    assert_eq!(second.document.name(), "a.md");
    assert_eq!(window_title(&second.document.name(), false), "a.md");
    assert_eq!(list_documents(&client).await?.as_array().unwrap().len(), 2);
    client.cancel().await?;
    server.stop().await
}

#[cfg(unix)]
#[tokio::test]
async fn file_021_symlink_to_an_open_file_returns_its_window() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a")?;
    let link = server.dir().join("link.md");
    std::os::unix::fs::symlink(&a, &link)?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;
    let first = windows.open(&server.registry, &a)?;

    let again = windows.open(&server.registry, &link)?;

    assert!(!again.new);
    assert_eq!(again.label, first.label);
    assert_eq!(
        list_documents(&client).await?,
        json!([{"documentId": "doc-1", "path": path_str(&a), "name": "a.md", "lineCount": 1, "kind": "text", "unsaved": false}])
    );
    client.cancel().await?;
    server.stop().await
}

#[cfg(unix)]
#[tokio::test]
async fn file_023_unreadable_file_is_not_opened() -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let server = TestServer::start().await?;
    let noread = server.write("noread.md", "a")?;
    fs::set_permissions(&noread, fs::Permissions::from_mode(0o000))?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    let result = windows.open(&server.registry, &noread);
    fs::set_permissions(&noread, fs::Permissions::from_mode(0o644))?;

    let error = result.unwrap_err();
    assert!(matches!(error, OpenError::Io { .. }));
    let notice = error.notice();
    assert_eq!(notice.title, "開けません");
    let reason = notice.body.strip_prefix("開けません: ").unwrap();
    assert!(!reason.is_empty());
    assert!(windows.is_empty());
    assert_eq!(list_documents(&client).await?, json!([]));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_024_default_name_of_the_save_dialog_is_untitled_md() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    assert_eq!(DEFAULT_NEW_FILE_NAME, "untitled.md");
    // 既定の名前のまま決めたときは、その名前の空のファイルとウィンドウができる。
    let chosen = server.dir().join(DEFAULT_NEW_FILE_NAME);
    let created = windows.create(&server.registry, &chosen)?;

    assert!(created.new);
    assert_eq!(created.document.name(), "untitled.md");
    assert_eq!(fs::read(&chosen)?, b"");
    assert_eq!(
        list_documents(&client).await?,
        json!([{"documentId": "doc-1", "path": path_str(&chosen), "name": "untitled.md", "lineCount": 1, "kind": "text", "unsaved": false}])
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_025_name_without_extension_gets_md() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();

    let created = windows.create(&server.registry, server.dir().join("memo"))?;

    assert!(created.new);
    assert_eq!(created.document.name(), "memo.md");
    assert_eq!(fs::read(server.dir().join("memo.md"))?, b"");
    assert!(!server.dir().join("memo").exists());
    server.stop().await
}

/// PNG の画像の中身（シグネチャと IHDR の長さ。`00` を含む）。
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0";

/// 開けなかったときのダイアログ（題名 `開けません`）。
fn cannot_open(body: &str) -> Notice {
    Notice {
        title: "開けません",
        body: body.into(),
    }
}

#[tokio::test]
async fn file_119_the_picker_has_no_filter_and_every_file_reaches_opening() -> anyhow::Result<()> {
    // 選ぶ画面には絞り込みを渡さない（`src-tauri/src/files.rs`）ので、どのファイルも選べて、開く処理に届く。拡張子で
    // 断ることはなく、開けないのは中身がバイナリの `a.png` だけ。
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    for name in ["a.md", "a.csv", "a.json", "Makefile"] {
        let path = server.write(name, "x\n")?;
        let opened = windows.open(&server.registry, &path)?;
        assert_eq!(opened.document.name(), name);
    }
    let png = server.dir().join("a.png");
    fs::write(&png, PNG)?;
    let error = windows.open(&server.registry, &png).unwrap_err();
    assert!(matches!(error, OpenError::Binary { .. }), "{error}");
    server.stop().await
}

#[tokio::test]
async fn file_120_json_makefile_and_dotfile_open_as_text_and_upper_csv_as_table()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let json_file = server.write("a.json", "{\"a\": 1}\n")?;
    let makefile = server.write("Makefile", "all:\n")?;
    let env = server.write(".env", "A=1\n")?;
    let csv = server.write("B.CSV", "x,y\n")?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    let opened = windows.open(&server.registry, &json_file)?;
    assert!(opened.new);
    assert_eq!(opened.document.name(), "a.json");
    assert_eq!(opened.document.content(), "{\"a\": 1}\n");
    for path in [&makefile, &env, &csv] {
        assert!(windows.open(&server.registry, path)?.new);
    }

    assert_eq!(
        list_documents(&client).await?,
        json!([
            {"documentId": "doc-1", "path": path_str(&json_file), "name": "a.json", "lineCount": 1, "kind": "text", "unsaved": false},
            {"documentId": "doc-2", "path": path_str(&makefile), "name": "Makefile", "lineCount": 1, "kind": "text", "unsaved": false},
            {"documentId": "doc-3", "path": path_str(&env), "name": ".env", "lineCount": 1, "kind": "text", "unsaved": false},
            {"documentId": "doc-4", "path": path_str(&csv), "name": "B.CSV", "lineCount": 1, "kind": "table", "unsaved": false},
        ])
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_121_png_and_a_text_with_nul_are_not_opened() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let png = server.dir().join("a.png");
    fs::write(&png, PNG)?;
    let nul = server.dir().join("a.txt");
    fs::write(&nul, b"abc\0def\n")?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    for path in [&png, &nul] {
        let error = windows.open(&server.registry, path).unwrap_err();
        assert!(matches!(error, OpenError::Binary { .. }), "{error}");
        assert_eq!(
            error.notice(),
            cannot_open("テキストのファイルではないため開けません")
        );
    }
    assert!(windows.is_empty());
    assert_eq!(list_documents(&client).await?, json!([]));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_122_nul_after_the_first_8000_bytes_is_not_looked_at() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let late = server.dir().join("late-nul.txt");
    let mut bytes = vec![b'a'; 8000];
    bytes.extend_from_slice(b"\0\n");
    fs::write(&late, &bytes)?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    let opened = windows.open(&server.registry, &late)?;

    assert!(opened.new);
    let listed = list_documents(&client).await?;
    assert_eq!(listed[0]["path"], path_str(&late));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_123_an_empty_file_without_extension_opens_as_text() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let empty = server.dir().join("empty");
    fs::write(&empty, b"")?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    let opened = windows.open(&server.registry, &empty)?;

    assert!(opened.new);
    assert_eq!(opened.document.name(), "empty");
    assert_eq!(opened.document.content(), "");
    assert_eq!(
        list_documents(&client).await?,
        json!([{"documentId": "doc-1", "path": path_str(&empty), "name": "empty", "lineCount": 1, "kind": "text", "unsaved": false}])
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_125_any_extension_is_created_and_csv_is_a_table() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    let json_file = server.dir().join("a.json");
    let created = windows.create(&server.registry, &json_file)?;

    assert!(created.new);
    assert_eq!(created.document.name(), "a.json");
    assert_eq!(fs::read(&json_file)?, b"");

    let csv = server.dir().join("new.csv");
    let created = windows.create(&server.registry, &csv)?;

    assert!(created.new);
    assert_eq!(created.document.name(), "new.csv");
    assert_eq!(fs::read(&csv)?, b"");
    assert_eq!(
        list_documents(&client).await?,
        json!([
            {"documentId": "doc-1", "path": path_str(&json_file), "name": "a.json", "lineCount": 1, "kind": "text", "unsaved": false},
            {"documentId": "doc-2", "path": path_str(&csv), "name": "new.csv", "lineCount": 1, "kind": "table", "unsaved": false},
        ])
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_126_comma_separated_txt_is_text_and_not_a_table() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.txt", "名前,数\nりんご,3\n")?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    windows.open(&server.registry, &a)?;

    assert_eq!(list_documents(&client).await?[0]["kind"], "text");
    let result = call(&client, "read_table", json!({"path": path_str(&a)})).await?;
    assert_eq!(result.is_error, Some(true));
    let message = error_text(&result);
    assert!(message.starts_with("UNSUPPORTED_DOCUMENT: "), "{message}");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_027_replacing_a_file_that_is_not_open_empties_it() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let b = server.write("b.md", "中身\n")?;
    let windows = DocumentWindows::new();

    let created = windows.create(&server.registry, &b)?;

    assert!(created.new);
    assert_eq!(created.document.name(), "b.md");
    assert_eq!(fs::read(&b)?, b"");
    assert_eq!(created.document.content(), "");
    server.stop().await
}

#[tokio::test]
async fn file_028_replacing_an_open_file_keeps_it_and_returns_its_window() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "中身\n")?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;
    let first = windows.open(&server.registry, &a)?;

    let again = windows.create(&server.registry, &a)?;

    assert!(!again.new);
    assert_eq!(again.label, first.label);
    assert_eq!(fs::read_to_string(&a)?, "中身\n");
    assert_eq!(again.document.content(), "中身\n");
    assert_eq!(list_documents(&client).await?.as_array().unwrap().len(), 1);
    client.cancel().await?;
    server.stop().await
}

#[cfg(unix)]
#[tokio::test]
async fn file_029_folder_without_write_permission_is_not_created() -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let server = TestServer::start().await?;
    let locked = server.dir().join("locked");
    fs::create_dir(&locked)?;
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555))?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    let result = windows.create(&server.registry, locked.join("a.md"));
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755))?;

    let error = result.unwrap_err();
    assert!(matches!(error, CreateError::Io { .. }));
    let notice = error.notice();
    assert_eq!(notice.title, "作れません");
    let reason = notice.body.strip_prefix("作れません: ").unwrap();
    assert!(!reason.is_empty());
    assert!(!locked.join("a.md").exists());
    assert!(windows.is_empty());
    assert_eq!(list_documents(&client).await?, json!([]));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_030_new_file_has_no_bom_and_uses_lf() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let new = server.dir().join("new.md");
    let windows = DocumentWindows::new();

    let created = windows.create(&server.registry, &new)?;

    assert_eq!(fs::read(&new)?, b"");
    let (bom, line_ending) = {
        let state = created.document.lock();
        (state.bom(), state.line_ending())
    };
    assert!(!bom);
    assert_eq!(line_ending, LineEnding::Lf);
    server.stop().await
}

#[tokio::test]
async fn file_031_adding_md_does_not_empty_an_existing_file() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let memo = server.write("memo.md", "中身\n")?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    let error = windows
        .create(&server.registry, server.dir().join("memo"))
        .unwrap_err();

    assert!(matches!(error, CreateError::Exists { .. }));
    assert_eq!(
        error.notice(),
        Notice {
            title: "作れません",
            body: "memo.md は既にあります".into(),
        }
    );
    assert_eq!(fs::read_to_string(&memo)?, "中身\n");
    assert!(!server.dir().join("memo").exists());
    assert!(windows.is_empty());
    assert_eq!(list_documents(&client).await?, json!([]));
    client.cancel().await?;
    server.stop().await
}

// ---- 保存・閉じる（FILE-005・FILE-006・FILE-030・FILE-036・FILE-037・FILE-061〜FILE-068）と APP-008 の本体の側 ----

/// 書き込みの権限がないときの帯・ダイアログの本文。
const NO_PERMISSION: &str = "保存できません: 書き込みの権限がありません";

/// 「3 秒待っても」の長さ。
const QUIET: Duration = Duration::from_secs(3);

/// 本体が知らせた保存の状態から作った、ウィンドウの題名の移り変わり。
#[derive(Clone, Default)]
struct Titles(Arc<Mutex<Vec<String>>>);

impl Titles {
    fn windows(&self) -> DocumentWindows {
        let titles = self.0.clone();
        DocumentWindows::with_save_status_listener(Arc::new(
            move |_label: &str, name: &str, status: &SaveStatus| {
                titles
                    .lock()
                    .unwrap()
                    .push(window_title(name, status.dirty));
            },
        ))
    }

    fn last(&self) -> Option<String> {
        self.0.lock().unwrap().last().cloned()
    }
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).expect("ファイルを読める")
}

/// 更新日時を古くしておき、書いたら新しくなることを、時間を待たずに確かめる。
fn make_old(path: &Path) -> anyhow::Result<SystemTime> {
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    fs::File::options()
        .write(true)
        .open(path)?
        .set_modified(old)?;
    Ok(old)
}

/// `path` の書き込みの権限を外す。権限を外しても書けてしまう（root で動いている）ときは偽を返す。
#[cfg(unix)]
fn remove_write_permission(path: &Path) -> anyhow::Result<bool> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o444))?;
    Ok(fs::OpenOptions::new().append(true).open(path).is_err())
}

#[cfg(unix)]
fn restore_write_permission(path: &Path) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o644))?;
    Ok(())
}

/// 一時フォルダのファイルの名前。
fn file_names(dir: &Path) -> anyhow::Result<Vec<String>> {
    let mut names = fs::read_dir(dir)?
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect::<anyhow::Result<Vec<_>>>()?;
    names.sort();
    Ok(names)
}

fn dirty(windows: &DocumentWindows, label: &str) -> bool {
    windows.save_status(label).is_some_and(|s| s.dirty)
}

#[tokio::test]
async fn file_061_typed_text_is_not_written_until_cmd_s() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let titles = Titles::default();
    let windows = titles.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;

    window.type_at_end(&windows, "追記")?;
    tokio::time::sleep(QUIET).await;

    assert_eq!(read(&a), "一\n");
    assert_eq!(titles.last().as_deref(), Some("a.md ●"));
    assert!(dirty(&windows, &window.label), "タブに ● が出る");

    let pressed = Instant::now();
    windows.save(&window.label)?;

    assert!(pressed.elapsed() < Duration::from_secs(1));
    assert!(read(&a).ends_with("追記"));
    assert_eq!(titles.last().as_deref(), Some("a.md"));
    assert!(!dirty(&windows, &window.label));
    server.stop().await
}

#[tokio::test]
async fn file_062_undoing_back_to_the_saved_text_clears_the_mark_without_writing()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let old = make_old(&a)?;
    let titles = Titles::default();
    let windows = titles.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;

    window.type_at_end(&windows, "x")?;
    assert_eq!(titles.last().as_deref(), Some("a.md ●"));
    // Cmd+Z: 打った x を消す。
    window.delete_at(&windows, 2, 1)?;

    assert_eq!(window.content(), "一\n");
    assert_eq!(titles.last().as_deref(), Some("a.md"));
    assert!(!dirty(&windows, &window.label));
    assert_eq!(read(&a), "一\n");
    assert_eq!(fs::metadata(&a)?.modified()?, old);
    server.stop().await
}

#[tokio::test]
async fn file_063_agent_replace_text_is_not_written_until_cmd_s() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一行目\n二行目\n三行目\n")?;
    let titles = Titles::default();
    let windows = titles.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;

    structured(
        &call(
            &client,
            "replace_text",
            json!({"path": path_str(&a), "oldText": "二行目", "newText": "書き換えた行"}),
        )
        .await?,
    );
    tokio::time::sleep(QUIET).await;

    assert_eq!(read(&a), "一行目\n二行目\n三行目\n");
    let read_back =
        structured(&call(&client, "read_document", json!({"path": path_str(&a)})).await?);
    assert_eq!(
        read_back["content"].as_str().unwrap().lines().nth(1),
        Some("2\t書き換えた行")
    );
    assert_eq!(titles.last().as_deref(), Some("a.md ●"));

    windows.save(&window.label)?;

    assert_eq!(read(&a).lines().nth(1), Some("書き換えた行"));
    assert_eq!(titles.last().as_deref(), Some("a.md"));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_064_cmd_w_right_after_typing_asks_and_save_writes_then_closes() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    window.type_at_end(&windows, "追記")?;

    // Cmd+W（タブを閉じる）。タブが 1 つのウィンドウの閉じるボタンも、対象は同じこの文書。
    let mut closer = Closer::new(&windows, &server.registry, &[&window.label]);
    let Step::Confirm { documents, dialog } = closer.next() else {
        panic!("確かめのダイアログが出る");
    };
    assert_eq!(documents, std::slice::from_ref(&window.label));
    assert_eq!(dialog.title, "“a.md” への変更を保存しますか？");
    assert_eq!(dialog.body, "保存しないと、変更は失われます。");
    assert_eq!(
        [dialog.save, dialog.dont_save, dialog.cancel],
        ["保存", "保存しない", "キャンセル"]
    );
    assert!(windows.document(&window.label).is_some(), "まだ閉じない");

    closer.confirm(Answer::Save);
    assert_eq!(closer.next(), Step::Close);

    assert_eq!(read(&a), "一\n追記");
    assert!(windows.is_empty());
    assert_eq!(list_documents(&client).await?, json!([]));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_065_dont_save_closes_without_writing_and_cancel_keeps_the_tab() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    window.type_at_end(&windows, "追記")?;

    // 「キャンセル」: 閉じず、打った内容と ● が残る。
    let mut closer = Closer::new(&windows, &server.registry, &[&window.label]);
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::Cancel);
    assert_eq!(closer.next(), Step::Cancelled);
    assert_eq!(
        windows.document(&window.label).unwrap().content(),
        "一\n追記"
    );
    assert!(dirty(&windows, &window.label));
    assert_eq!(list_documents(&client).await?.as_array().unwrap().len(), 1);

    // 「保存しない」: 書かずに閉じる。
    let mut closer = Closer::new(&windows, &server.registry, &[&window.label]);
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::DontSave);
    assert_eq!(closer.next(), Step::Close);

    assert_eq!(read(&a), "一\n");
    assert_eq!(list_documents(&client).await?, json!([]));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_066_cmd_w_without_changes_closes_without_asking_or_writing() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let old = make_old(&a)?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;

    let mut closer = Closer::new(&windows, &server.registry, &[&window.label]);

    assert_eq!(closer.next(), Step::Close);
    assert!(windows.is_empty());
    assert_eq!(fs::metadata(&a)?.modified()?, old);
    server.stop().await
}

#[cfg(unix)]
#[tokio::test]
async fn file_067_unwritable_file_shows_the_banner_only_on_cmd_s() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    if !remove_write_permission(&a)? {
        eprintln!("権限を外しても書けるので確かめない（root で動いている）");
        return server.stop().await;
    }
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;

    window.type_at_end(&windows, "追記")?;
    tokio::time::sleep(QUIET).await;
    let quiet = windows.save_status(&window.label).unwrap();

    let saved = windows.save(&window.label);
    let failed = windows.save_status(&window.label).unwrap();
    let bytes = fs::read(&a)?;
    let names = file_names(&server.dir())?;
    window.type_at_end(&windows, "!")?;
    tokio::time::sleep(QUIET).await;
    let after_editing = fs::read(&a)?;
    restore_write_permission(&a)?;

    assert_eq!(quiet.error, None, "保存するまで帯は出ない");
    assert_eq!(saved.unwrap_err().message(), NO_PERMISSION);
    assert_eq!(failed.error.as_deref(), Some(NO_PERMISSION));
    assert!(failed.dirty);
    assert_eq!(bytes, "一\n".as_bytes());
    assert_eq!(names, vec!["a.md".to_owned()]);
    assert_eq!(
        after_editing,
        "一\n".as_bytes(),
        "編集し直しても書き直さない"
    );

    windows.save(&window.label)?;

    assert_eq!(read(&a), "一\n追記!");
    let status = windows.save_status(&window.label).unwrap();
    assert_eq!(status.error, None);
    assert!(!status.dirty);
    server.stop().await
}

#[cfg(unix)]
#[tokio::test]
async fn file_068_unwritable_file_on_cmd_w_and_save_asks_cannot_close() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    if !remove_write_permission(&a)? {
        eprintln!("権限を外しても書けるので確かめない（root で動いている）");
        return server.stop().await;
    }
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;
    window.type_at_end(&windows, "追記")?;

    // Cmd+W から「保存」: 書けないので閉じず、閉じられないときのダイアログを出す。
    let mut closer = Closer::new(&windows, &server.registry, &[&window.label]);
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::Save);
    let Step::CannotClose { document, dialog } = closer.next() else {
        panic!("閉じられないときのダイアログが出る");
    };
    assert_eq!(document, window.label);
    assert_eq!(dialog.title, "閉じられません");
    assert_eq!(dialog.body, NO_PERMISSION);
    assert_eq!(
        [dialog.discard, dialog.cancel],
        ["保存せずに閉じる", "キャンセル"]
    );

    // 「キャンセル」: タブと編集した内容が残り、list_documents にも出る。
    closer.cannot_close(false);
    assert_eq!(closer.next(), Step::Cancelled);
    assert_eq!(
        windows.document(&window.label).unwrap().content(),
        "一\n追記"
    );
    assert_eq!(
        list_documents(&client).await?,
        json!([{"documentId": "doc-1", "path": path_str(&a), "name": "a.md", "lineCount": 2, "kind": "text", "unsaved": true}])
    );

    // もう一度 Cmd+W から「保存」・「保存せずに閉じる」。
    let mut closer = Closer::new(&windows, &server.registry, &[&window.label]);
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::Save);
    assert!(matches!(closer.next(), Step::CannotClose { .. }));
    closer.cannot_close(true);
    assert_eq!(closer.next(), Step::Close);
    let bytes = fs::read(&a)?;
    let names = file_names(&server.dir())?;
    restore_write_permission(&a)?;

    assert!(windows.is_empty());
    assert_eq!(bytes, "一\n".as_bytes());
    assert_eq!(names, vec!["a.md".to_owned()]);
    assert_eq!(list_documents(&client).await?, json!([]));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_005_adding_a_line_to_a_crlf_file_and_cmd_s_writes_every_line_ending_as_crlf()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let crlf = server.write("crlf.md", "a\r\nb\r\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &crlf)?;

    window.type_at_end(&windows, "c\n")?;
    windows.save(&window.label)?;

    let bytes = fs::read(&crlf)?;
    assert_eq!(bytes, b"a\r\nb\r\nc\r\n");
    for (i, b) in bytes.iter().enumerate() {
        if *b == b'\n' {
            assert!(i > 0 && bytes[i - 1] == b'\r', "{bytes:?}");
        }
    }
    server.stop().await
}

#[tokio::test]
async fn file_006_editing_a_bom_file_and_cmd_s_keeps_the_bom() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let bom = server.dir().join("bom.md");
    fs::write(&bom, b"\xEF\xBB\xBF\xE4\xB8\x80\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &bom)?;

    window.type_at_end(&windows, "追記")?;
    windows.save(&window.label)?;

    let mut expected = b"\xEF\xBB\xBF".to_vec();
    expected.extend_from_slice("一\n追記".as_bytes());
    assert_eq!(fs::read(&bom)?, expected);
    server.stop().await
}

#[cfg(unix)]
#[tokio::test]
async fn file_036_cmd_s_keeps_mode_0640() -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    fs::set_permissions(&a, fs::Permissions::from_mode(0o640))?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;

    window.type_at_end(&windows, "追記")?;
    windows.save(&window.label)?;

    assert_eq!(read(&a), "一\n追記");
    assert_eq!(fs::metadata(&a)?.permissions().mode() & 0o7777, 0o640);
    server.stop().await
}

#[tokio::test]
async fn file_037_cmd_s_without_changes_writes_the_same_content_now() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n二\n")?;
    let old = make_old(&a)?;
    let windows = DocumentWindows::new();
    let opened = windows.open(&server.registry, &a)?;
    assert_eq!(fs::metadata(&a)?.modified()?, old);

    windows.save(&opened.label)?;

    // 待たずに（呼んだ時点で）書かれている。
    assert!(fs::metadata(&a)?.modified()? > old);
    assert_eq!(fs::read(&a)?, "一\n二\n".as_bytes());
    server.stop().await
}

#[tokio::test]
async fn file_030_two_lines_typed_into_a_new_file_are_saved_with_lf() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let new = server.dir().join("new.md");
    let windows = DocumentWindows::new();
    let created = windows.create(&server.registry, &new)?;
    assert_eq!(fs::read(&new)?, b"");
    // 作ったウィンドウ（同じラベル）につなぐ。
    let window = FakeWindow::open(&windows, &server, &new)?;
    assert_eq!(window.label, created.label);

    window.type_at_end(&windows, "一行目\n二行目\n")?;
    windows.save(&window.label)?;

    assert_eq!(fs::read(&new)?, "一行目\n二行目\n".as_bytes());
    assert!(!fs::read(&new)?.contains(&b'\r'));
    server.stop().await
}

/// APP-008 の本体の側。開始ウィンドウを出すのは `src-tauri/`（docs/manual-tests/files.md で確かめる）。
#[tokio::test]
async fn app_008_closing_every_document_window_empties_list_documents() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let b = server.write("b.md", "二\n")?;
    let windows = DocumentWindows::new();
    let first = FakeWindow::open(&windows, &server, &a)?;
    let second = FakeWindow::open(&windows, &server, &b)?;
    let client = server.connect().await?;

    for label in [&first.label, &second.label] {
        assert_eq!(
            Closer::new(&windows, &server.registry, &[label]).next(),
            Step::Close
        );
    }

    assert!(windows.is_empty());
    assert_eq!(list_documents(&client).await?, json!([]));
    client.cancel().await?;
    server.stop().await
}

/// 「日本語\n二行目\n」を Shift_JIS で書いたもの。
const SJIS: &[u8] = b"\x93\xFA\x96\x7B\x8C\xEA\n\x93\xF1\x8D\x73\x96\xDA\n";

async fn read_content(client: &Client, path: &Path) -> anyhow::Result<Value> {
    Ok(structured(&call(client, "read_document", json!({"path": path_str(path)})).await?)["content"].clone())
}

#[tokio::test]
async fn file_132_shift_jis_file_opens_and_saves_in_shift_jis() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let sjis = server.dir().join("sjis.txt");
    fs::write(&sjis, SJIS)?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    let window = FakeWindow::open(&windows, &server, &sjis)?;

    assert_eq!(read_content(&client, &sjis).await?, "1\t日本語\n2\t二行目");
    structured(
        &call(
            &client,
            "insert_text",
            json!({"path": path_str(&sjis), "at": "end", "text": "追記"}),
        )
        .await?,
    );
    windows.save(&window.label)?;

    // 「追記」の Shift_JIS は 92 C7 8B 4C。
    assert_eq!(
        fs::read(&sjis)?,
        [SJIS, b"\x92\xC7\x8B\x4C".as_slice()].concat()
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_133_euc_jp_and_iso_2022_jp_files_open_and_save_in_their_encoding()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    // 「日本語\n」の EUC-JP と ISO-2022-JP。
    let euc = server.dir().join("euc.txt");
    fs::write(&euc, b"\xC6\xFC\xCB\xDC\xB8\xEC\n")?;
    let jis = server.dir().join("jis.txt");
    fs::write(&jis, b"\x1B$BF|K\\8l\x1B(B\n")?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    let euc_window = FakeWindow::open(&windows, &server, &euc)?;
    let jis_window = FakeWindow::open(&windows, &server, &jis)?;

    assert_eq!(read_content(&client, &euc).await?, "1\t日本語");
    assert_eq!(read_content(&client, &jis).await?, "1\t日本語");
    euc_window.type_at_end(&windows, "あ")?;
    jis_window.type_at_end(&windows, "あ")?;
    windows.save(&euc_window.label)?;
    windows.save(&jis_window.label)?;

    // 「あ」の EUC-JP は A4 A2、ISO-2022-JP は ESC $ B 24 22 ESC ( B。
    assert_eq!(fs::read(&euc)?, b"\xC6\xFC\xCB\xDC\xB8\xEC\n\xA4\xA2");
    assert_eq!(fs::read(&jis)?, b"\x1B$BF|K\\8l\x1B(B\n\x1B$B$\"\x1B(B");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_134_utf16_with_bom_opens_and_saves_in_utf16_with_the_bom() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let le = server.dir().join("u16.txt");
    fs::write(&le, b"\xFF\xFEa\0\n\0")?;
    let be = server.dir().join("u16be.txt");
    fs::write(&be, b"\xFE\xFF\0a\0\n")?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    let le_window = FakeWindow::open(&windows, &server, &le)?;
    let be_window = FakeWindow::open(&windows, &server, &be)?;

    assert_eq!(read_content(&client, &le).await?, "1\ta");
    assert_eq!(read_content(&client, &be).await?, "1\ta");
    le_window.type_at_end(&windows, "あ")?;
    be_window.type_at_end(&windows, "あ")?;
    windows.save(&le_window.label)?;
    windows.save(&be_window.label)?;

    // 「あ」は U+3042。
    assert_eq!(fs::read(&le)?, b"\xFF\xFEa\0\n\0\x42\x30");
    assert_eq!(fs::read(&be)?, b"\xFE\xFF\0a\0\n\x30\x42");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_135_ascii_file_is_utf8_and_saves_without_bom() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.txt", "abc\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;

    window.type_at_end(&windows, "あ")?;
    windows.save(&window.label)?;

    assert_eq!(fs::read(&a)?, "abc\nあ".as_bytes());
    server.stop().await
}

/// `sjis.txt`（[`SJIS`]）を開き、エージェントが `replace_text` で 1 行目の末尾に `😀` を入れた状態（FILE-136 の途中まで）。
async fn shift_jis_with_emoji() -> anyhow::Result<(
    TestServer,
    std::path::PathBuf,
    Titles,
    DocumentWindows,
    FakeWindow,
)> {
    let server = TestServer::start().await?;
    let sjis = server.dir().join("sjis.txt");
    fs::write(&sjis, SJIS)?;
    let titles = Titles::default();
    let windows = titles.windows();
    let window = FakeWindow::open(&windows, &server, &sjis)?;
    let client = server.connect().await?;

    let result = call(
        &client,
        "replace_text",
        json!({"path": path_str(&sjis), "oldText": "日本語", "newText": "日本語😀"}),
    )
    .await?;
    assert_ne!(result.is_error, Some(true), "{}", error_text(&result));
    assert_eq!(
        read_content(&client, &sjis).await?,
        "1\t日本語😀\n2\t二行目"
    );
    client.cancel().await?;
    Ok((server, sjis, titles, windows, window))
}

/// FILE-136・FILE-137 の帯とダイアログの本文。
const UNREPRESENTABLE: &str =
    "保存できません: Shift_JIS で表せない文字があります（1 行 4 列の「😀」）";

#[tokio::test]
async fn file_136_unrepresentable_character_is_accepted_but_not_written() -> anyhow::Result<()> {
    let (server, sjis, titles, windows, window) = shift_jis_with_emoji().await?;

    let error = windows.save(&window.label).unwrap_err();

    assert_eq!(error.message(), UNREPRESENTABLE);
    assert_eq!(
        windows.save_status(&window.label).unwrap().error.as_deref(),
        Some(UNREPRESENTABLE)
    );
    assert_eq!(fs::read(&sjis)?, SJIS);
    assert_eq!(titles.last().as_deref(), Some("sjis.txt ●"));

    // 😀 を消して Cmd+S。
    window.process(&windows)?;
    let emoji = window.content().find('😀').unwrap();
    let index = u32::try_from(window.content()[..emoji].encode_utf16().count())?;
    window.delete_at(&windows, index, 2)?;
    windows.save(&window.label)?;

    assert_eq!(fs::read(&sjis)?, SJIS);
    let status = windows.save_status(&window.label).unwrap();
    assert_eq!(status.error, None);
    assert!(!status.dirty);
    assert_eq!(titles.last().as_deref(), Some("sjis.txt"));
    server.stop().await
}

#[tokio::test]
async fn file_137_cmd_w_save_with_unrepresentable_character_cannot_close() -> anyhow::Result<()> {
    let (server, sjis, _titles, windows, window) = shift_jis_with_emoji().await?;

    let mut closer = Closer::new(&windows, &server.registry, &[&window.label]);
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::Save);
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
            UNREPRESENTABLE,
            "保存せずに閉じる",
            "キャンセル"
        )
    );
    closer.cannot_close(false);
    assert_eq!(closer.next(), Step::Cancelled);
    assert!(windows.document(&window.label).is_some(), "タブは閉じない");
    assert_eq!(fs::read(&sjis)?, SJIS);
    server.stop().await
}

#[tokio::test]
async fn file_140_new_file_is_written_as_utf8_without_bom() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let new = server.dir().join("new.md");
    let windows = DocumentWindows::new();
    let created = windows.create(&server.registry, &new)?;
    // 作ったウィンドウ（同じラベル）につなぐ。
    let window = FakeWindow::open(&windows, &server, &new)?;
    assert_eq!(window.label, created.label);

    window.type_at_end(&windows, "あ")?;
    windows.save(&window.label)?;

    assert_eq!(fs::read(&new)?, b"\xE3\x81\x82");
    server.stop().await
}

// ---- 文字コードを指定して開き直す（FILE-143〜FILE-152・APP-070・APP-071 の本体の側） ----
// 「メニュー・下端の欄で `{文字コード}` を選ぶ」は `DocumentWindows::reopen` を呼ぶこと、「確かめのシートが出る・出ない」は
// 選んだ時点の保存の状態の `dirty`（未保存なら `reopen::confirmation` のシートを出してから呼ぶ。`src-tauri/src/reopen.rs`）、
// 確かめの「キャンセル」は呼ばないこと、「開き直せませんのシート」は `ReopenError::failure` の値、「下端の欄の文字コード」は
// 保存の状態の `encoding`・`bom` から作る表示の名前、「知らせ `{表示の名前} で開き直しました`」の表示の名前も同じもの、
// 「一覧と ✓」は `reopen::choices` に読み替える。帯はファイルを監視せずに開き、監視の知らせを `check_file` を呼ぶことに
// して出す（実時間で待たない）。シート・メニュー・ポップアップが画面に出ることは `e2e/files.spec.ts` と
// `docs/manual-tests/files.md` で確かめる。

/// Shift_JIS で `日本語\n` と書いた 7 バイト（推測で `windows-1250` になる）。
const SHORT_SJIS: &[u8] = b"\x93\xFA\x96\x7B\x8C\xEA\n";

/// 下端の欄に出す文字コードの表示の名前（知らせ `{表示の名前} で開き直しました` の表示の名前も同じ）。
fn encoding_shown(windows: &DocumentWindows, label: &str) -> String {
    let status = windows.save_status(label).expect("開いている");
    with_editor_core::text::Charset::from_name(&status.encoding)
        .unwrap_or_else(|| panic!("文字コードの名前: {}", status.encoding))
        .display_name(status.bom)
}

/// 開き直す一覧の項目の名前と ✓・区切り（`|` は区切り、`✓` は ✓ の付いた項目）。
fn shown_choices(current: Option<with_editor_core::text::Charset>) -> Vec<String> {
    let mut shown = Vec::new();
    for choice in with_editor_core::reopen::choices(current) {
        if choice.separator_before {
            shown.push("|".to_owned());
        }
        let name = choice.charset.name();
        shown.push(if choice.checked {
            format!("✓{name}")
        } else {
            name.to_owned()
        });
    }
    shown
}

fn current_charset(
    windows: &DocumentWindows,
    label: &str,
) -> Option<with_editor_core::text::Charset> {
    with_editor_core::text::Charset::from_name(
        &windows.save_status(label).expect("開いている").encoding,
    )
}

#[tokio::test]
async fn file_143_reopening_a_windows_1250_guess_as_shift_jis_reads_and_saves_shift_jis()
-> anyhow::Result<()> {
    use with_editor_core::text::Charset;
    let server = TestServer::start().await?;
    let s = server.dir().join("s.txt");
    fs::write(&s, SHORT_SJIS)?;
    let windows = DocumentWindows::new().without_watching();
    let client = server.connect().await?;
    let window = FakeWindow::open(&windows, &server, &s)?;
    assert_eq!(encoding_shown(&windows, &window.label), "windows-1250");
    assert!(!dirty(&windows, &window.label), "確かめのシートは出ない");

    windows.reopen(&window.label, Charset::SHIFT_JIS)?;

    assert_eq!(read_content(&client, &s).await?, "1\t日本語");
    assert_eq!(encoding_shown(&windows, &window.label), "Shift_JIS");
    assert!(!dirty(&windows, &window.label), "未保存の印は出ない");
    window.process(&windows)?;
    assert_eq!(window.content(), "日本語\n");

    window.type_at_end(&windows, "追記")?;
    windows.save(&window.label)?;

    // 「追記」の Shift_JIS は 92 C7 8B 4C。
    assert_eq!(
        fs::read(&s)?,
        [SHORT_SJIS, b"\x92\xC7\x8B\x4C".as_slice()].concat()
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_144_utf8_a_reopened_as_shift_jis_shows_the_invalid_sheet_and_changes_nothing()
-> anyhow::Result<()> {
    use with_editor_core::{reopen::ReopenError, text::Charset};
    let server = TestServer::start().await?;
    let a = server.write("a.txt", "あ")?;
    let windows = DocumentWindows::new().without_watching();
    let client = server.connect().await?;
    let window = FakeWindow::open(&windows, &server, &a)?;
    assert!(!dirty(&windows, &window.label));

    let error = windows
        .reopen(&window.label, Charset::SHIFT_JIS)
        .unwrap_err();

    assert!(matches!(error, ReopenError::Invalid(_)), "{error:?}");
    let sheet = error.failure("a.txt").expect("シートが出る");
    assert_eq!(sheet.title, "“a.txt”を Shift_JIS で開き直せません");
    assert_eq!(sheet.body, "Shift_JIS として正しくない部分があります。");
    assert_eq!(read_content(&client, &a).await?, "1\tあ");
    assert_eq!(encoding_shown(&windows, &window.label), "UTF-8");
    assert!(!dirty(&windows, &window.label));
    assert_eq!(fs::read(&a)?, "あ".as_bytes());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_145_unsaved_document_asks_and_cancel_keeps_and_reopen_reads_the_disk()
-> anyhow::Result<()> {
    use with_editor_core::{reopen, text::Charset};
    let server = TestServer::start().await?;
    let a = server.write("a.txt", "abc\n")?;
    let windows = DocumentWindows::new().without_watching();
    let client = server.connect().await?;
    let window = FakeWindow::open(&windows, &server, &a)?;
    window.type_at_end(&windows, "x")?;

    // UTF-8 を選んだ: 未保存なので確かめのシートが出る。
    assert!(dirty(&windows, &window.label), "確かめのシートが出る");
    let sheet = reopen::confirmation("a.txt", Charset::UTF_8);
    assert_eq!(
        (sheet.title.as_str(), sheet.body, sheet.reopen, sheet.cancel),
        (
            "“a.txt”を UTF-8 で開き直しますか?",
            "保存していない変更は失われます。",
            "開き直す",
            "キャンセル"
        )
    );
    // 「キャンセル」: 何もしない。
    assert_eq!(read_content(&client, &a).await?, "1\tabc\n2\tx");
    assert!(dirty(&windows, &window.label), "未保存の印が残る");

    // もう一度選んで「開き直す」。
    assert!(dirty(&windows, &window.label), "もう一度シートが出る");
    windows.reopen(&window.label, Charset::UTF_8)?;

    assert_eq!(read_content(&client, &a).await?, "1\tabc");
    assert!(!dirty(&windows, &window.label), "未保存の印が消える");
    assert_eq!(encoding_shown(&windows, &window.label), "UTF-8");
    assert_eq!(read(&a), "abc\n", "ファイルは変わらない");
    window.process(&windows)?;
    assert_eq!(window.content(), "abc\n");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_146_reopen_that_fails_after_the_confirmation_keeps_the_unsaved_changes()
-> anyhow::Result<()> {
    use with_editor_core::{reopen::ReopenError, text::Charset};
    let server = TestServer::start().await?;
    let a = server.write("a.txt", "あ")?;
    let windows = DocumentWindows::new().without_watching();
    let client = server.connect().await?;
    let window = FakeWindow::open(&windows, &server, &a)?;
    window.type_at_end(&windows, "x")?;
    assert!(dirty(&windows, &window.label), "確かめのシートが出る");

    // 確かめのシートで「開き直す」。
    let error = windows
        .reopen(&window.label, Charset::SHIFT_JIS)
        .unwrap_err();

    assert!(matches!(error, ReopenError::Invalid(_)), "{error:?}");
    assert_eq!(
        error.failure("a.txt").expect("シートが出る").title,
        "“a.txt”を Shift_JIS で開き直せません"
    );
    assert_eq!(read_content(&client, &a).await?, "1\tあx");
    assert!(dirty(&windows, &window.label), "未保存の印が残る");
    assert_eq!(encoding_shown(&windows, &window.label), "UTF-8");
    window.process(&windows)?;
    assert_eq!(window.content(), "あx");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_147_reopen_adds_no_agent_edit_and_keeps_the_document_id_and_path()
-> anyhow::Result<()> {
    use with_editor_core::text::Charset;
    let server = TestServer::start().await?;
    let s = server.dir().join("s.txt");
    fs::write(&s, SHORT_SJIS)?;
    let windows = DocumentWindows::new().without_watching();
    let client = server.connect().await?;
    let window = FakeWindow::open(&windows, &server, &s)?;
    let before = list_documents(&client).await?;
    let agent_edits = || {
        windows
            .document(&window.label)
            .expect("文書")
            .agent_edits_and_subscribe()
            .0
            .len()
    };
    assert_eq!(agent_edits(), 0);

    windows.reopen(&window.label, Charset::SHIFT_JIS)?;

    assert_eq!(agent_edits(), 0, "エージェントの編集の一覧に項目が増えない");
    let after = list_documents(&client).await?;
    assert_eq!(after[0]["documentId"], before[0]["documentId"]);
    assert_eq!(after[0]["path"], before[0]["path"]);
    assert_eq!(after[0]["path"], json!(path_str(&s)));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_148_reopen_is_refused_while_the_file_is_missing() -> anyhow::Result<()> {
    use with_editor_core::{reopen::ReopenError, save::Checked, text::Charset};
    let server = TestServer::start().await?;
    let a = server.write("a.txt", "abc\n")?;
    let windows = DocumentWindows::new().without_watching();
    let client = server.connect().await?;
    let window = FakeWindow::open(&windows, &server, &a)?;

    fs::remove_file(&a)?;
    assert_eq!(windows.check_file(&window.label), Some(Checked::Missing));
    assert!(windows.save_status(&window.label).unwrap().missing);

    // 押せない項目・要素の代わりに直接呼んでも、何も変わらず、シートも出さない。
    let error = windows.reopen(&window.label, Charset::UTF_8).unwrap_err();
    assert!(matches!(error, ReopenError::Missing), "{error:?}");
    assert!(error.failure("a.txt").is_none());
    assert_eq!(read_content(&client, &a).await?, "1\tabc");
    assert!(windows.save_status(&window.label).unwrap().missing);
    assert!(!a.exists());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_149_reopening_as_utf8_while_the_invalid_encoding_banner_is_shown_imports_the_file()
-> anyhow::Result<()> {
    use with_editor_core::{save::Checked, text::Charset};
    let server = TestServer::start().await?;
    let sjis = server.dir().join("sjis.txt");
    fs::write(&sjis, SJIS)?;
    let windows = DocumentWindows::new().without_watching();
    let client = server.connect().await?;
    let window = FakeWindow::open(&windows, &server, &sjis)?;
    assert_eq!(encoding_shown(&windows, &window.label), "Shift_JIS");

    let temp = sjis.with_file_name(".external.tmp");
    fs::write(&temp, "あ\n")?;
    fs::rename(&temp, &sjis)?;
    assert_eq!(
        windows.check_file(&window.label),
        Some(Checked::InvalidEncoding)
    );
    let status = windows.save_status(&window.label).unwrap();
    assert_eq!(
        status
            .invalid_encoding
            .as_deref()
            .map(with_editor_core::save::invalid_encoding_message)
            .as_deref(),
        Some("アプリの外で Shift_JIS として正しくない内容に変わったため、取り込みませんでした")
    );
    assert!(!status.dirty, "確かめのシートは出ない");

    windows.reopen(&window.label, Charset::UTF_8)?;

    assert_eq!(read_content(&client, &sjis).await?, "1\tあ");
    let status = windows.save_status(&window.label).unwrap();
    assert_eq!(status.invalid_encoding, None, "帯が消える: {status:?}");
    assert!(!status.dirty, "{status:?}");
    assert_eq!(encoding_shown(&windows, &window.label), "UTF-8");
    client.cancel().await?;
    server.stop().await
}

#[cfg(unix)]
#[tokio::test]
async fn file_150_unreadable_file_shows_the_cannot_reopen_sheet_with_the_reason()
-> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    use with_editor_core::{reopen::ReopenError, text::Charset};
    let server = TestServer::start().await?;
    let a = server.write("a.txt", "abc\n")?;
    let windows = DocumentWindows::new().without_watching();
    let client = server.connect().await?;
    let window = FakeWindow::open(&windows, &server, &a)?;
    fs::set_permissions(&a, fs::Permissions::from_mode(0o000))?;
    if fs::read(&a).is_ok() {
        // root で動いていて権限を外しても読める。
        fs::set_permissions(&a, fs::Permissions::from_mode(0o644))?;
        return server.stop().await;
    }
    // 「開く」の `開けません: {理由}` の理由（同じく読めないファイルを開いたとき）。
    let other = server.write("other.txt", "x")?;
    fs::set_permissions(&other, fs::Permissions::from_mode(0o000))?;
    let open_notice = windows.open(&server.registry, &other).unwrap_err().notice();

    let result = windows.reopen(&window.label, Charset::UTF_8);
    fs::set_permissions(&a, fs::Permissions::from_mode(0o644))?;
    fs::set_permissions(&other, fs::Permissions::from_mode(0o644))?;

    let error = result.unwrap_err();
    assert!(matches!(error, ReopenError::Unreadable(_)), "{error:?}");
    let sheet = error.failure("a.txt").expect("シートが出る");
    assert_eq!(sheet.title, "“a.txt”を開き直せません");
    let reason = open_notice
        .body
        .strip_prefix("開けません: ")
        .expect("開けません: {理由}");
    assert!(!sheet.body.is_empty());
    assert_eq!(sheet.body, reason, "理由は「開く」と同じ文");
    assert_eq!(read_content(&client, &a).await?, "1\tabc");
    assert_eq!(encoding_shown(&windows, &window.label), "UTF-8");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_151_utf16_le_without_bom_is_read_without_the_binary_check_and_saved_without_bom()
-> anyhow::Result<()> {
    use with_editor_core::{save::Checked, text::Charset};
    let server = TestServer::start().await?;
    let a = server.write("a.txt", "a\n")?;
    let windows = DocumentWindows::new().without_watching();
    let client = server.connect().await?;
    let window = FakeWindow::open(&windows, &server, &a)?;

    let temp = a.with_file_name(".external.tmp");
    fs::write(&temp, b"a\0\n\0")?;
    fs::rename(&temp, &a)?;
    assert_eq!(windows.check_file(&window.label), Some(Checked::NotText));
    assert!(windows.save_status(&window.label).unwrap().not_text);

    windows.reopen(&window.label, Charset::UTF_16_LE)?;

    assert_eq!(read_content(&client, &a).await?, "1\ta");
    let status = windows.save_status(&window.label).unwrap();
    assert!(!status.not_text, "帯が消える: {status:?}");
    assert_eq!(encoding_shown(&windows, &window.label), "UTF-16 LE");

    window.process(&windows)?;
    window.type_at_end(&windows, "あ")?;
    windows.save(&window.label)?;

    assert_eq!(fs::read(&a)?, b"a\0\n\0\x42\x30");
    // そのあとの監視の読み込み（3 秒の間に届く知らせ）でも、テキストでない内容の帯は出ない。
    let checked = windows.check_file(&window.label);
    assert_ne!(checked, Some(Checked::NotText));
    let status = windows.save_status(&window.label).unwrap();
    assert!(!status.not_text && !status.dirty, "{status:?}");
    assert_eq!(read_content(&client, &a).await?, "1\ta\n2\tあ");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_152_bom_is_kept_for_the_same_encoding_and_not_stripped_by_windows_1252()
-> anyhow::Result<()> {
    use with_editor_core::text::Charset;
    let server = TestServer::start().await?;
    let bom = server.dir().join("bom.txt");
    fs::write(&bom, b"\xEF\xBB\xBFa\n")?;
    let windows = DocumentWindows::new().without_watching();
    let client = server.connect().await?;
    let window = FakeWindow::open(&windows, &server, &bom)?;
    assert_eq!(encoding_shown(&windows, &window.label), "UTF-8（BOM 付き）");

    windows.reopen(&window.label, Charset::UTF_8)?;

    assert_eq!(encoding_shown(&windows, &window.label), "UTF-8（BOM 付き）");
    assert_eq!(read_content(&client, &bom).await?, "1\ta");

    windows.reopen(&window.label, Charset::WINDOWS_1252)?;

    assert_eq!(read_content(&client, &bom).await?, "1\tï»¿a");
    assert_eq!(encoding_shown(&windows, &window.label), "windows-1252");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_152_reopening_with_the_same_encoding_reads_the_file_again() -> anyhow::Result<()> {
    use with_editor_core::text::Charset;
    let server = TestServer::start().await?;
    let a = server.write("a.txt", "abc\n")?;
    let windows = DocumentWindows::new().without_watching();
    let client = server.connect().await?;
    let window = FakeWindow::open(&windows, &server, &a)?;
    // 監視の知らせが届く前に、ファイルが変わっている。
    fs::write(&a, "def\n")?;

    windows.reopen(&window.label, Charset::UTF_8)?;

    assert_eq!(read_content(&client, &a).await?, "1\tdef");
    assert!(!dirty(&windows, &window.label));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn app_070_app_071_choices_are_in_order_and_only_the_current_encoding_is_checked()
-> anyhow::Result<()> {
    use with_editor_core::text::Charset;
    let server = TestServer::start().await?;
    let a = server.write("a.txt", "abc\n")?;
    let s = server.dir().join("s.txt");
    fs::write(&s, SHORT_SJIS)?;
    let windows = DocumentWindows::new().without_watching();
    let a_window = FakeWindow::open(&windows, &server, &a)?;
    let s_window = FakeWindow::open(&windows, &server, &s)?;

    assert_eq!(encoding_shown(&windows, &a_window.label), "UTF-8");
    assert_eq!(
        shown_choices(current_charset(&windows, &a_window.label)),
        [
            "✓UTF-8",
            "UTF-16 LE",
            "UTF-16 BE",
            "Shift_JIS",
            "EUC-JP",
            "ISO-2022-JP",
            "|",
            "windows-1252",
            "GBK",
            "Big5",
            "EUC-KR"
        ]
    );
    // 推測で windows-1250 になった文書では、どの項目にも ✓ が付かない。
    assert_eq!(encoding_shown(&windows, &s_window.label), "windows-1250");
    assert!(
        !shown_choices(current_charset(&windows, &s_window.label))
            .iter()
            .any(|c| c.starts_with('✓'))
    );
    // 選んでいるタブの文書の文字コードに ✓（開き直したあとの文字コード）。
    windows.reopen(&s_window.label, Charset::SHIFT_JIS)?;
    let shown = shown_choices(current_charset(&windows, &s_window.label));
    assert_eq!(
        shown
            .iter()
            .filter(|c| c.starts_with('✓'))
            .collect::<Vec<_>>(),
        ["✓Shift_JIS"]
    );
    // 前に文書のウィンドウがないとき（一覧は ✓ なし）。
    assert!(!shown_choices(None).iter().any(|c| c.starts_with('✓')));
    server.stop().await
}
