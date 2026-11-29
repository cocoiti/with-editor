//! 受け入れテスト: `docs/spec/files.md` の「新しく作る」（名称未設定の文書と最初の保存）の本体の側
//! （FILE-233〜FILE-243・FILE-246。FILE-244 は `recent.rs`、FILE-245 は `recovery.rs`）。
//!
//! 読み替えは `files.rs`・`save_all.rs` と同じにする。
//!
//! - 「Cmd+N」「新規作成」は `DocumentWindows::open_untitled` で名称未設定の文書を開いて正本につなぐこと
//!   （[`FakeWindow::open_untitled`]）と、`tabs::Tabs::place` でタブに置くこと。文書のウィンドウがないときに
//!   新しいウィンドウができることは `Tabs` で確かめ、開始ウィンドウを閉じるのは `src-tauri/`（`e2e/files.spec.ts`）
//! - 題名とタブの名前は文書の名前（`Document::name`）から `save::window_title` で作ったもの、`●` は保存の状態の `dirty`
//! - 「保存先の画面の名前の欄」は `files::untitled_file_name`、場所の既定は `files::first_save_directory` の値
//! - 「保存先の画面で決める」は `DocumentWindows::save_untitled` に決めたパスを渡すこと、「取り消す」は渡さないこと。
//!   「OS の置き換えの確かめで置き換える」は、既にあるファイルのパスをそのまま渡すこと
//! - 書けなかったときのダイアログは `SaveAsError::first_save_notice` の値。閉じる・終了の確かめは [`Closer`]、
//!   「すべて保存」は `closing::SaveAllFlow` で進める
//!
//! 保存先の画面がシートで出ること・名前の欄と場所が画面に出ること・OS の置き換えの確かめ・ダイアログが OS の画面に
//! 出ること・メニューの項目が押せないこと（FILE-243 のメニュー）は `docs/manual-tests/files.md` の手順で、タブの
//! ツールチップと下端の欄の文字コードの要素は `e2e/files.spec.ts` で確かめる。

use std::{fs, path::Path};

use serde_json::{Value, json};
use with_editor_core::{
    closing::{Answer, SaveAllFlow, SaveAllStep, Step},
    files::{Notice, first_save_directory, untitled_file_name},
    save::window_title,
    sync::DocumentWindows,
    tabs::Tabs,
};

use crate::support::{
    Client, Closer, FakeWindow, TestServer, call, path_str, structured,
    without_versions_and_selection,
};

async fn list_documents(client: &Client) -> anyhow::Result<Value> {
    Ok(without_versions_and_selection(
        structured(&call(client, "list_documents", json!({})).await?)["documents"].clone(),
    ))
}

/// 一時フォルダの中のファイルの名前（並びは名前の順）。
fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .map(|e| {
                    e.expect("読める")
                        .file_name()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// 文書 `label` の題名（未保存なら `●` を付けたもの）。
fn title(windows: &DocumentWindows, label: &str) -> String {
    let name = windows.document(label).expect("開いている").name();
    let dirty = windows.save_status(label).is_some_and(|s| s.dirty);
    window_title(&name, dirty)
}

fn notice(body: &str) -> Notice {
    Notice {
        title: "保存できません".into(),
        body: body.into(),
    }
}

#[tokio::test]
async fn file_233_cmd_n_opens_untitled_at_once_without_a_file() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "a\n")?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let client = server.connect().await?;
    let opened = windows.open(&server.registry, &a)?;
    tabs.place(&opened.label);
    let before = entries(&server.dir());

    let untitled = FakeWindow::open_untitled(&windows, &server.registry)?;
    let placement = tabs.place(&untitled.label);

    let window = tabs.window(placement.window()).unwrap();
    assert_eq!(
        window.tabs(),
        [opened.label.clone(), untitled.label.clone()]
    );
    assert_eq!(window.selected(), Some(untitled.label.as_str()));
    assert_eq!(title(&windows, &untitled.label), "名称未設定");
    assert_eq!(entries(&server.dir()), before, "ファイルは作られない");
    assert_eq!(
        list_documents(&client).await?[1],
        json!({"documentId": untitled.label, "path": null, "name": "名称未設定", "lineCount": 1, "kind": "text", "unsaved": false})
    );

    let second = FakeWindow::open_untitled(&windows, &server.registry)?;
    tabs.place(&second.label);
    assert_eq!(title(&windows, &second.label), "名称未設定 2");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_234_the_smallest_unused_number_is_used() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let first = FakeWindow::open_untitled(&windows, &server.registry)?;
    let second = FakeWindow::open_untitled(&windows, &server.registry)?;
    windows.close(&server.registry, &first.label);

    let again = FakeWindow::open_untitled(&windows, &server.registry)?;
    assert_eq!(title(&windows, &again.label), "名称未設定");
    let third = FakeWindow::open_untitled(&windows, &server.registry)?;
    assert_eq!(title(&windows, &third.label), "名称未設定 3");
    assert_eq!(title(&windows, &second.label), "名称未設定 2");
    server.stop().await
}

