//! 受け入れテスト: `docs/spec/files.md` の「改行コード」の「混ざっているとき」の本体の側と、`docs/spec/editor.md` の
//! 行番号と MCP の行の数え方（EDIT-048 の `lineCount`）。
//!
//! 人間の文書のウィンドウの代わりに yrs の `Doc`（[`FakeWindow`]）を同期の窓口につなぐ（`files.rs` と同じ読み替え）。
//! 「帯が出る」は本体が知らせる保存の状態の `mixed_line_endings`（帯の文言は `save::mixed_line_endings_message`）、
//! 帯の「閉じる」は `DocumentWindows::dismiss_mixed_line_endings`、「Cmd+S」は `DocumentWindows::save`、下端の欄の
//! 改行コードは保存の状態の `line_ending`、タブと題名の `●` は保存の状態の `dirty` に読み替える。
//! FILE-262 の「アプリの外で書き換えて 2 秒以内に取り込まれる」は、ファイルを監視せずに開き
//! （`DocumentWindows::without_watching`）、監視の知らせが届くことを `DocumentWindows::check_file` を呼ぶことに
//! 読み替えて、実時間で待たずに確かめる（監視の知らせが 2 秒以内に届くことは `external.rs` の FILE-007 で確かめる）。
//! 帯の見え方・「閉じる」のボタン・行番号と下端の欄の `行 4、列 1` は `e2e/files.spec.ts`・`e2e/editor.spec.ts` で確かめる。

use std::fs;

use serde_json::json;
use with_editor_core::{
    document::LineEnding,
    save::{Checked, mixed_line_endings_message},
    sync::DocumentWindows,
    text::MixedLineEndings,
};

use crate::support::{FakeWindow, TestServer, call, path_str, structured};

fn mixed(lf: usize, crlf: usize) -> Option<MixedLineEndings> {
    Some(MixedLineEndings { lf, crlf })
}

#[tokio::test]
async fn file_259_opening_mixed_line_endings_shows_the_banner_and_saving_unifies_to_crlf()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let path = server.write("mixed.md", "a\r\nb\r\nc\n")?;
    let windows = DocumentWindows::new().without_watching();
    let window = FakeWindow::open(&windows, &server, &path)?;

    let status = windows.save_status(&window.label).unwrap();
    assert_eq!(status.mixed_line_endings, mixed(1, 2));
    assert_eq!(status.line_ending, LineEnding::CrLf);
    assert_eq!(
        mixed_line_endings_message(status.mixed_line_endings.unwrap(), status.line_ending),
        "改行コードが混ざっています（LF 1 行・CRLF 2 行）。保存すると、すべて CRLF にそろえます。"
    );

    window.type_at_end(&windows, "d")?;
    windows.save(&window.label)?;

    assert_eq!(fs::read(&path)?, b"a\r\nb\r\nc\r\nd");
    let status = windows.save_status(&window.label).unwrap();
    assert_eq!(status.mixed_line_endings, None);
    assert!(!status.dirty);
    // 書いたことによるファイルの変化を読んでも、帯は出し直さない。
    windows.check_file(&window.label);
    assert_eq!(
        windows
            .save_status(&window.label)
            .unwrap()
            .mixed_line_endings,
        None
    );
    server.stop().await
}

#[tokio::test]
async fn file_260_dismissing_the_banner_changes_neither_the_file_nor_the_dirty_mark()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let path = server.write("mixed.md", "a\r\nb\r\nc\n")?;
    let modified = fs::metadata(&path)?.modified()?;
    let windows = DocumentWindows::new().without_watching();
    let window = FakeWindow::open(&windows, &server, &path)?;
    assert_eq!(
        windows
            .save_status(&window.label)
            .unwrap()
            .mixed_line_endings,
        mixed(1, 2)
    );

    windows.dismiss_mixed_line_endings(&window.label);

    let status = windows.save_status(&window.label).unwrap();
    assert_eq!(status.mixed_line_endings, None);
    assert!(!status.dirty, "タブと題名に ● は出ない");
    assert_eq!(fs::read(&path)?, b"a\r\nb\r\nc\n");
    assert_eq!(fs::metadata(&path)?.modified()?, modified);
    assert_eq!(window.content(), "a\nb\nc\n");
    // 同じファイルを読み直しても（監視の知らせ）、閉じた帯は出し直さない。
    assert_eq!(windows.check_file(&window.label), Some(Checked::Unchanged));
    assert_eq!(
        windows
            .save_status(&window.label)
            .unwrap()
            .mixed_line_endings,
        None
    );
    server.stop().await
}

#[tokio::test]
async fn file_261_crlf_only_and_lone_cr_files_show_no_banner() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let crlf = server.write("crlf.md", "a\r\nb\r\n")?;
    let cr = server.write("cr.txt", "a\rb\nc\n")?;
    let windows = DocumentWindows::new().without_watching();

    let crlf_window = FakeWindow::open(&windows, &server, &crlf)?;
    let cr_window = FakeWindow::open(&windows, &server, &cr)?;

    for window in [&crlf_window, &cr_window] {
        assert_eq!(
            windows
                .save_status(&window.label)
                .unwrap()
                .mixed_line_endings,
            None
        );
    }
    // 単独の `\r` は改行にせず、文字のまま本文に残す。
    assert_eq!(cr_window.content(), "a\rb\nc\n");
    server.stop().await
}

#[tokio::test]
async fn file_262_external_rewrite_recounts_and_shows_then_hides_the_banner() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let path = server.write("lf.md", "a\nb\n")?;
    let windows = DocumentWindows::new().without_watching();
    let window = FakeWindow::open(&windows, &server, &path)?;
    assert_eq!(
        windows
            .save_status(&window.label)
            .unwrap()
            .mixed_line_endings,
        None
    );

    fs::write(&path, "a\r\nb\nc\n")?;
    assert_eq!(windows.check_file(&window.label), Some(Checked::Imported));

    window.process(&windows)?;
    assert_eq!(window.content(), "a\nb\nc\n");
    let status = windows.save_status(&window.label).unwrap();
    assert_eq!(status.line_ending, LineEnding::Lf);
    assert_eq!(status.mixed_line_endings, mixed(2, 1));
    assert_eq!(
        mixed_line_endings_message(status.mixed_line_endings.unwrap(), status.line_ending),
        "改行コードが混ざっています（LF 2 行・CRLF 1 行）。保存すると、すべて LF にそろえます。"
    );

    fs::write(&path, "a\nb\nc\n")?;
    windows.check_file(&window.label);

    window.process(&windows)?;
    assert_eq!(window.content(), "a\nb\nc\n");
    assert_eq!(
        windows
            .save_status(&window.label)
            .unwrap()
            .mixed_line_endings,
        None
    );
    server.stop().await
}

#[tokio::test]
async fn edit_048_line_count_does_not_count_the_empty_part_after_the_last_newline()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let path = server.open("a.md", "一\n二\n三\n")?;
    let client = server.connect().await?;

    let read = structured(&call(&client, "read_document", json!({"path": path_str(&path)})).await?);

    assert_eq!(read["lineCount"], 3);
    assert_eq!(read["content"], "1\t一\n2\t二\n3\t三");
    client.cancel().await?;
    server.stop().await
}
