//! 文書のウィンドウのタブの文書（画面の Yjs の複製）と正本（yrs）の同期の窓口（`docs/spec/sync.md`）。
//!
//! 画面とのやりとりは、登録簿が開いた文書に振る ID（`doc-{連番}`。MCP の `documentId` と同じ値）で指す。1 つの文書のウィンドウは
//! 複数の文書（タブ）につながる。どの文書がどのウィンドウのタブかは [`crate::tabs`] が持つ
//! （`docs/adr/2026-12-01-agent-color-by-name.md`）。以下で「ウィンドウ」「ラベル」と書くのは、
//! その文書のタブの文書と、文書の ID のこと。
//!
//! やりとりは y-sync（y-protocols の sync）のメッセージ（SyncStep1・SyncStep2・Update）を 1 つずつ送る
//! （`docs/adr/2026-11-28-window-sync-over-ipc.md`）。画面が SyncStep1 を送ると、本体は SyncStep2 と
//! 自分の SyncStep1 を返す。画面から届いた更新は出どころ `human:{文書の ID}` で正本に入れ、
//! 正本のほかの更新（エージェントの編集など）はトランザクションが終わったらすぐにウィンドウに送る。
//! 画面から届いた更新をその画面には送り返さない。
//!
//! Tauri には依存しない。ウィンドウへの送り方（Tauri の Channel など）は [`Sender`] で受け取る。

use std::{
    collections::{HashMap, HashSet},
    fmt, fs,
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
};

use yrs::{
    Origin, ReadTxn, StateVector, Transact, Update,
    encoding::read::Error as ReadError,
    sync::SyncMessage,
    updates::{
        decoder::{Decode, Decoder, DecoderV1},
        encoder::Encode,
    },
};

use crate::{
    document::{Document, OpenError, Opened, Registry, Restored},
    files::{self, CreateError, DuplicateError, SaveAsError},
    follow::Follow,
    recovery::{Backup, Backups},
    relocate::{self, MoveError, Relocated, RenameError},
    reopen::ReopenError,
    revert::RevertError,
    save::{self, Checked, SaveError, SaveStatus, Saved, SavedUnsaved, Saver},
    text::Charset,
};

/// 名称変更・移動の結果（[`DocumentWindows::rename`]・[`DocumentWindows::move_to`]）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Relocation {
    /// 名前・場所が同じだったので、何もしなかった。
    Unchanged,
    /// 動かして、文書を新しいパスの文書にした。
    Relocated(Relocated),
}

/// 文書の ID の頭（ID は `doc-{連番}`。画面の `src/document/window.ts` も同じ形で受け取る）。
pub const DOCUMENT_ID_PREFIX: &str = "doc-";

/// ウィンドウに y-sync のメッセージ（1 つ分のバイト列）を送る。
pub type Sender = Arc<dyn Fn(Vec<u8>) + Send + Sync>;

/// ウィンドウ `label` から届いた更新を正本に入れるときの出どころ。
pub fn human_origin(label: &str) -> String {
    format!("human:{label}")
}

/// 同期できなかった理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncError {
    /// そのラベルの文書のウィンドウがない。
    UnknownWindow(String),
    /// そのウィンドウとはまだつながっていない（[`DocumentWindows::connect`] の前）。
    NotConnected(String),
    /// 読めないメッセージか、読めても正本に入れられない更新。ウィンドウに SyncStep1 を送り直した。
    /// 読めないものは文書を変えずに捨てた。入れられない更新は、途中まで入った分が残っていることがある。
    Malformed(String),
}

impl fmt::Display for SyncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownWindow(label) => write!(f, "文書のウィンドウ {label} はありません"),
            Self::NotConnected(label) => {
                write!(f, "文書のウィンドウ {label} とはつながっていません")
            }
            Self::Malformed(reason) => write!(f, "読めない同期のデータです: {reason}"),
        }
    }
}

impl std::error::Error for SyncError {}

/// 1 つのウィンドウと正本の同期。捨てると、正本の更新をウィンドウに送るのをやめる。
pub struct SyncConnection {
    document: Arc<Document>,
    origin: String,
    observer: String,
    send: Sender,
}

impl fmt::Debug for SyncConnection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyncConnection")
            .field("document", &self.document.path())
            .field("origin", &self.origin)
            .finish_non_exhaustive()
    }
}

impl SyncConnection {
    /// ウィンドウ `label` を `document` の正本につなぐ。これ以後の正本の更新（ウィンドウ自身から届いたものを除く）を
    /// `send` で送る。同期を始めるのは、ウィンドウが SyncStep1 を送ってから。
    pub fn connect(document: Arc<Document>, label: &str, send: Sender) -> Self {
        let origin = human_origin(label);
        let observer = format!("sync:{label}");
        {
            let state = document.lock();
            let own = Origin::from(origin.as_str());
            let forward = Arc::clone(&send);
            // 同じウィンドウが前につないだ分は、上書きして 1 つにする。
            state
                .doc()
                .observe_update_v1(observer.as_str(), move |txn, event| {
                    if txn.origin() != Some(&own) {
                        forward(encode(&SyncMessage::Update(event.update.clone())));
                    }
                })
                .expect("文書のロックの中では、ほかのトランザクションはない");
        }
        Self {
            document,
            origin,
            observer,
            send,
        }
    }

    /// つないでいる文書。
    pub fn document(&self) -> &Arc<Document> {
        &self.document
    }

    /// ウィンドウから届いたメッセージ 1 つを扱う。SyncStep1 には SyncStep2 と本体の SyncStep1 を返し、
    /// SyncStep2・Update は正本に入れる。読めないメッセージ（y-sync や更新としてデコードできないもの）は
    /// 文書を変えずに捨て、ウィンドウに SyncStep1 を送り直して [`SyncError::Malformed`] を返す。
    ///
    /// デコードはできても正本に入れられない更新（親が文字列などの型でない item を指すものなど）も、
    /// ウィンドウに SyncStep1 を送り直して [`SyncError::Malformed`] を返す。yrs は更新を入れる途中で
    /// これに気づくので、同じ更新の前の方のブロックは正本に入ったまま残ることがある（取り消さない）。
    /// どちらの場合も、送り直しへのウィンドウの返事で、ウィンドウと正本の内容は同じになる。
    pub fn receive(&self, message: &[u8]) -> Result<(), SyncError> {
        let decoded = decode(message).and_then(|message| match message {
            SyncMessage::SyncStep1(sv) => Ok(Incoming::StateVector(sv)),
            SyncMessage::SyncStep2(update) | SyncMessage::Update(update) => {
                Update::decode_v1(&update).map(Incoming::Update)
            }
        });
        let incoming = match decoded {
            Ok(incoming) => incoming,
            Err(e) => {
                self.request_sync();
                return Err(SyncError::Malformed(e.to_string()));
            }
        };
        let state = self.document.lock();
        match incoming {
            Incoming::StateVector(sv) => {
                let (diff, own) = {
                    let txn = state.doc().transact();
                    (txn.encode_diff_v1(&sv), txn.state_vector())
                };
                (self.send)(encode(&SyncMessage::SyncStep2(diff)));
                (self.send)(encode(&SyncMessage::SyncStep1(own)));
                Ok(())
            }
            Incoming::Update(update) => {
                let applied = {
                    let mut txn = state.doc().transact_mut_with(self.origin.as_str());
                    txn.apply_update(update)
                };
                // request_sync は文書のロックを取るので、外してから送る。
                drop(state);
                applied.map_err(|e| {
                    self.request_sync();
                    SyncError::Malformed(e.to_string())
                })
            }
        }
    }

    /// ウィンドウに本体の SyncStep1 を送り、ウィンドウが持っていて正本にない更新を送り直させる。
    pub fn request_sync(&self) {
        let sv = self.document.lock().doc().transact().state_vector();
        (self.send)(encode(&SyncMessage::SyncStep1(sv)));
    }
}

impl Drop for SyncConnection {
    fn drop(&mut self) {
        let state = self.document.lock();
        let _ = state.doc().unobserve_update_v1(self.observer.as_str());
    }
}

enum Incoming {
    StateVector(StateVector),
    Update(Update),
}

/// y-sync のメッセージ 1 つをバイト列にする。
pub fn encode(message: &SyncMessage) -> Vec<u8> {
    message.encode_v1()
}

/// バイト列から y-sync のメッセージ 1 つを読む。後ろに余りがあれば読めないとする。
pub fn decode(bytes: &[u8]) -> Result<SyncMessage, ReadError> {
    let mut decoder = DecoderV1::from(bytes);
    let message = SyncMessage::decode(&mut decoder)?;
    if !decoder.read_to_end()?.is_empty() {
        return Err(ReadError::UnexpectedValue);
    }
    Ok(message)
}

/// 文書のウィンドウの保存の状態が変わったことを受け取る。引数はウィンドウのラベル・文書の（今の）ファイル名・状態。
pub type SaveStatusListener = Arc<dyn Fn(&str, &str, &SaveStatus) + Send + Sync>;

/// 文書のウィンドウの文書に、外部の変更を取り込んだことを受け取る。引数はウィンドウのラベル。
pub type ImportedListener = Arc<dyn Fn(&str) + Send + Sync>;

/// 文書のウィンドウの文書のファイルの名前・場所がアプリの外で変わり、追いかけたことを受け取る。引数はウィンドウの
/// ラベル・元のパス・新しいパス。
pub type FollowedListener = Arc<dyn Fn(&str, &Path, &Path) + Send + Sync>;

