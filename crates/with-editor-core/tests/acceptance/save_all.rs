//! 受け入れテスト: `docs/spec/files.md` の「保存」の「すべて保存」と、「未保存」のウィンドウの閉じるボタンの点の本体の側
//! （FILE-086・FILE-087・FILE-089・FILE-090・FILE-103）。
//!
//! 読み替えは `files.rs`・`external.rs`・`tabs.rs` と同じにする。
//!
//! - 「人間が打つ」は [`FakeWindow`] に入れた変更を正本に送ること。「打った直後の 1 秒以内」は、打った変更をまだ
//!   正本に送らずにおき（`FakeWindow::type_locally`）、「すべて保存」の前の送り切りでそれを送ってから書くことにする
//! - 「すべて保存」（Cmd+Option+S）は `DocumentWindows::save_all` に、すべての文書のウィンドウのすべてのタブの文書を
//!   ウィンドウの前から順に、ウィンドウの中はタブの左から順に並べて渡すこと
//! - タブ・題名の `●` は保存の状態の `dirty`（題名は `save::window_title`）、帯は保存の状態（`error`・`missing`・
//!   `external_change`）。「上書きの確かめのシートが出る」は保存の結果が確かめを求めること
//! - ウィンドウとタブは `tabs::Tabs`。本体の `Tabs` は文書のウィンドウを 2 つにする操作を持たないので、2 つの
//!   ウィンドウは 2 つの `Tabs` で表し、前のウィンドウの文書から順に並べる
//! - 「別のプログラムが書き換える」「削除する」はテストからファイルを書く・消すこと。監視の知らせは、ファイルを
//!   監視せずに開き（`DocumentWindows::without_watching`）、`DocumentWindows::check_file` を呼ぶことにする。
//!   「知らせを読む前の 200 ms の間」は、呼ぶ前に「すべて保存」を押すこと
//! - ウィンドウの閉じるボタンの点（FILE-090）は、そのウィンドウのタブのどれかの文書の `dirty` とする
//!
//! メニューの並び（FILE-085）、OS のダイアログが出ないこと、閉じるボタンの点の見た目と、開始ウィンドウ・設定の
//! ウィンドウ・MCP の接続情報のウィンドウに点が出ないことは `docs/manual-tests/files.md` の手順で確かめる。

use std::{
    fs,
    path::Path,
    time::{Duration, SystemTime},
};

use serde_json::json;
use with_editor_core::{
    save::{Checked, EXTERNAL_CHANGE_MESSAGE, MISSING_MESSAGE, SavedUnsaved, window_title},
    sync::DocumentWindows,
    tabs::Tabs,
};

use crate::support::{FakeWindow, TestServer, call, path_str, structured};

const NO_PERMISSION: &str = "保存できません: 書き込みの権限がありません";

fn read(path: &Path) -> String {
    fs::read_to_string(path).expect("ファイルを読める")
}

/// 更新日時を古くしておき、書いたかどうかを時間を待たずに確かめる。
fn make_old(path: &Path) -> anyhow::Result<SystemTime> {
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    fs::File::options()
        .write(true)
        .open(path)?
        .set_modified(old)?;
    Ok(old)
}

fn modified(path: &Path) -> anyhow::Result<SystemTime> {
    Ok(fs::metadata(path)?.modified()?)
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

fn dirty(windows: &DocumentWindows, label: &str) -> bool {
    windows.save_status(label).expect("開いている").dirty
}

/// ウィンドウの題名（選んでいるタブの文書の名前と `●`）。
fn title(windows: &DocumentWindows, tabs: &Tabs, window: &str) -> String {
    let selected = tabs
        .window(window)
        .expect("ウィンドウがある")
        .selected()
        .unwrap();
    let document = windows.document(selected).expect("文書がある");
    window_title(&document.name(), dirty(windows, selected))
}

/// ウィンドウの閉じるボタンの点: そのウィンドウのどれかのタブの文書が未保存か。
fn close_button_dot(windows: &DocumentWindows, tabs: &Tabs, window: &str) -> bool {
    tabs.window(window)
        .expect("ウィンドウがある")
        .tabs()
        .iter()
        .any(|document| dirty(windows, document))
}

/// すべて保存（Cmd+Option+S）: `windows_front_to_back` のウィンドウの前から順に、タブの左から順に渡す。
fn save_all(windows: &DocumentWindows, front_to_back: &[&Tabs]) -> Vec<(String, SavedUnsaved)> {
    let documents: Vec<String> = front_to_back
        .iter()
        .flat_map(|tabs| tabs.documents_front_to_back())
        .collect();
    windows.save_all(&documents)
}

fn result<'a>(results: &'a [(String, SavedUnsaved)], label: &str) -> Option<&'a SavedUnsaved> {
    results.iter().find(|(l, _)| l == label).map(|(_, r)| r)
}

