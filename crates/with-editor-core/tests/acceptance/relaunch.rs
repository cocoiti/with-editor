//! 受け入れテスト: `docs/spec/app.md` の「ウィンドウの復元」（終了のときのウィンドウとタブを次の起動で開き直す）と、
//! それにかかわる `files.md`（FILE-185）・`folders.md`（FOLDER-029）の本体の側。
//!
//! 読み替えは次のとおり（`recovery.rs`・`tabs.rs` と同じ流儀）。
//!
//! - 「ウィンドウを残す設定」: 起動・終了のときに渡す真偽値（「残す」なら `true`。`NSQuitAlwaysKeepsWindows`）
//! - 「起動する」: アプリのデータのフォルダ（一時フォルダ。起動し直しても同じ）の `session.json` を
//!   `relaunch::startup` で読み、開き直すなら本番（`src-tauri/src/relaunch.rs`）と同じく `relaunch::plan_reopen` で
//!   タブの文書を開き（控えとの突き合わせ・文書の ID の振り順・開けないタブを飛ばすこと・選ぶタブもこの関数）、記録の
//!   奥のウィンドウから順に `Tabs::restore_window` でウィンドウを作る（最後に作った先頭のウィンドウが前面）。位置と
//!   大きさは `relaunch::fit_frame` で決める。ウィンドウが 1 つもできなければ開始ウィンドウを出したとする
//! - 「復元」: 開き直す起動では、開き直したあとに `recovery::restore_backups` でほかの控えを開き、最後に前面にあった
//!   文書のウィンドウのタブに置く（本番の `src-tauri/src/recovery.rs` の `restore_rest` と同じ順）
//! - 書く時点の記録: 本番と同じ `relaunch::snapshot` で、前面からのウィンドウと、画面が知らせた位置と表示の状態から作る
//! - 「書く時点の出来事」（開く・閉じる・選ぶ・動かす・カーソル・表示の状態）: `SessionWriter::touch`。「2 秒待つ」は
//!   差し替えた時計（[`ManualClock`]）を進めることにする（実時間では待たない）
//! - 「Cmd+Q」「Option+Cmd+Q」: 終了の確かめを [`Closer`] で進め、`relaunch::reopen_after_quit` で決めた値で
//!   `SessionWriter::finish` を呼ぶ。Option を押したときの項目の名前は `relaunch::alternate_quit_label`
//! - 「強制終了」: 文書・控え・記録の書き手を閉じずに捨てる
//! - 画面の表示の状態（カーソル・スクロール・タブの出し方・右の欄・サイドバーの幅・開いた行）は、画面が本体に知らせた
//!   値（[`TabScreen`] など）として持ち、開き直したウィンドウの画面に渡す値として確かめる。画面がその値で
//!   カーソルを置く・スクロールする・プレビューを出すことは `e2e/relaunch.spec.ts` で確かめる
//!
//! OS のウィンドウ（実際の位置・前面・メニューの Option・画面の数）とシステム設定は `docs/manual-tests/app.md` の手順で
//! 確かめる。

use std::{
    collections::HashMap,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use serde_json::{Value, json};
use with_editor_core::{
    clock::ManualClock,
    closing::{Answer, CloseFlow, Step},
    recovery::{self, Backup, Backups, RecoveryDir},
    relaunch::{
        self, Frame, QuitChoice, RightPane, SessionFile, SessionRecord, SessionWriter, TabRestore,
        TabScreen, TabView, WindowScreen,
    },
    settings::{ChatPanelSettings, FILE_NAME, Settings},
    sync::DocumentWindows,
    tabs::Tabs,
    text::Charset,
};

use crate::support::{
    Client, Closer, FakeWindow, SharedTabs, TestServer, call, eventually, path_str, structured,
    targets, watch_selection,
};

/// 書き手・控えのスレッドが書く・消すまで待つ長さ（実時間。時計は差し替えているので、これは処理が届くまでの余裕）。
const WITHIN: Duration = Duration::from_secs(10);

/// 「2 秒待つ」。
const TWO_SECONDS: Duration = Duration::from_secs(2);

/// 主の画面の見える範囲（ほかの画面はない）。
const PRIMARY: Frame = Frame {
    x: 0.0,
    y: 0.0,
    width: 1920.0,
    height: 1080.0,
};

/// アプリのデータのフォルダ（起動し直しても同じ）と、文書を置くフォルダ。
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

    /// アプリのデータのフォルダ。
    fn app_data(&self) -> PathBuf {
        let dir = self.path().join("app");
        fs::create_dir_all(&dir).expect("フォルダを作れる");
        dir
    }

    fn files(&self) -> PathBuf {
        let files = self.path().join("files");
        fs::create_dir_all(&files).expect("フォルダを作れる");
        files
    }

    fn write(&self, name: &str, content: &str) -> anyhow::Result<PathBuf> {
        let path = self.files().join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, content)?;
        Ok(path)
    }

    fn session_path(&self) -> PathBuf {
        self.app_data().join("session.json")
    }

    /// `session.json` の中身（なければ `None`）。
    fn session(&self) -> Option<Value> {
        let bytes = fs::read(self.session_path()).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    fn recovery(&self) -> RecoveryDir {
        RecoveryDir::in_data_dir(&self.app_data())
    }
}

/// ウィンドウのラベルから、そのウィンドウの位置と表示の状態（OS のウィンドウと画面が本体に知らせたもの）。
type Screen = HashMap<String, WindowScreen>;

/// 開き直したウィンドウに渡した位置と、画面に渡した表示の状態。
#[derive(Debug, Clone, PartialEq)]
struct Restored {
    frame: Frame,
    tabs: Vec<TabRestore>,
    right_pane: Option<RightPane>,
    sidebar_width: Option<f64>,
    expanded: Vec<String>,
    chat_panel: Option<ChatPanelSettings>,
}

/// 起動した 1 回のアプリ。
struct App {
    server: TestServer,
    clock: ManualClock,
    backup_clock: ManualClock,
    backups: Backups,
    windows: DocumentWindows,
    tabs: SharedTabs,
    screen: Arc<Mutex<Screen>>,
    writer: SessionWriter,
    fakes: HashMap<String, FakeWindow>,
    /// 開き直したウィンドウのラベルから、渡した位置と表示の状態。
    restored: HashMap<String, Restored>,
    /// 起動のときに開き直すと決めて、復元のダイアログの答えを待っている記録。
    pending: Option<SessionRecord>,
    /// 開始ウィンドウが出ているか。
    start_window: bool,
}

