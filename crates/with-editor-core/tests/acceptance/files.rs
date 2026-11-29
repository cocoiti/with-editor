//! 受け入れテスト: `docs/spec/files.md` の「開く」「新しく作る」の本体の側。
//!
//! OS のファイルを選ぶ画面・保存先を決める画面で「選んだ」「決めた」は、そのパスを文書の登録
//! （`with_editor_core::sync::DocumentWindows`）の `open`・`create` に渡すことに読み替える。「ウィンドウ（タブ）が開く」は
//! 新しい文書の ID（`label`）が振られること、「増えず、既存のウィンドウが前に出る」は同じ ID が返ることに読み替える
//! （文書の ID をタブに置いてウィンドウを出す・前に出すのは `src-tauri/src/commands/document.rs`。タブの並びは
//! `with_editor_core::tabs::Tabs`）。ダイアログの題名と本文は本体が作る [`Notice`] の値で確かめる。
//!
//! FILE-024 は名前の欄に入れる既定の名前（`files::DEFAULT_NEW_FILE_NAME`）で、FILE-056 は選ぶ画面に渡す絞り込み
//! （`files::FILTER_NAME`・`files::is_target_extension`）で確かめる。FILE-016 の画面の側は `e2e/files.spec.ts` で、
//! 画面の側（FILE-014〜FILE-018・FILE-019 の画面・FILE-022・FILE-024・FILE-056 の OS の画面・APP-047 と、ダイアログが OS の画面に出ること）は
//! `docs/manual-tests/files.md` の手順で確かめる。
//!
//! 「改行コード」「自動保存」「閉じる」（FILE-004〜FILE-006・FILE-011・FILE-013・FILE-030 の保存・FILE-032〜FILE-039・
//! APP-008 の本体の側）は、人間の文書のウィンドウの代わりに yrs の `Doc`
//! （[`FakeWindow`]）を同期の窓口につないで確かめる。「人間が打つ」はその `Doc` に入れた変更を正本に送ること、
//! 「Cmd+W」「閉じるボタン」は `DocumentWindows::close_saving`、ダイアログの「保存せずに閉じる」は
//! `DocumentWindows::close`、「キャンセル」は何もしないこと、「Cmd+S」は `DocumentWindows::save` に読み替える。
//! ウィンドウの題名は、本体が知らせる保存の状態（`DocumentWindows::with_save_status_listener`）から
//! `autosave::window_title` で作ったものとし、ダイアログの題名・ボタンは本体の値で確かめる。
//! 画面の側（帯の文言・送り切ってから閉じる）は `e2e/files.spec.ts` で、OS のダイアログ・ウィンドウの題名・
//! メニュー（FILE-059）は `docs/manual-tests/files.md` の手順で確かめる。

use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

use serde_json::{Value, json};
use with_editor_core::{
    autosave::{
        CANCEL, CANNOT_CLOSE_TITLE, CLOSE_WITHOUT_SAVING, SAVE_DELAY, SaveStatus, window_title,
    },
    document::{LineEnding, OpenError},
    files::{
        CreateError, DEFAULT_NEW_FILE_NAME, EXTENSIONS, FILTER_NAME, Notice, is_target_extension,
    },
    sync::DocumentWindows,
    tabs::Tabs,
};

use crate::support::{Client, FakeWindow, TestServer, call, eventually, path_str, structured};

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
        json!([{"path": path_str(&new), "name": "new.md", "lineCount": 1, "kind": "text"}])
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
    assert_eq!(window.selected(), second.label);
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
        json!([{"path": path_str(&a), "name": "a.md", "lineCount": 1, "kind": "text"}])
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
        json!([{"path": path_str(&chosen), "name": "untitled.md", "lineCount": 1, "kind": "text"}])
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
async fn file_014_json_is_not_selectable_in_the_open_dialog() -> anyhow::Result<()> {
    // 選ぶ画面に渡す絞り込みの拡張子は .md・.markdown・.txt・.csv・.tsv で、`a.json` の拡張子は当たらない。
    let mut extensions: Vec<&str> = EXTENSIONS.to_vec();
    extensions.sort_unstable();
    assert_eq!(extensions, ["csv", "markdown", "md", "tsv", "txt"]);
    for extension in ["md", "markdown", "txt", "csv", "tsv"] {
        assert!(
            is_target_extension(std::ffi::OsStr::new(extension)),
            "{extension}"
        );
    }
    let json = std::path::Path::new("a.json");
    assert!(!is_target_extension(json.extension().unwrap()));
    Ok(())
}