/// タブ `a.md`・`b.md` の 1 つのウィンドウで、両方に打った状態（`b.md` は 1 行目。監視の知らせは `check_file` で届ける）。
struct TwoEdited {
    server: TestServer,
    a: std::path::PathBuf,
    b: std::path::PathBuf,
    windows: DocumentWindows,
    tabs: Tabs,
    wa: FakeWindow,
    wb: FakeWindow,
}

impl TwoEdited {
    async fn start() -> anyhow::Result<Self> {
        let server = TestServer::start().await?;
        let a = server.write("a.md", "一\n")?;
        let b = server.write("b.md", "二\n")?;
        let windows = DocumentWindows::new().without_watching();
        let mut tabs = Tabs::new();
        let wa = FakeWindow::open(&windows, &server, &a)?;
        tabs.place(&wa.label);
        let wb = FakeWindow::open(&windows, &server, &b)?;
        tabs.place(&wb.label);
        tabs.select(&wa.label);
        wa.type_at_end(&windows, "あ")?;
        wb.send(&windows, &wb.type_locally(1, "い"))?;
        assert!(dirty(&windows, &wa.label) && dirty(&windows, &wb.label));
        Ok(Self {
            server,
            a,
            b,
            windows,
            tabs,
            wa,
            wb,
        })
    }

    fn save_all(&self) -> Vec<(String, SavedUnsaved)> {
        save_all(&self.windows, &[&self.tabs])
    }

    /// `a.md` が書かれて `●` が消えた。
    fn assert_a_written(&self, results: &[(String, SavedUnsaved)]) {
        assert_eq!(
            result(results, &self.wa.label),
            Some(&SavedUnsaved::Written)
        );
        assert_eq!(read(&self.a), "一\nあ");
        assert!(!dirty(&self.windows, &self.wa.label), "a.md の ● が消える");
    }

    fn selected(&self) -> String {
        let window = self.tabs.window_of(&self.wa.label).unwrap();
        self.tabs
            .window(window)
            .unwrap()
            .selected()
            .unwrap()
            .to_owned()
    }
}