/// 本体の側: 文書のウィンドウがないときの「新規作成」は、名称未設定の文書のタブ 1 つの新しいウィンドウになる。
#[tokio::test]
async fn file_235_new_without_a_document_window_opens_one_with_an_untitled_tab()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();

    let untitled = FakeWindow::open_untitled(&windows, &server.registry)?;
    let placement = tabs.place(&untitled.label);

    assert_eq!(tabs.windows().len(), 1);
    let window = tabs.window(placement.window()).unwrap();
    assert_eq!(window.tabs(), std::slice::from_ref(&untitled.label));
    assert_eq!(title(&windows, &untitled.label), "名称未設定");
    assert!(entries(&server.dir()).is_empty());
    server.stop().await
}

#[tokio::test]
async fn file_236_first_save_writes_lf_utf8_and_keeps_the_document_id() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;
    let untitled = FakeWindow::open_untitled(&windows, &server.registry)?;
    untitled.type_at_end(&windows, "一行目\nあ")?;
    let name = windows.document(&untitled.label).unwrap().name();
    assert_eq!(untitled_file_name(&name), "名称未設定.md");

    // 保存先の画面を取り消したとき。
    assert!(entries(&server.dir()).is_empty());
    assert_eq!(title(&windows, &untitled.label), "名称未設定 ●");

    let new = server.dir().join("new.md");
    windows.save_untitled(&server.registry, &untitled.label, &new)?;

    let bytes = fs::read(&new)?;
    assert_eq!(bytes, "一行目\nあ".as_bytes());
    assert!(!bytes.contains(&b'\r'));
    assert!(bytes.ends_with(b"\xE3\x81\x82"));
    assert_eq!(title(&windows, &untitled.label), "new.md");
    assert_eq!(
        list_documents(&client).await?,
        json!([{"documentId": untitled.label, "path": path_str(&fs::canonicalize(&new)?), "name": "new.md", "lineCount": 2, "kind": "text", "unsaved": false}])
    );
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_237_md_is_added_existing_names_are_refused_and_csv_becomes_a_table()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    let memo = FakeWindow::open_untitled(&windows, &server.registry)?;
    memo.type_at_end(&windows, "メモ")?;
    windows.save_untitled(&server.registry, &memo.label, server.dir().join("memo"))?;
    assert_eq!(fs::read_to_string(server.dir().join("memo.md"))?, "メモ");
    assert!(!server.dir().join("memo").exists());
    windows.close(&server.registry, &memo.label);

    let other = FakeWindow::open_untitled(&windows, &server.registry)?;
    other.type_at_end(&windows, "x")?;
    let error = windows
        .save_untitled(&server.registry, &other.label, server.dir().join("memo"))
        .unwrap_err();
    assert_eq!(error.first_save_notice(), notice("memo.md は既にあります"));
    assert_eq!(fs::read_to_string(server.dir().join("memo.md"))?, "メモ");
    assert!(!server.dir().join("memo").exists());
    assert_eq!(title(&windows, &other.label), "名称未設定 ●");

    let json_file = server.dir().join("a.json");
    windows.save_untitled(&server.registry, &other.label, &json_file)?;
    assert_eq!(fs::read_to_string(&json_file)?, "x");
    let csv = FakeWindow::open_untitled(&windows, &server.registry)?;
    csv.type_at_end(&windows, "a,b\n")?;
    windows.save_untitled(&server.registry, &csv.label, server.dir().join("new.csv"))?;
    assert_eq!(fs::read_to_string(server.dir().join("new.csv"))?, "a,b\n");
    assert!(!server.dir().join("new.csv.md").exists());
    assert!(!server.dir().join("a.json.md").exists());
    let listed = list_documents(&client).await?;
    let kind_of = |name: &str| {
        listed
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["name"] == name)
            .map(|d| d["kind"].clone())
    };
    assert_eq!(kind_of("a.json"), Some(json!("text")));
    assert_eq!(kind_of("new.csv"), Some(json!("table")));
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_238_a_file_not_open_is_replaced_and_an_open_one_is_refused() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let b = server.write("b.md", "古い中身\n")?;
    let a = server.write("a.md", "開いている\n")?;
    windows.open(&server.registry, &a)?;

    let first = FakeWindow::open_untitled(&windows, &server.registry)?;
    first.type_at_end(&windows, "新しい内容")?;
    windows.save_untitled(&server.registry, &first.label, &b)?;
    assert_eq!(fs::read_to_string(&b)?, "新しい内容");
    assert_eq!(title(&windows, &first.label), "b.md");

    let second = FakeWindow::open_untitled(&windows, &server.registry)?;
    second.type_at_end(&windows, "上書きしない")?;
    let error = windows
        .save_untitled(&server.registry, &second.label, &a)
        .unwrap_err();
    assert_eq!(
        error.first_save_notice(),
        notice("すでに開いている文書です")
    );
    assert_eq!(fs::read_to_string(&a)?, "開いている\n");
    assert_eq!(title(&windows, &second.label), "名称未設定 ●");
    server.stop().await
}

