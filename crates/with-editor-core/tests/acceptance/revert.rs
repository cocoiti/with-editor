//! 受け入れテスト: `docs/spec/files.md` の「最後に保存した版に戻す」の本体の側（FILE-186〜FILE-190・FILE-192〜FILE-194。
//! FILE-195 は `recovery.rs`）。
//!
//! 人間の文書のウィンドウの代わりに yrs の `Doc`（[`FakeWindow`]）を同期の窓口につなぐ（`files.rs` と同じ読み替え）。
//! メニューの「最後に保存した版に戻す」を選んで確かめのシートの「戻す」を押すことは `DocumentWindows::revert` を呼ぶことに、
//! 「確かめのシートが出る」は選んだ時点の保存の状態の `dirty` と `revert::confirmation` の値に、「キャンセル」は
//! 呼ばないことに、「戻せないシート」は `RevertError::failure` の値に読み替える。題名・タブの `●` は本体が知らせる保存の
//! 状態から `save::window_title` で作ったもの、帯は保存の状態とする。「別のプログラムが書き換える・消す」はテストから
//! ファイルを書く・消すこと、監視の知らせは `check_file` を呼ぶことにする（ファイルを監視せずに開き、実時間で待たない）。
//! 編集の一覧の状態 `変更済み` は、エージェントの編集の範囲（記録の相対位置をウィンドウで解いたもの）のテキストが
//! 入れたテキストと違うこととする。
//!
//! シートが OS の画面に出ること（ボタンの並び・既定のボタン・Return・Esc）、メニューの並びと押せるか（FILE-188 の
//! 画面の側・FILE-191）、Cmd+Z（FILE-186 の後半）は `e2e/files.spec.ts` と `docs/manual-tests/files.md` の手順で確かめる。

use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
};

use serde_json::{Value, json};
use with_editor_core::{
    agent_edits::AgentEditPayload,
    revert::{self, RevertError},
    save::{Checked, SaveStatus, window_title},
    sync::DocumentWindows,
    text::Charset,
};
use yrs::{GetString, StickyIndex, Transact, updates::decoder::Decode};

use crate::support::{
    Client, FakeWindow, TestServer, call, path_str, structured, without_versions_and_selection,
};

/// 本体が知らせた題名（最後のもの）と保存の状態。
#[derive(Clone, Default)]
struct Observed {
    title: Arc<Mutex<Option<String>>>,
    status: Arc<Mutex<SaveStatus>>,
}

impl Observed {
    /// ファイルを監視しない文書のウィンドウ（監視の知らせは `check_file` を呼ぶことにする）。
    fn windows(&self) -> DocumentWindows {
        let title = self.title.clone();
        let status = self.status.clone();
        DocumentWindows::with_save_status_listener(Arc::new(
            move |_label: &str, name: &str, s: &SaveStatus| {
                *title.lock().unwrap() = Some(window_title(name, s.dirty));
                *status.lock().unwrap() = s.clone();
            },
        ))
        .without_watching()
    }

    fn title(&self) -> Option<String> {
        self.title.lock().unwrap().clone()
    }
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).expect("ファイルを読める")
}

fn dirty(windows: &DocumentWindows, label: &str) -> bool {
    windows.save_status(label).expect("開いている").dirty
}

async fn read_content(client: &Client, path: &Path) -> anyhow::Result<Value> {
    Ok(
        structured(&call(client, "read_document", json!({"path": path_str(path)})).await?)
            ["content"]
            .clone(),
    )
}

async fn unsaved(client: &Client, path: &Path) -> anyhow::Result<Value> {
    let documents = without_versions_and_selection(
        structured(&call(client, "list_documents", json!({})).await?)["documents"].clone(),
    );
    Ok(documents
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["path"] == json!(path_str(path))))
        .map(|row| row["unsaved"].clone())
        .unwrap_or(Value::Null))
}

/// 下端の欄に出す文字コードの表示の名前。
fn encoding_shown(windows: &DocumentWindows, label: &str) -> String {
    let status = windows.save_status(label).expect("開いている");
    Charset::from_name(&status.encoding)
        .unwrap_or_else(|| panic!("文字コードの名前: {}", status.encoding))
        .display_name(status.bom)
}

