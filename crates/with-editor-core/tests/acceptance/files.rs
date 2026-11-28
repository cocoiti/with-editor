//! 受け入れテスト: `docs/spec/files.md` の「開く」「新しく作る」の本体の側。
//!
//! OS のファイルを選ぶ画面・保存先を決める画面で「選んだ」「決めた」は、そのパスを文書のウィンドウの登録
//! （`with_editor_core::sync::DocumentWindows`）の `open`・`create` に渡すことに読み替える。「ウィンドウが開く」は
//! 新しいラベルが振られること、「ウィンドウは増えず、既存のウィンドウが前に出る」は同じラベルが返ることに読み替える
//! （ラベルのウィンドウを出す・前に出すのは `src-tauri/src/commands/document.rs`）。ダイアログの題名と本文は
//! 本体が作る [`Notice`] の値で確かめる。
//!
//! FILE-024 は名前の欄に入れる既定の名前（`files::DEFAULT_NEW_FILE_NAME`）で確かめる。FILE-016 の画面の側は `e2e/files.spec.ts` で、
//! 画面の側（FILE-014〜FILE-018・FILE-019 の画面・FILE-022・FILE-024 の OS の画面・APP-032 と、ダイアログが OS の画面に出ること）は
//! `docs/manual-tests/files.md` の手順で確かめる。FILE-030 の「保存したとき改行が LF で書かれる」は
//! 自動保存（docs/spec/files.md の「自動保存」）の受け入れテストで確かめる。

use std::fs;

use serde_json::{Value, json};
use with_editor_core::{
    document::{LineEnding, OpenError},
    files::{CreateError, DEFAULT_NEW_FILE_NAME, Notice},
    sync::DocumentWindows,
};

use crate::support::{Client, TestServer, call, path_str, structured};

async fn list_documents(client: &Client) -> anyhow::Result<Value> {
    Ok(structured(&call(client, "list_documents", json!({})).await?)["documents"].clone())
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
async fn file_003_shift_jis_file_is_not_opened() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    // 「日本語」を Shift_JIS で書いたもの。
    let sjis = server.dir().join("sjis.txt");
    fs::write(&sjis, b"\x93\xfa\x96\x7b\x8c\xea\n")?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    let error = windows.open(&server.registry, &sjis).unwrap_err();

    assert!(matches!(error, OpenError::NotUtf8 { .. }));
    assert_eq!(
        error.notice(),
        Notice {
            title: "開けません",
            body: "UTF-8 のテキストではないため開けません".into(),
        }
    );
    assert!(windows.is_empty());
    assert_eq!(list_documents(&client).await?, json!([]));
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
        json!([{"path": path_str(&new), "name": "new.md", "lineCount": 1}])
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_020_same_name_in_different_folders_opens_two_windows_titled_a_md()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    fs::create_dir(server.dir().join("x"))?;
    fs::create_dir(server.dir().join("y"))?;
    let x = server.write("x/a.md", "x")?;
    let y = server.write("y/a.md", "y")?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    let first = windows.open(&server.registry, &x)?;
    let second = windows.open(&server.registry, &y)?;

    assert!(first.new && second.new);
    assert_ne!(first.label, second.label);
    assert_eq!(first.document.name(), "a.md");
    assert_eq!(second.document.name(), "a.md");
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
        json!([{"path": path_str(&a), "name": "a.md", "lineCount": 1}])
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
        json!([{"path": path_str(&chosen), "name": "untitled.md", "lineCount": 1}])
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

#[tokio::test]
async fn file_026_other_extension_is_not_created() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    let error = windows
        .create(&server.registry, server.dir().join("a.json"))
        .unwrap_err();

    assert!(matches!(error, CreateError::Extension { .. }));
    assert_eq!(
        error.notice(),
        Notice {
            title: "作れません",
            body: "拡張子は .md・.markdown・.txt のどれかにしてください".into(),
        }
    );
    assert!(!server.dir().join("a.json").exists());
    assert!(windows.is_empty());
    assert_eq!(list_documents(&client).await?, json!([]));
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