impl App {
    /// `data` のアプリを起動する。`keep` はその時点のウィンドウを残す設定（「残す」なら `true`）。
    async fn launch(data: &Data, keep: bool) -> anyhow::Result<Self> {
        Self::launch_in(&data.app_data(), keep).await
    }

    /// アプリのデータのフォルダを `app_data` にして起動する。
    async fn launch_in(app_data: &Path, keep: bool) -> anyhow::Result<Self> {
        let server = TestServer::start().await?;
        let clock = ManualClock::at("2026-11-29T10:00:00+09:00");
        let backup_clock = ManualClock::at("2026-11-29T10:00:00+09:00");
        let backups = Backups::start(
            RecoveryDir::in_data_dir(app_data),
            Arc::new(backup_clock.clone()),
        )?;
        let windows = DocumentWindows::new()
            .without_watching()
            .with_backups(backups.clone());
        let tabs: SharedTabs = Arc::new(Mutex::new(Tabs::new()));
        watch_selection(&server, &tabs, &windows);
        let screen = Arc::new(Mutex::new(Screen::new()));
        let file = SessionFile::in_data_dir(app_data);
        let record = relaunch::startup(&file, keep);
        let snapshot: relaunch::Snapshot = Arc::new({
            let (tabs, screen, windows) = (tabs.clone(), screen.clone(), windows.clone());
            move || {
                let tabs = tabs.lock().unwrap();
                let screen = screen.lock().unwrap();
                Some(relaunch::snapshot(
                    tabs.windows_front_to_back(),
                    &windows,
                    |label| screen.get(label).cloned().unwrap_or_default(),
                ))
            }
        });
        let writer = SessionWriter::start(file, Arc::new(clock.clone()), snapshot)?;
        let mut app = Self {
            server,
            clock,
            backup_clock,
            backups,
            windows,
            tabs,
            screen,
            writer,
            fakes: HashMap::new(),
            restored: HashMap::new(),
            pending: None,
            start_window: false,
        };
        let offered = app.backups.dir().scan();
        match record {
            // 開き直さないときは開始ウィンドウを出す（復元のダイアログはそのあと）。
            None => app.start_window = true,
            // 開き直すとき、控えがあれば、ウィンドウを開く前に復元のダイアログを出す。
            Some(record) if !offered.is_empty() => app.pending = Some(record),
            Some(record) => {
                app.reopen(&record, &[])?;
            }
        }
        Ok(app)
    }

    /// 復元のダイアログが出ているか（読める控えがあるか）。
    fn offered(&self) -> bool {
        !self.backups.dir().scan().is_empty()
    }

    /// 復元のダイアログで「復元」（`true`）か「破棄」（`false`）を押す（`src-tauri/src/relaunch.rs` の
    /// `reopen_on_launch` と同じ順）。開き直す起動なら、そのあとに前回のウィンドウを開き直し（「復元」なら、開き直す
    /// タブのパスの控えはそのタブの文書を控えから開く）、ほかの控えを開く。
    fn answer_recovery(&mut self, restore: bool) -> anyhow::Result<()> {
        let found = if restore {
            self.backups.dir().scan()
        } else {
            self.backups.dir().discard_all()?;
            Vec::new()
        };
        let in_place = match self.pending.take() {
            Some(record) => self.reopen(&record, &found)?,
            None => HashMap::new(),
        };
        if restore {
            self.restore_rest(&found, &in_place);
        }
        Ok(())
    }

    /// 記録 `record` のウィンドウを開き直す（`src-tauri/src/relaunch.rs` の `reopen` と同じく
    /// `relaunch::plan_reopen` で文書を開き、奥のウィンドウから作る）。控えを入れた文書の対応を返す。
    fn reopen(
        &mut self,
        record: &SessionRecord,
        backups: &[Backup],
    ) -> anyhow::Result<HashMap<PathBuf, String>> {
        let plan = relaunch::plan_reopen(&self.windows, &self.server.registry, record, backups);
        for window in &plan.windows {
            for (id, _) in &window.tabs {
                let path = self
                    .windows
                    .document(id)
                    .expect("開いた文書がある")
                    .path()
                    .unwrap();
                let fake = FakeWindow::open(&self.windows, &self.server, &path)?;
                assert_eq!(&fake.label, id, "開いた文書の画面がつながる");
                self.fakes.insert(id.clone(), fake);
            }
        }
        for window in plan.windows.iter().rev() {
            let label = self.tabs.lock().unwrap().restore_window(
                window.documents(),
                window.selected,
                window.folder.clone(),
            );
            let Some(label) = label else { continue };
            let frame = relaunch::fit_frame(
                window.record.frame,
                &[PRIMARY],
                Some(PRIMARY),
                window.default_size(),
            );
            let restore = window.restore();
            self.screen
                .lock()
                .unwrap()
                .insert(label.clone(), window.screen(frame));
            self.restored.insert(
                label,
                Restored {
                    frame,
                    tabs: restore.tabs,
                    right_pane: restore.right_pane,
                    sidebar_width: restore.sidebar_width,
                    expanded: restore.expanded,
                    chat_panel: restore.chat_panel,
                },
            );
        }
        if self.tabs.lock().unwrap().windows().is_empty() {
            self.start_window = true;
        } else {
            self.writer.touch();
        }
        Ok(plan.in_place)
    }

    /// 「復元」の残り: `in_place` 以外の控えを、最後に前面にあった文書のウィンドウに新しいタブで開き、いちばん新しい
    /// 控えの文書のタブを選ぶ（`src-tauri/src/recovery.rs` の `restore_rest`）。
    fn restore_rest(&mut self, found: &[Backup], in_place: &HashMap<PathBuf, String>) {
        let restored =
            recovery::restore_backups(&self.windows, &self.server.registry, found, in_place);
        let mut tabs = self.tabs.lock().unwrap();
        for window in &restored.opened {
            tabs.place(&window.label);
        }
        if let Some(newest) = &restored.newest {
            tabs.select(newest);
        }
        if !tabs.windows().is_empty() {
            self.start_window = false;
        }
        drop(tabs);
        self.writer.touch();
    }

    /// `path` を開く（Cmd+O）。最後に前面にあった文書のウィンドウのタブに置く。文書の ID を返す。
    fn open(&mut self, path: &Path) -> anyhow::Result<String> {
        let fake = FakeWindow::open(&self.windows, &self.server, path)?;
        let id = fake.label.clone();
        self.tabs.lock().unwrap().place(&id);
        self.fakes.insert(id.clone(), fake);
        self.start_window = false;
        self.writer.touch();
        Ok(id)
    }