#[tokio::test]
async fn file_056_picker_accepts_csv_and_tsv_but_not_json() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();

    assert_eq!(FILTER_NAME, "Markdown・テキスト・CSV・TSV");
    for name in ["a.csv", "b.tsv", "C.CSV"] {
        let path = server.write(name, "x,y\n")?;
        assert!(
            is_target_extension(path.extension().unwrap()),
            "{name} を選べる"
        );
        let opened = windows.open(&server.registry, &path)?;
        assert_eq!(opened.document.name(), name);
    }
    assert!(!is_target_extension(std::ffi::OsStr::new("json")));
    server.stop().await
}

#[tokio::test]
async fn file_057_other_extension_is_not_created_and_csv_is() -> anyhow::Result<()> {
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
            body: "拡張子は .md・.markdown・.txt・.csv・.tsv のどれかにしてください".into(),
        }
    );
    assert!(!server.dir().join("a.json").exists());
    assert!(windows.is_empty());
    assert_eq!(list_documents(&client).await?, json!([]));

    let chosen = server.dir().join("new.csv");
    let created = windows.create(&server.registry, &chosen)?;

    assert!(created.new);
    assert_eq!(created.document.name(), "new.csv");
    assert_eq!(fs::read(&chosen)?, b"");
    assert_eq!(
        list_documents(&client).await?,
        json!([{"path": path_str(&chosen), "name": "new.csv", "lineCount": 1, "kind": "table"}])
    );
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

// ---- 自動保存・閉じる（FILE-032〜FILE-039） ----

/// 書き込みの権限がないときの帯・ダイアログの本文。
const NO_PERMISSION: &str = "保存できません: 書き込みの権限がありません";

/// 自動保存がファイルに届くのを待つ長さ（SPEC の「2 秒以内」）。
const WITHIN: Duration = Duration::from_secs(2);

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

    fn list(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).expect("ファイルを読める")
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

#[tokio::test]
async fn file_032_title_has_dirty_mark_until_written() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let titles = Titles::default();
    let windows = titles.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;

    window.type_at_end(&windows, "追記")?;
    // 状態を先に読む。未保存の印が消えているなら、その時点でもう書き終えている。
    let status = windows.save_status(&window.label).unwrap();
    if !status.dirty {
        assert_eq!(read(&a), "一\n追記");
    }

    assert!(eventually(WITHIN, || read(&a) == "一\n追記").await);
    assert!(
        eventually(WITHIN, || titles.list().last().map(String::as_str)
            == Some("a.md"))
        .await,
        "{:?}",
        titles.list()
    );
    let list = titles.list();
    let dirty = list
        .iter()
        .position(|t| t == "a.md ●")
        .unwrap_or_else(|| panic!("題名が a.md ● になる: {list:?}"));
    assert!(list[dirty..].iter().any(|t| t == "a.md"), "{list:?}");
    assert!(!windows.save_status(&window.label).unwrap().dirty);
    server.stop().await
}

#[tokio::test]
async fn file_033_typing_every_half_second_is_written_after_the_last_character()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;

    let mut previous: Option<Instant> = None;
    for c in ["あ", "い", "う", "え", "お"] {
        if previous.is_some() {
            // 人間が 0.5 秒ごとに打つ。
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        // 前の文字から 1 秒たっていなければ、まだ書いていない（遅い CI で 1 秒を過ぎたときは確かめない）。
        let quiet = previous.is_none_or(|p| p.elapsed() < SAVE_DELAY);
        let before = read(&a);
        if quiet {
            assert_eq!(before, "", "{c} を打つ前にファイルが変わった");
        }
        window.type_at_end(&windows, c)?;
        previous = Some(Instant::now());
    }

    assert!(eventually(WITHIN, || read(&a) == "あいうえお").await);
    server.stop().await
}

#[tokio::test]
async fn file_034_agent_replace_text_is_written_without_human_typing() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一行目\n二行目\n三行目\n")?;
    let windows = DocumentWindows::new();
    let _window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;

    structured(
        &call(
            &client,
            "replace_text",
            json!({"path": path_str(&a), "oldText": "二行目", "newText": "書き換えた行"}),
        )
        .await?,
    );

    assert!(
        eventually(WITHIN, || read(&a).lines().nth(1) == Some("書き換えた行")).await,
        "{:?}",
        read(&a)
    );
    assert_eq!(read(&a), "一行目\n書き換えた行\n三行目\n");
    client.cancel().await?;
    server.stop().await
}

