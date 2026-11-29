//! 受け入れテスト: `docs/spec/preview.md` の「リンクと画像」の本体の側。
//!
//! プレビューの手元の画像とファイルへのパスのリンクは、画面が書いたままの行き先を本体に渡し、本体が文書のフォルダ
//! から解いて確かめる。ここでは本体の公開された入口を次のように読み替える。
//!
//! - 「プレビューに手元の画像を出す」: `with_editor_core::preview::read_image`（文書のパスと書いたままの行き先）。
//!   読めたら画面に渡すバイト列、出せないときは理由（`ImageError`）
//! - 「本体はファイルの中身を読まない」: 権限を外して読めなくしたファイルでも、理由が「読めない」にならず、
//!   中身を読む前に分かる理由（「この種類の画像は出せません」「大きすぎます」）になる
//! - 「ファイルへのパスのリンクを押す」: `with_editor_core::preview::link_target` で解き、解いた先を
//!   `DocumentWindows::open`（Cmd+O と同じ）で開いて、押したウィンドウのタブに `Tabs::place_in` で置く
//!
//! 画面の側（枠の文言・画像の大きさ・知らせ・既定のアプリで開く呼び出し・ページの URL）は `e2e/preview.spec.ts` で、
//! WKWebView での見え方は `docs/manual-tests/preview.md` で確かめる。

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use serde_json::json;
use with_editor_core::{
    document::OpenError,
    preview::{ImageError, LinkError, link_target, read_image},
    sync::DocumentWindows,
    tabs::{Placement, Tabs},
};

use crate::support::{FakeWindow, TestServer, call, structured};

/// 100×50 の PNG。
const PNG_100X50: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x64, 0x00, 0x00, 0x00, 0x32, 0x08, 0x02, 0x00, 0x00, 0x00, 0x25, 0x57, 0xe9,
    0xe9, 0x00, 0x00, 0x00, 0x5f, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0xed, 0xd0, 0x01, 0x0d, 0x00,
    0x00, 0x08, 0x03, 0xa0, 0x97, 0x31, 0x99, 0xf1, 0x2d, 0x61, 0x85, 0x07, 0x60, 0x23, 0x01, 0x99,
    0x3d, 0x4a, 0x51, 0x20, 0x4b, 0x96, 0x2c, 0x59, 0xb2, 0x64, 0x29, 0x90, 0x25, 0x4b, 0x96, 0x2c,
    0x59, 0xb2, 0x14, 0xc8, 0x92, 0x25, 0x4b, 0x96, 0x2c, 0x59, 0x0a, 0x64, 0xc9, 0x92, 0x25, 0x4b,
    0x96, 0x2c, 0x05, 0xb2, 0x64, 0xc9, 0x92, 0x25, 0x4b, 0x96, 0x02, 0x59, 0xb2, 0x64, 0xc9, 0x92,
    0x25, 0x4b, 0x81, 0x2c, 0x59, 0xb2, 0x64, 0xc9, 0x92, 0xa5, 0x40, 0x96, 0x2c, 0x59, 0xb2, 0x64,
    0xc9, 0x52, 0xd0, 0x7b, 0x69, 0x3d, 0x4f, 0xbd, 0xdf, 0x4b, 0xa5, 0xfc, 0x00, 0x00, 0x00, 0x00,
    0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// 21 MB。
const MB21: u64 = 21 * 1024 * 1024;

/// 権限を外して、中身を読もうとすると失敗するようにする。
fn make_unreadable(path: &Path) -> anyhow::Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(0o000))?;
    Ok(())
}

/// テストのあとで一時フォルダを消せるよう、権限を戻す。
fn make_readable(path: &Path) -> anyhow::Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(0o644))?;
    Ok(())
}

/// 一時フォルダの下にフォルダ `x` を作り、その中の `a.md` のパスを返す。
fn folder_x(server: &TestServer, content: &str) -> anyhow::Result<PathBuf> {
    let x = server.dir().join("x");
    fs::create_dir_all(&x)?;
    let a = x.join("a.md");
    fs::write(&a, content)?;
    Ok(a)
}

