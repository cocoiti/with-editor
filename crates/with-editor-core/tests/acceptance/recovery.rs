//! 受け入れテスト: `docs/spec/files.md` の「未保存の変更の控え」「復元」と、`docs/spec/app.md` の「起動と終了」の
//! 控えを消すこと（APP-066）の本体の側。
//!
//! 人間の文書のウィンドウの代わりに yrs の `Doc`（[`FakeWindow`]）を同期の窓口につなぐ（`files.rs` と同じ読み替え）。
//! 控えの待ちの時計は [`ManualClock`] に差し替え、「2 秒待つ」「0.5 秒おきに打つ」は時計を進めることにする（実時間では
//! 待たない）。アプリのデータのフォルダは一時フォルダにする。
//!
//! 「アプリのプロセスを強制終了する」は、本体の文書と保存を閉じずに捨てる（[`App::crash`]。閉じる手順も正しい終了の
//! 手順も通らない）こと、「起動し直す」は新しい登録簿・MCP サーバ・控え（[`App::launch`]）で始めることにする。
//! 起動のときの復元のダイアログは本体が作る値（`recovery::prompt`）で確かめ、「復元」は読める控えを新しい順に
//! `DocumentWindows::restore` で開いてタブに置くこと（`src-tauri/src/recovery.rs` と同じ。タブは `tabs::Tabs`）、
//! 「破棄」は `RecoveryDir::discard_all` にする。「Cmd+Q で終える」は終了の確かめを [`Closer`] で進めてから
//! `Backups::finish`（`src-tauri/src/terminate.rs` が呼ぶ正しい終了）を呼ぶことにする。
//!
//! ダイアログが OS の画面に出ること（ボタンの並び・Return・Esc）、知らせ `保存されていなかった変更を復元しました`
//! が右下に出ること、Cmd+Z の取り消しの履歴に入らないことの画面の側は、`docs/manual-tests/files.md` の手順と
//! 画面の単体テストで確かめる。

use std::{fs, path::Path, path::PathBuf, sync::Arc, time::Duration};

use serde_json::{Value, json};
use with_editor_core::{
    clock::ManualClock,
    closing::{Answer, Step},
    files::Notice,
    recovery::{self, Backup, Backups, RecoveryDir},
    save::{SaveStatus, Saved},
    sync::{DocumentWindows, OpenedWindow},
    tabs::Tabs,
};

use crate::support::{
    Closer, FakeWindow, TestServer, call, eventually, path_str, structured,
    without_versions_and_selection,
};

/// 控えのスレッドが書く・消すまで待つ長さ（実時間。時計は差し替えているので、これは処理が届くまでの余裕）。
const WITHIN: Duration = Duration::from_secs(5);

/// 起きないことを確かめるときに、控えのスレッドが知らせを扱うのを待つ長さ（実時間）。
const SETTLE: Duration = Duration::from_millis(100);

/// 「2 秒待つ」。
const TWO_SECONDS: Duration = Duration::from_secs(2);

/// アプリのデータのフォルダ（起動し直しても同じ）。
struct Data {
    dir: tempfile::TempDir,
}

impl Data {
    fn new() -> anyhow::Result<Self> {
        Ok(Self {
            dir: tempfile::tempdir()?,
        })
    }

    fn path(&self) -> PathBuf {
        fs::canonicalize(self.dir.path()).expect("一時フォルダを解決できる")
    }

    /// 文書を置くフォルダ（起動し直しても残る。SPEC の `/Users/u` に当たる）。
    fn files(&self) -> PathBuf {
        let files = self.path().join("files");
        fs::create_dir_all(&files).expect("フォルダを作れる");
        files
    }

    /// 文書のフォルダに `name` のファイルを `content` で書く。開きはしない。
    fn write(&self, name: &str, content: &str) -> anyhow::Result<PathBuf> {
        let path = self.files().join(name);
        fs::write(&path, content)?;
        Ok(path)
    }

    fn recovery(&self) -> RecoveryDir {
        RecoveryDir::in_data_dir(&self.path())
    }

    /// `document` の控えのファイル。
    fn file_for(&self, document: &Path) -> PathBuf {
        self.recovery().file_for(document).expect("UTF-8 のパス")
    }