/// 確かめのシートの題名・本文・ボタン（左から）。
fn assert_confirmation(file_name: &str) {
    let sheet = revert::confirmation(file_name);
    assert_eq!(
        sheet.title,
        format!("“{file_name}” を最後に保存した版に戻しますか？")
    );
    assert_eq!(
        sheet.body,
        "保存していない変更は失われます。この操作は取り消せません。"
    );
    // 右に「キャンセル」（既定）、その左に「戻す」。
    assert_eq!((sheet.reopen, sheet.cancel), ("戻す", "キャンセル"));
}

/// 戻せないシートの題名。
fn cannot_revert_title(file_name: &str) -> String {
    format!("“{file_name}” を最後に保存した版に戻せません")
}

const SJIS: &[u8] = b"\x93\xFA\x96\x7B\x8C\xEA\n\x93\xF1\x8D\x73\x96\xDA\n";
const SJIS_CRLF: &[u8] = b"\x93\xFA\x96\x7B\x8C\xEA\r\n\x93\xF1\x8D\x73\x96\xDA\r\n";

#[tokio::test]
async fn file_186_revert_asks_and_discards_the_unsaved_text_without_writing() -> anyhow::Result<()>
{
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let client = server.connect().await?;
    let window = FakeWindow::open(&windows, &server, &a)?;
    window.type_at_end(&windows, "追記")?;
    assert_eq!(observed.title().as_deref(), Some("a.md ●"));

    // 「最後に保存した版に戻す」を選ぶ: 未保存なので確かめのシートが出る。
    assert!(dirty(&windows, &window.label), "確かめのシートが出る");
    assert_confirmation("a.md");

    // 「戻す」
    windows
        .revert(&window.label)
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;

    assert_eq!(read_content(&client, &a).await?, "1\t一");
    assert!(!dirty(&windows, &window.label), "● が消える");
    assert_eq!(observed.title().as_deref(), Some("a.md"));
    assert_eq!(unsaved(&client, &a).await?, json!(false));
    assert_eq!(read(&a), "一\n", "ファイルは変わらない");
    window.process(&windows)?;
    assert_eq!(window.content(), "一\n");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_187_cancel_on_the_confirmation_keeps_the_text_and_the_mark() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let client = server.connect().await?;
    let window = FakeWindow::open(&windows, &server, &a)?;
    window.type_at_end(&windows, "追記")?;
    assert!(dirty(&windows, &window.label), "確かめのシートが出る");
    assert_confirmation("a.md");

    // 「キャンセル」: 戻さない。

    assert_eq!(read_content(&client, &a).await?, "1\t一\n2\t追記");
    assert!(dirty(&windows, &window.label));
    assert_eq!(observed.title().as_deref(), Some("a.md ●"));
    assert_eq!(read(&a), "一\n");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_188_revert_is_available_only_while_unsaved_and_not_missing() -> anyhow::Result<()> {
    // メニューの項目が押せるかは、選んでいるタブの文書の保存の状態（未保存で、ファイルが見つからない帯が出ていない）。
    let available = |windows: &DocumentWindows, label: &str| {
        let status = windows.save_status(label).expect("開いている");
        status.dirty && !status.missing
    };
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    assert!(!available(&windows, &window.label), "変更がないと押せない");

    window.type_at_end(&windows, "x")?;
    assert!(available(&windows, &window.label), "1 文字打つと押せる");

    windows.save(&window.label)?;
    assert!(!available(&windows, &window.label), "保存すると押せない");

    window.type_at_end(&windows, "y")?;
    assert!(available(&windows, &window.label));
    fs::remove_file(&a)?;
    assert_eq!(windows.check_file(&window.label), Some(Checked::Missing));
    assert!(
        !available(&windows, &window.label),
        "ファイルが見つかりませんの帯が出ている間は押せない"
    );
    server.stop().await
}

#[tokio::test]
async fn file_189_revert_while_the_external_change_banner_is_shown_reads_the_disk()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n二\n三\n四\n五\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let client = server.connect().await?;
    let window = FakeWindow::open(&windows, &server, &a)?;
    // 3 行目の末尾（UTF-16 の位置 5）に `人間` と打つ。
    window.send(&windows, &window.type_locally(5, "人間"))?;
    fs::write(&a, "一\n二\n外の変更\n四\n五\n")?;
    assert_eq!(windows.check_file(&window.label), Some(Checked::Asked));
    let status = windows.save_status(&window.label).unwrap();
    assert!(status.external_change, "帯が出る（FILE-095）: {status:?}");
    let modified = fs::metadata(&a)?.modified()?;

    windows
        .revert(&window.label)
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;

    assert_eq!(
        read_content(&client, &a).await?,
        "1\t一\n2\t二\n3\t外の変更\n4\t四\n5\t五"
    );
    let status = windows.save_status(&window.label).unwrap();
    assert!(!status.external_change, "帯が消える: {status:?}");
    assert!(!status.dirty, "● が消える");
    assert_eq!(observed.title().as_deref(), Some("a.md"));
    assert_eq!(read(&a), "一\n二\n外の変更\n四\n五\n");
    assert_eq!(
        fs::metadata(&a)?.modified()?,
        modified,
        "ファイルは変わらない"
    );
    client.cancel().await?;
    server.stop().await
}