#[cfg(unix)]
#[tokio::test]
async fn file_035_unwritable_file_shows_the_reason_and_leaves_no_temp_file() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    if !remove_write_permission(&a)? {
        eprintln!("権限を外しても書けるので確かめない（root で動いている）");
        return server.stop().await;
    }
    let titles = Titles::default();
    let windows = titles.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;

    window.type_at_end(&windows, "追記")?;

    let saw_error = eventually(WITHIN + SAVE_DELAY, || {
        windows
            .save_status(&window.label)
            .is_some_and(|s| s.error.is_some())
    })
    .await;
    let status = windows.save_status(&window.label).unwrap();
    let bytes = fs::read(&a)?;
    let names = file_names(&server.dir())?;
    restore_write_permission(&a)?;

    assert!(saw_error, "帯が出る: {status:?}");
    assert_eq!(status.error.as_deref(), Some(NO_PERMISSION));
    assert!(status.dirty);
    assert_eq!(titles.list().last().map(String::as_str), Some("a.md ●"));
    assert_eq!(bytes, "一\n".as_bytes());
    assert_eq!(names, vec!["a.md".to_owned()]);
    assert!(!server.dir().join(".a.md.with-editor.tmp").exists());
    assert_eq!(window.content(), "一\n追記");
    server.stop().await
}

#[cfg(unix)]
#[tokio::test]
async fn file_036_autosave_keeps_mode_0640() -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    fs::set_permissions(&a, fs::Permissions::from_mode(0o640))?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;

    window.type_at_end(&windows, "追記")?;

    assert!(eventually(WITHIN, || read(&a) == "一\n追記").await);
    assert_eq!(fs::metadata(&a)?.permissions().mode() & 0o7777, 0o640);
    server.stop().await
}

#[tokio::test]
async fn file_037_cmd_s_without_changes_writes_the_same_content_now() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n二\n")?;
    // 更新日時を古くしておき、書いたら新しくなることを、時間を待たずに確かめる。
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    fs::File::options()
        .write(true)
        .open(&a)?
        .set_modified(old)?;
    let windows = DocumentWindows::new();
    let opened = windows.open(&server.registry, &a)?;
    assert_eq!(fs::metadata(&a)?.modified()?, old);

    windows.save(&opened.label)?;

    // 待たずに（呼んだ時点で）書かれている。
    assert!(fs::metadata(&a)?.modified()? > old);
    assert_eq!(fs::read(&a)?, "一\n二\n".as_bytes());
    server.stop().await
}

/// 人間が打った直後に閉じるボタン（Cmd+W と同じ動き）で閉じる。
#[tokio::test]
async fn file_038_closing_right_after_typing_writes_and_removes_from_list() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let other = server.write("other.md", "他\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let _other = FakeWindow::open(&windows, &server, &other)?;
    let client = server.connect().await?;

    window.type_at_end(&windows, "追記")?;
    let closed = windows.close_saving(&server.registry, &window.label)?;

    assert!(closed.is_some());
    assert_eq!(read(&a), "一\n追記");
    assert!(!windows.labels().contains(&window.label));
    assert_eq!(
        list_documents(&client).await?,
        json!([{"path": path_str(&other), "name": "other.md", "lineCount": 1, "kind": "text"}])
    );
    client.cancel().await?;
    server.stop().await
}

#[cfg(unix)]
#[tokio::test]
async fn file_039_unwritable_file_on_cmd_w_asks_and_cancel_or_close_without_saving()
-> anyhow::Result<()> {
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

    // Cmd+W: 書けないので閉じず、ダイアログを出す。
    let error = windows
        .close_saving(&server.registry, &window.label)
        .unwrap_err();
    assert_eq!(CANNOT_CLOSE_TITLE, "閉じられません");
    assert_eq!(error.message(), NO_PERMISSION);
    assert_eq!(
        [CLOSE_WITHOUT_SAVING, CANCEL],
        ["保存せずに閉じる", "キャンセル"]
    );
    assert!(windows.labels().contains(&window.label));

    // 「キャンセル」: ウィンドウと編集した内容が残り、list_documents にも出る。
    assert_eq!(
        windows.document(&window.label).unwrap().content(),
        "一\n追記"
    );
    assert_eq!(window.content(), "一\n追記");
    assert_eq!(
        list_documents(&client).await?,
        json!([{"path": path_str(&a), "name": "a.md", "lineCount": 2, "kind": "text"}])
    );

    // もう一度 Cmd+W: また同じダイアログ。「保存せずに閉じる」で閉じる。
    let again = windows
        .close_saving(&server.registry, &window.label)
        .unwrap_err();
    assert_eq!(again.message(), NO_PERMISSION);
    let closed = windows.close(&server.registry, &window.label);
    let bytes = fs::read(&a)?;
    let names = file_names(&server.dir())?;
    restore_write_permission(&a)?;

    assert!(closed.is_some());
    assert!(!windows.labels().contains(&window.label));
    assert_eq!(bytes, "一\n".as_bytes());
    assert_eq!(names, vec!["a.md".to_owned()]);
    assert_eq!(list_documents(&client).await?, json!([]));
    client.cancel().await?;
    server.stop().await
}