    /// `document` の控え（あれば）。
    fn backup_of(&self, document: &Path) -> Option<Value> {
        let bytes = fs::read(self.file_for(document)).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// `recovery/` の中のファイルの名前。
    fn entries(&self) -> Vec<String> {
        match fs::read_dir(self.recovery().path()) {
            Ok(entries) => entries
                .map(|e| {
                    e.expect("読める")
                        .file_name()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect(),
            Err(_) => Vec::new(),
        }
    }
}

/// 起動した 1 回のアプリ。
struct App {
    server: TestServer,
    clock: ManualClock,
    backups: Backups,
    windows: DocumentWindows,
}

impl App {
    /// アプリを起動する（控えはまだ読まない。読むのは [`App::offered`]）。
    async fn launch(data: &Data) -> anyhow::Result<Self> {
        let server = TestServer::start().await?;
        let clock = ManualClock::at("2026-11-29T10:00:00+09:00");
        let backups = Backups::start(data.recovery(), Arc::new(clock.clone()))?;
        // 監視の知らせはテストが決める（外部の変更は起動し直す前に書く）。
        let windows = DocumentWindows::new()
            .without_watching()
            .with_backups(backups.clone());
        Ok(Self {
            server,
            clock,
            backups,
            windows,
        })
    }

    /// 起動のときに読める控え（復元のダイアログに出すもの。新しい順）。読めない控えは消える。
    fn offered(&self) -> Vec<Backup> {
        self.backups.dir().scan()
    }

    /// 復元のダイアログの「復元」: 控えを新しい順に開いてタブに置き、いちばん新しい控えの文書のタブを選ぶ。開けた
    /// 文書のウィンドウと、開けなかった控えのダイアログを返す。
    fn restore(&self, tabs: &mut Tabs) -> (Vec<OpenedWindow>, Vec<Notice>) {
        let mut opened = Vec::new();
        let mut notices = Vec::new();
        for backup in self.offered() {
            match self.windows.restore(&self.server.registry, &backup) {
                Ok(window) => opened.push(window),
                Err(e) => notices.push(e.notice()),
            }
        }
        for window in &opened {
            tabs.place(&window.label);
        }
        if let Some(newest) = opened.first() {
            tabs.select(&newest.label);
        }
        (opened, notices)
    }

    /// 文書の今の本文。
    fn content(&self, label: &str) -> String {
        self.windows.document(label).expect("開いている").content()
    }

    fn status(&self, label: &str) -> SaveStatus {
        self.windows.save_status(label).expect("開いている")
    }

    /// 時計を `duration` 進める。
    fn wait(&self, duration: Duration) {
        self.clock.advance(duration);
    }

    /// プロセスを強制終了する: 文書も保存も閉じずに、そのまま捨てる。
    async fn crash(self) -> anyhow::Result<()> {
        std::mem::forget(self.windows);
        self.server.stop().await
    }

    /// Cmd+Q で終える: 終了の確かめで未保存の文書に `answer` を押して終わり、正しい終了の手順で控えを消す。
    async fn quit(self, answer: Answer) -> anyhow::Result<()> {
        let labels = self.windows.labels();
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let mut closer = Closer::new(&self.windows, &self.server.registry, &labels);
        loop {
            match closer.next() {
                Step::Confirm { .. } => closer.confirm(answer),
                Step::Close => break,
                other => panic!("終わる: {other:?}"),
            }
        }
        self.backups.finish();
        self.server.stop().await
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

/// `a.md`（`content`）を開いて末尾に `typed` を打ち、2 秒待って控えができた状態にする。
async fn typed_and_backed_up(
    app: &App,
    data: &Data,
    name: &str,
    content: &str,
    typed: &str,
) -> anyhow::Result<(PathBuf, FakeWindow)> {
    let path = data.write(name, content)?;
    let window = FakeWindow::open(&app.windows, &app.server, &path)?;
    window.type_at_end(&app.windows, typed)?;
    app.wait(TWO_SECONDS);
    assert!(eventually(WITHIN, || data.backup_of(&path).is_some()).await);
    Ok((path, window))
}

/// 1 行目から数えて `line` 行目（1 から）の末尾に、人間が `s` を打つ。
fn type_at_line_end(app: &App, window: &FakeWindow, line: usize, s: &str) -> anyhow::Result<()> {
    let content = window.content();
    let end: usize = content
        .split_inclusive('\n')
        .take(line)
        .map(|l| l.encode_utf16().count())
        .sum::<usize>()
        - 1;
    let update = window.type_locally(u32::try_from(end)?, s);
    window.send(&app.windows, &update)
}

#[tokio::test]
async fn file_104_typing_writes_a_0600_backup_after_two_seconds_and_cmd_s_removes_it()
-> anyhow::Result<()> {
    let data = Data::new()?;
    let app = App::launch(&data).await?;
    let a = data.write("a.md", "一\n二\n")?;
    let window = FakeWindow::open(&app.windows, &app.server, &a)?;
    window.type_at_end(&app.windows, "三")?;
    app.wait(TWO_SECONDS);

    assert!(eventually(WITHIN, || data.backup_of(&a).is_some()).await);
    let backup = data.backup_of(&a).unwrap();
    assert_eq!(
        backup,
        json!({
            "version": 1,
            "path": path_str(&a),
            "content": "一\n二\n三",
            "lastWritten": "一\n二\n",
            "lineEnding": "lf",
            "bom": false,
            "encoding": "UTF-8",
            "updatedAt": backup["updatedAt"],
        })
    );
    let name = data.file_for(&a);
    // 名前は a.md のパス（解決した先）の UTF-8 のバイト列の SHA-256 の小文字の 16 進数に .json を付けたもの。
    let expected = {
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(path_str(&a).as_bytes());
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        format!("{hex}.json")
    };
    assert_eq!(data.entries(), [expected]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&name), 0o600);
        assert_eq!(mode(data.recovery().path()), 0o700);
    }
    assert_eq!(read(&a), "一\n二\n");

    // Cmd+S
    assert_eq!(app.windows.save(&window.label)?, Saved::Written);
    assert!(eventually(WITHIN, || !name.exists()).await);
    assert_eq!(read(&a), "一\n二\n三");
    app.quit(Answer::Save).await
}

#[tokio::test]
async fn file_105_backup_waits_one_second_after_the_last_keystroke() -> anyhow::Result<()> {
    let data = Data::new()?;
    let app = App::launch(&data).await?;
    let a = data.write("a.md", "")?;
    let window = FakeWindow::open(&app.windows, &app.server, &a)?;

    // 0.5 秒おきに 1 文字ずつ 3 秒打ち続ける。
    let mut typed = String::new();
    for c in ["あ", "い", "う", "え", "お", "か"] {
        window.type_at_end(&app.windows, c)?;
        typed.push_str(c);
        app.wait(Duration::from_millis(500));
        tokio::time::sleep(SETTLE).await;
        assert!(data.backup_of(&a).is_none(), "打っている間は控えができない");
    }
    window.type_at_end(&app.windows, "き")?;
    typed.push('き');
    app.wait(Duration::from_millis(999));
    tokio::time::sleep(SETTLE).await;
    assert!(data.backup_of(&a).is_none(), "最後に打ってから 1 秒たつ前");

    app.wait(Duration::from_millis(1));
    assert!(eventually(WITHIN, || data.backup_of(&a).is_some()).await);
    assert_eq!(data.backup_of(&a).unwrap()["content"], typed.as_str());
    app.quit(Answer::DontSave).await
}

#[tokio::test]
async fn file_106_undo_back_to_the_opened_text_removes_the_backup_and_agent_edits_back_up()
-> anyhow::Result<()> {
    let data = Data::new()?;
    let app = App::launch(&data).await?;
    let (a, window) = typed_and_backed_up(&app, &data, "a.md", "一\n二\n", "三").await?;

    // Cmd+Z（人間の取り消し）で開いたときと同じ本文に戻す。
    window.delete_at(&app.windows, 4, 1)?;
    assert_eq!(app.content(&window.label), "一\n二\n");
    assert!(eventually(WITHIN, || data.backup_of(&a).is_none()).await);
    app.wait(TWO_SECONDS);
    tokio::time::sleep(SETTLE).await;
    assert!(data.backup_of(&a).is_none());

    // エージェントの編集でも控えができる。
    let client = app.server.connect().await?;
    structured(
        &call(
            &client,
            "replace_text",
            json!({"path": path_str(&a), "oldText": "二", "newText": "弐"}),
        )
        .await?,
    );
    app.wait(TWO_SECONDS);
    assert!(eventually(WITHIN, || data.backup_of(&a).is_some()).await);
    assert_eq!(data.backup_of(&a).unwrap()["content"], "一\n弐\n");
    assert_eq!(read(&a), "一\n二\n");
    client.cancel().await?;
    app.quit(Answer::DontSave).await
}

#[tokio::test]
async fn file_107_restore_after_a_crash_reopens_the_unsaved_text_without_writing()
-> anyhow::Result<()> {
    let data = Data::new()?;
    let app = App::launch(&data).await?;
    let (a, _window) = typed_and_backed_up(&app, &data, "a.md", "一\n二\n", "三").await?;
    app.crash().await?;

    let app = App::launch(&data).await?;
    let offered = app.offered();
    let dialog = recovery::prompt(&offered);
    assert_eq!(dialog.title, "保存されずに終わった変更があります");
    assert_eq!(
        dialog.body,
        "前回、with-editor が正しく終了しなかったため、次の 1 個の文書の変更が保存されていません。\n\na.md"
    );
    assert_eq!((dialog.restore, dialog.discard), ("復元", "破棄"));
    let client = app.server.connect().await?;
    assert_eq!(
        structured(&call(&client, "list_documents", json!({})).await?)["documents"],
        json!([]),
        "答えるまで文書は開かない"
    );

    let mut tabs = Tabs::new();
    let (opened, notices) = app.restore(&mut tabs);
    assert!(notices.is_empty());
    let [window] = opened.as_slice() else {
        panic!("a.md のタブが 1 つ開く");
    };
    assert_eq!(app.content(&window.label), "一\n二\n三");
    assert!(app.status(&window.label).dirty, "題名は a.md ●");
    assert_eq!(window.document.name(), "a.md");
    assert_eq!(read(&a), "一\n二\n");
    let read_back =
        structured(&call(&client, "read_document", json!({"path": path_str(&a)})).await?);
    assert_eq!(read_back["unsaved"], true);
    assert!(
        window.document.lock().agent_edits().is_empty(),
        "編集の一覧は空"
    );
    // 画面には開いたときの内容として届く（人間の取り消しの履歴に入らない）。
    let screen = FakeWindow::open(&app.windows, &app.server, &a)?;
    assert_eq!(screen.label, window.label);
    assert_eq!(screen.content(), "一\n二\n三");
    client.cancel().await?;
    app.quit(Answer::DontSave).await
}

#[tokio::test]
async fn file_108_non_overlapping_external_change_after_the_crash_keeps_both() -> anyhow::Result<()>
{
    let data = Data::new()?;
    let app = App::launch(&data).await?;
    let a = data.write("a.md", "一\n二\n三\n四\n五\n")?;
    let window = FakeWindow::open(&app.windows, &app.server, &a)?;
    type_at_line_end(&app, &window, 1, "人間")?;
    app.wait(TWO_SECONDS);
    assert!(eventually(WITHIN, || data.backup_of(&a).is_some()).await);
    app.crash().await?;
    replace_externally(&a, "一\n二\n三\n外の変更\n五\n".as_bytes())?;

    let app = App::launch(&data).await?;
    let (opened, _) = app.restore(&mut Tabs::new());
    let label = &opened[0].label;
    assert_eq!(app.content(label), "一人間\n二\n三\n外の変更\n五\n");
    let status = app.status(label);
    assert!(status.dirty);
    assert!(!status.external_change, "帯は出ない");

    // Cmd+S: 確かめのシートは出ずに書く。
    assert_eq!(app.windows.save(label)?, Saved::Written);
    assert_eq!(read(&a), "一人間\n二\n三\n外の変更\n五\n");
    app.quit(Answer::Save).await
}

#[tokio::test]
async fn file_109_overlapping_external_change_restores_the_backup_with_the_banner()
-> anyhow::Result<()> {
    let data = Data::new()?;
    let app = App::launch(&data).await?;
    let a = data.write("a.md", "一\n二\n三\n四\n五\n")?;
    let window = FakeWindow::open(&app.windows, &app.server, &a)?;
    type_at_line_end(&app, &window, 3, "人間")?;
    app.wait(TWO_SECONDS);
    assert!(eventually(WITHIN, || data.backup_of(&a).is_some()).await);
    app.crash().await?;
    let theirs = "一\n二\n外の変更\n四\n五\n";
    replace_externally(&a, theirs.as_bytes())?;

    let app = App::launch(&data).await?;
    let (opened, _) = app.restore(&mut Tabs::new());
    let label = &opened[0].label;
    assert_eq!(app.content(label).lines().nth(2), Some("三人間"));
    let status = app.status(label);
    assert!(status.dirty);
    assert!(status.external_change);
    assert_eq!(read(&a), theirs);

    // 帯の「ディスクの内容にする」
    app.windows.use_disk(label);
    assert_eq!(app.content(label), theirs);
    assert_eq!(read(&a), theirs, "ファイルは変わらない");
    assert!(!app.status(label).dirty);
    assert!(!app.status(label).external_change);
    assert!(eventually(WITHIN, || data.backup_of(&a).is_none()).await);
    app.quit(Answer::Save).await
}

#[tokio::test]
async fn file_110_restored_text_equal_to_the_file_is_not_unsaved_and_removes_the_backup()
-> anyhow::Result<()> {
    let data = Data::new()?;
    let app = App::launch(&data).await?;
    let (a, _window) = typed_and_backed_up(&app, &data, "a.md", "一\n二\n", "三").await?;
    app.crash().await?;
    replace_externally(&a, "一\n二\n三".as_bytes())?;

    let app = App::launch(&data).await?;
    let (opened, _) = app.restore(&mut Tabs::new());
    let label = &opened[0].label;
    assert_eq!(app.content(label), "一\n二\n三");
    assert!(!app.status(label).dirty, "● が出ない");
    assert!(eventually(WITHIN, || data.backup_of(&a).is_none()).await);
    app.quit(Answer::Save).await
}

#[tokio::test]
async fn file_111_discard_removes_every_backup_and_the_next_launch_does_not_ask()
-> anyhow::Result<()> {
    let data = Data::new()?;
    let app = App::launch(&data).await?;
    let (a, _window) = typed_and_backed_up(&app, &data, "a.md", "一\n二\n", "三").await?;
    app.crash().await?;

    let app = App::launch(&data).await?;
    assert_eq!(app.offered().len(), 1);
    // 「破棄」
    app.backups.dir().discard_all()?;
    assert!(app.windows.is_empty());
    let client = app.server.connect().await?;
    assert_eq!(
        without_versions_and_selection(structured(
            &call(&client, "list_documents", json!({})).await?
        )),
        json!({"documents": []})
    );
    assert!(data.entries().is_empty());
    assert_eq!(read(&a), "一\n二\n");
    client.cancel().await?;
    app.quit(Answer::Save).await?;

    let app = App::launch(&data).await?;
    assert!(app.offered().is_empty(), "ダイアログが出ない");
    app.quit(Answer::Save).await
}

#[tokio::test]
async fn file_112_missing_file_is_restored_with_the_backup_line_ending_and_bom()
-> anyhow::Result<()> {
    let data = Data::new()?;
    let app = App::launch(&data).await?;
    let a = data.files().join("a.md");
    fs::write(&a, b"\xEF\xBB\xBF\xE4\xB8\x80\r\n")?;
    let window = FakeWindow::open(&app.windows, &app.server, &a)?;
    window.type_at_end(&app.windows, "二\n")?;
    app.wait(TWO_SECONDS);
    assert!(eventually(WITHIN, || data.backup_of(&a).is_some()).await);
    let backup = data.backup_of(&a).unwrap();
    assert_eq!(backup["lineEnding"], "crlf");
    assert_eq!(backup["bom"], true);
    app.crash().await?;
    fs::remove_file(&a)?;

    let app = App::launch(&data).await?;
    let (opened, _) = app.restore(&mut Tabs::new());
    let label = &opened[0].label;
    assert_eq!(app.content(label), "一\n二\n");
    let status = app.status(label);
    assert!(status.dirty);
    assert!(status.missing, "ファイルが見つかりません の帯");

    // 帯の「元の場所に保存」
    app.windows.save(label)?;
    assert_eq!(fs::read(&a)?, "\u{FEFF}一\r\n二\r\n".as_bytes());
    let status = app.status(label);
    assert!(!status.missing);
    assert!(!status.dirty);
    assert!(eventually(WITHIN, || data.backup_of(&a).is_none()).await);
    app.quit(Answer::Save).await
}

/// 「日本語\n二行目\n」を Shift_JIS で書いたもの。
const SJIS: &[u8] = b"\x93\xFA\x96\x7B\x8C\xEA\n\x93\xF1\x8D\x73\x96\xDA\n";

#[tokio::test]
async fn file_141_shift_jis_backup_keeps_the_encoding_and_save_in_place_writes_shift_jis()
-> anyhow::Result<()> {
    let data = Data::new()?;
    let app = App::launch(&data).await?;
    let sjis = data.files().join("sjis.txt");
    fs::write(&sjis, SJIS)?;
    let window = FakeWindow::open(&app.windows, &app.server, &sjis)?;
    window.type_at_end(&app.windows, "追記")?;
    app.wait(TWO_SECONDS);
    assert!(eventually(WITHIN, || data.backup_of(&sjis).is_some()).await);
    let backup = data.backup_of(&sjis).unwrap();
    assert_eq!(backup["encoding"], "Shift_JIS");
    assert_eq!(backup["bom"], false);
    assert_eq!(backup["content"], "日本語\n二行目\n追記");
    app.crash().await?;
    fs::remove_file(&sjis)?;

    let app = App::launch(&data).await?;
    let (opened, notices) = app.restore(&mut Tabs::new());
    assert!(notices.is_empty(), "{notices:?}");
    let label = &opened[0].label;
    assert_eq!(app.content(label), "日本語\n二行目\n追記");
    assert!(app.status(label).missing, "ファイルが見つかりません の帯");

    // 帯の「元の場所に保存」
    app.windows.save(label)?;
    assert_eq!(
        fs::read(&sjis)?,
        [SJIS, b"\x92\xC7\x8B\x4C".as_slice()].concat()
    );
    let status = app.status(label);
    assert!(!status.missing && !status.dirty, "{status:?}");
    app.quit(Answer::Save).await
}

/// 控えの `encoding` がないとき（文字コードを控える前に書いた控え）は `UTF-8` として読む。ファイルがあるときは
/// 文字コードを推測して読み、控えの変更をその上に入れる（`docs/spec/files.md` の「未保存の変更の控え」「復元」）。
#[tokio::test]
async fn restore_reads_a_backup_without_encoding_as_utf8_and_guesses_an_existing_file()
-> anyhow::Result<()> {
    let data = Data::new()?;
    let missing = app_path(&data, "old.md");
    let present = data.files().join("sjis.txt");
    fs::write(&present, SJIS)?;
    let recovery = data.recovery();
    for (path, content, last_written, updated_at) in [
        (&missing, "あ", "", "2026-11-29T10:00:00+09:00"),
        (
            &present,
            "日本語\n二行目\n追記",
            "日本語\n二行目\n",
            "2026-11-29T09:00:00+09:00",
        ),
    ] {
        recovery.write(&Backup {
            version: 1,
            path: path_str(path),
            content: content.into(),
            last_written: last_written.into(),
            line_ending: recovery::BackupLineEnding::Lf,
            bom: false,
            encoding: None,
            updated_at: updated_at.into(),
        })?;
    }

    let app = App::launch(&data).await?;
    let (opened, notices) = app.restore(&mut Tabs::new());
    assert!(notices.is_empty(), "{notices:?}");
    assert_eq!(opened.len(), 2);
    app.windows.save(&opened[0].label)?;
    assert_eq!(fs::read(&missing)?, "あ".as_bytes());
    app.windows.save(&opened[1].label)?;
    assert_eq!(
        fs::read(&present)?,
        [SJIS, b"\x92\xC7\x8B\x4C".as_slice()].concat()
    );
    app.quit(Answer::Save).await
}

#[tokio::test]
async fn file_251_a_json_backup_is_restored_and_a_binary_file_is_not_opened_and_kept()
-> anyhow::Result<()> {
    let data = Data::new()?;
    let app = App::launch(&data).await?;
    let (json_file, _window) =
        typed_and_backed_up(&app, &data, "a.json", "{\"a\": 1}\n", "x").await?;
    app.crash().await?;

    let app = App::launch(&data).await?;
    let offered = app.offered();
    assert!(
        recovery::prompt(&offered).body.ends_with("\n\na.json"),
        "a.json の行が出る"
    );
    let (opened, notices) = app.restore(&mut Tabs::new());
    assert!(notices.is_empty());
    let [window] = opened.as_slice() else {
        panic!("a.json のタブが 1 つ開く");
    };
    assert_eq!(window.document.name(), "a.json");
    assert_eq!(window.document.path().unwrap(), json_file);
    assert_eq!(app.content(&window.label), "{\"a\": 1}\nx");
    app.quit(Answer::DontSave).await?;

    let app = App::launch(&data).await?;
    let (a, _window) = typed_and_backed_up(&app, &data, "a.md", "一\n", "二").await?;
    app.crash().await?;
    replace_externally(&a, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")?;

    let app = App::launch(&data).await?;
    let (opened, notices) = app.restore(&mut Tabs::new());
    assert!(opened.is_empty(), "a.md は開かない");
    assert_eq!(
        notices,
        [Notice::new(
            "書類“a.md”を開けませんでした。",
            "テキストのファイルではありません。"
        )]
    );
    assert!(data.backup_of(&a).is_some(), "控えは残る");
    app.quit(Answer::Save).await
}

#[tokio::test]
async fn file_114_restored_tabs_are_newest_first_and_the_newest_is_selected_and_twelve_are_listed()
-> anyhow::Result<()> {
    let data = Data::new()?;
    let app = App::launch(&data).await?;
    let (a, _wa) = typed_and_backed_up(&app, &data, "a.md", "一\n", "a").await?;
    // b.md はあとで打つので、控えの updatedAt が新しい。
    let (b, _wb) = typed_and_backed_up(&app, &data, "b.md", "二\n", "b").await?;
    app.crash().await?;

    let app = App::launch(&data).await?;
    let mut tabs = Tabs::new();
    let (opened, _) = app.restore(&mut tabs);
    let names: Vec<String> = opened.iter().map(|w| w.document.name()).collect();
    assert_eq!(names, ["b.md", "a.md"]);
    let [window] = tabs.windows() else {
        panic!("1 つの文書のウィンドウ");
    };
    let tab_paths: Vec<PathBuf> = window
        .tabs()
        .iter()
        .map(|label| app.windows.document(label).unwrap().path().unwrap())
        .collect();
    assert_eq!(tab_paths, [b.clone(), a.clone()], "新しい順に左から");
    assert_eq!(
        app.windows
            .document(window.selected().unwrap())
            .unwrap()
            .path()
            .unwrap(),
        b,
        "新しいほうのタブが選ばれる"
    );
    app.quit(Answer::DontSave).await?;

    // 控えが 12 個のときのダイアログの本文。
    let recovery = data.recovery();
    for i in 1..=12 {
        recovery.write(&Backup {
            version: 1,
            path: path_str(&app_path(&data, &format!("{i:02}.md"))),
            content: "x".into(),
            last_written: String::new(),
            line_ending: recovery::BackupLineEnding::Lf,
            bom: false,
            encoding: Some("UTF-8".into()),
            updated_at: format!("2026-11-29T10:{i:02}:00+09:00"),
        })?;
    }
    let app = App::launch(&data).await?;
    let dialog = recovery::prompt(&app.offered());
    let lines: Vec<&str> = dialog.body.lines().collect();
    assert_eq!(
        lines[0],
        "前回、with-editor が正しく終了しなかったため、次の 12 個の文書の変更が保存されていません。"
    );
    assert_eq!(
        &lines[2..],
        [
            "12.md",
            "11.md",
            "10.md",
            "09.md",
            "08.md",
            "07.md",
            "06.md",
            "05.md",
            "04.md",
            "03.md",
            "ほか 2 個"
        ]
    );
    app.backups.dir().discard_all()?;
    app.quit(Answer::Save).await
}

fn app_path(data: &Data, name: &str) -> PathBuf {
    data.path().join(name)
}

#[tokio::test]
async fn file_115_unreadable_backups_are_removed_without_asking() -> anyhow::Result<()> {
    let data = Data::new()?;
    let recovery = data.recovery();
    fs::create_dir_all(recovery.path())?;
    fs::write(recovery.path().join("broken.json"), "{")?;
    let v2 = json!({
        "version": 2,
        "path": path_str(&app_path(&data, "a.md")),
        "content": "x",
        "lastWritten": "",
        "lineEnding": "lf",
        "bom": false,
        "updatedAt": "2026-11-29T10:00:00+09:00",
    });
    fs::write(
        recovery.file_for(&app_path(&data, "a.md")).unwrap(),
        v2.to_string(),
    )?;

    let app = App::launch(&data).await?;
    assert!(app.offered().is_empty(), "ダイアログは出ない");
    assert!(data.entries().is_empty(), "2 つの控えが消える");
    app.quit(Answer::Save).await
}

#[tokio::test]
async fn file_116_dont_save_on_cmd_w_removes_the_backup_and_a_pending_one_is_not_written()
-> anyhow::Result<()> {
    let data = Data::new()?;
    let app = App::launch(&data).await?;
    let (a, window) = typed_and_backed_up(&app, &data, "a.md", "一\n", "二").await?;
    let mut closer = Closer::new(&app.windows, &app.server.registry, &[&window.label]);
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::DontSave);
    assert_eq!(closer.next(), Step::Close);
    assert!(app.windows.is_empty());
    assert!(eventually(WITHIN, || data.backup_of(&a).is_none()).await);
    app.wait(TWO_SECONDS);
    tokio::time::sleep(SETTLE).await;
    assert!(data.backup_of(&a).is_none(), "閉じたあとに控えは戻らない");
    assert_eq!(read(&a), "一\n");

    // 打った直後（1 秒以内）に閉じる。
    let b = data.write("b.md", "一\n")?;
    let window = FakeWindow::open(&app.windows, &app.server, &b)?;
    window.type_at_end(&app.windows, "二")?;
    app.wait(Duration::from_millis(300));
    let mut closer = Closer::new(&app.windows, &app.server.registry, &[&window.label]);
    assert!(matches!(closer.next(), Step::Confirm { .. }));
    closer.confirm(Answer::DontSave);
    assert_eq!(closer.next(), Step::Close);
    app.wait(TWO_SECONDS);
    tokio::time::sleep(SETTLE).await;
    assert!(data.backup_of(&b).is_none(), "2 秒たっても控えはできない");
    assert_eq!(read(&b), "一\n");
    app.quit(Answer::Save).await
}

#[tokio::test]
async fn file_117_save_as_removes_the_old_backup_and_backs_up_the_new_path() -> anyhow::Result<()> {
    let data = Data::new()?;
    let app = App::launch(&data).await?;
    let x = data.files().join("x");
    let y = data.files().join("y");
    fs::create_dir_all(&x)?;
    fs::create_dir_all(&y)?;
    let a = x.join("a.md");
    fs::write(&a, "一\n")?;
    let window = FakeWindow::open(&app.windows, &app.server, &a)?;
    fs::remove_file(&a)?;
    app.windows.check_file(&window.label);
    assert!(app.status(&window.label).missing);
    window.type_at_end(&app.windows, "二")?;
    app.wait(TWO_SECONDS);
    assert!(eventually(WITHIN, || data.backup_of(&a).is_some()).await);

    // 「別の場所に保存」で y/b.md を決める。
    let b = y.join("b.md");
    app.windows
        .save_as(&app.server.registry, &window.label, &b)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    assert!(eventually(WITHIN, || data.backup_of(&a).is_none()).await);
    tokio::time::sleep(SETTLE).await;
    assert!(data.backup_of(&b).is_none(), "書いたので未保存でない");

    window.type_at_end(&app.windows, "三")?;
    app.wait(TWO_SECONDS);
    assert!(eventually(WITHIN, || data.backup_of(&b).is_some()).await);
    assert_eq!(data.backup_of(&b).unwrap()["path"], path_str(&b));
    assert!(data.backup_of(&a).is_none());
    app.quit(Answer::DontSave).await
}

#[tokio::test]
async fn file_167_save_as_removes_the_old_backup_and_duplicate_keeps_it() -> anyhow::Result<()> {
    let data = Data::new()?;
    let app = App::launch(&data).await?;
    let a = data.write("a.md", "一\n")?;
    let window = FakeWindow::open(&app.windows, &app.server, &a)?;
    window.type_at_end(&app.windows, "二")?;
    app.wait(TWO_SECONDS);
    assert!(eventually(WITHIN, || data.backup_of(&a).is_some()).await);

    // メニューの「別名で保存…」で b.md を決める。
    let b = data.files().join("b.md");
    app.windows
        .save_as(&app.server.registry, &window.label, &b)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    assert!(eventually(WITHIN, || data.backup_of(&a).is_none()).await);
    tokio::time::sleep(SETTLE).await;
    assert!(data.backup_of(&b).is_none(), "書いたので未保存でない");

    let c = data.write("c.md", "一\n")?;
    let c_window = FakeWindow::open(&app.windows, &app.server, &c)?;
    c_window.type_at_end(&app.windows, "二")?;
    app.wait(TWO_SECONDS);
    assert!(eventually(WITHIN, || data.backup_of(&c).is_some()).await);

    // メニューの「複製…」で c のコピー.md を決める。
    let copy = data.files().join("c のコピー.md");
    app.windows
        .duplicate(&app.server.registry, &c_window.label, &copy)
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .expect("複製した文書");
    app.wait(TWO_SECONDS);
    tokio::time::sleep(SETTLE).await;
    assert!(data.backup_of(&c).is_some(), "元の文書の控えは残る");
    assert!(
        data.backup_of(&copy).is_none(),
        "複製した文書は未保存でない"
    );
    app.quit(Answer::DontSave).await
}

#[tokio::test]
async fn file_181_rename_removes_the_old_backup_and_backs_up_the_new_path() -> anyhow::Result<()> {
    let data = Data::new()?;
    let app = App::launch(&data).await?;
    let a = data.write("a.md", "一\n")?;
    let window = FakeWindow::open(&app.windows, &app.server, &a)?;
    window.type_at_end(&app.windows, "二")?;
    app.wait(TWO_SECONDS);
    assert!(eventually(WITHIN, || data.backup_of(&a).is_some()).await);

    // メニューの「名称変更…」で b.md にする。
    app.windows
        .rename(&app.server.registry, &window.label, "b.md")
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let b = fs::canonicalize(data.files())?.join("b.md");
    tokio::time::sleep(SETTLE).await;
    app.wait(TWO_SECONDS);
    assert!(eventually(WITHIN, || data.backup_of(&a).is_none()).await);
    assert!(eventually(WITHIN, || data.backup_of(&b).is_some()).await);
    let backup = data.backup_of(&b).expect("b.md の控え");
    assert_eq!(backup["content"], "一\n二");
    assert_eq!(fs::read_to_string(&b)?, "一\n", "ファイルの中身は変えない");
    app.quit(Answer::DontSave).await
}

#[tokio::test]
async fn file_195_revert_to_saved_removes_the_backup() -> anyhow::Result<()> {
    let data = Data::new()?;
    let app = App::launch(&data).await?;
    let (a, window) = typed_and_backed_up(&app, &data, "a.md", "一\n", "二").await?;

    // メニューの「最後に保存した版に戻す」から「戻す」を押す。
    app.windows
        .revert(&window.label)
        .map_err(|e| anyhow::anyhow!("{e:?}"))?;

    assert!(eventually(WITHIN, || data.backup_of(&a).is_none()).await);
    assert!(!app.status(&window.label).dirty);
    assert_eq!(read(&a), "一\n");
    // 戻したあとに時計を進めても控えはできない（未保存でない）。
    app.wait(TWO_SECONDS);
    tokio::time::sleep(SETTLE).await;
    assert!(data.backup_of(&a).is_none());
    app.quit(Answer::DontSave).await
}

#[tokio::test]
async fn file_118_backup_failure_shows_nothing_and_editing_and_saving_continue()
-> anyhow::Result<()> {
    let data = Data::new()?;
    // アプリのデータのフォルダに同じ名前のファイル `recovery` がある。
    fs::write(data.recovery().path(), "")?;
    let app = App::launch(&data).await?;
    let a = data.write("a.md", "一\n")?;
    let window = FakeWindow::open(&app.windows, &app.server, &a)?;
    window.type_at_end(&app.windows, "二")?;
    app.wait(TWO_SECONDS);
    tokio::time::sleep(SETTLE).await;

    let status = app.status(&window.label);
    assert_eq!(
        status,
        SaveStatus {
            dirty: true,
            ..SaveStatus::default()
        },
        "帯もダイアログも出ない"
    );
    window.type_at_end(&app.windows, "三")?;
    assert_eq!(app.content(&window.label), "一\n二三");
    app.windows.save(&window.label)?;
    assert_eq!(read(&a), "一\n二三");
    assert!(data.recovery().path().is_file());
    app.quit(Answer::Save).await
}

#[tokio::test]
async fn app_066_clean_quit_removes_backups_and_the_next_launch_does_not_ask() -> anyhow::Result<()>
{
    let data = Data::new()?;

    // Cmd+Q から「保存しない」
    let app = App::launch(&data).await?;
    let (a, _window) = typed_and_backed_up(&app, &data, "a.md", "一\n", "二").await?;
    app.quit(Answer::DontSave).await?;
    assert_eq!(read(&a), "一\n");
    let app = App::launch(&data).await?;
    assert!(app.offered().is_empty(), "復元のダイアログは出ない");
    assert!(data.entries().is_empty(), "recovery/ が空");
    assert!(
        app.windows.is_empty(),
        "文書は開かない（開始ウィンドウだけ）"
    );

    // Cmd+Q から「保存」
    let window = FakeWindow::open(&app.windows, &app.server, &a)?;
    window.type_at_end(&app.windows, "三")?;
    app.wait(TWO_SECONDS);
    assert!(eventually(WITHIN, || data.backup_of(&a).is_some()).await);
    app.quit(Answer::Save).await?;
    assert_eq!(read(&a), "一\n三");
    let app = App::launch(&data).await?;
    assert!(app.offered().is_empty());
    assert!(data.entries().is_empty());
    app.quit(Answer::Save).await
}

/// 復元した文書を開けないとき（ファイルがフォルダになっていた）も、その控えを残してほかの控えを開き続ける
/// （FILE-251 と同じ扱いの、読めないとき）。
#[tokio::test]
async fn restore_skips_a_path_that_became_a_folder_and_opens_the_rest() -> anyhow::Result<()> {
    let data = Data::new()?;
    let app = App::launch(&data).await?;
    let (a, _wa) = typed_and_backed_up(&app, &data, "a.md", "一\n", "a").await?;
    let (b, _wb) = typed_and_backed_up(&app, &data, "b.md", "二\n", "b").await?;
    app.crash().await?;
    fs::remove_file(&b)?;
    fs::create_dir(&b)?;

    let app = App::launch(&data).await?;
    let (opened, notices) = app.restore(&mut Tabs::new());
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].document.path().unwrap(), a);
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].title, "書類“b.md”を開けませんでした。");
    assert!(data.backup_of(&b).is_some());
    app.backups.dir().discard_all()?;
    app.quit(Answer::DontSave).await
}