    /// Cmd+N で名称未設定の文書を開く（`new_window` なら新しい文書のウィンドウ、そうでなければ最後に前面にあった文書の
    /// ウィンドウのタブ）。文書の ID を返す。
    fn open_untitled(&mut self, new_window: bool) -> anyhow::Result<String> {
        let fake = FakeWindow::open_untitled(&self.windows, &self.server.registry)?;
        let id = fake.label.clone();
        {
            let mut tabs = self.tabs.lock().unwrap();
            if new_window {
                tabs.place_in_new_window(&id);
            } else {
                tabs.place(&id);
            }
        }
        self.fakes.insert(id.clone(), fake);
        self.start_window = false;
        self.writer.touch();
        Ok(id)
    }

    /// `path` を新しい文書のウィンドウで開く。文書の ID を返す。
    fn open_in_new_window(&mut self, path: &Path) -> anyhow::Result<String> {
        let fake = FakeWindow::open(&self.windows, &self.server, path)?;
        let id = fake.label.clone();
        self.tabs.lock().unwrap().place_in_new_window(&id);
        self.fakes.insert(id.clone(), fake);
        self.start_window = false;
        self.writer.touch();
        Ok(id)
    }

    /// フォルダ `folder` をフォルダのウィンドウで開く。ウィンドウのラベルを返す。
    fn open_folder(&mut self, folder: &Path) -> String {
        let label = self
            .tabs
            .lock()
            .unwrap()
            .open_folder(folder)
            .window()
            .to_owned();
        self.start_window = false;
        self.writer.touch();
        label
    }

    /// サイドバーで `path` のファイルを開く（フォルダのウィンドウ `label` のタブにする）。文書の ID を返す。
    fn open_from_sidebar(&mut self, label: &str, path: &Path) -> anyhow::Result<String> {
        let fake = FakeWindow::open(&self.windows, &self.server, path)?;
        let id = fake.label.clone();
        self.tabs.lock().unwrap().place_in(Some(label), &id);
        self.fakes.insert(id.clone(), fake);
        self.writer.touch();
        Ok(id)
    }

    /// タブ `document` を押す。
    fn select(&self, document: &str) {
        self.tabs.lock().unwrap().select(document);
        self.writer.touch();
    }

    /// 文書 `document` のウィンドウのラベル。
    fn window_of(&self, document: &str) -> String {
        self.tabs
            .lock()
            .unwrap()
            .window_of(document)
            .expect("タブがある")
            .to_owned()
    }

    /// OS のウィンドウ・画面がウィンドウ `label` の位置と表示の状態を知らせる。
    fn update_screen(&self, label: &str, update: impl FnOnce(&mut WindowScreen)) {
        update(
            self.screen
                .lock()
                .unwrap()
                .entry(label.to_owned())
                .or_default(),
        );
        self.writer.touch();
    }

    /// ウィンドウ `label` を `frame` に動かす・大きさを変える。
    fn move_window(&self, label: &str, frame: Frame) {
        self.update_screen(label, |s| s.frame = Some(frame));
    }

    /// 画面がタブ `document` の表示の状態を知らせる。
    fn set_tab_screen(&self, document: &str, tab: TabScreen) {
        let label = self.window_of(document);
        self.update_screen(&label, |s| {
            s.tabs.insert(document.to_owned(), tab);
        });
    }

    /// 画面がウィンドウ `label` の右の欄を知らせる。
    fn set_right_pane(&self, label: &str, pane: Option<RightPane>) {
        self.update_screen(label, |s| s.right_pane = pane);
    }

    /// 画面がフォルダのウィンドウ `label` のサイドバーの幅と開いた行を知らせる。
    fn set_sidebar(&self, label: &str, width: f64, expanded: Vec<String>) {
        self.update_screen(label, |s| {
            s.sidebar_width = Some(width);
            s.expanded = expanded;
        });
    }

    /// 開き直したタブ `document` の画面に渡した表示の状態。
    fn tab_screen(&self, document: &str) -> TabScreen {
        let label = self.window_of(document);
        let tab = self.restored[&label]
            .tabs
            .iter()
            .find(|t| t.document_id == document)
            .expect("開き直したタブ");
        TabScreen {
            cursor_line: tab.cursor_line,
            cursor_column: tab.cursor_column,
            top_line: tab.top_line,
            view: tab.view,
        }
    }

    /// 文書のウィンドウ（前面から順）の、タブの文書のファイル名と選んでいるタブの位置。
    fn layout(&self) -> Vec<(Vec<String>, Option<usize>)> {
        let tabs = self.tabs.lock().unwrap();
        tabs.windows_front_to_back()
            .into_iter()
            .map(|w| {
                let names = w
                    .tabs()
                    .iter()
                    .map(|id| self.windows.document(id).expect("文書がある").name())
                    .collect();
                let selected = w
                    .selected()
                    .and_then(|s| w.tabs().iter().position(|t| t == s));
                (names, selected)
            })
            .collect()
    }

    /// 前面にある文書のウィンドウのラベル。
    fn front(&self) -> String {
        let tabs = self.tabs.lock().unwrap();
        tabs.windows_front_to_back()
            .first()
            .expect("文書のウィンドウがある")
            .label()
            .to_owned()
    }

    /// 開始ウィンドウだけが出ているか。
    fn only_start_window(&self) -> bool {
        self.start_window && self.tabs.lock().unwrap().windows().is_empty()
    }

    /// 時計を進め（「2 秒待つ」）、`session.json` が `want` を満たすまで待つ。
    async fn wait_written(&self, data: &Data, want: impl Fn(&Value) -> bool) -> bool {
        let file = data.session_path();
        let clock = self.clock.clone();
        eventually(WITHIN, || {
            clock.advance(TWO_SECONDS);
            fs::read(&file)
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                .is_some_and(|v| want(&v))
        })
        .await
    }

    /// 人間が文書 `document` の末尾に `s` を打つ。
    fn type_at_end(&self, document: &str, s: &str) -> anyhow::Result<()> {
        self.fakes[document].type_at_end(&self.windows, s)
    }

    async fn client(&self) -> anyhow::Result<Client> {
        self.server.connect().await
    }