/// 編集の記録の範囲を、ウィンドウの本文で解いたテキスト。
fn range_text_in_window(window: &FakeWindow, payload: &AgentEditPayload) -> String {
    let offset = |encoded: &str| -> usize {
        let bytes = base64_decode(encoded);
        let index = StickyIndex::decode_v1(&bytes).expect("相対位置の符号化");
        let txn = window.doc.transact();
        index.get_offset(&txn).expect("位置が分かる").index as usize
    };
    let (start, end) = (offset(&payload.start), offset(&payload.end));
    let content: Vec<u16> = window
        .text
        .get_string(&window.doc.transact())
        .encode_utf16()
        .collect();
    String::from_utf16(&content[start..end.max(start)]).expect("UTF-16")
}

fn base64_decode(text: &str) -> Vec<u8> {
    const ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let values: Vec<u32> = text
        .trim_end_matches('=')
        .chars()
        .map(|c| ALPHABET.find(c).expect("base64 の文字") as u32)
        .collect();
    let mut bytes = Vec::new();
    for chunk in values.chunks(4) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0, |n, (i, v)| n | v << (18 - 6 * i));
        for i in 0..chunk.len() - 1 {
            bytes.push((n >> (16 - 8 * i)) as u8);
        }
    }
    bytes
}

#[tokio::test]
async fn file_190_revert_after_an_agent_insert_removes_it_and_the_edit_becomes_modified()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let window = FakeWindow::open(&windows, &server, &a)?;
    let document = windows.document(&window.label).expect("文書");
    let (_, mut events) = document.agent_edits_and_subscribe();
    let client = server.connect_as("claude-code").await?;
    structured(
        &call(
            &client,
            "insert_text",
            json!({"path": path_str(&a), "at": "end", "text": "新しい文"}),
        )
        .await?,
    );
    let payload = events.try_recv()?.payload();
    window.process(&windows)?;
    assert_eq!(
        range_text_in_window(&window, &payload),
        "新しい文",
        "未確認"
    );
    assert!(dirty(&windows, &window.label));
    let count = document.lock().agent_edits().len();

    windows
        .revert(&window.label)
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    window.process(&windows)?;

    assert!(
        !window.content().contains("新しい文"),
        "{}",
        window.content()
    );
    assert_eq!(read_content(&client, &a).await?, "1\t一");
    assert_ne!(
        range_text_in_window(&window, &payload),
        "新しい文",
        "範囲のテキストが変わり 変更済み になる"
    );
    assert_eq!(
        document.lock().agent_edits().len(),
        count,
        "一覧の件数は増えない"
    );
    let (records, _) = document.agent_edits_and_subscribe();
    assert_eq!(records.len(), count, "記録は消えない");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_192_revert_of_a_deleted_file_shows_the_missing_banner_and_keeps_the_text()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let client = server.connect().await?;
    let window = FakeWindow::open(&windows, &server, &a)?;
    window.type_at_end(&windows, "追記")?;
    // 監視の知らせが届く前に消す。
    fs::remove_file(&a)?;
    assert!(!windows.save_status(&window.label).unwrap().missing);

    let error = windows.revert(&window.label).unwrap_err();

    assert!(matches!(error, RevertError::Missing), "{error:?}");
    assert!(error.failure("a.md").is_none(), "シートは出ない");
    let status = windows.save_status(&window.label).unwrap();
    assert!(
        status.missing,
        "ファイルが見つかりませんの帯が出る: {status:?}"
    );
    assert!(status.dirty, "● が残る");
    assert_eq!(read_content(&client, &a).await?, "1\t一\n2\t追記");
    assert!(!a.exists());
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_192_revert_of_an_unreadable_file_shows_the_cannot_revert_sheet_with_the_reason()
-> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let observed = Observed::default();
    let windows = observed.windows();
    let client = server.connect().await?;
    let window = FakeWindow::open(&windows, &server, &a)?;
    window.type_at_end(&windows, "追記")?;
    fs::set_permissions(&a, fs::Permissions::from_mode(0o000))?;
    if fs::read(&a).is_ok() {
        // root で動いていて権限を外しても読める。
        fs::set_permissions(&a, fs::Permissions::from_mode(0o644))?;
        return server.stop().await;
    }
    // 「開く」の `開けません: {理由}` の理由（同じく読めないファイルを開いたとき）。
    let other = server.write("other.md", "x")?;
    fs::set_permissions(&other, fs::Permissions::from_mode(0o000))?;
    let open_notice = windows.open(&server.registry, &other).unwrap_err().notice();

    let result = windows.revert(&window.label);
    fs::set_permissions(&a, fs::Permissions::from_mode(0o644))?;
    fs::set_permissions(&other, fs::Permissions::from_mode(0o644))?;

    let error = result.unwrap_err();
    assert!(matches!(error, RevertError::Unreadable(_)), "{error:?}");
    let sheet = error.failure("a.md").expect("シートが出る");
    assert_eq!(sheet.title, cannot_revert_title("a.md"));
    let reason = open_notice
        .body
        .strip_prefix("開けません: ")
        .expect("開けません: {理由}");
    assert!(!sheet.body.is_empty());
    assert_eq!(sheet.body, reason, "理由は「開く」と同じ文");
    assert_eq!(read_content(&client, &a).await?, "1\t一\n2\t追記");
    assert!(dirty(&windows, &window.label), "● が残る");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_193_revert_of_invalid_shift_jis_shows_the_cannot_revert_sheet_and_keeps_everything()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let sjis = server.dir().join("sjis.txt");
    fs::write(&sjis, SJIS)?;
    let observed = Observed::default();
    let windows = observed.windows();
    let client = server.connect().await?;
    let window = FakeWindow::open(&windows, &server, &sjis)?;
    assert_eq!(encoding_shown(&windows, &window.label), "Shift_JIS");
    window.type_at_end(&windows, "追記")?;
    let before = read_content(&client, &sjis).await?;
    // 別のプログラムが UTF-8 で `あ\n` に書き換える（監視の知らせも届く）。
    fs::write(&sjis, "あ\n")?;
    windows.check_file(&window.label);

    let error = windows.revert(&window.label).unwrap_err();

    assert!(matches!(error, RevertError::Invalid(_)), "{error:?}");
    let sheet = error.failure("sjis.txt").expect("シートが出る");
    assert_eq!(sheet.title, cannot_revert_title("sjis.txt"));
    assert_eq!(sheet.body, "Shift_JIS として正しくない部分があります。");
    assert_eq!(read_content(&client, &sjis).await?, before);
    assert_eq!(before, "1\t日本語\n2\t二行目\n3\t追記");
    assert!(dirty(&windows, &window.label), "● が残る");
    assert_eq!(encoding_shown(&windows, &window.label), "Shift_JIS");
    client.cancel().await?;
    server.stop().await
}

#[tokio::test]
async fn file_194_revert_of_a_crlf_shift_jis_file_keeps_the_encoding_and_the_line_ending()
-> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let sjis = server.dir().join("sjis.txt");
    fs::write(&sjis, SJIS_CRLF)?;
    let observed = Observed::default();
    let windows = observed.windows();
    let client = server.connect().await?;
    let window = FakeWindow::open(&windows, &server, &sjis)?;
    assert_eq!(encoding_shown(&windows, &window.label), "Shift_JIS");
    window.type_at_end(&windows, "追記")?;

    windows
        .revert(&window.label)
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;

    assert_eq!(read_content(&client, &sjis).await?, "1\t日本語\n2\t二行目");
    assert_eq!(encoding_shown(&windows, &window.label), "Shift_JIS");
    window.process(&windows)?;
    window.type_at_end(&windows, "三")?;
    windows.save(&window.label)?;
    // 「三」の Shift_JIS は 8E 4F。
    assert_eq!(
        fs::read(&sjis)?,
        [SJIS_CRLF, b"\x8E\x4F".as_slice()].concat()
    );
    client.cancel().await?;
    server.stop().await
}