#[test]
fn preview_025_relative_images_and_percent_encoded_folder_names_are_read_from_the_document_folder()
-> anyhow::Result<()> {
    let rt = tokio::runtime::Runtime::new()?;
    let server = rt.block_on(TestServer::start())?;
    let a = folder_x(&server, "![図](img/b.png)\n\n![図2](img%20c/b.png)\n")?;
    let x = a.parent().unwrap();
    fs::create_dir_all(x.join("img"))?;
    fs::create_dir_all(x.join("img c"))?;
    fs::write(x.join("img/b.png"), PNG_100X50)?;
    fs::write(x.join("img c/b.png"), PNG_100X50)?;

    assert_eq!(read_image(Some(&a), "img/b.png"), Ok(PNG_100X50.to_vec()));
    assert_eq!(
        read_image(Some(&a), "img%20c/b.png"),
        Ok(PNG_100X50.to_vec())
    );
    rt.block_on(server.stop())
}

#[test]
fn preview_026_missing_image_is_not_found_and_non_image_key_is_unsupported_without_reading_it()
-> anyhow::Result<()> {
    let rt = tokio::runtime::Runtime::new()?;
    let server = rt.block_on(TestServer::start())?;
    let a = folder_x(&server, "![図](none.png)\n\n![鍵](../.ssh/id_rsa)\n")?;
    let ssh = server.dir().join(".ssh");
    fs::create_dir_all(&ssh)?;
    let key = ssh.join("id_rsa");
    fs::write(&key, "-----BEGIN OPENSSH PRIVATE KEY-----\nsecret\n")?;

    assert_eq!(read_image(Some(&a), "none.png"), Err(ImageError::NotFound));
    assert_eq!(
        read_image(Some(&a), "../.ssh/id_rsa"),
        Err(ImageError::Unsupported)
    );

    // 中身を読もうとすれば失敗するようにしても、理由は「この種類の画像は出せません」のまま（中身を読まない）。
    make_unreadable(&key)?;
    let unreadable = read_image(Some(&a), "../.ssh/id_rsa");
    make_readable(&key)?;
    assert_eq!(unreadable, Err(ImageError::Unsupported));
    rt.block_on(server.stop())
}

#[test]
fn preview_028_image_over_20_mb_is_too_large_without_reading_it() -> anyhow::Result<()> {
    let rt = tokio::runtime::Runtime::new()?;
    let server = rt.block_on(TestServer::start())?;
    let a = folder_x(&server, "![大](big.png)\n")?;
    let big = a.parent().unwrap().join("big.png");
    {
        let file = fs::File::create(&big)?;
        file.set_len(MB21)?;
    }

    assert_eq!(read_image(Some(&a), "big.png"), Err(ImageError::TooLarge));

    // 中身を読もうとすれば失敗するようにしても、理由は「大きすぎます」のまま（中身を読まない）。
    make_unreadable(&big)?;
    let unreadable = read_image(Some(&a), "big.png");
    make_readable(&big)?;
    assert_eq!(unreadable, Err(ImageError::TooLarge));
    rt.block_on(server.stop())
}