/// 開いている文書（ID `doc-{連番}`）と、その同期の窓口・保存（`docs/spec/files.md`）。
/// `clone` しても同じものを指す。
#[derive(Clone)]
pub struct DocumentWindows {
    inner: Arc<Mutex<Windows>>,
    listener: Option<SaveStatusListener>,
    imported: Option<ImportedListener>,
    followed: Option<FollowedListener>,
    /// ファイルを監視しない（テストで監視の知らせを [`DocumentWindows::check_file`] に差し替える）。
    unwatched: bool,
    /// 未保存の変更の控え（`docs/spec/files.md` の「未保存の変更の控え」）。
    backups: Option<Backups>,
    /// アプリの外で名前・場所が変わったファイルの追いかけ方（`docs/spec/files.md` の「名前の変更・移動を追いかける」）。
    /// `None` なら追いかけない。
    follow: Option<Follow>,
}

impl Default for DocumentWindows {
    fn default() -> Self {
        Self {
            inner: Arc::default(),
            listener: None,
            imported: None,
            followed: None,
            unwatched: false,
            backups: None,
            follow: Some(Follow::system()),
        }
    }
}

impl fmt::Debug for DocumentWindows {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DocumentWindows")
            .field("inner", &self.inner)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Default)]
struct Windows {
    windows: HashMap<String, Window>,
    /// 復元の知らせをまだ出していない文書（[`DocumentWindows::mark_restored`]）。
    restored: HashSet<String>,
}

#[derive(Debug)]
struct Window {
    document: Arc<Document>,
    connection: Option<Arc<SyncConnection>>,
    saver: Arc<Saver>,
}

/// エージェントが名称未設定の文書を作れない理由（`docs/spec/mcp.md` の「create_untitled_document」の `UNAVAILABLE`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UntitledUnavailable {
    /// アプリが終了の手順の途中（終了を始めてから、終わるかキャンセルされるまで）。
    Quitting,
    /// 文書のウィンドウを開けなかった。
    NoWindow,
}

impl UntitledUnavailable {
    /// エラーの文の括弧の中に入れる理由。
    pub fn reason(self) -> &'static str {
        match self {
            Self::Quitting => "アプリが終了の途中です",
            Self::NoWindow => "文書のウィンドウを開けませんでした",
        }
    }
}

/// [`DocumentWindows::open`] の結果。
#[derive(Debug, Clone)]
pub struct OpenedWindow {
    /// ウィンドウのラベル。
    pub label: String,
    pub document: Arc<Document>,
    /// 新しくラベルを振ったか（偽なら、その文書のウィンドウはすでにある）。
    pub new: bool,
}

impl DocumentWindows {
    pub fn new() -> Self {
        Self::default()
    }

    /// 文書のウィンドウの保存の状態が変わるたびに `listener` で知らせる。
    pub fn with_save_status_listener(listener: SaveStatusListener) -> Self {
        Self {
            listener: Some(listener),
            ..Self::default()
        }
    }

    /// これから開く文書の、未保存の間の本文の控えを `backups` に書く。
    pub fn with_backups(mut self, backups: Backups) -> Self {
        self.backups = Some(backups);
        self
    }

    /// 未保存の変更の控え（[`DocumentWindows::with_backups`] で渡したもの）。
    pub fn backups(&self) -> Option<&Backups> {
        self.backups.as_ref()
    }

    /// これから開く文書のファイルを監視しない。ファイルを読んで確かめるのは [`DocumentWindows::check_file`] を呼んだ
    /// ときと保存の前だけになる（受け入れテストで、監視の知らせの時機をテストが決める）。
    pub fn without_watching(mut self) -> Self {
        self.unwatched = true;
        self
    }

    /// 文書のウィンドウの文書に外部の変更を取り込むたびに `listener` で知らせる。
    pub fn with_imported_listener(mut self, listener: ImportedListener) -> Self {
        self.imported = Some(listener);
        self
    }

    /// 文書のウィンドウの文書のファイルの名前・場所の変更を追いかけるたびに `listener` で知らせる。
    pub fn with_followed_listener(mut self, listener: FollowedListener) -> Self {
        self.followed = Some(listener);
        self
    }

    /// これから開く文書のファイルの名前・場所の変更を `follow` で追いかける（既定は [`Follow::system`]。テストで
    /// 手がかりの作り方やホームのフォルダを差し替える）。`None` なら追いかけない。
    pub fn with_follow(mut self, follow: Option<Follow>) -> Self {
        self.follow = follow;
        self
    }