#[tokio::test]
async fn file_153_backup_after_reopening_as_shift_jis_keeps_the_encoding_and_restores_with_it()
-> anyhow::Result<()> {
    use with_editor_core::text::Charset;
    // Shift_JIS で `日本語\n` と書いた 7 バイト（推測で windows-1250 になる）。
    const SHORT_SJIS: &[u8] = b"\x93\xFA\x96\x7B\x8C\xEA\n";
    let data = Data::new()?;
    let app = App::launch(&data).await?;
    let s = data.files().join("s.txt");
    fs::write(&s, SHORT_SJIS)?;
    let window = FakeWindow::open(&app.windows, &app.server, &s)?;
    assert_eq!(app.status(&window.label).encoding, "windows-1250");
    app.windows.reopen(&window.label, Charset::SHIFT_JIS)?;
    window.process(&app.windows)?;
    assert_eq!(window.content(), "日本語\n");

    window.type_at_end(&app.windows, "追記")?;
    app.wait(TWO_SECONDS);

    assert!(eventually(WITHIN, || data.backup_of(&s).is_some()).await);
    let backup = data.backup_of(&s).unwrap();
    assert_eq!(backup["encoding"], "Shift_JIS");
    assert_eq!(backup["content"], "日本語\n追記");
    app.crash().await?;

    let app = App::launch(&data).await?;
    let (opened, notices) = app.restore(&mut Tabs::new());
    assert!(notices.is_empty(), "{notices:?}");
    let [window] = opened.as_slice() else {
        panic!("s.txt のタブが 1 つ開く");
    };
    let client = app.server.connect().await?;
    let read_back =
        structured(&call(&client, "read_document", json!({"path": path_str(&s)})).await?);
    assert_eq!(read_back["content"], "1\t日本語\n2\t追記");
    let status = app.status(&window.label);
    assert_eq!(
        Charset::from_name(&status.encoding).map(|c| c.display_name(status.bom)),
        Some("Shift_JIS".to_owned()),
        "下端の欄の文字コード: {status:?}"
    );
    client.cancel().await?;
    app.quit(Answer::DontSave).await
}