/// `list_documents` の `name` を返した順に。
async fn listed_names(client: &crate::support::Client) -> anyhow::Result<Vec<String>> {
    Ok(
        structured(&call(client, "list_documents", json!({})).await?)["documents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["name"].as_str().unwrap().to_owned())
            .collect(),
    )
}

#[tokio::test]
async fn preview_030_file_link_opens_a_tab_in_the_same_window_and_selects_it_the_second_time()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "[次](b.md#目的)\n")?;
    let b = server.write("b.md", "# b\n\n## 目的\n")?;
    let client = server.connect().await?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let wa = windows.open(&server.registry, &a)?;
    let window = tabs.place(&wa.label).window().to_owned();

    // `次` を押す: リンクの `#目的` は無視して b.md を解き、押したウィンドウのタブに開く。
    let target = link_target(Some(&a), "b.md#目的").expect("b.md を解ける");
    assert_eq!(fs::canonicalize(&target)?, fs::canonicalize(&b)?);
    let wb = windows.open(&server.registry, &target)?;
    let placed = tabs.place_in(Some(&window), &wb.label);
    assert!(matches!(placed, Placement::Added { .. }), "{placed:?}");
    assert_eq!(placed.window(), window);
    let w = tabs.window(&window).unwrap();
    assert_eq!(w.tabs(), [wa.label.clone(), wb.label.clone()]);
    assert_eq!(w.selected().unwrap(), wb.label);
    assert_eq!(tabs.windows().len(), 1);
    assert_eq!(listed_names(&client).await?, ["a.md", "b.md"]);

    // a.md のタブに戻ってもう一度 `次` を押す: タブは増えず b.md のタブを選ぶ。
    tabs.select(&wa.label);
    let target = link_target(Some(&a), "b.md#目的").expect("b.md を解ける");
    let again = windows.open(&server.registry, &target)?;
    assert_eq!(again.label, wb.label);
    let placed = tabs.place_in(Some(&window), &again.label);
    assert!(matches!(placed, Placement::Selected { .. }), "{placed:?}");
    let w = tabs.window(&window).unwrap();
    assert_eq!(w.tabs(), [wa.label.clone(), wb.label.clone()]);
    assert_eq!(w.selected().unwrap(), wb.label);
    assert_eq!(listed_names(&client).await?, ["a.md", "b.md"]);
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn preview_031_links_to_a_missing_file_and_a_binary_file_open_nothing() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.write("a.md", "[無い](none.md)\n\n[絵](b.png)\n")?;
    fs::write(server.dir().join("b.png"), PNG_100X50)?;
    let client = server.connect().await?;
    let windows = DocumentWindows::new();
    let mut tabs = Tabs::new();
    let wa = windows.open(&server.registry, &a)?;
    let window = tabs.place(&wa.label).window().to_owned();

    assert_eq!(link_target(Some(&a), "none.md"), Err(LinkError::NotFound));

    // b.png は解けるが、開くとバイナリと分かり、タブは増えない。
    let target = link_target(Some(&a), "b.png").expect("b.png を解ける");
    let opened = windows.open(&server.registry, &target);
    assert!(
        matches!(opened, Err(OpenError::Binary { .. })),
        "{:?}",
        opened.map(|o| o.label)
    );
    assert_eq!(
        tabs.window(&window).unwrap().tabs(),
        std::slice::from_ref(&wa.label)
    );
    assert_eq!(listed_names(&client).await?, ["a.md"]);
    client.cancel().await?;
    server.stop().await
}

/// 本体の側: 名称未設定の文書（パスがない）では相対パスの画像を解かず、最初の保存のあとはそのフォルダで解く。
/// プレビューの欄が出ること・枠の文言・描き直しは `e2e/preview.spec.ts` で確かめる。
#[tokio::test]
async fn preview_037_untitled_does_not_resolve_relative_images_until_the_first_save()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    fs::write(server.dir().join("b.png"), PNG_100X50)?;
    let windows = DocumentWindows::new();
    let window = FakeWindow::open_untitled(&windows, &server.registry)?;
    window.type_at_end(&windows, "![図](b.png)\n")?;
    let document = windows.document(&window.label).unwrap();

    assert_eq!(
        read_image(document.path().as_deref(), "b.png"),
        Err(ImageError::NotFound)
    );

    windows.save_untitled(&server.registry, &window.label, server.dir().join("n.md"))?;
    assert_eq!(
        read_image(document.path().as_deref(), "b.png"),
        Ok(PNG_100X50.to_vec())
    );
    server.stop().await
}