    fn lock(&self) -> MutexGuard<'_, Windows> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn saver(&self, label: &str) -> Option<Arc<Saver>> {
        self.lock().windows.get(label).map(|w| Arc::clone(&w.saver))
    }

    fn start_saver(&self, label: &str, document: &Arc<Document>) -> Saver {
        let status = self.listener.clone().map(|listener| {
            let label = label.to_owned();
            // ファイル名は「別名で保存…」で変わるので、知らせるときに読む。
            let document = Arc::downgrade(document);
            let forward: save::StatusListener = Arc::new(move |status: &SaveStatus| {
                if let Some(document) = document.upgrade() {
                    listener(&label, &document.name(), status);
                }
            });
            forward
        });
        let imported = self.imported.clone().map(|listener| {
            let label = label.to_owned();
            let forward: save::ImportListener = Arc::new(move || listener(&label));
            forward
        });
        let followed = self.followed.clone().map(|listener| {
            let label = label.to_owned();
            let forward: save::FollowListener =
                Arc::new(move |from: &Path, to: &Path| listener(&label, from, to));
            forward
        });
        let following = self.follow.clone().map(|follow| {
            // 新しいパスが、ほかのウィンドウの文書（`ファイルが見つかりません` の帯が出ている文書を含む）のパスか。
            let windows = Arc::downgrade(&self.inner);
            let label = label.to_owned();
            let taken: save::TakenCheck = Arc::new(move |path: &Path| {
                windows.upgrade().is_some_and(|windows| {
                    windows
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .windows
                        .iter()
                        .any(|(other, w)| {
                            *other != label && w.document.path().as_deref() == Some(path)
                        })
                })
            });
            save::Following { follow, taken }
        });
        Saver::start_following(
            Arc::clone(document),
            save::Listeners {
                status,
                imported,
                followed,
            },
            !self.unwatched,
            self.backups.as_ref(),
            following,
        )
    }

    /// 新しく開いた文書 `document` を、その文書の ID（登録簿が振ったもの）をラベルにして加え、保存を始める。
    fn add(&self, document: Arc<Document>) -> (OpenedWindow, Arc<Saver>) {
        let mut windows = self.lock();
        let label = document.id().to_owned();
        let saver = Arc::new(self.start_saver(&label, &document));
        windows.windows.insert(
            label.clone(),
            Window {
                document: Arc::clone(&document),
                connection: None,
                saver: Arc::clone(&saver),
            },
        );
        (
            OpenedWindow {
                label,
                document,
                new: true,
            },
            saver,
        )
    }

    /// 控え `backup` から文書を登録簿に開き（[`Registry::restore`]）、その文書のウィンドウのラベルを返す
    /// （`docs/spec/files.md` の「復元」）。控えの変更とファイルの変更が重なれば外部の変更の帯を、ファイルがなければ
    /// `ファイルが見つかりません` の帯を出させる。開いた本文が最後に書いた内容と同じなら控えを消し、未保存なら同じ
    /// 控えを書き直させる。すでに開いていれば、控えを入れずにそのウィンドウのラベルを返す。開けなかったときは控えを
    /// 残す。
    pub fn restore(&self, registry: &Registry, backup: &Backup) -> Result<OpenedWindow, OpenError> {
        let (document, restored) = registry.restore(backup)?;
        if restored == Restored::AlreadyOpen
            && let Some(label) = self.id_of(&document)
        {
            return Ok(OpenedWindow {
                label,
                document,
                new: false,
            });
        }
        let (opened, saver) = self.add(document);
        if matches!(restored, Restored::Overlapping | Restored::Missing) {
            saver.check_file();
        }
        saver.sync_backup();
        Ok(opened)
    }

    /// 文書 `label` を、復元の知らせ（表の `files.recovery.restored` の文言）を出す文書にする。
    pub fn mark_restored(&self, label: &str) {
        self.lock().restored.insert(label.to_owned());
    }

    /// 文書 `label` が復元の知らせを出す文書なら、それを取り消して `true` を返す（画面が初めてつないだとき）。
    pub fn take_restored(&self, label: &str) -> bool {
        self.lock().restored.remove(label)
    }

    /// `path` を登録簿に開き、その文書のウィンドウのラベルを返す。すでにウィンドウがあればそのラベルを返す。
    pub fn open(
        &self,
        registry: &Registry,
        path: impl AsRef<Path>,
    ) -> Result<OpenedWindow, OpenError> {
        self.open_preferring(registry, path, None)
    }

    /// [`DocumentWindows::open`] と同じだが、ファイルが文字コード `preferred` として正しく読めればそれで読む
    /// （[`Registry::open_preferring`]。起動のときにウィンドウを開き直すタブ）。
    pub fn open_preferring(
        &self,
        registry: &Registry,
        path: impl AsRef<Path>,
        preferred: Option<Charset>,
    ) -> Result<OpenedWindow, OpenError> {
        let (document, opened) = registry.open_preferring(path, preferred)?;
        if opened == Opened::AlreadyOpen
            && let Some(label) = self.id_of(&document)
        {
            return Ok(OpenedWindow {
                label,
                document,
                new: false,
            });
        }
        Ok(self.add(document).0)
    }

    /// 空の名称未設定の文書を登録簿に開き（[`Registry::open_untitled`]）、その文書のウィンドウのラベルを返す
    /// （`docs/spec/files.md` の「新しく作る」）。ファイルは作らず、監視も控えもしない。
    pub fn open_untitled(&self, registry: &Registry) -> OpenedWindow {
        self.add(registry.open_untitled()).0
    }

    /// エージェントの `create_untitled_document`（`docs/spec/mcp.md` の「create_untitled_document」）で、空の名称未設定の
    /// 文書を開き（[`DocumentWindows::open_untitled`]）、タブに置く前に `prepare` で最初の本文を入れる。アプリが終了の
    /// 手順の途中（`quitting`）なら開かずに [`UntitledUnavailable::Quitting`] を返す（文書の ID も振らない）。
    pub fn open_untitled_for_agent(
        &self,
        registry: &Registry,
        quitting: bool,
        prepare: impl FnOnce(&Arc<Document>),
    ) -> Result<OpenedWindow, UntitledUnavailable> {
        if quitting {
            return Err(UntitledUnavailable::Quitting);
        }
        let opened = self.open_untitled(registry);
        prepare(&opened.document);
        Ok(opened)
    }

    /// 名称未設定の文書 `label` を、保存先の画面で決めた `chosen` に書き、文書をそのパスのファイルのある文書にする
    /// （`docs/spec/files.md` の「新しく作る」の「最初の保存」）。拡張子がなければ `.md` を足す
    /// （[`files::new_file_path`]）。そのパス（シンボリックリンクは解決した先）をアプリで開いていれば書かずに
    /// [`SaveAsError::AlreadyOpen`]、`.md` を足した名前のファイル・フォルダが既にあれば書かずに
    /// [`SaveAsError::Create`]（[`CreateError::Exists`]）、書けなかったときは [`SaveAsError::Save`]（帯は出さない）。
    /// どの場合も、書かなかったときは文書を名称未設定のまま変えない。書けたら文書の ID・タブはそのままに、ファイルの
    /// 監視と控えを始める。そのウィンドウがない・名称未設定の文書でないときは何もしない。
    pub fn save_untitled(
        &self,
        registry: &Registry,
        label: &str,
        chosen: impl AsRef<Path>,
    ) -> Result<(), SaveAsError> {
        let Some(saver) = self.saver(label) else {
            return Ok(());
        };
        let document = Arc::clone(saver.document());
        if !document.is_untitled() {
            return Ok(());
        }
        let chosen = chosen.as_ref();
        let path = files::new_file_path(chosen);
        if registry.find(&path).is_some() {
            return Err(SaveAsError::AlreadyOpen { path });
        }
        if path != chosen && fs::symlink_metadata(&path).is_ok() {
            return Err(SaveAsError::Create(CreateError::Exists { path }));
        }
        // シンボリックリンクを決めたら、リンクを普通のファイルで置き換えず、たどった先に書く。
        let resolved = crate::document::resolve(&path);
        if !saver.save_first(&resolved).map_err(SaveAsError::Save)? {
            return Ok(());
        }
        // ファイルのある文書として、監視と控えのある保存を始め直す（名称未設定の間は持たない）。
        let restarted = Arc::new(self.start_saver(label, &document));
        let replaced = {
            let mut windows = self.lock();
            match windows.windows.get_mut(label) {
                Some(window) if Arc::ptr_eq(&window.saver, &saver) => {
                    Some(std::mem::replace(&mut window.saver, Arc::clone(&restarted)))
                }
                _ => None,
            }
        };
        match replaced {
            Some(old) => old.stop(),
            // 書いている間に閉じた。
            None => restarted.stop(),
        }
        Ok(())
    }

    /// 文書のウィンドウが 1 つもないか。
    pub fn is_empty(&self) -> bool {
        self.lock().windows.is_empty()
    }

    /// ウィンドウ `label` の文書。
    pub fn document(&self, label: &str) -> Option<Arc<Document>> {
        self.lock()
            .windows
            .get(label)
            .map(|w| Arc::clone(&w.document))
    }

    /// 文書 `document` の ID。文書のウィンドウで開いていなければ `None`。
    pub fn id_of(&self, document: &Arc<Document>) -> Option<String> {
        self.lock()
            .windows
            .iter()
            .find(|(_, w)| Arc::ptr_eq(&w.document, document))
            .map(|(label, _)| label.clone())
    }

    /// ウィンドウ `label` を正本につなぐ。前につないでいた窓口は捨てる（つなぎ直し）。
    pub fn connect(&self, label: &str, send: Sender) -> Result<Arc<Document>, SyncError> {
        let mut windows = self.lock();
        let window = windows
            .windows
            .get_mut(label)
            .ok_or_else(|| SyncError::UnknownWindow(label.to_owned()))?;
        // 前の窓口を捨ててから新しくつなぐ（観測の名前が同じなので、逆にすると新しい方が外れる）。
        drop(window.connection.take());
        let connection = SyncConnection::connect(Arc::clone(&window.document), label, send);
        window.connection = Some(Arc::new(connection));
        Ok(Arc::clone(&window.document))
    }

    /// ウィンドウ `label` から届いたメッセージ 1 つを扱う（[`SyncConnection::receive`]）。
    pub fn receive(&self, label: &str, message: &[u8]) -> Result<(), SyncError> {
        let connection = {
            let windows = self.lock();
            let window = windows
                .windows
                .get(label)
                .ok_or_else(|| SyncError::UnknownWindow(label.to_owned()))?;
            window
                .connection
                .clone()
                .ok_or_else(|| SyncError::NotConnected(label.to_owned()))?
        };
        connection.receive(message)
    }

    /// ウィンドウ `label` を書かずに閉じる（書くものは閉じる前の確かめで書く。`crate::closing`）。保存の状態の追跡と
    /// 監視をやめ、同期の窓口を外し、文書を登録簿から閉じる。閉じた文書を返す。
    pub fn close(&self, registry: &Registry, label: &str) -> Option<Arc<Document>> {
        let window = {
            let mut windows = self.lock();
            windows.restored.remove(label);
            windows.windows.remove(label)?
        };
        window.saver.stop();
        drop(window.connection);
        registry.remove(&window.document);
        Some(window.document)
    }

    /// ウィンドウ `label` の保存の状態。
    pub fn save_status(&self, label: &str) -> Option<SaveStatus> {
        Some(self.saver(label)?.status())
    }

    /// ウィンドウ `label` の文書を書く（メニューの「保存」・帯の「元の場所に保存」）。変更がないときも書き、ファイルが
    /// なくなっていれば作る。書く前に上書きの確かめをし、要れば書かずに [`Saved::NeedsConfirmation`] を返す
    /// （[`Saver::save`]）。そのウィンドウがなければ何もしない。
    pub fn save(&self, label: &str) -> Result<Saved, SaveError> {
        match self.saver(label) {
            Some(saver) => saver.save(),
            None => Ok(Saved::Written),
        }
    }

    /// メニューの「すべて保存」: `documents`（文書の ID。ウィンドウの前から順に、ウィンドウの中はタブの左から順に並べて
    /// 渡す）のうち未保存の文書を、この順に 1 つずつ書く（[`Saver::save_unsaved`]）。書けなかった・飛ばした文書が
    /// あっても残りを書き続け、文書ごとの結果を返す。開いていない文書は飛ばす（結果に入れない）。
    pub fn save_all(&self, documents: &[String]) -> Vec<(String, SavedUnsaved)> {
        documents
            .iter()
            .filter_map(|label| {
                let saver = self.saver(label)?;
                Some((label.clone(), saver.save_unsaved()))
            })
            .collect()
    }

    /// ウィンドウ `label` の文書を、上書きの確かめをせずに書く（上書きの確かめの「上書き保存」）。そのウィンドウがなければ
    /// 何もしない。
    pub fn overwrite(&self, label: &str) -> Result<(), SaveError> {
        match self.saver(label) {
            Some(saver) => saver.overwrite(),
            None => Ok(()),
        }
    }

    /// ウィンドウ `label` の文書を書く（閉じる・終了の確かめの「保存」「すべて保存」）。ファイルがなくなっていれば作らずに
    /// [`SaveError::missing`] を返す。上書きの確かめは [`DocumentWindows::save`] と同じ。そのウィンドウがなければ何もしない。
    pub fn write_for_close(&self, label: &str) -> Result<Saved, SaveError> {
        match self.saver(label) {
            Some(saver) => saver.write_for_close(),
            None => Ok(Saved::Written),
        }
    }

    /// 閉じる・終了の確かめから出した上書きの確かめの「上書き保存」で、ウィンドウ `label` の文書を確かめずに書く。
    /// ファイルがなくなっていれば作らない。そのウィンドウがなければ何もしない。
    pub fn overwrite_for_close(&self, label: &str) -> Result<(), SaveError> {
        match self.saver(label) {
            Some(saver) => saver.overwrite_for_close(),
            None => Ok(()),
        }
    }

    /// ウィンドウ `label` の文書の「ディスクの内容にする」（外部の変更の帯・上書きの確かめ。[`Saver::use_disk`]）。
    pub fn use_disk(&self, label: &str) {
        if let Some(saver) = self.saver(label) {
            saver.use_disk();
        }
    }

    /// ウィンドウ `label` の文書の「自分の内容を残す」（外部の変更の帯。[`Saver::keep_mine`]）。
    pub fn keep_mine(&self, label: &str) {
        if let Some(saver) = self.saver(label) {
            saver.keep_mine();
        }
    }

    /// ウィンドウ `label` の文書の、改行コードが混ざっていることの帯の「閉じる」
    /// （[`Saver::dismiss_mixed_line_endings`]）。
    pub fn dismiss_mixed_line_endings(&self, label: &str) {
        if let Some(saver) = self.saver(label) {
            saver.dismiss_mixed_line_endings();
        }
    }

    /// ウィンドウ `label` の文書の上書きの確かめのシートの「キャンセル」（[`Saver::cancel_overwrite`]）。
    pub fn cancel_overwrite(&self, label: &str) {
        if let Some(saver) = self.saver(label) {
            saver.cancel_overwrite();
        }
    }

    /// ウィンドウ `label` の文書を、文字コード `charset` を指定して開き直す（[`Saver::reopen`]。未保存かの確かめは
    /// 呼ぶ側）。そのウィンドウがなければ [`ReopenError::Closed`]。
    pub fn reopen(&self, label: &str, charset: Charset) -> Result<(), ReopenError> {
        match self.saver(label) {
            Some(saver) => saver.reopen(charset),
            None => Err(ReopenError::Closed),
        }
    }

    /// ウィンドウ `label` の文書を最後に保存した版に戻す（[`Saver::revert`]。未保存かの確かめは呼ぶ側）。そのウィンドウが
    /// なければ [`RevertError::Closed`]。
    pub fn revert(&self, label: &str) -> Result<(), RevertError> {
        match self.saver(label) {
            Some(saver) => saver.revert(),
            None => Err(RevertError::Closed),
        }
    }

    /// ウィンドウ `label` の画面に、同期が途切れてまだ正本へ送れていない変更があるか。ある間は未保存の印を出す。
    pub fn set_unsent(&self, label: &str, unsent: bool) {
        if let Some(saver) = self.saver(label) {
            saver.set_unsent(unsent);
        }
    }

    /// ウィンドウ `label` の文書を、保存先の画面で決めた `chosen` に書き、文書をそのパスの文書にする（メニューの
    /// 「別名で保存…」と帯の「別の場所に保存」。`docs/spec/files.md` の「別名で保存と複製」）。拡張子のない名前は
    /// [`files::save_as_path`] で決め、`.md` を足した名前のファイルが既にあれば書かずに [`CreateError::Exists`]。
    /// そのパス（シンボリックリンクは解決した先）をほかのウィンドウで開いていれば、書かずに [`SaveAsError::AlreadyOpen`]。
    /// そのパスが文書の今のパスならメニューの「保存」と同じにする（上書きの確かめが要れば書かずに
    /// [`Saved::NeedsConfirmation`]）。ほかのパスには上書きの確かめをせずに書く。書けなかったときは文書のパスを
    /// 変えない（理由は保存の状態の帯に出る）。そのウィンドウがなければ何もしない。
    pub fn save_as(
        &self,
        registry: &Registry,
        label: &str,
        chosen: impl AsRef<Path>,
    ) -> Result<Saved, SaveAsError> {
        let Some(saver) = self.saver(label) else {
            return Ok(Saved::Written);
        };
        let Some(current) = saver.document().path() else {
            // 名称未設定の文書の「別名で保存…」は最初の保存にする。
            return self
                .save_untitled(registry, label, chosen)
                .map(|()| Saved::Written);
        };
        let chosen = chosen.as_ref();
        let path = files::save_as_path(chosen, &current);
        if let Some(open) = registry.find(&path) {
            if Arc::ptr_eq(&open, saver.document()) {
                return saver.save().map_err(SaveAsError::Save);
            }
            return Err(SaveAsError::AlreadyOpen { path });
        }
        if path != chosen && fs::symlink_metadata(&path).is_ok() {
            return Err(SaveAsError::Create(CreateError::Exists { path }));
        }
        // シンボリックリンクを決めたら、リンクを普通のファイルで置き換えず、たどった先に書く。
        let resolved = crate::document::resolve(&path);
        saver
            .save_as(&resolved)
            .map(|()| Saved::Written)
            .map_err(SaveAsError::Save)
    }

    /// ウィンドウ `label` の文書の今の内容を、保存先の画面で決めた `chosen` に元の文書の改行コード・文字コード・BOM で
    /// 書き、そのファイルを新しい文書（新しい文書の ID）として開いてラベルを返す（メニューの「複製…」。
    /// `docs/spec/files.md` の「複製」）。元の文書は変えない。名前の決め方は [`DocumentWindows::save_as`] と同じ。
    /// そのパスをアプリで開いていれば（元の文書のパスを含む）書かずに [`DuplicateError::AlreadyOpen`]。書けなかった
    /// ときは [`DuplicateError::Save`]（元の文書の帯は出さない）。そのウィンドウがなければ何もせずに `None`。
    pub fn duplicate(
        &self,
        registry: &Registry,
        label: &str,
        chosen: impl AsRef<Path>,
    ) -> Result<Option<OpenedWindow>, DuplicateError> {
        let Some(saver) = self.saver(label) else {
            return Ok(None);
        };
        // 名称未設定の文書は複製しない（「複製…」は押せない）。
        let Some(current) = saver.document().path() else {
            return Ok(None);
        };
        let chosen = chosen.as_ref();
        let path = files::save_as_path(chosen, &current);
        if registry.find(&path).is_some() {
            return Err(DuplicateError::AlreadyOpen { path });
        }
        if path != chosen && fs::symlink_metadata(&path).is_ok() {
            return Err(DuplicateError::Create(CreateError::Exists { path }));
        }
        let resolved = crate::document::resolve(&path);
        let Some(copied) = saver.write_copy(&resolved).map_err(DuplicateError::Save)? else {
            return Ok(None);
        };
        // 書く前にはなかったファイルは、書いたあとに解決し直す（フォルダのシンボリックリンクもたどる）。
        let (document, opened) = registry.open_copy(crate::document::resolve(&resolved), &copied);
        if opened == Opened::AlreadyOpen {
            // 書いている間にほかから同じパスが開かれた。
            return Err(DuplicateError::AlreadyOpen { path });
        }
        Ok(Some(self.add(document).0))
    }

    /// ウィンドウ `label` の文書のファイルの名前を、名称変更の枠に入れた `input` に変える（メニューの「名称変更…」。
    /// `docs/spec/files.md` の「名称変更と移動」）。入力の前後の空白を除き、使えない名前なら
    /// [`RenameError::InvalidName`]、今のファイル名と同じなら何もせずに [`Relocation::Unchanged`]、同じフォルダに同じ
    /// 名前のファイル・フォルダがあれば（大文字・小文字だけが違う今のファイル自身は除く）[`RenameError::Exists`]、
    /// 新しいパスをアプリで開いているほかの文書のパスなら [`RenameError::AlreadyOpen`]。動かせなかったときは
    /// [`RenameError::Io`]。どの場合も、変えなかったときはファイルと文書を変えない。そのウィンドウがなければ何もしない。
    pub fn rename(
        &self,
        registry: &Registry,
        label: &str,
        input: &str,
    ) -> Result<Relocation, RenameError> {
        let Some(saver) = self.saver(label) else {
            return Ok(Relocation::Unchanged);
        };
        let name = relocate::rename_name(input)?;
        // 名称未設定の文書は名称変更しない（「名称変更…」は押せない）。
        let Some(current) = saver.document().path() else {
            return Ok(Relocation::Unchanged);
        };
        if current.file_name() == Some(std::ffi::OsStr::new(name)) {
            return Ok(Relocation::Unchanged);
        }
        let target = current.with_file_name(name);
        if fs::symlink_metadata(&target).is_ok() && !relocate::same_file(&current, &target) {
            return Err(RenameError::Exists {
                name: name.to_owned(),
            });
        }
        if let Some(open) = registry.find(&target)
            && !Arc::ptr_eq(&open, saver.document())
        {
            return Err(RenameError::AlreadyOpen { path: target });
        }
        match saver.relocate(&target).map_err(RenameError::Io)? {
            Some(relocated) => Ok(Relocation::Relocated(relocated)),
            None => Ok(Relocation::Unchanged),
        }
    }

    /// ウィンドウ `label` の文書のファイルを、フォルダを選ぶ画面で選んだ `folder` に動かす（メニューの「移動…」。
    /// `docs/spec/files.md` の「名称変更と移動」）。`folder` はシンボリックリンクを解いた先にし、今のファイルのフォルダ
    /// なら何もせずに [`Relocation::Unchanged`]。そこに同じ名前のファイル・フォルダがあれば [`MoveError::Exists`]、
    /// 移動先のパスをアプリで開いているほかの文書のパスなら [`MoveError::AlreadyOpen`]、動かせなかったときは
    /// [`MoveError::Io`]。どの場合も、動かさなかったときはファイルと文書を変えない。元のファイルを消せなかったとき
    /// （別のボリューム）は移動先に付け替えて [`Relocated::OriginalLeft`]。そのウィンドウがなければ何もしない。
    pub fn move_to(
        &self,
        registry: &Registry,
        label: &str,
        folder: impl AsRef<Path>,
    ) -> Result<Relocation, MoveError> {
        let Some(saver) = self.saver(label) else {
            return Ok(Relocation::Unchanged);
        };
        let folder = crate::document::resolve(folder.as_ref());
        // 名称未設定の文書は移動しない（「移動…」は押せない）。
        let Some(current) = saver.document().path() else {
            return Ok(Relocation::Unchanged);
        };
        if current.parent() == Some(folder.as_path()) {
            return Ok(Relocation::Unchanged);
        }
        let Some(name) = current.file_name() else {
            return Ok(Relocation::Unchanged);
        };
        let target = folder.join(name);
        if fs::symlink_metadata(&target).is_ok() {
            return Err(MoveError::Exists {
                folder: folder
                    .file_name()
                    .unwrap_or(folder.as_os_str())
                    .to_string_lossy()
                    .into_owned(),
                name: name.to_string_lossy().into_owned(),
            });
        }
        if let Some(open) = registry.find(&target)
            && !Arc::ptr_eq(&open, saver.document())
        {
            return Err(MoveError::AlreadyOpen { path: target });
        }
        match saver.relocate(&target).map_err(MoveError::Io)? {
            Some(relocated) => Ok(Relocation::Relocated(relocated)),
            None => Ok(Relocation::Unchanged),
        }
    }

    /// ウィンドウ `label` のファイルを読んで確かめ、外部の変更があれば取り込むか帯を出す（ファイルの監視と同じ処理を、
    /// 待たずに行う）。
    pub fn check_file(&self, label: &str) -> Option<Checked> {
        Some(self.saver(label)?.check_file())
    }

    /// 開いている文書のウィンドウのラベル。開いた順。
    pub fn labels(&self) -> Vec<String> {
        let mut labels: Vec<(u64, String)> = self
            .lock()
            .windows
            .keys()
            .map(|label| {
                let number = label
                    .strip_prefix(DOCUMENT_ID_PREFIX)
                    .and_then(|n| n.parse().ok())
                    .unwrap_or(u64::MAX);
                (number, label.clone())
            })
            .collect();
        labels.sort();
        labels.into_iter().map(|(_, label)| label).collect()
    }

    /// ウィンドウ `label` が正本につながっているか（[`DocumentWindows::connect`] のあと）。
    pub fn is_connected(&self, label: &str) -> bool {
        self.lock()
            .windows
            .get(label)
            .is_some_and(|w| w.connection.is_some())
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use yrs::{Doc, GetString, Map, OffsetKind, Options, Text};

    use super::*;
    use crate::{
        agent_edits::{EditTool, Editor},
        document::CONTENT,
    };

    /// テストの中でウィンドウの代わりをする yrs の `Doc` と、本体から届いたメッセージ。
    struct FakeWindow {
        doc: Doc,
        inbox: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    impl FakeWindow {
        fn new() -> Self {
            Self {
                doc: Doc::with_options(Options {
                    offset_kind: OffsetKind::Utf16,
                    ..Options::default()
                }),
                inbox: Arc::default(),
            }
        }

        fn sender(&self) -> Sender {
            let inbox = Arc::clone(&self.inbox);
            Arc::new(move |bytes| inbox.lock().unwrap().push(bytes))
        }

        fn take(&self) -> Vec<SyncMessage> {
            let messages = std::mem::take(&mut *self.inbox.lock().unwrap());
            messages.iter().map(|m| decode(m).unwrap()).collect()
        }

        /// 届いたメッセージを入れる。SyncStep1 への返事（SyncStep2）を返す。
        fn apply(&self, messages: Vec<SyncMessage>) -> Vec<Vec<u8>> {
            let mut replies = Vec::new();
            for message in messages {
                match message {
                    SyncMessage::SyncStep1(sv) => {
                        let diff = self.doc.transact().encode_diff_v1(&sv);
                        replies.push(encode(&SyncMessage::SyncStep2(diff)));
                    }
                    SyncMessage::SyncStep2(u) | SyncMessage::Update(u) => {
                        let mut txn = self.doc.transact_mut_with("remote");
                        txn.apply_update(Update::decode_v1(&u).unwrap()).unwrap();
                    }
                }
            }
            replies
        }

        fn step1(&self) -> Vec<u8> {
            encode(&SyncMessage::SyncStep1(self.doc.transact().state_vector()))
        }

        fn content(&self) -> String {
            let text = self.doc.get_or_insert_text(CONTENT);
            text.get_string(&self.doc.transact())
        }

        /// 人間が打ったことにして、その更新のメッセージを返す。
        fn type_at(&self, index: u32, chunk: &str) -> Vec<u8> {
            let text = self.doc.get_or_insert_text(CONTENT);
            let before = self.doc.transact().state_vector();
            text.insert(&mut self.doc.transact_mut(), index, chunk);
            let update = self.doc.transact().encode_diff_v1(&before);
            encode(&SyncMessage::Update(update))
        }
    }

    fn open(content: &str) -> (tempfile::TempDir, Registry, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        fs::write(&path, content).unwrap();
        (dir, Registry::new(), path)
    }

    /// `content` の文書をウィンドウ `doc-1` で開いてつなぎ、最初の同期を済ませる。
    fn synced(content: &str) -> (tempfile::TempDir, Registry, DocumentWindows, FakeWindow) {
        let (dir, registry, path) = open(content);
        let windows = DocumentWindows::new();
        let opened = windows.open(&registry, &path).unwrap();
        assert_eq!(opened.label, "doc-1");
        let window = FakeWindow::new();
        windows.connect("doc-1", window.sender()).unwrap();
        windows.receive("doc-1", &window.step1()).unwrap();
        for reply in window.apply(window.take()) {
            windows.receive("doc-1", &reply).unwrap();
        }
        (dir, registry, windows, window)
    }

    fn agent_insert(document: &Document, at: usize, text: &str) {
        let edit = crate::edit::Edit {
            start: at,
            end: at,
            insert: text.to_owned(),
            lead: 0,
        };
        document.lock().apply_agent_edit(
            document.path().as_deref(),
            "edit-1".into(),
            Editor {
                session_id: None,
                name: "agent".into(),
                color: "#2563eb",
            },
            EditTool::InsertText,
            &edit,
        );
    }

    #[test]
    fn sync_step1_is_answered_with_step2_and_own_step1() {
        let (_dir, registry, path) = open("一\n😀二\n");
        let windows = DocumentWindows::new();
        windows.open(&registry, &path).unwrap();
        let window = FakeWindow::new();
        windows.connect("doc-1", window.sender()).unwrap();

        windows.receive("doc-1", &window.step1()).unwrap();

        let messages = window.take();
        assert!(matches!(
            messages.as_slice(),
            [SyncMessage::SyncStep2(_), SyncMessage::SyncStep1(_)]
        ));
        assert!(window.apply(messages).len() == 1);
        assert_eq!(window.content(), "一\n😀二\n");
    }

    #[test]
    fn window_updates_enter_the_document_and_are_not_echoed() {
        let (_dir, registry, windows, window) = synced("あ😀い\n");
        let document = registry.list().remove(0);

        // 「😀」の後ろ（UTF-16 で 3）。
        windows
            .receive("doc-1", &window.type_at(3, "人間"))
            .unwrap();

        assert_eq!(document.content(), "あ😀人間い\n");
        assert!(window.take().is_empty(), "送ってきた更新は送り返さない");
    }

    #[test]
    fn agent_edits_are_sent_to_the_window_when_the_transaction_ends() {
        let (_dir, registry, _windows, window) = synced("一\n二\n");
        let document = registry.list().remove(0);

        agent_insert(&document, 0, "前\n");

        // ツールの結果を返す前（apply_agent_edit が戻った時点）に、もう届いている。
        let messages = window.take();
        assert!(matches!(messages.as_slice(), [SyncMessage::Update(_)]));
        window.apply(messages);
        assert_eq!(window.content(), "前\n一\n二\n");
    }

    #[test]
    fn concurrent_human_and_agent_edits_converge() {
        let (_dir, registry, windows, window) = synced("abcdef\n");
        let document = registry.list().remove(0);

        // 人間が abc と def の間に 123 を打つのと同時に、エージェントが末尾に挿入する。
        let human = window.type_at(3, "123");
        agent_insert(&document, 7, "エージェント\n");
        windows.receive("doc-1", &human).unwrap();
        window.apply(window.take());

        assert_eq!(document.content(), "abc123def\nエージェント\n");
        assert_eq!(window.content(), document.content());
    }

    #[test]
    fn malformed_message_does_not_change_the_document_and_requests_sync() {
        let (_dir, registry, windows, window) = synced("本文\n");
        let document = registry.list().remove(0);
        let mut truncated = window.type_at(0, "途中");
        truncated.truncate(truncated.len() - 2);

        for bad in [vec![9, 1, 0], vec![2, 3, 1, 2, 3], truncated, vec![]] {
            let error = windows.receive("doc-1", &bad).unwrap_err();
            assert!(matches!(error, SyncError::Malformed(_)), "{error:?}");
        }

        assert_eq!(document.content(), "本文\n");
        let messages = window.take();
        assert_eq!(messages.len(), 4);
        assert!(
            messages
                .iter()
                .all(|m| matches!(m, SyncMessage::SyncStep1(_)))
        );
        // 送り直しを受けた画面の返事で、捨てた分（途中）が正本に入る。
        for reply in window.apply(messages) {
            windows.receive("doc-1", &reply).unwrap();
        }
        assert_eq!(document.content(), "途中本文\n");
        assert_eq!(window.content(), document.content());
    }

    #[test]
    fn update_that_cannot_be_integrated_requests_sync() {
        let (_dir, registry, windows, window) = synced("本文\n");
        let document = registry.list().remove(0);
        // ウィンドウの client の clock 0 の item は文字列「x」。
        windows.receive("doc-1", &window.type_at(0, "x")).unwrap();
        assert_eq!(document.content(), "x本文\n");

        // 同じ client で、clock 0 を入れ子の型（map の値の Text）にし、その中に clock 1 を入れた文書を作る。
        // clock 1 だけを取り出すと、親の ID が正本では文字列の item（clock 0）を指す更新になる。
        let client = window.doc.client_id();
        let other = Doc::with_options(Options {
            client_id: client,
            offset_kind: OffsetKind::Utf16,
            ..Options::default()
        });
        let map = other.get_or_insert_map("m");
        let nested = map.insert(&mut other.transact_mut(), "k", yrs::TextPrelim::new(""));
        nested.insert(&mut other.transact_mut(), 0, "y");
        let mut sv = StateVector::default();
        sv.set_max(client, 1);
        let bad = encode(&SyncMessage::Update(other.transact().encode_diff_v1(&sv)));
        assert!(decode(&bad).is_ok(), "デコードはできる");

        let error = windows.receive("doc-1", &bad).unwrap_err();
        assert!(matches!(error, SyncError::Malformed(_)), "{error:?}");

        let messages = window.take();
        assert!(
            matches!(messages.as_slice(), [SyncMessage::SyncStep1(_)]),
            "SyncStep1 を送り直す: {messages:?}"
        );
        for reply in window.apply(messages) {
            windows.receive("doc-1", &reply).unwrap();
        }
        assert_eq!(document.content(), "x本文\n");
        assert_eq!(window.content(), document.content());

        // そのあとの人間とエージェントの編集も両方に入る。
        windows.receive("doc-1", &window.type_at(1, "人")).unwrap();
        agent_insert(&document, 0, "エ");
        window.apply(window.take());
        assert_eq!(document.content(), "エx人本文\n");
        assert_eq!(window.content(), document.content());
    }

    #[test]
    fn trailing_bytes_are_malformed() {
        let mut bytes = encode(&SyncMessage::SyncStep1(StateVector::default()));
        assert!(decode(&bytes).is_ok());
        bytes.push(0);
        assert!(decode(&bytes).is_err());
    }

    #[test]
    fn updates_missed_while_disconnected_arrive_after_reconnecting() {
        let (_dir, registry, windows, window) = synced("本文\n");
        let document = registry.list().remove(0);

        // 送れなかった人間の変更と、その間のエージェントの編集。
        let _lost = window.type_at(0, "あいう");
        agent_insert(&document, 0, "エ");
        window.take();

        // つなぎ直す: 窓口を作り直し、SyncStep1 から。
        windows.connect("doc-1", window.sender()).unwrap();
        windows.receive("doc-1", &window.step1()).unwrap();
        for reply in window.apply(window.take()) {
            windows.receive("doc-1", &reply).unwrap();
        }

        assert!(document.content().contains("あいう"));
        assert!(document.content().contains('エ'));
        assert_eq!(window.content(), document.content());
        // 作り直したあとも、更新は 1 回ずつだけ届く。
        agent_insert(&document, 0, "後");
        assert_eq!(window.take().len(), 1);
    }

    #[test]
    fn dropping_the_connection_stops_forwarding() {
        let (_dir, registry, windows, window) = synced("本文\n");
        let document = registry.list().remove(0);

        assert!(windows.close(&registry, "doc-1").is_some());
        agent_insert(&document, 0, "後");

        assert!(window.take().is_empty());
        assert!(registry.list().is_empty());
        assert_eq!(
            windows.receive("doc-1", &window.step1()),
            Err(SyncError::UnknownWindow("doc-1".into()))
        );
    }

    #[test]
    fn opening_the_same_file_returns_the_same_window() {
        let (dir, registry, path) = open("a");
        let other = dir.path().join("b.md");
        fs::write(&other, "b").unwrap();
        let windows = DocumentWindows::new();

        let first = windows.open(&registry, &path).unwrap();
        let again = windows.open(&registry, dir.path().join("./a.md")).unwrap();
        let second = windows.open(&registry, &other).unwrap();

        assert!(first.new);
        assert!(!again.new);
        assert_eq!(again.label, "doc-1");
        assert_eq!(second.label, "doc-2");
        assert!(Arc::ptr_eq(
            &windows.document("doc-1").unwrap(),
            &first.document
        ));
        assert_eq!(
            windows.receive("doc-2", &[0, 0]),
            Err(SyncError::NotConnected("doc-2".into()))
        );
    }

    #[test]
    fn id_of_finds_the_document_id_until_closed() {
        let (_dir, registry, path) = open("a");
        let windows = DocumentWindows::new();
        let opened = windows.open(&registry, &path).unwrap();
        assert_eq!(windows.id_of(&opened.document).as_deref(), Some("doc-1"));

        windows.close(&registry, &opened.label);
        assert_eq!(windows.id_of(&opened.document), None);
    }

    #[test]
    fn is_empty_after_closing_every_window() {
        let (_dir, registry, path) = open("a");
        let windows = DocumentWindows::new();
        assert!(windows.is_empty());

        let opened = windows.open(&registry, &path).unwrap();
        assert!(!windows.is_empty());

        windows.close(&registry, &opened.label);
        assert!(windows.is_empty());
    }

    /// 名称未設定の文書を開き、`content` を打ったことにする。
    fn untitled_with(
        windows: &DocumentWindows,
        registry: &Registry,
        content: &str,
    ) -> OpenedWindow {
        let opened = windows.open_untitled(registry);
        let state = opened.document.lock();
        let text = state.doc().get_or_insert_text(CONTENT);
        text.insert(&mut state.doc().transact_mut(), 0, content);
        drop(state);
        opened
    }

    #[test]
    fn open_untitled_for_agent_prepares_the_document_and_refuses_while_quitting() {
        let registry = Registry::new();
        let windows = DocumentWindows::new();

        let refused =
            windows.open_untitled_for_agent(&registry, true, |_| panic!("終了の途中は開かない"));
        let opened = windows
            .open_untitled_for_agent(&registry, false, |document| {
                let state = document.lock();
                let text = state.doc().get_or_insert_text(CONTENT);
                text.insert(&mut state.doc().transact_mut(), 0, "下書き");
            })
            .unwrap();

        assert_eq!(refused.err(), Some(UntitledUnavailable::Quitting));
        assert_eq!(registry.list().len(), 1);
        assert_eq!(
            opened.document.id(),
            "doc-1",
            "断ったときは文書の ID を振らない"
        );
        assert_eq!(opened.document.name(), "名称未設定");
        assert_eq!(opened.document.lock().content(), "下書き");
        assert_eq!(
            windows.save_status(&opened.label).map(|s| s.dirty),
            Some(true)
        );
    }

    #[test]
    fn open_untitled_makes_no_file_and_names_with_the_smallest_unused_number() {
        let dir = tempfile::tempdir().unwrap();
        let registry = Registry::new();
        let windows = DocumentWindows::new();

        let first = windows.open_untitled(&registry);
        let second = windows.open_untitled(&registry);
        let third = windows.open_untitled(&registry);

        assert!(first.new);
        assert_eq!(first.document.name(), "名称未設定");
        assert_eq!(second.document.name(), "名称未設定 2");
        assert_eq!(third.document.name(), "名称未設定 3");
        assert_eq!(first.document.path(), None);
        assert!(first.document.is_untitled());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        {
            let state = first.document.lock();
            assert_eq!(state.content(), "");
            assert_eq!(state.last_written(), "");
            assert!(!state.bom());
            assert_eq!(state.charset(), Charset::UTF_8);
            assert_eq!(state.line_ending(), crate::document::LineEnding::Lf);
        }
        assert_eq!(
            windows.save_status(&first.label).map(|s| s.dirty),
            Some(false)
        );

        // 閉じた番号は空き、次に使う。ほかの文書の名前は変えない。
        windows.close(&registry, &first.label);
        assert_eq!(
            windows.open_untitled(&registry).document.name(),
            "名称未設定"
        );
        assert_eq!(
            windows.open_untitled(&registry).document.name(),
            "名称未設定 4"
        );
        assert_eq!(second.document.name(), "名称未設定 2");
    }

    #[test]
    fn save_untitled_writes_lf_utf8_and_keeps_the_document_id() {
        let dir = tempfile::tempdir().unwrap();
        let registry = Registry::new();
        let windows = DocumentWindows::new();
        let opened = untitled_with(&windows, &registry, "一行目\nあ");
        assert_eq!(
            windows.save_status(&opened.label).map(|s| s.dirty),
            Some(true)
        );

        windows
            .save_untitled(&registry, &opened.label, dir.path().join("new"))
            .unwrap();

        let path = fs::canonicalize(dir.path().join("new.md")).unwrap();
        assert_eq!(fs::read(&path).unwrap(), "一行目\nあ".as_bytes());
        assert_eq!(opened.document.path(), Some(path.clone()));
        assert_eq!(opened.document.name(), "new.md");
        assert_eq!(opened.document.id(), opened.label);
        assert_eq!(
            windows.save_status(&opened.label).map(|s| s.dirty),
            Some(false)
        );
        assert!(registry.find(&path).is_some());
        // 名前は空き、次の名称未設定の文書が使う。
        assert_eq!(
            windows.open_untitled(&registry).document.name(),
            "名称未設定"
        );
        // そのあとはファイルのある文書と同じに保存する。
        windows.save(&opened.label).unwrap();
        assert_eq!(fs::read(&path).unwrap(), "一行目\nあ".as_bytes());
    }

    #[test]
    fn save_untitled_does_not_write_when_the_name_cannot_be_used() {
        let dir = tempfile::tempdir().unwrap();
        let registry = Registry::new();
        let windows = DocumentWindows::new();
        let open_path = dir.path().join("a.md");
        fs::write(&open_path, "開いている\n").unwrap();
        windows.open(&registry, &open_path).unwrap();
        fs::write(dir.path().join("memo.md"), "残す\n").unwrap();
        let opened = untitled_with(&windows, &registry, "x");

        let exists = windows
            .save_untitled(&registry, &opened.label, dir.path().join("memo"))
            .unwrap_err();
        assert_eq!(exists.first_save_notice().body, "memo.md は既にあります");
        let open = windows
            .save_untitled(&registry, &opened.label, &open_path)
            .unwrap_err();
        assert_eq!(open.first_save_notice().body, "すでに開いている文書です");

        assert_eq!(
            fs::read_to_string(dir.path().join("memo.md")).unwrap(),
            "残す\n"
        );
        assert_eq!(fs::read_to_string(&open_path).unwrap(), "開いている\n");
        assert!(!dir.path().join("memo").exists());
        assert!(opened.document.is_untitled());
        assert_eq!(opened.document.name(), "名称未設定");
        let status = windows.save_status(&opened.label).unwrap();
        assert!(status.dirty);
        assert_eq!(status.error, None);
    }

    #[test]
    fn save_untitled_replaces_a_file_that_is_not_open() {
        let dir = tempfile::tempdir().unwrap();
        let registry = Registry::new();
        let windows = DocumentWindows::new();
        let b = dir.path().join("b.md");
        fs::write(&b, "古い\n").unwrap();
        let opened = untitled_with(&windows, &registry, "新しい内容");

        windows.save_untitled(&registry, &opened.label, &b).unwrap();

        assert_eq!(fs::read_to_string(&b).unwrap(), "新しい内容");
        assert_eq!(opened.document.name(), "b.md");
    }

    #[test]
    fn untitled_documents_are_not_saved_renamed_moved_or_duplicated() {
        let dir = tempfile::tempdir().unwrap();
        let registry = Registry::new();
        let windows = DocumentWindows::new();
        let opened = untitled_with(&windows, &registry, "x");

        assert!(windows.save(&opened.label).is_err());
        assert_eq!(
            windows.rename(&registry, &opened.label, "b.md").unwrap(),
            Relocation::Unchanged
        );
        assert_eq!(
            windows
                .move_to(&registry, &opened.label, dir.path())
                .unwrap(),
            Relocation::Unchanged
        );
        assert!(
            windows
                .duplicate(&registry, &opened.label, dir.path().join("c.md"))
                .unwrap()
                .is_none()
        );
        assert!(matches!(
            windows.revert(&opened.label),
            Err(RevertError::Closed)
        ));
        assert!(matches!(
            windows.reopen(&opened.label, Charset::UTF_8),
            Err(ReopenError::Closed)
        ));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        assert!(opened.document.is_untitled());
        assert_eq!(windows.save_status(&opened.label).unwrap().error, None);
    }

    #[test]
    fn labels_are_in_the_order_the_windows_were_opened() {
        let (dir, registry, _) = open("a");
        let windows = DocumentWindows::new();
        for n in 0..11 {
            let path = dir.path().join(format!("{n}.md"));
            fs::write(&path, "").unwrap();
            windows.open(&registry, &path).unwrap();
        }
        windows.close(&registry, "doc-3");

        let labels = windows.labels();

        assert_eq!(labels.len(), 10);
        assert_eq!(labels.first().map(String::as_str), Some("doc-1"));
        assert_eq!(labels.last().map(String::as_str), Some("doc-11"));
        assert!(!labels.contains(&"doc-3".to_owned()));
    }

    #[test]
    fn typed_text_is_unsaved_until_saved_and_closing_does_not_write() {
        let (_dir, registry, windows, window) = synced("本文\n");
        let path = registry.list()[0].path().unwrap();

        windows
            .receive("doc-1", &window.type_at(0, "人間"))
            .unwrap();
        assert_eq!(windows.save_status("doc-1").map(|s| s.dirty), Some(true));
        windows.write_for_close("doc-1").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "人間本文\n");
        assert_eq!(windows.save_status("doc-1").map(|s| s.dirty), Some(false));

        windows.receive("doc-1", &window.type_at(0, "!")).unwrap();
        let closed = windows.close(&registry, "doc-1");

        assert!(closed.is_some());
        assert_eq!(fs::read_to_string(&path).unwrap(), "人間本文\n");
        assert!(registry.list().is_empty());
        assert!(windows.save_status("doc-1").is_none());
        assert!(windows.write_for_close("doc-1").is_ok());
    }

    #[test]
    fn unsent_changes_keep_the_dirty_mark() {
        let (_dir, _registry, windows, _window) = synced("本文\n");

        windows.set_unsent("doc-1", true);
        assert_eq!(windows.save_status("doc-1").map(|s| s.dirty), Some(true));
        windows.set_unsent("doc-1", false);
        assert_eq!(windows.save_status("doc-1").map(|s| s.dirty), Some(false));
    }

    #[test]
    fn save_as_moves_the_document_and_reports_the_new_name() {
        let got = Arc::new(Mutex::new(Vec::new()));
        let windows = DocumentWindows::with_save_status_listener(Arc::new({
            let got = Arc::clone(&got);
            move |_: &str, name: &str, _: &SaveStatus| got.lock().unwrap().push(name.to_owned())
        }));
        let (dir, registry, path) = open("本文\n");
        windows.open(&registry, &path).unwrap();
        fs::remove_file(&path).unwrap();
        windows.check_file("doc-1");

        windows
            .save_as(&registry, "doc-1", dir.path().join("b"))
            .unwrap();

        let b = fs::canonicalize(dir.path().join("b.md")).unwrap();
        assert_eq!(fs::read_to_string(&b).unwrap(), "本文\n");
        assert_eq!(registry.list()[0].path().unwrap(), b);
        assert!(registry.find(&path).is_none());
        // パスが変わっても文書の ID（ラベル）は変わらない。
        assert_eq!(registry.list()[0].id(), "doc-1");
        assert_eq!(registry.find_by_id("doc-1").unwrap().path().unwrap(), b);
        assert_eq!(got.lock().unwrap().last().map(String::as_str), Some("b.md"));
        assert!(!windows.save_status("doc-1").unwrap().missing);
        // 閉じたら、新しいパスの文書が登録簿から外れる。
        windows.close(&registry, "doc-1");
        assert!(registry.list().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn save_as_a_symlink_writes_to_its_target_and_keeps_the_link() {
        let (dir, registry, path) = open("本文\n");
        let real = dir.path().join("real.md");
        fs::write(&real, "前\n").unwrap();
        let link = dir.path().join("link.md");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let windows = DocumentWindows::new();
        windows.open(&registry, &path).unwrap();
        fs::remove_file(&path).unwrap();
        windows.check_file("doc-1");

        windows.save_as(&registry, "doc-1", &link).unwrap();

        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read_link(&link).unwrap(), real);
        assert_eq!(fs::read_to_string(&real).unwrap(), "本文\n");
        let resolved = fs::canonicalize(&real).unwrap();
        assert_eq!(windows.document("doc-1").unwrap().path().unwrap(), resolved);
        assert!(!windows.save_status("doc-1").unwrap().missing);
    }

    #[test]
    fn save_as_an_open_document_does_nothing() {
        let (dir, registry, path) = open("a\n");
        let other = dir.path().join("b.md");
        fs::write(&other, "b\n").unwrap();
        let windows = DocumentWindows::new();
        windows.open(&registry, &path).unwrap();
        windows.open(&registry, &other).unwrap();
        let before = windows.document("doc-1").unwrap().path();
        fs::remove_file(&path).unwrap();
        windows.check_file("doc-1");

        let error = windows.save_as(&registry, "doc-1", &other).unwrap_err();

        assert!(matches!(error, SaveAsError::AlreadyOpen { .. }));
        assert_eq!(fs::read_to_string(&other).unwrap(), "b\n");
        assert_eq!(windows.document("doc-1").unwrap().path(), before);
        assert!(windows.save_status("doc-1").unwrap().missing);
    }

    #[test]
    fn save_as_follows_the_rules_of_creating() {
        let (dir, registry, path) = open("a\n");
        fs::write(dir.path().join("memo.md"), "memo\n").unwrap();
        let windows = DocumentWindows::new();
        windows.open(&registry, &path).unwrap();
        fs::remove_file(&path).unwrap();
        windows.check_file("doc-1");

        let exists = windows
            .save_as(&registry, "doc-1", dir.path().join("memo"))
            .unwrap_err();

        assert!(matches!(
            exists,
            SaveAsError::Create(CreateError::Exists { .. })
        ));
        assert_eq!(
            fs::read_to_string(dir.path().join("memo.md")).unwrap(),
            "memo\n"
        );
        // 元のパスを決めたら、元の場所に保存と同じ。
        windows.save_as(&registry, "doc-1", &path).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "a\n");
        assert!(!windows.save_status("doc-1").unwrap().missing);
    }

    #[test]
    fn save_as_the_current_path_checks_for_overwriting_like_save() {
        let (_dir, registry, path) = open("a\n");
        let windows = DocumentWindows::new().without_watching();
        windows.open(&registry, &path).unwrap();
        let document = windows.document("doc-1").unwrap();
        {
            let state = document.lock();
            let text = state.doc().get_or_insert_text(CONTENT);
            text.insert(&mut state.doc().transact_mut(), 2, "mine\n");
        }
        fs::write(&path, "theirs\n").unwrap();

        let saved = windows.save_as(&registry, "doc-1", &path).unwrap();

        assert_eq!(saved, Saved::NeedsConfirmation);
        assert_eq!(fs::read_to_string(&path).unwrap(), "theirs\n");
    }

    #[test]
    fn save_as_without_an_extension_adds_md_only_when_the_current_name_has_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Makefile");
        fs::write(&path, "all:\n").unwrap();
        let registry = Registry::new();
        let windows = DocumentWindows::new().without_watching();
        windows.open(&registry, &path).unwrap();

        windows
            .save_as(&registry, "doc-1", dir.path().join("Makefile2"))
            .unwrap();

        let saved = fs::canonicalize(dir.path().join("Makefile2")).unwrap();
        assert_eq!(windows.document("doc-1").unwrap().path().unwrap(), saved);
        assert!(!dir.path().join("Makefile2.md").exists());
    }

    #[test]
    fn duplicate_writes_a_new_document_and_leaves_the_original_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        // Shift_JIS ではなく、BOM 付き・CRLF で書いた文書。
        fs::write(&path, b"\xEF\xBB\xBF\xE4\xB8\x80\r\n").unwrap();
        let registry = Registry::new();
        let windows = DocumentWindows::new().without_watching();
        windows.open(&registry, &path).unwrap();
        let document = windows.document("doc-1").unwrap();
        {
            let state = document.lock();
            let text = state.doc().get_or_insert_text(CONTENT);
            let end = text.len(&state.doc().transact());
            text.insert(&mut state.doc().transact_mut(), end, "追記");
        }

        let copy = dir.path().join("a のコピー.md");
        let opened = windows
            .duplicate(&registry, "doc-1", &copy)
            .unwrap()
            .unwrap();

        assert_ne!(opened.label, "doc-1");
        assert!(opened.new);
        assert_eq!(fs::read(&copy).unwrap(), "\u{FEFF}一\r\n追記".as_bytes());
        assert_eq!(opened.document.content(), "一\n追記");
        assert_eq!(
            opened.document.path().unwrap(),
            fs::canonicalize(&copy).unwrap()
        );
        let status = windows.save_status(&opened.label).unwrap();
        assert!(!status.dirty);
        assert!(status.bom);
        // 元の文書は変わらない。
        assert!(windows.save_status("doc-1").unwrap().dirty);
        assert_eq!(fs::read(&path).unwrap(), b"\xEF\xBB\xBF\xE4\xB8\x80\r\n");
        assert_eq!(document.path().unwrap(), fs::canonicalize(&path).unwrap());
        assert_eq!(registry.list().len(), 2);
    }

    #[test]
    fn duplicate_to_an_open_document_or_an_existing_md_does_nothing() {
        let (dir, registry, path) = open("a\n");
        let other = dir.path().join("b.md");
        fs::write(&other, "b\n").unwrap();
        fs::write(dir.path().join("memo.md"), "memo\n").unwrap();
        let windows = DocumentWindows::new().without_watching();
        windows.open(&registry, &path).unwrap();
        windows.open(&registry, &other).unwrap();

        for chosen in [other.clone(), path.clone()] {
            let error = windows.duplicate(&registry, "doc-1", &chosen).unwrap_err();
            assert!(matches!(error, DuplicateError::AlreadyOpen { .. }));
        }
        let exists = windows
            .duplicate(&registry, "doc-1", dir.path().join("memo"))
            .unwrap_err();
        assert!(matches!(
            exists,
            DuplicateError::Create(CreateError::Exists { .. })
        ));
        assert_eq!(fs::read_to_string(&other).unwrap(), "b\n");
        assert_eq!(
            fs::read_to_string(dir.path().join("memo.md")).unwrap(),
            "memo\n"
        );
        assert_eq!(registry.list().len(), 2);
    }

    #[test]
    fn duplicate_that_cannot_be_written_opens_nothing() {
        let (dir, registry, path) = open("a\n");
        let windows = DocumentWindows::new().without_watching();
        windows.open(&registry, &path).unwrap();

        let error = windows
            .duplicate(&registry, "doc-1", dir.path().join("none/b.md"))
            .unwrap_err();

        assert!(matches!(error, DuplicateError::Save(_)));
        assert_eq!(registry.list().len(), 1);
        assert_eq!(windows.save_status("doc-1").unwrap().error, None);
    }

    #[test]
    fn imported_listener_receives_the_label() {
        let got = Arc::new(Mutex::new(Vec::new()));
        let windows = DocumentWindows::new().with_imported_listener(Arc::new({
            let got = Arc::clone(&got);
            move |label: &str| got.lock().unwrap().push(label.to_owned())
        }));
        let (_dir, registry, path) = open("a\n");
        windows.open(&registry, &path).unwrap();
        fs::write(&path, "b\n").unwrap();

        assert_eq!(windows.check_file("doc-1"), Some(Checked::Imported));
        assert_eq!(windows.check_file("doc-1"), Some(Checked::Unchanged));

        assert_eq!(*got.lock().unwrap(), ["doc-1"]);
        assert_eq!(registry.list()[0].content(), "b\n");
    }

    #[test]
    fn save_all_writes_unsaved_documents_and_continues_past_skipped_ones() {
        let dir = tempfile::tempdir().unwrap();
        let registry = Registry::new();
        let windows = DocumentWindows::new().without_watching();
        let paths: Vec<PathBuf> = ["a.md", "b.md", "c.md"]
            .iter()
            .map(|name| {
                let path = dir.path().join(name);
                fs::write(&path, "本文\n").unwrap();
                windows.open(&registry, &path).unwrap();
                path
            })
            .collect();
        let documents: Vec<String> = windows.labels();
        // doc-1 は外で変わり、doc-2 は変更なし、doc-3 は編集した。
        agent_insert(&windows.document("doc-1").unwrap(), 0, "前");
        agent_insert(&windows.document("doc-3").unwrap(), 0, "前");
        fs::write(&paths[0], "外\n").unwrap();
        let unchanged = fs::metadata(&paths[1]).unwrap().modified().unwrap();

        let saved = windows.save_all(&[documents.clone(), vec!["doc-9".to_owned()]].concat());

        assert_eq!(
            saved,
            [
                ("doc-1".to_owned(), SavedUnsaved::ExternalChange),
                ("doc-2".to_owned(), SavedUnsaved::NotUnsaved),
                ("doc-3".to_owned(), SavedUnsaved::Written),
            ]
        );
        assert_eq!(fs::read_to_string(&paths[0]).unwrap(), "外\n");
        assert_eq!(
            fs::metadata(&paths[1]).unwrap().modified().unwrap(),
            unchanged
        );
        assert_eq!(fs::read_to_string(&paths[2]).unwrap(), "前本文\n");
        assert!(windows.save_status("doc-1").unwrap().external_change);
        assert!(!windows.save_status("doc-3").unwrap().dirty);
    }

    #[test]
    fn save_status_listener_receives_label_and_name() {
        let got = Arc::new(Mutex::new(Vec::new()));
        let windows = DocumentWindows::with_save_status_listener(Arc::new({
            let got = Arc::clone(&got);
            move |label: &str, name: &str, status: &SaveStatus| {
                got.lock()
                    .unwrap()
                    .push((label.to_owned(), name.to_owned(), status.dirty))
            }
        }));
        let (_dir, registry, path) = open("本文\n");
        windows.open(&registry, &path).unwrap();
        let window = FakeWindow::new();
        windows.connect("doc-1", window.sender()).unwrap();
        assert!(windows.is_connected("doc-1"));

        agent_insert(&registry.list()[0], 0, "前");
        windows.save("doc-1").unwrap();

        assert_eq!(
            *got.lock().unwrap(),
            [
                ("doc-1".to_owned(), "a.md".to_owned(), true),
                ("doc-1".to_owned(), "a.md".to_owned(), false)
            ]
        );
    }

    /// Yjs と yrs の更新の互換（`docs/design/concept.md` 8 章「Yjs と yrs の違い」）。
    /// yrs が作った更新を `tests/fixtures/yjs-compat/` に書き、画面の単体テスト（`src/document/compat.test.ts`）が
    /// Yjs に入れて確かめる。逆向きに、画面の単体テストが書いた Yjs の更新をここで yrs に入れる。
    /// 書き直すときは `WITH_EDITOR_UPDATE_FIXTURES=1` を付けて両方のテストを流す。
    mod compat {
        use super::*;

        const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/yjs-compat");
        /// 共通の初めの内容（yrs の client 1 が書く）。
        const BASE: &str = "あ😀い\n";
        /// yrs が「😀」の後ろ（UTF-16 で 3）に「Rust」を入れたあと。
        const YRS_EDITED: &str = "あ😀Rustい\n";
        /// Yjs が「あ」の後ろ（UTF-16 で 1）に「JS」を入れたあと（`compat.test.ts`）。
        const YJS_EDITED: &str = "あJS😀い\n";
        /// 両方の編集を入れたあと。
        const MERGED: &str = "あJS😀Rustい\n";

        fn new_doc(client_id: u64) -> Doc {
            Doc::with_options(Options {
                client_id: yrs::block::ClientID::new(client_id),
                offset_kind: OffsetKind::Utf16,
                ..Options::default()
            })
        }

        fn content(doc: &Doc) -> String {
            let text = doc.get_or_insert_text(CONTENT);
            text.get_string(&doc.transact())
        }

        fn apply(doc: &Doc, update: &[u8]) {
            let mut txn = doc.transact_mut();
            txn.apply_update(Update::decode_v1(update).unwrap())
                .unwrap();
        }

        /// `name` の中身が `bytes` と同じことを確かめる。書き直すときは書く。
        fn check_fixture(name: &str, bytes: &[u8]) {
            let path = Path::new(DIR).join(name);
            if std::env::var_os("WITH_EDITOR_UPDATE_FIXTURES").is_some() {
                fs::create_dir_all(DIR).unwrap();
                fs::write(&path, bytes).unwrap();
            }
            let stored =
                fs::read(&path).unwrap_or_else(|e| panic!("{} を読めない: {e}", path.display()));
            assert_eq!(stored, bytes, "{name} が yrs の作る更新と違う");
        }

        fn read_fixture(name: &str) -> Vec<u8> {
            let path = Path::new(DIR).join(name);
            fs::read(&path).unwrap_or_else(|e| panic!("{} を読めない: {e}", path.display()))
        }

        #[test]
        fn yrs_updates_are_written_for_yjs() {
            let doc = new_doc(1);
            let text = doc.get_or_insert_text(CONTENT);
            text.insert(&mut doc.transact_mut(), 0, BASE);
            let base = doc.transact().encode_diff_v1(&StateVector::default());
            let before = doc.transact().state_vector();
            text.insert(&mut doc.transact_mut(), 3, "Rust");
            let edit = doc.transact().encode_diff_v1(&before);

            assert_eq!(content(&doc), YRS_EDITED);
            check_fixture("yrs-base.bin", &base);
            check_fixture("yrs-edit.bin", &edit);
        }

        #[test]
        fn yjs_updates_converge_with_yrs_edits() {
            let doc = new_doc(3);
            apply(&doc, &read_fixture("yrs-base.bin"));
            apply(&doc, &read_fixture("yjs-edit.bin"));
            assert_eq!(content(&doc), YJS_EDITED);

            apply(&doc, &read_fixture("yrs-edit.bin"));
            assert_eq!(content(&doc), MERGED);

            // 逆の順で入れても同じになる。
            let other = new_doc(4);
            apply(&other, &read_fixture("yrs-base.bin"));
            apply(&other, &read_fixture("yrs-edit.bin"));
            apply(&other, &read_fixture("yjs-edit.bin"));
            assert_eq!(content(&other), MERGED);
        }
    }
}