#[tokio::test]
async fn file_086_save_all_writes_only_unsaved_documents_of_every_window() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let b = server.write("b.md", "二\n")?;
    let c = server.write("c.md", "三\n")?;
    let windows = DocumentWindows::new().without_watching();
    let client = server.connect().await?;

    // 1 つ目のウィンドウ: タブ a.md・c.md（c.md を選んでいる）。
    let mut first = Tabs::new();
    let wa = FakeWindow::open(&windows, &server, &a)?;
    let first_window = first.place(&wa.label).window().to_owned();
    let wc = FakeWindow::open(&windows, &server, &c)?;
    first.place(&wc.label);
    // 2 つ目のウィンドウ: タブ b.md。
    let mut second = Tabs::new();
    let wb = FakeWindow::open(&windows, &server, &b)?;
    let second_window = second.place(&wb.label).window().to_owned();
    assert_eq!(
        first.window(&first_window).unwrap().selected().unwrap(),
        wc.label
    );

    // b.md はエージェントが編集し、a.md は人間が打った直後（まだ正本に届いていない）。
    structured(
        &call(
            &client,
            "insert_text",
            json!({"path": path_str(&b), "at": "end", "text": "エージェント"}),
        )
        .await?,
    );
    let typed = wa.type_locally(2, "追記");
    let old_a = make_old(&a)?;
    let old_b = make_old(&b)?;
    let old_c = make_old(&c)?;
    assert!(dirty(&windows, &wb.label));
    assert!(!dirty(&windows, &wc.label));

    // Cmd+Option+S: 送り切り（打った分を正本に入れる）のあとに書く。
    wa.send(&windows, &typed)?;
    let results = save_all(&windows, &[&first, &second]);

    assert_eq!(result(&results, &wa.label), Some(&SavedUnsaved::Written));
    assert_eq!(result(&results, &wb.label), Some(&SavedUnsaved::Written));
    assert_eq!(read(&a), "一\n追記");
    assert_eq!(read(&b), "二\nエージェント");
    assert_eq!(read(&c), "三\n");
    assert!(modified(&a)? > old_a);
    assert!(modified(&b)? > old_b);
    assert_eq!(modified(&c)?, old_c, "c.md の更新日時は変わらない");
    for label in [&wa.label, &wb.label, &wc.label] {
        assert!(!dirty(&windows, label), "どのタブにも ● が出ない");
    }
    assert_eq!(title(&windows, &first, &first_window), "c.md");
    assert_eq!(title(&windows, &second, &second_window), "b.md");
    assert_eq!(
        first.window(&first_window).unwrap().selected().unwrap(),
        wc.label
    );
    assert_eq!(
        second.window(&second_window).unwrap().selected().unwrap(),
        wb.label
    );

    // 続けて何も編集せずにもう一度押す: どのファイルの更新日時も変わらない。
    let old_a = make_old(&a)?;
    let old_b = make_old(&b)?;
    let old_c = make_old(&c)?;
    let again = save_all(&windows, &[&first, &second]);
    assert!(
        again.iter().all(|(_, r)| *r != SavedUnsaved::Written),
        "{again:?}"
    );
    assert_eq!(modified(&a)?, old_a);
    assert_eq!(modified(&b)?, old_b);
    assert_eq!(modified(&c)?, old_c);
    client.cancel().await?;
    server.stop().await
}

#[cfg(unix)]
#[tokio::test]
async fn file_087_save_all_skips_an_unwritable_document_and_shows_its_banner() -> anyhow::Result<()>
{
    let edited = TwoEdited::start().await?;
    if !remove_write_permission(&edited.b)? {
        eprintln!("権限を外しても書けるので確かめない（root で動いている）");
        return edited.server.stop().await;
    }

    let results = edited.save_all();
    let b_content = read(&edited.b);
    restore_write_permission(&edited.b)?;

    edited.assert_a_written(&results);
    let Some(SavedUnsaved::Failed(error)) = result(&results, &edited.wb.label) else {
        panic!("b.md は書けない: {results:?}");
    };
    assert_eq!(error.message(), NO_PERMISSION);
    assert_eq!(b_content, "二\n", "b.md の中身は変わらない");
    let status = edited.windows.save_status(&edited.wb.label).unwrap();
    assert!(status.dirty, "b.md の ● が残る");
    assert_eq!(status.error.as_deref(), Some(NO_PERMISSION), "b.md の帯");
    assert_eq!(
        edited.selected(),
        edited.wa.label,
        "選んでいるタブは変わらない"
    );
    edited.server.stop().await
}

/// 別のプログラムが `b.md` の 1 行目（人間が打った行）を書き換え、外部の変更の帯が出たあとに「すべて保存」を押す。
#[tokio::test]
async fn file_103_save_all_after_the_external_change_banner_skips_b_without_the_sheet()
-> anyhow::Result<()> {
    let edited = TwoEdited::start().await?;
    fs::write(&edited.b, "外の変更\n")?;
    assert_eq!(
        edited.windows.check_file(&edited.wb.label),
        Some(Checked::Asked)
    );

    let results = edited.save_all();

    edited.assert_a_written(&results);
    assert_eq!(
        result(&results, &edited.wb.label),
        Some(&SavedUnsaved::ExternalChange),
        "上書きの確かめのシートは出さずに飛ばす"
    );
    assert_b_kept_external(&edited);
    edited.server.stop().await
}