    /// 正しい終了（`choice`）。終了の確かめでは「保存しない」を押す。`keep` は終了の時点のウィンドウを残す設定。
    /// 確かめが済んだら、文書を閉じる前に記録を書くか消す（`src-tauri/src/terminate.rs` の `finish` と同じ順）。
    async fn quit(self, choice: QuitChoice, keep: bool) -> anyhow::Result<()> {
        let labels = self.windows.labels();
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let mut flow = CloseFlow::new([]);
        loop {
            match flow.next(&self.windows, &targets(&self.windows, &labels)) {
                Step::Confirm { .. } => flow.confirmed(&self.windows, Answer::DontSave),
                Step::Close => break,
                other => panic!("終わる: {other:?}"),
            }
        }
        self.writer
            .finish(relaunch::reopen_after_quit(choice, keep));
        for label in &labels {
            self.windows.close(&self.server.registry, label);
        }
        self.backups.finish();
        self.server.stop().await
    }

    /// プロセスを強制終了する: 文書・控え・記録の書き手を閉じずに、そのまま捨てる。
    async fn crash(self) -> anyhow::Result<()> {
        std::mem::forget(self.windows);
        std::mem::forget(self.writer);
        std::mem::forget(self.backups);
        self.server.stop().await
    }
}

async fn list_documents(client: &Client) -> anyhow::Result<Vec<Value>> {
    Ok(
        structured(&call(client, "list_documents", json!({})).await?)["documents"]
            .as_array()
            .expect("documents は配列")
            .clone(),
    )
}