#[cfg(unix)]
#[tokio::test]
async fn file_239_a_folder_without_write_permission_keeps_it_untitled() -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let server = TestServer::start().await?;
    let ro = server.dir().join("ro");
    fs::create_dir(&ro)?;
    fs::set_permissions(&ro, fs::Permissions::from_mode(0o555))?;
    if fs::write(ro.join("probe"), "").is_ok() {
        eprintln!("root で動いているので飛ばす");
        return server.stop().await;
    }
    let windows = DocumentWindows::new();
    let client = server.connect().await?;
    let untitled = FakeWindow::open_untitled(&windows, &server.registry)?;
    untitled.type_at_end(&windows, "x")?;

    let result = windows.save_untitled(&server.registry, &untitled.label, ro.join("c.md"));
    let left = entries(&ro);
    fs::set_permissions(&ro, fs::Permissions::from_mode(0o755))?;

    let error = result.unwrap_err();
    assert_eq!(
        error.first_save_notice(),
        notice("保存できません: 書き込みの権限がありません")
    );
    assert!(left.is_empty(), "c.md も一時ファイルも残らない: {left:?}");
    assert_eq!(title(&windows, &untitled.label), "名称未設定 ●");
    assert_eq!(list_documents(&client).await?[0]["path"], Value::Null);
    assert_eq!(windows.save_status(&untitled.label).unwrap().error, None);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_240_closing_untitled_asks_only_when_typed_and_saves_with_the_dialog()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let client = server.connect().await?;

    // 何も打っていなければ、確かめずに閉じる。
    let empty = FakeWindow::open_untitled(&windows, &server.registry)?;
    let mut closer = Closer::new(&windows, &server.registry, &[&empty.label]);
    assert_eq!(closer.next(), Step::Close);
    assert_eq!(list_documents(&client).await?, json!([]));

    // 打っていれば確かめ、「保存」で保存先の画面を出す。取り消すとタブは閉じない。
    let typed = FakeWindow::open_untitled(&windows, &server.registry)?;
    typed.type_at_end(&windows, "打った")?;
    let mut closer = Closer::new(&windows, &server.registry, &[&typed.label]);
    let Step::Confirm { dialog, .. } = closer.next() else {
        panic!("確かめる");
    };
    assert_eq!(dialog.title, "“名称未設定” への変更を保存しますか？");
    closer.confirm(Answer::Save);
    let Step::SaveUntitled { document } = closer.next() else {
        panic!("保存先の画面を出す");
    };
    assert_eq!(document, typed.label);
    let name = windows.document(&document).unwrap().name();
    assert_eq!(untitled_file_name(&name), "名称未設定.md");
    assert_eq!(closer.save_untitled(None), None);
    assert_eq!(closer.next(), Step::Cancelled);
    assert!(windows.document(&typed.label).is_some());
    assert_eq!(windows.document(&typed.label).unwrap().content(), "打った");
    assert_eq!(title(&windows, &typed.label), "名称未設定 ●");

    // もう一度 Cmd+W から「保存」で d.md を決めると、書いてから閉じる。
    let d = server.dir().join("d.md");
    let mut closer = Closer::new(&windows, &server.registry, &[&typed.label]);
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::Save);
    assert!(matches!(closer.next(), Step::SaveUntitled { .. }));
    assert_eq!(closer.save_untitled(Some(&d)), None);
    assert_eq!(closer.next(), Step::Close);
    assert_eq!(fs::read_to_string(&d)?, "打った");
    assert!(windows.document(&typed.label).is_none());

    // 「保存しない」なら作らずに閉じる。
    let discarded = FakeWindow::open_untitled(&windows, &server.registry)?;
    discarded.type_at_end(&windows, "捨てる")?;
    let before = entries(&server.dir());
    let mut closer = Closer::new(&windows, &server.registry, &[&discarded.label]);
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::DontSave);
    assert_eq!(closer.next(), Step::Close);
    assert_eq!(entries(&server.dir()), before);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_241_save_all_writes_files_and_stops_untitled_dialogs_after_a_cancel()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let a = server.write("a.md", "a\n")?;
    let file = FakeWindow::open(&windows, &server, &a)?;
    let first = FakeWindow::open_untitled(&windows, &server.registry)?;
    let second = FakeWindow::open_untitled(&windows, &server.registry)?;
    let mut tabs = Tabs::new();
    for label in [&file.label, &first.label, &second.label] {
        tabs.place(label);
    }
    file.type_at_end(&windows, "打った")?;
    first.type_at_end(&windows, "一")?;
    second.type_at_end(&windows, "二")?;

    let mut flow = SaveAllFlow::new(tabs.documents_front_to_back());
    assert_eq!(
        flow.next(&windows),
        SaveAllStep::SaveUntitled {
            document: first.label.clone()
        }
    );
    assert_eq!(fs::read_to_string(&a)?, "a\n打った");
    assert_eq!(flow.untitled_answered(None), None);
    assert_eq!(
        flow.next(&windows),
        SaveAllStep::Done,
        "名称未設定 2 の画面は出ない"
    );
    assert_eq!(title(&windows, &first.label), "名称未設定 ●");
    assert_eq!(title(&windows, &second.label), "名称未設定 2 ●");
    assert_eq!(title(&windows, &file.label), "a.md");
    server.stop().await
}