/// 別のプログラムが `b.md` の 1 行目を書き換え、知らせを読む前（200 ms でまとめている間）に「すべて保存」を押す。
#[tokio::test]
async fn file_103_save_all_before_the_watch_notice_skips_b_without_the_sheet() -> anyhow::Result<()>
{
    let edited = TwoEdited::start().await?;
    fs::write(&edited.b, "外の変更\n")?;

    let results = edited.save_all();

    edited.assert_a_written(&results);
    assert_eq!(
        result(&results, &edited.wb.label),
        Some(&SavedUnsaved::ExternalChange),
        "上書きの確かめのシートは出さずに飛ばす"
    );
    assert_b_kept_external(&edited);
    // そのあと知らせが届いても、b.md は別のプログラムの内容のまま。
    edited.windows.check_file(&edited.wb.label);
    assert_b_kept_external(&edited);
    edited.server.stop().await
}

fn assert_b_kept_external(edited: &TwoEdited) {
    assert_eq!(
        read(&edited.b),
        "外の変更\n",
        "b.md は別のプログラムの内容のまま"
    );
    let status = edited.windows.save_status(&edited.wb.label).unwrap();
    assert!(status.dirty, "b.md の ● が残る");
    assert!(status.external_change, "b.md の外部の変更の帯: {status:?}");
    assert_eq!(
        EXTERNAL_CHANGE_MESSAGE,
        "アプリの外でファイルが変更されました。保存していない変更があります。"
    );
    edited.wb.process(&edited.windows).unwrap();
    assert_eq!(
        edited.wb.content(),
        "二い\n",
        "b.md の文書は自分の内容のまま"
    );
    assert_eq!(
        edited.selected(),
        edited.wa.label,
        "選んでいるタブは変わらない"
    );
}

#[tokio::test]
async fn file_089_save_all_skips_a_missing_document_without_creating_it() -> anyhow::Result<()> {
    let edited = TwoEdited::start().await?;
    fs::remove_file(&edited.b)?;
    assert_eq!(
        edited.windows.check_file(&edited.wb.label),
        Some(Checked::Missing)
    );
    assert!(
        edited
            .windows
            .save_status(&edited.wb.label)
            .unwrap()
            .missing
    );
    assert_eq!(MISSING_MESSAGE, "ファイルが見つかりません");

    let results = edited.save_all();

    edited.assert_a_written(&results);
    assert_eq!(
        result(&results, &edited.wb.label),
        Some(&SavedUnsaved::Missing)
    );
    assert!(!edited.b.exists(), "b.md は作られない");
    let status = edited.windows.save_status(&edited.wb.label).unwrap();
    assert!(status.missing, "b.md の帯が残る");
    assert!(status.dirty, "b.md の ● が残る");
    assert_eq!(
        edited.selected(),
        edited.wa.label,
        "選んでいるタブは変わらない"
    );
    edited.server.stop().await
}

#[tokio::test]
async fn file_090_close_button_dot_follows_any_unsaved_tab_of_the_window() -> anyhow::Result<()> {
    let server = TestServer::start().await?;
    let a = server.write("a.md", "一\n")?;
    let b = server.write("b.md", "二\n")?;
    let windows = DocumentWindows::new().without_watching();
    let mut tabs = Tabs::new();
    let wa = FakeWindow::open(&windows, &server, &a)?;
    let window = tabs.place(&wa.label).window().to_owned();
    let wb = FakeWindow::open(&windows, &server, &b)?;
    tabs.place(&wb.label);
    tabs.select(&wb.label);
    let client = server.connect().await?;
    assert!(!close_button_dot(&windows, &tabs, &window));

    // エージェントが選んでいない a.md を編集する: 点が出る（題名は b.md のまま）。
    structured(
        &call(
            &client,
            "insert_text",
            json!({"path": path_str(&a), "at": "end", "text": "エージェント"}),
        )
        .await?,
    );
    assert!(close_button_dot(&windows, &tabs, &window));
    assert_eq!(title(&windows, &tabs, &window), "b.md");

    // a.md のタブを選んで Cmd+S: 点が消える。
    tabs.select(&wa.label);
    windows.save(tabs.window(&window).unwrap().selected().unwrap())?;
    assert!(!close_button_dot(&windows, &tabs, &window));

    // b.md に x と打つと点が出て、Cmd+Z で消すと点が消える。
    tabs.select(&wb.label);
    wb.type_at_end(&windows, "x")?;
    assert!(close_button_dot(&windows, &tabs, &window));
    wb.delete_at(&windows, 2, 1)?;
    assert!(!close_button_dot(&windows, &tabs, &window));
    client.cancel().await?;
    server.stop().await
}