#[tokio::test]
async fn file_245_untitled_is_not_backed_up_and_imports_external_changes_after_the_first_save()
-> anyhow::Result<()> {
    let data = Data::new()?;
    let app = App::launch(&data).await?;
    let window = FakeWindow::open_untitled(&app.windows, &app.server.registry)?;
    window.type_at_end(&app.windows, "x")?;
    app.wait(Duration::from_secs(3));
    tokio::time::sleep(SETTLE).await;
    assert!(data.entries().is_empty(), "控えは増えない");

    let n = data.files().join("n.md");
    app.windows
        .save_untitled(&app.server.registry, &window.label, &n)?;
    assert_eq!(read(&n), "x");
    // 監視の知らせ（2 秒以内）は `check_file` を呼ぶことにする。
    replace_externally(&n, "外で書いた\n".as_bytes())?;
    assert_eq!(
        app.windows.check_file(&window.label),
        Some(with_editor_core::save::Checked::Imported)
    );
    assert_eq!(app.content(&window.label), "外で書いた\n");
    assert!(!app.status(&window.label).dirty);

    // 最初の保存のあとは、ファイルのある文書と同じに控える。
    window.process(&app.windows)?;
    window.type_at_end(&app.windows, "追記")?;
    app.wait(TWO_SECONDS);
    assert!(eventually(WITHIN, || data.backup_of(&n).is_some()).await);
    app.quit(Answer::DontSave).await
}