#[tokio::test]
async fn file_242_quit_ignores_empty_untitled_and_cancelling_the_dialog_stops_quitting()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let typed = FakeWindow::open_untitled(&windows, &server.registry)?;
    let empty = FakeWindow::open_untitled(&windows, &server.registry)?;
    typed.type_at_end(&windows, "打った")?;
    let labels = [typed.label.as_str(), empty.label.as_str()];

    let mut closer = Closer::new(&windows, &server.registry, &labels);
    let Step::Confirm { documents, dialog } = closer.next() else {
        panic!("確かめる");
    };
    assert_eq!(
        documents,
        std::slice::from_ref(&typed.label),
        "名称未設定 2 は数えない"
    );
    assert_eq!(dialog.title, "“名称未設定” への変更を保存しますか？");
    closer.confirm(Answer::Save);
    assert!(matches!(closer.next(), Step::SaveUntitled { .. }));
    assert_eq!(closer.save_untitled(None), None);
    assert_eq!(closer.next(), Step::Cancelled, "終了をやめる");
    assert!(windows.document(&typed.label).is_some());
    assert!(windows.document(&empty.label).is_some());

    let mut closer = Closer::new(&windows, &server.registry, &labels);
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::DontSave);
    assert_eq!(closer.next(), Step::Close);
    assert!(entries(&server.dir()).is_empty(), "ファイルは作られない");
    server.stop().await
}