// ---- 改行コード・自動保存・閉じる（FILE-004〜FILE-013）と APP-008 の本体の側 ----

#[tokio::test]
async fn file_004_appended_text_is_written_within_2_seconds_with_dirty_mark_meanwhile()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let titles = Titles::default();
    let windows = titles.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;

    window.type_at_end(&windows, "追記")?;
    let typed = Instant::now();

    assert!(eventually(WITHIN, || read(&a).ends_with("追記")).await);
    assert!(typed.elapsed() <= WITHIN, "{:?}", typed.elapsed());
    assert_eq!(read(&a), "一\n追記");
    // その間だけ ● が出て、書き終えたら消える。
    assert!(
        eventually(WITHIN, || titles.list().last().map(String::as_str)
            == Some("a.md"))
        .await,
        "{:?}",
        titles.list()
    );
    let list = titles.list();
    assert!(list.iter().any(|t| t == "a.md ●"), "{list:?}");
    server.stop().await
}

#[tokio::test]
async fn file_005_adding_a_line_to_a_crlf_file_writes_every_line_ending_as_crlf()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let crlf = server.write("crlf.md", "a\r\nb\r\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &crlf)?;

    window.type_at_end(&windows, "c\n")?;

    assert!(
        eventually(WITHIN, || fs::read(&crlf).unwrap() == b"a\r\nb\r\nc\r\n").await,
        "{:?}",
        fs::read(&crlf)?
    );
    let bytes = fs::read(&crlf)?;
    for (i, b) in bytes.iter().enumerate() {
        if *b == b'\n' {
            assert!(i > 0 && bytes[i - 1] == b'\r', "{bytes:?}");
        }
    }
    server.stop().await
}

#[tokio::test]
async fn file_006_editing_a_bom_file_keeps_the_bom() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let bom = server.dir().join("bom.md");
    fs::write(&bom, b"\xEF\xBB\xBF\xE4\xB8\x80\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &bom)?;

    window.type_at_end(&windows, "追記")?;

    let mut expected = b"\xEF\xBB\xBF".to_vec();
    expected.extend_from_slice("一\n追記".as_bytes());
    assert!(
        eventually(WITHIN, || fs::read(&bom).unwrap() == expected).await,
        "{:?}",
        fs::read(&bom)?
    );
    assert_eq!(&fs::read(&bom)?[..3], b"\xEF\xBB\xBF");
    server.stop().await
}

#[cfg(unix)]
#[tokio::test]
async fn file_011_unwritable_file_shows_the_banner_and_cmd_s_writes_after_restoring()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    if !remove_write_permission(&a)? {
        eprintln!("権限を外しても書けるので確かめない（root で動いている）");
        return server.stop().await;
    }
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;

    window.type_at_end(&windows, "追記")?;

    let saw_error = eventually(WITHIN + SAVE_DELAY, || {
        windows
            .save_status(&window.label)
            .is_some_and(|s| s.error.is_some())
    })
    .await;
    let status = windows.save_status(&window.label).unwrap();
    let bytes = fs::read(&a)?;
    restore_write_permission(&a)?;
    assert!(saw_error, "「保存できません」の帯が出る: {status:?}");
    assert!(
        status
            .error
            .as_deref()
            .is_some_and(|e| e.starts_with("保存できません")),
        "{status:?}"
    );
    assert_eq!(bytes, "一\n".as_bytes());
    // 編集した内容はウィンドウ（と正本）に残る。
    assert_eq!(window.content(), "一\n追記");
    assert_eq!(
        windows.document(&window.label).unwrap().content(),
        "一\n追記"
    );

    // 権限を戻して Cmd+S: 今の内容が書かれ、帯が消える。
    windows.save(&window.label)?;

    assert_eq!(read(&a), "一\n追記");
    let status = windows.save_status(&window.label).unwrap();
    assert_eq!(status.error, None);
    assert!(!status.dirty);
    server.stop().await
}

#[tokio::test]
async fn file_013_cmd_w_right_after_typing_writes_and_removes_from_list() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let client = server.connect().await?;

    // 打った直後（自動保存の 1 秒を待たずに）Cmd+W。
    window.type_at_end(&windows, "追記")?;
    let closed = windows.close_saving(&server.registry, &window.label)?;

    assert!(closed.is_some());
    assert_eq!(read(&a), "一\n追記");
    assert!(windows.is_empty());
    assert_eq!(list_documents(&client).await?, json!([]));
    client.cancel().await?;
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

    windows.close_saving(&server.registry, &first.label)?;
    windows.close_saving(&server.registry, &second.label)?;

    assert!(windows.is_empty());
    assert_eq!(list_documents(&client).await?, json!([]));
    client.cancel().await?;
    server.stop().await
}