/// `list_documents` の `name` を返した順に。
async fn listed_names(client: &Client) -> anyhow::Result<Vec<String>> {
    Ok(list_documents(client)
        .await?
        .iter()
        .map(|d| d["name"].as_str().unwrap().to_owned())
        .collect())
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

// ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn app_009_with_the_default_setting_a_file_opened_and_closed_is_not_reopened()
-> anyhow::Result<()> {
    let data = Data::new()?;
    let a = data.write("a.md", "一\n")?;
    let mut app = App::launch(&data, false).await?;
    assert!(app.only_start_window());
    let id = app.open(&a)?;
    assert_eq!(
        Closer::new(&app.windows, &app.server.registry, &[&id]).next(),
        Step::Close
    );
    app.tabs.lock().unwrap().close(&id);
    app.windows.close(&app.server.registry, &id);
    app.quit(QuitChoice::Default, false).await?;

    let app = App::launch(&data, false).await?;
    assert!(app.only_start_window(), "開始ウィンドウだけが出る");
    let client = app.client().await?;
    assert!(list_documents(&client).await?.is_empty());
    client.cancel().await?;
    app.quit(QuitChoice::Default, false).await
}

/// APP-072 の操作: 「残す」で `a.md`・`b.md` を開いて `b.md` を選び、ウィンドウを (100, 80)・1000×700 にして Cmd+Q。
async fn quit_with_a_and_b(data: &Data) -> anyhow::Result<(PathBuf, PathBuf)> {
    let a = data.write("a.md", "一\n")?;
    let b = data.write("b.md", "二\n")?;
    let mut app = App::launch(data, true).await?;
    app.open(&a)?;
    let doc_b = app.open(&b)?;
    app.select(&doc_b);
    let label = app.window_of(&doc_b);
    app.move_window(
        &label,
        Frame {
            x: 100.0,
            y: 80.0,
            width: 1000.0,
            height: 700.0,
        },
    );
    app.quit(QuitChoice::Default, true).await?;
    Ok((a, b))
}

#[tokio::test]
async fn app_072_keep_setting_records_tabs_and_frame_and_reopens_them() -> anyhow::Result<()> {
    let data = Data::new()?;
    let (a, b) = quit_with_a_and_b(&data).await?;

    let session = data.session().expect("session.json がある");
    let mode = fs::metadata(data.session_path())?.permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "権限が 0600");
    assert_eq!(session["keepWindows"], true);
    let first = &session["windows"][0];
    let paths: Vec<&str> = first["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, vec![path_str(&a), path_str(&b)]);
    assert_eq!(first["selected"], 1);

    let app = App::launch(&data, true).await?;
    assert!(!app.start_window, "開始ウィンドウは出ない");
    assert_eq!(app.layout(), vec![(names(&["a.md", "b.md"]), Some(1))]);
    let front = app.front();
    assert_eq!(
        app.restored[&front].frame,
        Frame {
            x: 100.0,
            y: 80.0,
            width: 1000.0,
            height: 700.0
        }
    );
    let client = app.client().await?;
    let listed = list_documents(&client).await?;
    let summary: Vec<(String, String, bool)> = listed
        .iter()
        .map(|d| {
            (
                d["name"].as_str().unwrap().to_owned(),
                d["documentId"].as_str().unwrap().to_owned(),
                d["unsaved"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            ("a.md".to_owned(), "doc-1".to_owned(), false),
            ("b.md".to_owned(), "doc-2".to_owned(), false),
        ]
    );
    client.cancel().await?;
    app.quit(QuitChoice::Default, true).await
}

#[tokio::test]
async fn app_073_quit_and_keep_windows_reopens_once_with_the_default_setting() -> anyhow::Result<()>
{
    let data = Data::new()?;
    let a = data.write("a.md", "一\n")?;
    let mut app = App::launch(&data, false).await?;
    app.open(&a)?;
    assert_eq!(
        relaunch::alternate_quit_label(false),
        "終了してウィンドウを保持"
    );
    app.quit(QuitChoice::alternate(false), false).await?;

    let app = App::launch(&data, false).await?;
    assert!(!app.start_window);
    assert_eq!(app.layout(), vec![(names(&["a.md"]), Some(0))]);
    app.quit(QuitChoice::Default, false).await?;
    assert!(!data.session_path().exists(), "session.json が消える");

    let app = App::launch(&data, false).await?;
    assert!(app.only_start_window(), "開始ウィンドウだけが出る");
    app.quit(QuitChoice::Default, false).await
}

#[tokio::test]
async fn app_074_quit_and_close_all_windows_does_not_reopen_with_the_keep_setting()
-> anyhow::Result<()> {
    let data = Data::new()?;
    let a = data.write("a.md", "一\n")?;
    let mut app = App::launch(&data, true).await?;
    app.open(&a)?;
    assert_eq!(
        relaunch::alternate_quit_label(true),
        "終了してすべてのウィンドウを閉じる"
    );
    app.quit(QuitChoice::alternate(true), true).await?;

    let app = App::launch(&data, true).await?;
    assert!(app.only_start_window(), "開始ウィンドウだけが出る");
    app.quit(QuitChoice::CloseWindows, true).await
}

#[tokio::test]
async fn app_075_deleted_files_are_skipped_and_nothing_left_shows_the_start_window()
-> anyhow::Result<()> {
    let data = Data::new()?;
    let (a, b) = quit_with_a_and_b(&data).await?;
    fs::remove_file(&b)?;

    let app = App::launch(&data, true).await?;
    assert!(!app.start_window);
    assert_eq!(
        app.layout(),
        vec![(names(&["a.md"]), Some(0))],
        "a.md が選ばれる"
    );
    app.quit(QuitChoice::Default, true).await?;
    fs::remove_file(&a)?;

    let app = App::launch(&data, true).await?;
    assert!(app.only_start_window(), "開始ウィンドウだけが出る");
    app.quit(QuitChoice::Default, true).await
}

#[tokio::test]
async fn app_076_cursor_and_scroll_are_recorded_and_given_back_to_the_reopened_tab()
-> anyhow::Result<()> {
    let data = Data::new()?;
    let content: String = (1..=100).map(|n| format!("行{n}\n")).collect();
    let a = data.write("a.md", &content)?;
    let mut app = App::launch(&data, true).await?;
    let id = app.open(&a)?;
    let at_50 = TabScreen {
        cursor_line: 50,
        cursor_column: 3,
        top_line: 40,
        view: TabView::Editor,
    };
    app.set_tab_screen(&id, at_50);
    app.quit(QuitChoice::Default, true).await?;
    let tab = &data.session().unwrap()["windows"][0]["tabs"][0];
    assert_eq!(
        (&tab["cursorLine"], &tab["cursorColumn"], &tab["topLine"]),
        (&json!(50), &json!(3), &json!(40))
    );

    let app = App::launch(&data, true).await?;
    let reopened = app.layout();
    assert_eq!(reopened, vec![(names(&["a.md"]), Some(0))]);
    let id = app.windows.labels().pop().unwrap();
    assert_eq!(app.tab_screen(&id), at_50);
    app.quit(QuitChoice::Default, true).await?;

    // 10 行に書き換えても開き直せる（行を 10 行目に収めるのは画面。e2e/relaunch.spec.ts）。
    let short: String = (1..=10).map(|n| format!("行{n}\n")).collect();
    fs::write(&a, short)?;
    let app = App::launch(&data, true).await?;
    assert_eq!(app.layout(), vec![(names(&["a.md"]), Some(0))]);
    let id = app.windows.labels().pop().unwrap();
    assert_eq!(app.tab_screen(&id).cursor_line, 50);
    app.quit(QuitChoice::Default, true).await
}

#[tokio::test]
async fn app_077_a_broken_or_other_version_record_shows_the_start_window_and_is_removed()
-> anyhow::Result<()> {
    for content in [
        "{x".to_owned(),
        json!({"version": 2, "keepWindows": true, "windows": []}).to_string(),
    ] {
        let data = Data::new()?;
        fs::write(data.session_path(), &content)?;
        let app = App::launch(&data, true).await?;
        assert!(
            app.only_start_window(),
            "{content}: 開始ウィンドウだけが出る"
        );
        assert!(
            !data.session_path().exists(),
            "{content}: session.json が消える"
        );
        app.quit(QuitChoice::Default, true).await?;
    }
    Ok(())
}

#[tokio::test]
async fn app_078_after_a_forced_quit_the_setting_at_launch_decides() -> anyhow::Result<()> {
    let data = Data::new()?;
    let a = data.write("a.md", "一\n")?;
    let mut app = App::launch(&data, true).await?;
    app.open(&a)?;
    assert!(
        app.wait_written(&data, |v| v["windows"][0]["tabs"][0]["path"]
            == path_str(&a))
            .await
    );
    app.crash().await?;

    let app = App::launch(&data, true).await?;
    assert!(
        !app.offered(),
        "未保存の変更はないので復元のダイアログは出ない"
    );
    assert_eq!(app.layout(), vec![(names(&["a.md"]), Some(0))]);
    // 開き直したあとも書く（書き終えたのが分かるように、ウィンドウを動かしてから待つ）。
    let front = app.front();
    app.move_window(
        &front,
        Frame {
            x: 50.0,
            y: 60.0,
            width: 960.0,
            height: 720.0,
        },
    );
    assert!(
        app.wait_written(&data, |v| {
            v["windows"][0]["tabs"][0]["path"] == path_str(&a)
                && v["windows"][0]["frame"]["x"] == 50.0
        })
        .await
    );
    app.crash().await?;

    // 設定を「閉じる」に戻して起動し直す。
    let app = App::launch(&data, false).await?;
    assert!(app.only_start_window(), "開始ウィンドウだけが出る");
    assert!(!data.session_path().exists(), "session.json が消える");
    app.quit(QuitChoice::Default, false).await
}

#[tokio::test]
async fn app_079_two_windows_reopen_in_order_and_cmd_o_goes_to_the_front_one() -> anyhow::Result<()>
{
    let data = Data::new()?;
    let a = data.write("a.md", "一\n")?;
    let b = data.write("b.md", "二\n")?;
    let c = data.write("c.md", "三\n")?;
    let d = data.write("d.md", "四\n")?;
    let mut app = App::launch(&data, true).await?;
    app.open(&b)?;
    app.open(&c)?;
    app.open_in_new_window(&a)?;
    assert_eq!(
        app.layout(),
        vec![
            (names(&["a.md"]), Some(0)),
            (names(&["b.md", "c.md"]), Some(1))
        ]
    );
    app.quit(QuitChoice::Default, true).await?;

    let mut app = App::launch(&data, true).await?;
    let reopened = app.layout();
    assert_eq!(reopened.len(), 2, "2 つのウィンドウが開く");
    assert_eq!(reopened[0].0, names(&["a.md"]), "a.md のウィンドウが前面");
    assert_eq!(reopened[1].0, names(&["b.md", "c.md"]));
    let client = app.client().await?;
    let listed = list_documents(&client).await?;
    let order: Vec<&str> = listed.iter().map(|d| d["name"].as_str().unwrap()).collect();
    assert_eq!(order, vec!["a.md", "b.md", "c.md"]);
    assert_eq!(listed[0]["focused"], true, "a.md の focused が true");

    let front = app.front();
    let doc_d = app.open(&d)?;
    assert_eq!(
        app.window_of(&doc_d),
        front,
        "d.md は a.md のウィンドウのタブになる"
    );
    client.cancel().await?;
    app.quit(QuitChoice::Default, true).await
}

#[tokio::test]
async fn app_080_a_frame_outside_every_screen_opens_960_by_720_centered_on_the_primary_screen()
-> anyhow::Result<()> {
    let data = Data::new()?;
    let a = data.write("a.md", "一\n")?;
    let mut app = App::launch(&data, true).await?;
    app.open(&a)?;
    app.quit(QuitChoice::Default, true).await?;
    let mut session = data.session().unwrap();
    session["windows"][0]["frame"] = json!({"x": 20000, "y": 20000, "width": 800, "height": 600});
    fs::write(data.session_path(), serde_json::to_vec(&session)?)?;

    let app = App::launch(&data, true).await?;
    let front = app.front();
    assert_eq!(
        app.restored[&front].frame,
        Frame {
            x: (PRIMARY.width - 960.0) / 2.0,
            y: (PRIMARY.height - 720.0) / 2.0,
            width: 960.0,
            height: 720.0
        }
    );
    app.quit(QuitChoice::Default, true).await
}

#[tokio::test]
async fn app_081_tab_views_and_the_right_pane_are_recorded_and_given_back() -> anyhow::Result<()> {
    let data = Data::new()?;
    let a = data.write("a.md", "# 見出し\n")?;
    let t = data.write("t.csv", "名前,数\nりんご,3\n")?;
    let mut app = App::launch(&data, true).await?;
    let doc_a = app.open(&a)?;
    let doc_t = app.open(&t)?;
    app.set_tab_screen(
        &doc_a,
        TabScreen {
            view: TabView::Split,
            ..TabScreen::default()
        },
    );
    app.set_tab_screen(
        &doc_t,
        TabScreen {
            view: TabView::Text,
            ..TabScreen::default()
        },
    );
    let label = app.window_of(&doc_a);
    app.set_right_pane(&label, Some(RightPane::Comments));
    app.quit(QuitChoice::Default, true).await?;
    let window = &data.session().unwrap()["windows"][0];
    assert_eq!(window["tabs"][0]["view"], "split");
    assert_eq!(window["tabs"][1]["view"], "text");
    assert_eq!(window["rightPane"], "comments");

    let app = App::launch(&data, true).await?;
    assert_eq!(app.layout(), vec![(names(&["a.md", "t.csv"]), Some(1))]);
    let front = app.front();
    let tabs = app
        .tabs
        .lock()
        .unwrap()
        .window(&front)
        .unwrap()
        .tabs()
        .to_vec();
    assert_eq!(app.tab_screen(&tabs[0]).view, TabView::Split);
    assert_eq!(app.tab_screen(&tabs[1]).view, TabView::Text);
    assert_eq!(app.restored[&front].right_pane, Some(RightPane::Comments));
    app.quit(QuitChoice::Default, true).await
}

#[tokio::test]
async fn app_147_chat_panel_is_recorded_per_window_and_given_back() -> anyhow::Result<()> {
    let data = Data::new()?;
    let a = data.write("a.md", "一\n")?;
    let b = data.write("b.md", "二\n")?;
    let mut app = App::launch(&data, true).await?;
    let doc_a = app.open(&a)?;
    let doc_b = app.open_in_new_window(&b)?;
    let (label_a, label_b) = (app.window_of(&doc_a), app.window_of(&doc_b));
    assert_ne!(label_a, label_b);
    app.update_screen(&label_a, |s| {
        s.chat_panel = Some(ChatPanelSettings {
            open: true,
            width: 420,
        })
    });
    app.update_screen(&label_b, |s| {
        s.chat_panel = Some(ChatPanelSettings {
            open: false,
            width: 360,
        })
    });
    app.quit(QuitChoice::Default, true).await?;

    let session = data.session().expect("記録が書かれる");
    let windows = session["windows"].as_array().unwrap();
    let of = |name: &str| {
        windows
            .iter()
            .find(|w| w["tabs"][0]["path"].as_str().unwrap().ends_with(name))
            .unwrap_or_else(|| panic!("{name} のウィンドウ"))
            .clone()
    };
    assert_eq!(of("a.md")["chatPanel"], json!({"open": true, "width": 420}));
    assert_eq!(of("b.md")["chatPanel"]["open"], json!(false));

    let app = App::launch(&data, true).await?;
    let mut shown = Vec::new();
    for (names, _) in app.layout() {
        assert_eq!(names.len(), 1);
    }
    for (label, restored) in &app.restored {
        let tabs = app.tabs.lock().unwrap();
        let window = tabs
            .windows()
            .into_iter()
            .find(|w| w.label() == label)
            .unwrap();
        let name = app.windows.document(&window.tabs()[0]).unwrap().name();
        shown.push((name, restored.chat_panel));
    }
    shown.sort_by(|x, y| x.0.cmp(&y.0));
    assert_eq!(shown.len(), 2);
    assert_eq!(shown[0].0, "a.md");
    assert_eq!(
        shown[0].1,
        Some(ChatPanelSettings {
            open: true,
            width: 420
        })
    );
    assert_eq!(shown[1].0, "b.md");
    assert!(!shown[1].1.expect("b の記録がある").open);
    app.quit(QuitChoice::Default, true).await
}

#[tokio::test]
async fn app_147_a_record_without_chat_panel_reopens_and_follows_the_settings_file()
-> anyhow::Result<()> {
    let data = Data::new()?;
    let a = data.write("a.md", "一\n")?;
    let mut app = App::launch(&data, true).await?;
    app.open(&a)?;
    app.quit(QuitChoice::Default, true).await?;
    // 前の版の記録: `chatPanel` がない。
    let mut session = data.session().expect("記録が書かれる");
    for window in session["windows"].as_array_mut().unwrap() {
        window.as_object_mut().unwrap().remove("chatPanel");
    }
    fs::write(data.session_path(), serde_json::to_vec(&session)?)?;

    let app = App::launch(&data, true).await?;
    assert_eq!(app.layout(), vec![(names(&["a.md"]), Some(0))]);
    assert_eq!(app.restored[&app.front()].chat_panel, None);
    assert!(data.session_path().exists(), "記録は消されない");

    // 欄は設定ファイルのとおり: 項目がなければ隠れていて、あれば `chatPanelOpen`・`chatPanelWidth`。
    let settings_path = data.app_data().join(FILE_NAME);
    fs::write(&settings_path, r#"{"port": 39217, "token": "x"}"#)?;
    let loaded = Settings::load(&settings_path)?.settings;
    assert_eq!(
        loaded.chat_panel(),
        ChatPanelSettings {
            open: false,
            width: 360
        }
    );
    fs::write(
        &settings_path,
        r#"{"port": 39217, "token": "x", "chatPanelOpen": true, "chatPanelWidth": 420}"#,
    )?;
    let loaded = Settings::load(&settings_path)?.settings;
    assert_eq!(
        loaded.chat_panel(),
        ChatPanelSettings {
            open: true,
            width: 420
        }
    );
    app.quit(QuitChoice::Default, true).await
}

#[tokio::test]
async fn chat_034_closed_windows_setting_gives_the_panel_to_a_new_window_from_the_settings_file()
-> anyhow::Result<()> {
    // 「閉じる」の起動では記録を開き直さず、新しい文書のウィンドウは設定ファイルのとおりに欄を出す。
    let data = Data::new()?;
    let a = data.write("a.md", "一\n")?;
    let settings_path = data.app_data().join(FILE_NAME);
    let mut settings = Settings::load(&settings_path)?.settings;
    settings.set_chat_panel(ChatPanelSettings {
        open: true,
        width: 420,
    });
    settings.save(&settings_path)?;

    let mut app = App::launch(&data, false).await?;
    assert!(app.only_start_window());
    app.open(&a)?;
    let reloaded = Settings::load(&settings_path)?.settings;
    assert_eq!(
        reloaded.chat_panel(),
        ChatPanelSettings {
            open: true,
            width: 420
        }
    );
    // 隠して終了したあとは隠れている。
    let mut hidden = reloaded;
    hidden.set_chat_panel(ChatPanelSettings {
        open: false,
        width: 420,
    });
    hidden.save(&settings_path)?;
    assert!(!Settings::load(&settings_path)?.settings.chat_panel().open);
    app.quit(QuitChoice::Default, false).await
}

#[tokio::test]
async fn app_082_the_record_is_written_while_running_and_failures_are_silent() -> anyhow::Result<()>
{
    let data = Data::new()?;
    let a = data.write("a.md", "一\n")?;
    let mut app = App::launch(&data, false).await?;
    let id = app.open(&a)?;
    assert!(
        app.wait_written(&data, |v| {
            v["windows"][0]["tabs"][0]["path"] == path_str(&a) && v["keepWindows"] == false
        })
        .await,
        "2 秒後に session.json に a.md がある: {:?}",
        data.session()
    );
    let label = app.window_of(&id);
    app.move_window(
        &label,
        Frame {
            x: 300.0,
            y: 200.0,
            width: 960.0,
            height: 720.0,
        },
    );
    assert!(
        app.wait_written(&data, |v| {
            let frame = &v["windows"][0]["frame"];
            frame["x"] == 300.0 && frame["y"] == 200.0
        })
        .await,
        "{:?}",
        data.session()
    );
    app.quit(QuitChoice::Default, false).await?;

    // アプリのデータのフォルダに書き込めない（フォルダの代わりにファイルがある）。
    let blocked = data.path().join("blocked");
    fs::write(&blocked, "")?;
    let app_data = blocked.join("app");
    let mut app = App::launch_in(&app_data, false).await?;
    let id = app.open(&a)?;
    app.type_at_end(&id, "二")?;
    let label = app.window_of(&id);
    app.move_window(
        &label,
        Frame {
            x: 10.0,
            y: 10.0,
            width: 960.0,
            height: 720.0,
        },
    );
    app.clock.advance(TWO_SECONDS);
    assert_eq!(app.windows.document(&id).unwrap().content(), "一\n二");
    app.windows.save(&id)?;
    assert_eq!(fs::read_to_string(&a)?, "一\n二");
    let status = app.windows.save_status(&id).unwrap();
    assert!(!status.dirty);
    assert_eq!(status.error, None, "帯は出ない");
    app.quit(QuitChoice::Default, false).await
}

#[tokio::test]
async fn app_083_an_encoding_chosen_by_reopening_is_kept_after_relaunch() -> anyhow::Result<()> {
    // Shift_JIS の半角カナ `ｶﾌｪ`（推測では windows-1252 になる中身）。
    const SJIS: &[u8] = b"\xB6\xCC\xAA\n";
    let data = Data::new()?;
    let s = data.files().join("s.txt");
    fs::write(&s, SJIS)?;
    let mut app = App::launch(&data, true).await?;
    let id = app.open(&s)?;
    assert_eq!(
        app.windows.save_status(&id).unwrap().encoding,
        "windows-1252",
        "前提: 推測では windows-1252"
    );
    app.windows.reopen(&id, Charset::SHIFT_JIS)?;
    app.writer.touch();
    assert_eq!(app.windows.document(&id).unwrap().content(), "ｶﾌｪ\n");
    app.quit(QuitChoice::Default, true).await?;

    let app = App::launch(&data, true).await?;
    let id = app.windows.labels().pop().expect("s.txt のタブが開く");
    let status = app.windows.save_status(&id).unwrap();
    assert_eq!(
        Charset::from_name(&status.encoding).map(|c| c.display_name(status.bom)),
        Some("Shift_JIS".to_owned()),
        "下端の欄の文字コード: {status:?}"
    );
    assert_eq!(app.windows.document(&id).unwrap().content(), "ｶﾌｪ\n");
    app.quit(QuitChoice::Default, true).await
}

/// FILE-185 の操作: 「残す」で `a.md`（`一\n二\n`）・`b.md` を開き、`a.md` の末尾に `三` と打って 2 秒待ち、強制終了する。
async fn crash_with_unsaved_a(data: &Data) -> anyhow::Result<(PathBuf, PathBuf)> {
    let a = data.write("a.md", "一\n二\n")?;
    let b = data.write("b.md", "四\n")?;
    let mut app = App::launch(data, true).await?;
    let doc_a = app.open(&a)?;
    app.open(&b)?;
    app.select(&doc_a);
    app.type_at_end(&doc_a, "三")?;
    // 控えのスレッドが待ち始める前に進めても効かないので、できるまで 2 秒ずつ進める。
    let recovery = data.recovery();
    let backup_clock = app.backup_clock.clone();
    assert!(
        eventually(WITHIN, || {
            backup_clock.advance(TWO_SECONDS);
            // 読めない控えを消す `scan` は書いている途中の控えも消しうるので、ファイルの数で見る。
            recovery.file_for(&a).is_some_and(|f| f.is_file())
        })
        .await,
        "控えができる: {:?} {:?}",
        fs::read_dir(recovery.path()).map(|d| d.count()),
        app.windows.save_status(&doc_a)
    );
    assert!(
        app.wait_written(data, |v| {
            v["windows"][0]["tabs"]
                .as_array()
                .is_some_and(|t| t.len() == 2)
                && v["windows"][0]["selected"] == 0
        })
        .await,
        "{:?}",
        data.session()
    );
    app.crash().await?;
    Ok((a, b))
}

#[tokio::test]
async fn file_185_recovery_is_asked_before_reopening_and_restore_goes_into_the_reopened_tab()
-> anyhow::Result<()> {
    let data = Data::new()?;
    crash_with_unsaved_a(&data).await?;

    let mut app = App::launch(&data, true).await?;
    assert!(app.offered(), "復元のダイアログが出る");
    assert!(
        !app.start_window && app.tabs.lock().unwrap().windows().is_empty(),
        "開始ウィンドウも文書のウィンドウもない"
    );
    app.answer_recovery(true)?;
    assert_eq!(app.layout(), vec![(names(&["a.md", "b.md"]), Some(0))]);
    let front = app.front();
    let reopened = app
        .tabs
        .lock()
        .unwrap()
        .window(&front)
        .unwrap()
        .tabs()
        .to_vec();
    // 文書の ID の並びも開き直した順のまま（控えから開いた `a.md` があとから振られない）。
    assert_eq!(reopened, app.windows.labels(), "タブの並びが ID の振った順");
    let doc_a = reopened[0].clone();
    assert_eq!(
        app.windows.document(&doc_a).unwrap().content(),
        "一\n二\n三"
    );
    assert!(app.windows.save_status(&doc_a).unwrap().dirty, "● が出る");
    let client = app.client().await?;
    assert_eq!(listed_names(&client).await?, names(&["a.md", "b.md"]));
    client.cancel().await?;
    app.crash().await
}

#[tokio::test]
async fn file_185_discard_reopens_the_same_windows_without_the_change() -> anyhow::Result<()> {
    let data = Data::new()?;
    crash_with_unsaved_a(&data).await?;
    let mut app = App::launch(&data, true).await?;
    assert!(app.offered());
    app.answer_recovery(false)?;
    assert_eq!(app.layout(), vec![(names(&["a.md", "b.md"]), Some(0))]);
    let front = app.front();
    let doc_a = app.tabs.lock().unwrap().window(&front).unwrap().tabs()[0].clone();
    assert_eq!(app.windows.document(&doc_a).unwrap().content(), "一\n二\n");
    assert!(
        !app.windows.save_status(&doc_a).unwrap().dirty,
        "● は出ない"
    );
    app.quit(QuitChoice::Default, true).await
}

#[tokio::test]
async fn folder_029_a_folder_window_reopens_with_its_sidebar_and_tabs() -> anyhow::Result<()> {
    let data = Data::new()?;
    let deep = data.write("notes/sub/deep.md", "深い\n")?;
    let notes = data.files().join("notes");
    let sub = notes.join("sub");
    let mut app = App::launch(&data, true).await?;
    let label = app.open_folder(&notes);
    app.open_from_sidebar(&label, &deep)?;
    app.set_sidebar(&label, 300.0, vec![path_str(&sub)]);
    app.quit(QuitChoice::Default, true).await?;
    let folder = &data.session().unwrap()["windows"][0]["folder"];
    assert_eq!(folder["path"], path_str(&notes));
    assert_eq!(folder["sidebarWidth"], 300.0);
    assert_eq!(folder["expanded"], json!([path_str(&sub)]));

    let app = App::launch(&data, true).await?;
    assert_eq!(app.layout(), vec![(names(&["deep.md"]), Some(0))]);
    let front = app.front();
    assert_eq!(
        app.tabs.lock().unwrap().window(&front).unwrap().folder(),
        Some(notes.as_path()),
        "notes のフォルダのウィンドウ"
    );
    assert_eq!(app.restored[&front].sidebar_width, Some(300.0));
    assert_eq!(app.restored[&front].expanded, vec![path_str(&sub)]);
    app.quit(QuitChoice::Default, true).await?;

    fs::remove_dir_all(&notes)?;
    let app = App::launch(&data, true).await?;
    assert!(app.only_start_window(), "開始ウィンドウだけが出る");
    app.quit(QuitChoice::Default, true).await?;

    // タブが 0 個のフォルダのウィンドウも、タブ 0 個のまま開く。
    let data = Data::new()?;
    data.write("empty/x.md", "x\n")?;
    let empty = data.files().join("empty");
    let mut app = App::launch(&data, true).await?;
    app.open_folder(&empty);
    app.quit(QuitChoice::Default, true).await?;
    let app = App::launch(&data, true).await?;
    assert!(!app.start_window);
    assert_eq!(app.layout(), vec![(Vec::<String>::new(), None)]);
    let front = app.front();
    assert_eq!(
        app.tabs.lock().unwrap().window(&front).unwrap().folder(),
        Some(empty.as_path())
    );
    app.quit(QuitChoice::Default, true).await
}

#[tokio::test]
async fn app_096_untitled_tabs_are_not_recorded_and_untitled_only_windows_are_not_reopened()
-> anyhow::Result<()> {
    let data = Data::new()?;
    let a = data.write("a.md", "一\n")?;
    let mut app = App::launch(&data, true).await?;
    app.open(&a)?;
    let untitled = app.open_untitled(false)?;
    app.type_at_end(&untitled, "打った")?;
    let untitled_2 = app.open_untitled(true)?;
    assert_eq!(
        app.windows.document(&untitled_2).unwrap().name(),
        "名称未設定 2"
    );
    // 名称未設定のタブを選んで Cmd+Q を押し、確かめのダイアログで「保存しない」を押す。
    app.select(&untitled);
    app.quit(QuitChoice::Default, true).await?;

    let session = data.session().expect("session.json がある");
    let windows = session["windows"].as_array().unwrap();
    assert_eq!(
        windows.len(),
        1,
        "名称未設定の文書だけのウィンドウは書かない"
    );
    let paths: Vec<&str> = windows[0]["tabs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, vec![path_str(&a)]);
    assert_eq!(
        windows[0]["selected"], 0,
        "選んでいた名称未設定のタブの左の a.md"
    );

    let app = App::launch(&data, true).await?;
    assert_eq!(app.layout(), vec![(names(&["a.md"]), Some(0))]);
    let client = app.client().await?;
    assert_eq!(listed_names(&client).await?, names(&["a.md"]));
    client.cancel().await?;
    app.quit(QuitChoice::Default, true).await
}