/// 本体の側: 名称未設定の文書は複製・名称変更・移動・戻す・開き直すをしても何も変わらず、「別名で保存…」は最初の保存
/// （名前の欄の既定は `名称未設定.md`）になる。メニューが押せないことと下端の欄は `docs/manual-tests/files.md`・
/// `e2e/files.spec.ts` で確かめる。
#[tokio::test]
async fn file_243_untitled_cannot_be_duplicated_renamed_moved_reverted_or_reopened()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let windows = DocumentWindows::new();
    let untitled = FakeWindow::open_untitled(&windows, &server.registry)?;
    untitled.type_at_end(&windows, "x")?;
    let label = &untitled.label;

    assert!(
        windows
            .duplicate(&server.registry, label, server.dir().join("c.md"))?
            .is_none()
    );
    windows.rename(&server.registry, label, "b.md")?;
    windows.move_to(&server.registry, label, server.dir())?;
    assert!(windows.revert(label).is_err());
    assert!(
        windows
            .reopen(label, with_editor_core::text::Charset::UTF_8)
            .is_err()
    );
    assert!(entries(&server.dir()).is_empty());
    assert_eq!(title(&windows, label), "名称未設定 ●");
    assert_eq!(
        windows.save_status(label).unwrap().encoding,
        "UTF-8",
        "下端の欄の文字コード"
    );

    let name = windows.document(label).unwrap().name();
    assert_eq!(untitled_file_name(&name), "名称未設定.md");
    let e = server.dir().join("e.md");
    windows.save_as(&server.registry, label, &e)?;
    assert_eq!(fs::read_to_string(&e)?, "x");
    assert_eq!(title(&windows, label), "e.md");
    server.stop().await
}

#[tokio::test]
async fn file_246_the_save_dialog_starts_in_the_folder_the_recent_folder_or_documents()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let p = server.dir().join("p");
    fs::create_dir(&p)?;
    let recent = server.write("r.md", "r\n")?;
    let home = Path::new("/Users/u");

    assert_eq!(
        first_save_directory(Some(&p), Some(&recent), Some(home)),
        Some(p.clone()),
        "フォルダのウィンドウなら開いたフォルダ"
    );
    assert_eq!(
        first_save_directory(None, Some(&recent), Some(home)),
        Some(server.dir()),
        "最近使った項目の先頭のパスのフォルダ"
    );
    assert_eq!(
        first_save_directory(None, None, Some(home)),
        Some(home.join("Documents")),
        "最近使った項目が空なら ~/Documents"
    );
    server.stop().await
}
