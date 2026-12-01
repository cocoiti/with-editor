//! 開いている文書の正本と、その登録簿。
//!
//! 文書の内容の正本は yrs の `Doc` の `Y.Text`（名前は [`CONTENT`]。画面の Yjs と同じ名前）に置く
//! （`docs/adr/2026-11-30-crdt-yjs-yrs.md`）。エージェントが扱えるのは、ここに登録した（アプリで開いている）
//! 文書だけ（`docs/adr/2026-11-30-distribute-to-others-unsigned.md`）。

use crate::i18n::{Language, lookup, tf};
use std::{
    fmt, fs, io,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, RwLock},
    time::SystemTime,
};

use tokio::sync::broadcast;
use yrs::{
    Assoc, Doc, GetString, IndexedSequence, OffsetKind, Options, StickyIndex, Text, TextRef,
    Transact, TransactionMut,
};

use crate::{
    agent_edits::{AgentEdit, EditIds, EditTool, Editor},
    comments::CommentStore,
    edit::Edit,
    merge,
    recovery::Backup,
    save::Copied,
    table::Change,
    text::{self, Charset, Decoded, MixedLineEndings, NotText},
    versions::{Conflict, VersionLog, Versions},
};

/// 文書の内容を入れる `Y.Text` の名前。画面の Yjs と同じ名前にする。
pub const CONTENT: &str = "content";

/// 外部の変更（`docs/spec/files.md` の「外部の変更」）を正本に入れるトランザクションの出どころ。
/// 画面では本体からの更新として入る（人間の取り消しで戻らない）。未保存の変更がない文書への取り込みは、アプリの外の
/// 編集として記録する（`docs/spec/agent-edits.md` の「アプリの外の編集」）。
pub const EXTERNAL_ORIGIN: &str = "external";

/// 購読していて受け取っていないエージェントの編集の通知を、文書ごとに貯めておける数。
const AGENT_EDIT_EVENT_CAPACITY: usize = 256;

/// ファイルの改行コード。文書の中では LF にそろえ、保存のときに戻す。画面へは `"LF"`・`"CRLF"` で渡す
/// （下端の欄の改行コードの要素。`docs/spec/app.md` の「ウィンドウ」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum LineEnding {
    Lf,
    CrLf,
}

/// 文書を開けなかった理由。
#[derive(Debug)]
pub enum OpenError {
    /// ファイルを読めない（ない・権限がないなど）。
    Io { path: PathBuf, source: io::Error },
    /// 中身がバイナリ（`docs/spec/files.md` の「バイナリの判定」）。
    Binary { path: PathBuf },
    /// バイナリでなく、推測した文字コードで正しく読めない（`docs/spec/files.md` の「推測」の 5）。
    Undetermined { path: PathBuf },
}

impl OpenError {
    /// テキストとして読めなかった理由 `reason` から作る。
    fn not_text(path: &Path, reason: NotText) -> Self {
        let path = path.to_owned();
        match reason {
            NotText::Binary => Self::Binary { path },
            NotText::Invalid => Self::Undetermined { path },
        }
    }
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => f.write_str(&tf(
                "files.open.unreadable",
                &[("path", &path.display()), ("reason", source)],
            )),
            Self::Binary { path } => {
                f.write_str(&tf("files.open.notTextPath", &[("path", &path.display())]))
            }
            Self::Undetermined { path } => f.write_str(&tf(
                "files.open.undeterminedPath",
                &[("path", &path.display())],
            )),
        }
    }
}

impl std::error::Error for OpenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Binary { .. } | Self::Undetermined { .. } => None,
        }
    }
}

/// [`Registry::open`] で、新しく開いたか、すでに開いていたか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opened {
    New,
    AlreadyOpen,
}

/// [`Registry::restore`] で控えから開いた文書の状態（`docs/spec/files.md` の「復元」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restored {
    /// ファイルを読んで開き、控えの変更をその上に入れた（ファイルが変わっていなかった・変更が重ならなかった・控えの
    /// 本文と同じ内容だった）。読んだ内容が最後に書いた内容。
    Merged,
    /// 控えの変更とファイルの変更が重なるので、本文を控えの本文に、最後に書いた内容を控えの最後に書いた内容にした
    /// （ファイルを読み直して外部の変更の帯を出す）。文字コード・改行コード・BOM はファイルのもの。
    Overlapping,
    /// ファイルがないので、控えの本文・最後に書いた内容・文字コード・改行コード・BOM で開いた（`ファイルが見つかりません`
    /// の帯を出す）。
    Missing,
    /// そのパスの文書はすでに開いていた。控えは入れていない。
    AlreadyOpen,
}

/// 開いている 1 つの文書。パスは「別名で保存…」（帯の「別の場所に保存」を含む。`docs/spec/files.md` の
/// 「別名で保存と複製」）で変わる。
pub struct Document {
    location: RwLock<Location>,
    /// 文書の ID（`doc-{番号}`）。登録簿が開いたときに振り、パスが変わっても変えない（`docs/spec/mcp.md` の
    /// 「文書の指し方」）。画面と本体のやりとり（[`crate::sync::DocumentWindows`] のラベル）と MCP の `documentId` は
    /// この値を使う。
    id: String,
    state: Mutex<DocumentState>,
}

/// 文書のパス（解決したもの）とファイル名。名称未設定の文書（`docs/spec/files.md` の「新しく作る」）はパスを持たず、
/// 名前の番号（`名称未設定` は 1、`名称未設定 {n}` は n）を持つ。名称未設定の文書の `name` は日本語の名前
/// （エージェントに見せる名前）で、人に見せる名前は [`Document::name`] が表示の言語で作る。
#[derive(Debug, Clone)]
struct Location {
    path: Option<PathBuf>,
    name: String,
    untitled: Option<u32>,
}

impl Location {
    fn new(path: PathBuf) -> Self {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        Self {
            path: Some(path),
            name,
            untitled: None,
        }
    }

    fn untitled(number: u32) -> Self {
        Self {
            path: None,
            name: untitled_name_in(Language::Ja, number),
            untitled: Some(number),
        }
    }
}

/// 番号 `number` の名称未設定の文書の、表示の言語での名前。1 は `名称未設定`、2 以上は `名称未設定 {n}`
/// （TextEdit と同じ。英語は `Untitled`・`Untitled {n}`）。
pub fn untitled_name(number: u32) -> String {
    untitled_name_in(crate::i18n::language(), number)
}

/// 番号 `number` の名称未設定の文書の、`language` での名前。
pub fn untitled_name_in(language: Language, number: u32) -> String {
    let base = lookup(language, "files.untitled");
    if number <= 1 {
        base.to_owned()
    } else {
        format!("{base} {number}")
    }
}

/// 使われている番号 `used` にない最小の番号（1 から）。
fn smallest_unused(used: &[u32]) -> u32 {
    (1..).find(|n| !used.contains(n)).expect("番号は尽きない")
}

/// 文書のロックの中で触る状態。
pub struct DocumentState {
    doc: Doc,
    line_ending: LineEnding,
    /// 文書の文字コード（`docs/spec/files.md` の「文字コード」）。開いたときに決め、文字コードを指定して開き直した
    /// ときだけ変える。
    charset: Charset,
    bom: bool,
    /// 開いたときに読んだファイルの LF と CRLF が混ざっていれば、その数（`docs/spec/files.md` の「混ざっているとき」）。
    /// 保存を始めるときに保存の状態に移す。
    mixed_line_endings: Option<MixedLineEndings>,
    last_written: String,
    agent_edits: Vec<AgentEdit>,
    agent_edit_events: broadcast::Sender<AgentEdit>,
    /// アプリの外の編集の `editId` の通し番号（登録簿のものを共有する）。
    external_edit_ids: EditIds,
    /// 文書の版と、本文の変更の記録（`docs/spec/mcp.md` の「版と重なりの確かめ」）。
    versions: VersionLog,
    /// 本文の範囲に付いたコメントのスレッド（`docs/spec/comments.md`）。本文には入れない。
    comments: CommentStore,
}

impl fmt::Debug for Document {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Document")
            .field("location", &*self.location())
            .finish_non_exhaustive()
    }
}

impl Document {
    /// 登録簿 `registry` に開く文書を作る（文書の ID を振り、アプリの外の編集の通し番号と版を登録簿と共有する）。
    fn new(
        registry: &Registry,
        location: Location,
        content: &str,
        line_ending: LineEnding,
        charset: Charset,
        bom: bool,
        mixed_line_endings: Option<MixedLineEndings>,
    ) -> Self {
        let id = registry.document_ids.next();
        let external_edit_ids = registry.external_edit_ids.clone();
        let versions = registry.versions.clone();
        // Yjs の位置は UTF-16 の単位なので、合わせないと日本語・絵文字で位置がずれる。
        let doc = Doc::with_options(Options {
            offset_kind: OffsetKind::Utf16,
            ..Options::default()
        });
        let text = doc.get_or_insert_text(CONTENT);
        text.insert(&mut doc.transact_mut(), 0, content);
        // 開いたときの内容は変更に数えず、そのあとの変更を記録する。
        let versions = VersionLog::open(versions);
        versions.observe(&text);
        let comments = CommentStore::default();
        comments.observe(&text);
        Self {
            location: RwLock::new(location),
            id,
            state: Mutex::new(DocumentState {
                doc,
                line_ending,
                charset,
                bom,
                mixed_line_endings,
                last_written: content.to_owned(),
                agent_edits: Vec::new(),
                agent_edit_events: broadcast::channel(AGENT_EDIT_EVENT_CAPACITY).0,
                external_edit_ids,
                versions,
                comments,
            }),
        }
    }

    fn location(&self) -> std::sync::RwLockReadGuard<'_, Location> {
        self.location.read().unwrap_or_else(|e| e.into_inner())
    }

    /// 解決したパス（登録簿のパス）。名称未設定の文書（最初の保存の前）は `None`。
    pub fn path(&self) -> Option<PathBuf> {
        self.location().path.clone()
    }

    /// 人に見せるファイル名（ウィンドウのタイトル・タブ・シートなど）。名称未設定の文書は表示の言語の
    /// `名称未設定`・`名称未設定 2`（英語は `Untitled`・`Untitled 2`）などの名前。
    pub fn name(&self) -> String {
        let location = self.location();
        match location.untitled {
            Some(number) => untitled_name(number),
            None => location.name.clone(),
        }
    }

    /// エージェントに見せるファイル名（`list_documents` とチャットのイベントの `name`）。名称未設定の文書は
    /// 表示の言語によらず `名称未設定`・`名称未設定 2` などの日本語の名前（`docs/spec/mcp.md`・`docs/spec/app.md` の
    /// 「言語によって変えないもの」）。
    pub fn agent_name(&self) -> String {
        self.location().name.clone()
    }

    /// 名称未設定の文書（ファイルを持たない文書）か。
    pub fn is_untitled(&self) -> bool {
        self.location().path.is_none()
    }

    /// 名称未設定の文書なら、その名前の番号。
    fn untitled_number(&self) -> Option<u32> {
        self.location().untitled
    }

    /// 文書の ID（`doc-{番号}`）。
    pub fn id(&self) -> &str {
        &self.id
    }

    /// パスが `resolved` か。
    fn is_at(&self, resolved: &Path) -> bool {
        self.location().path.as_deref() == Some(resolved)
    }

    /// 文書のパスを `resolved`（解決したパス）に変える（「別の場所に保存」で書けたとき）。
    pub(crate) fn set_path(&self, resolved: PathBuf) {
        *self.location.write().unwrap_or_else(|e| e.into_inner()) = Location::new(resolved);
    }

    /// 文書のロックを取る。
    pub fn lock(&self) -> MutexGuard<'_, DocumentState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 今の内容（改行は LF）。
    pub fn content(&self) -> String {
        self.lock().content()
    }

    /// この文書にエージェントの編集の記録が足されたことの通知を購読する。購読した後に足された記録だけが届く。
    /// 文書を閉じて `Document` が捨てられると、通知の列も終わる。
    pub fn subscribe_agent_edits(&self) -> broadcast::Receiver<AgentEdit> {
        self.lock().agent_edit_events.subscribe()
    }

    /// 今までの記録（受け取った順）と、この後に足される記録の通知の購読を、間に足された記録を取りこぼさずに取る
    /// （文書のウィンドウが本体につないだとき）。
    pub fn agent_edits_and_subscribe(&self) -> (Vec<AgentEdit>, broadcast::Receiver<AgentEdit>) {
        let state = self.lock();
        (
            state.agent_edits.clone(),
            state.agent_edit_events.subscribe(),
        )
    }
}

impl DocumentState {
    /// 正本の yrs の `Doc`。
    pub fn doc(&self) -> &Doc {
        &self.doc
    }

    /// 今の内容（改行は LF）。
    pub fn content(&self) -> String {
        let text = self.doc.get_or_insert_text(CONTENT);
        text.get_string(&self.doc.transact())
    }

    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    /// 開いたときに読んだファイルの LF と CRLF が混ざっていれば、その数（名称未設定・複製の文書と、ファイルがなかった
    /// 復元では `None`）。
    pub fn mixed_line_endings(&self) -> Option<MixedLineEndings> {
        self.mixed_line_endings
    }

    /// 文書の文字コード。
    pub fn charset(&self) -> Charset {
        self.charset
    }

    /// 保存のときに BOM を付けるか（BOM のある文字コードのときだけ効く）。
    pub fn bom(&self) -> bool {
        self.bom
    }

    /// 最後にファイルに書いた（開いたときは読んだ）内容（改行は LF）。
    pub fn last_written(&self) -> &str {
        &self.last_written
    }

    /// 未保存か（今の内容が最後に書いた内容と違う）。人間の編集とエージェントの編集を分けない。
    pub fn unsaved(&self) -> bool {
        self.content() != self.last_written
    }

    /// ファイルに `content`（改行は LF）を書いたことにする（保存で書けたとき）。
    pub(crate) fn set_last_written(&mut self, content: String) {
        self.last_written = content;
    }

    /// 文書の文字コード・BOM の有無・改行コードを変える（文字コードを指定して開き直したとき）。
    pub(crate) fn set_encoding(&mut self, charset: Charset, bom: bool, line_ending: LineEnding) {
        self.charset = charset;
        self.bom = bom;
        self.line_ending = line_ending;
    }

    /// ファイルから読んだ `theirs`（改行は LF）を外部の変更として正本に入れ、それを最後に書いた内容にする（未保存の
    /// 変更がない文書と、未保存の変更と重ならない（[`merge::overlaps`]）文書の取り込み）。最後に書いた内容から `theirs` への差分を、今の内容（画面から届いたばかりの文字を
    /// 含む）の上に当てる（[`merge::rebase`]）。トランザクションの出どころは [`EXTERNAL_ORIGIN`]。当てた差分は
    /// まとまり（[`merge::hunks`]）ごとにアプリの外の編集として記録する（`path` は文書のパス）。最後に書いた内容と
    /// 同じなら何もせず `false` を返す。
    pub fn import_external(&mut self, path: Option<&Path>, theirs: &str) -> bool {
        if theirs == self.last_written {
            return false;
        }
        let ours = self.content();
        if ours != theirs {
            let splices = merge::rebase(&self.last_written, &ours, theirs);
            let hunks = merge::hunks(&ours, &splices);
            let ranges = self.apply_external(&ours, &splices, &hunks);
            let at = SystemTime::now();
            let chars: Vec<char> = ours.chars().collect();
            for (hunk, (start, end)) in hunks.into_iter().zip(ranges) {
                let id = self.external_edit_ids.next();
                self.record(AgentEdit {
                    id,
                    path: path.map(Path::to_owned),
                    editor: Editor::external(),
                    at,
                    tool: EditTool::ExternalChange,
                    deleted: chars[hunk.start..hunk.end].iter().collect(),
                    inserted: hunk.insert,
                    start,
                    end,
                });
            }
        }
        self.last_written = theirs.to_owned();
        true
    }

    /// 文書を `disk`（ファイルの内容。改行は LF）にし、それを最後に書いた内容にする（外部の変更の帯・上書きの確かめの
    /// 「ディスクの内容にする」）。今の内容から `disk` への差分（[`merge::changes`]）を出どころ [`EXTERNAL_ORIGIN`] の
    /// 1 つのトランザクションで入れ、丸ごとは置き換えない（変わらない部分のエージェントの編集の範囲を保つ）。
    pub fn reload_external(&mut self, disk: &str) {
        let ours = self.content();
        if ours != disk {
            let splices = merge::changes(&ours, disk);
            self.apply_external(&ours, &splices, &[]);
        }
        self.last_written = disk.to_owned();
    }

    /// `splices`（`ours` の文字の位置で決め、位置の大きいものから並べたもの）を出どころ [`EXTERNAL_ORIGIN`] の
    /// 1 つのトランザクションで正本に当てる。`ours` は今の内容。`hunks`（`splices` のまとまり。前から順）ごとの、
    /// 当てたあとの範囲を同じトランザクションの中で決めて返す。
    fn apply_external(
        &mut self,
        ours: &str,
        splices: &[merge::Splice],
        hunks: &[merge::Hunk],
    ) -> Vec<(StickyIndex, StickyIndex)> {
        // 文字の位置から `Y.Text` の位置（UTF-16）へ。当てる順は位置の大きいものからなので、今の内容の位置のまま使える。
        let mut utf16 = Vec::with_capacity(ours.len() + 1);
        let mut offset = 0u32;
        for c in ours.chars() {
            utf16.push(offset);
            offset += u32::try_from(c.len_utf16()).expect("1 文字の長さ");
        }
        utf16.push(offset);
        let text = self.doc.get_or_insert_text(CONTENT);
        let mut txn = self.doc.transact_mut_with(EXTERNAL_ORIGIN);
        for splice in splices {
            let start = utf16[splice.start];
            let removed = utf16[splice.start + splice.delete] - start;
            if removed > 0 {
                text.remove_range(&mut txn, start, removed);
            }
            if !splice.insert.is_empty() {
                text.insert(&mut txn, start, &splice.insert);
            }
        }
        // 前のまとまりで長さが変わった分だけ、後ろのまとまりの始まりがずれる。
        let mut shift = 0i64;
        hunks
            .iter()
            .map(|hunk| {
                let start = u32::try_from(i64::from(utf16[hunk.start]) + shift)
                    .expect("範囲の始まりは文書の中");
                let inserted = utf16_len(&hunk.insert);
                shift += i64::from(inserted) - i64::from(utf16[hunk.end] - utf16[hunk.start]);
                sticky_range(&text, &txn, start, inserted)
            })
            .collect()
    }

    /// 文書の版（最後の本文の変更の番号。変更がなければ開いたときの版）。
    pub fn version(&self) -> u64 {
        self.versions.version()
    }

    /// アプリ全体で今までに振った最も大きい版の番号。
    pub fn current_version_overall(&self) -> u64 {
        self.versions.current_overall()
    }

    /// `base` の版のあとに、`caller`（呼んだセッション）以外が変えた範囲が、今の本文の `target`（バイトの範囲。
    /// 空なら 1 点）に重なるか確かめる。
    pub fn check_since(
        &self,
        base: u64,
        caller: Option<&str>,
        target: std::ops::Range<usize>,
    ) -> Result<(), Conflict> {
        self.check_since_any(base, caller, std::slice::from_ref(&target))
            .map_err(|(_, conflict)| conflict)
    }

    /// [`Self::check_since`] を書く範囲 `targets`（バイトの範囲）のどれか 1 つでも重なるかに広げたもの。重なるときは
    /// `targets` の順で最初に重なったものの番号（0 から）も返す（[`VersionLog::check_any`]）。
    pub fn check_since_any(
        &self,
        base: u64,
        caller: Option<&str>,
        targets: &[std::ops::Range<usize>],
    ) -> Result<(), (usize, Conflict)> {
        let content = self.content();
        let offsets = utf16_offsets(
            &content,
            targets.iter().flat_map(|target| [target.start, target.end]),
        );
        let targets: Vec<std::ops::Range<u32>> = targets
            .iter()
            .map(|target| offsets[&target.start]..offsets[&target.end])
            .collect();
        self.versions
            .check_any(&self.doc.transact(), base, caller, &targets)
    }

    /// 本文の範囲に付いたコメントのスレッド。
    pub fn comments(&self) -> &CommentStore {
        &self.comments
    }

    /// エージェントの編集の記録。受け取った順。
    pub fn agent_edits(&self) -> &[AgentEdit] {
        &self.agent_edits
    }

    /// `edit`（今の内容から決めたもの）を 1 つのトランザクションで正本に入れ、エージェントの編集として記録する。
    /// トランザクションの origin は `id`（画面で人間の編集と分けるため）。
    pub fn apply_agent_edit(
        &mut self,
        path: Option<&Path>,
        id: String,
        editor: Editor,
        tool: EditTool,
        edit: &Edit,
    ) -> &AgentEdit {
        let change = Change {
            start: edit.start,
            end: edit.end,
            insert: edit.insert.clone(),
        };
        self.apply_agent_changes(path, id, editor, tool, std::slice::from_ref(&change))
    }

    /// `changes`（今の内容の位置で決めた、重ならず位置の順に並ぶ変更。表のツールの 1 回の呼び出しのもの）を
    /// 1 つのトランザクションで正本に入れ、1 つのエージェントの編集として記録する。範囲は最初の変更の始まりから
    /// 最後の変更の終わりまで（間の変えていないテキストを含む）で、消したテキスト・入れたテキストはその範囲の
    /// 前と後のテキスト（`docs/spec/agent-edits.md` の「表のツールの編集」）。origin は `id`。
    pub fn apply_agent_changes(
        &mut self,
        path: Option<&Path>,
        id: String,
        editor: Editor,
        tool: EditTool,
        changes: &[Change],
    ) -> &AgentEdit {
        let content = self.content();
        let range_start = changes.first().map_or(0, |c| c.start);
        let range_end = changes.last().map_or(0, |c| c.end);
        let deleted = content[range_start..range_end].to_owned();
        let mut inserted = String::new();
        let mut cursor = range_start;
        for change in changes {
            inserted.push_str(&content[cursor..change.start]);
            inserted.push_str(&change.insert);
            cursor = change.end;
        }
        inserted.push_str(&content[cursor..range_end]);
        let text = self.doc.get_or_insert_text(CONTENT);
        self.versions
            .expect_agent_edit(&id, editor.clone(), deleted == inserted);
        let (start, end) = {
            let mut txn = self.doc.transact_mut_with(id.as_str());
            // 後ろの変更から入れる（前の位置がずれない）。
            for change in changes.iter().rev() {
                let at = utf16_len(&content[..change.start]);
                let removed = utf16_len(&content[change.start..change.end]);
                if removed > 0 {
                    text.remove_range(&mut txn, at, removed);
                }
                if !change.insert.is_empty() {
                    text.insert(&mut txn, at, &change.insert);
                }
            }
            let start = utf16_len(&content[..range_start]);
            sticky_range(&text, &txn, start, utf16_len(&inserted))
        };
        self.versions.finish_agent_edit();
        self.record(AgentEdit {
            id,
            path: path.map(Path::to_owned),
            editor,
            at: SystemTime::now(),
            tool,
            deleted,
            inserted,
            start,
            end,
        })
    }

    /// `record` を記録に足し、購読している側に知らせる。
    fn record(&mut self, record: AgentEdit) -> &AgentEdit {
        // 購読している側がいなくてもよい。
        let _ = self.agent_edit_events.send(record.clone());
        self.agent_edits.push(record);
        self.agent_edits.last().expect("記録を足した")
    }
}

/// 入れたテキストの範囲（始まり `start`・長さ `inserted`。UTF-16）を `StickyIndex` にする。始まりは後ろの文字に、
/// 終わりは前の文字に付ける（境目のすぐ外に後から入った文字は範囲に入らない）。長さが 0 なら始まりと同じ 1 点。
fn sticky_range(
    text: &TextRef,
    txn: &TransactionMut<'_>,
    start: u32,
    inserted: u32,
) -> (StickyIndex, StickyIndex) {
    let start_index = text
        .sticky_index(txn, start, Assoc::After)
        .expect("範囲の始まりは文書の中");
    let end_index = if inserted == 0 {
        start_index.clone()
    } else {
        text.sticky_index(txn, start + inserted, Assoc::Before)
            .expect("範囲の終わりは文書の中")
    };
    (start_index, end_index)
}

/// `Y.Text` の位置の単位（UTF-16）での長さ。
fn utf16_len(text: &str) -> u32 {
    u32::try_from(text.encode_utf16().count()).expect("文書の長さは u32 に収まる")
}

/// `text` のバイトのオフセット（文字の境目）ごとの、先頭からの UTF-16 の長さ。本文を 1 回だけ辿る。
fn utf16_offsets(
    text: &str,
    offsets: impl IntoIterator<Item = usize>,
) -> std::collections::HashMap<usize, u32> {
    let mut sorted: Vec<usize> = offsets.into_iter().collect();
    sorted.sort_unstable();
    sorted.dedup();
    let mut result = std::collections::HashMap::with_capacity(sorted.len());
    let mut byte = 0;
    let mut utf16 = 0u32;
    for offset in sorted {
        utf16 += utf16_len(&text[byte..offset]);
        byte = offset;
        result.insert(offset, utf16);
    }
    result
}

/// 開いている文書を開いた順に持つ登録簿。`clone` しても同じ登録簿を指す。
#[derive(Debug, Clone)]
pub struct Registry {
    documents: Arc<Mutex<Vec<Arc<Document>>>>,
    edit_ids: EditIds,
    external_edit_ids: EditIds,
    /// 文書の ID の通し番号。閉じた文書の番号は使い直さない。
    document_ids: EditIds,
    versions: Versions,
}

impl Default for Registry {
    fn default() -> Self {
        Self {
            documents: Arc::default(),
            edit_ids: EditIds::default(),
            external_edit_ids: EditIds::external(),
            document_ids: EditIds::documents(),
            versions: Versions::default(),
        }
    }
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    /// エージェントの編集の `editId` の通し番号（アプリを起動してから、文書をまたいで振る）。
    pub fn edit_ids(&self) -> &EditIds {
        &self.edit_ids
    }

    fn documents(&self) -> MutexGuard<'_, Vec<Arc<Document>>> {
        self.documents.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `path` のファイルを開いて登録する。同じパスがすでに開いていれば、その文書を返す。
    pub fn open(&self, path: impl AsRef<Path>) -> Result<(Arc<Document>, Opened), OpenError> {
        self.open_preferring(path, None)
    }

    /// [`Registry::open`] と同じだが、ファイルが文字コード `preferred` として正しく読めればそれで読み、読めなければ
    /// 推測する（[`decode_preferring`]。起動のときにウィンドウを開き直すタブ。`docs/spec/app.md` の「開き直す」）。
    pub fn open_preferring(
        &self,
        path: impl AsRef<Path>,
        preferred: Option<Charset>,
    ) -> Result<(Arc<Document>, Opened), OpenError> {
        let path = path.as_ref();
        let io_error = |source| OpenError::Io {
            path: path.to_owned(),
            source,
        };
        let resolved = fs::canonicalize(path).map_err(io_error)?;
        if let Some(document) = self.find_resolved(&resolved) {
            return Ok((document, Opened::AlreadyOpen));
        }
        let bytes = fs::read(&resolved).map_err(io_error)?;
        let decoded = match preferred {
            Some(charset) => decode_preferring(bytes, charset),
            None => text::decode(bytes),
        };
        let Decoded {
            content,
            line_ending,
            charset,
            bom,
            mixed,
        } = decoded.map_err(|reason| OpenError::not_text(path, reason))?;

        let mut documents = self.documents();
        // 読んでいる間にほかから同じパスが開かれていれば、そちらを返す。
        if let Some(document) = documents.iter().find(|d| d.is_at(&resolved)) {
            return Ok((Arc::clone(document), Opened::AlreadyOpen));
        }
        let document = Arc::new(Document::new(
            self,
            Location::new(resolved),
            &content,
            line_ending,
            charset,
            bom,
            mixed,
        ));
        documents.push(Arc::clone(&document));
        Ok((document, Opened::New))
    }

    /// 「複製…」で書いた `copied` のファイル `resolved`（解決したパス）を、読み直さずにその内容・改行コード・文字コード・
    /// BOM の新しい文書として登録する（`docs/spec/files.md` の「複製」。推測し直すと短い本文で文字コードが変わるため）。
    /// 書いた内容を最後に書いた内容にする。同じパスがすでに開いていれば、その文書を返す。
    pub fn open_copy(&self, resolved: PathBuf, copied: &Copied) -> (Arc<Document>, Opened) {
        let mut documents = self.documents();
        if let Some(document) = documents.iter().find(|d| d.is_at(&resolved)) {
            return (Arc::clone(document), Opened::AlreadyOpen);
        }
        let document = Arc::new(Document::new(
            self,
            Location::new(resolved),
            &copied.content,
            copied.line_ending,
            copied.charset,
            copied.bom,
            None,
        ));
        documents.push(Arc::clone(&document));
        (document, Opened::New)
    }

    /// 空の名称未設定の文書を開いて登録する（`docs/spec/files.md` の「新しく作る」）。名前は、開いている名称未設定の
    /// 文書が使っていない最小の番号のもの（`名称未設定`・`名称未設定 2` …）。文字コードは `UTF-8`（BOM なし）、改行は
    /// LF、最後に書いた内容は空。ファイルは作らない。
    pub fn open_untitled(&self) -> Arc<Document> {
        let mut documents = self.documents();
        let used: Vec<u32> = documents
            .iter()
            .filter_map(|d| d.untitled_number())
            .collect();
        let document = Arc::new(Document::new(
            self,
            Location::untitled(smallest_unused(&used)),
            "",
            LineEnding::Lf,
            Charset::UTF_8,
            false,
            None,
        ));
        documents.push(Arc::clone(&document));
        document
    }

    /// 控え `backup` から文書を開いて登録する（`docs/spec/files.md` の「復元」）。ファイルがあれば読み（文字コードは、
    /// 控えの `encoding` として正しく読めればそれにし、読めなければ「開く」と同じに推測する（[`decode_backup`]）。改行
    /// コード・BOM はファイルのもの）、控えの最後に書いた内容から本文への変更を、重ならなければ（[`merge::overlaps`]）
    /// 読んだ内容の上に位置を移して入れた本文で開く。入れた本文は開いたときの内容にするので、版の変更・エージェントの
    /// 編集の記録・画面の取り消しの履歴には入らない。重なれば [`Restored::Overlapping`]、ファイルがなければ
    /// [`Restored::Missing`]（文字コードは控えの `encoding`）。バイナリ・文字コードを判別できない・読めないときは開かない。
    pub fn restore(&self, backup: &Backup) -> Result<(Arc<Document>, Restored), OpenError> {
        let path = backup.document_path();
        let io_error = |source| OpenError::Io {
            path: path.clone(),
            source,
        };
        let (resolved, bytes) = match fs::canonicalize(&path) {
            Ok(resolved) => {
                let bytes = fs::read(&resolved).map_err(io_error)?;
                (resolved, Some(bytes))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (resolve(&path), None),
            Err(e) => return Err(io_error(e)),
        };
        if let Some(document) = self.find_resolved(&resolved) {
            return Ok((document, Restored::AlreadyOpen));
        }
        let mine = &backup.content;
        let base = &backup.last_written;
        let (content, last_written, line_ending, charset, bom, mixed, restored) = match bytes {
            None => (
                mine.clone(),
                base.clone(),
                backup.line_ending.into(),
                backup.charset(),
                backup.bom,
                None,
                Restored::Missing,
            ),
            Some(bytes) => {
                let Decoded {
                    content: disk,
                    line_ending,
                    charset,
                    bom,
                    mixed,
                } = decode_preferring(bytes, backup.charset())
                    .map_err(|reason| OpenError::not_text(&path, reason))?;
                if disk == *mine {
                    (
                        disk.clone(),
                        disk,
                        line_ending,
                        charset,
                        bom,
                        mixed,
                        Restored::Merged,
                    )
                } else if disk == *base || !merge::overlaps(base, mine, &disk) {
                    let merged = merge::apply(&disk, &merge::rebase(base, &disk, mine));
                    (
                        merged,
                        disk,
                        line_ending,
                        charset,
                        bom,
                        mixed,
                        Restored::Merged,
                    )
                } else {
                    (
                        mine.clone(),
                        base.clone(),
                        line_ending,
                        charset,
                        bom,
                        mixed,
                        Restored::Overlapping,
                    )
                }
            }
        };

        let mut documents = self.documents();
        if let Some(document) = documents.iter().find(|d| d.is_at(&resolved)) {
            return Ok((Arc::clone(document), Restored::AlreadyOpen));
        }
        let document = Arc::new(Document::new(
            self,
            Location::new(resolved),
            &content,
            line_ending,
            charset,
            bom,
            mixed,
        ));
        document.lock().set_last_written(last_written);
        documents.push(Arc::clone(&document));
        Ok((document, restored))
    }

    /// `path` の文書を登録簿から外す。外したら `true`。
    pub fn close(&self, path: impl AsRef<Path>) -> bool {
        let resolved = resolve(path.as_ref());
        let mut documents = self.documents();
        let before = documents.len();
        documents.retain(|d| !d.is_at(&resolved));
        documents.len() != before
    }

    /// `document` を登録簿から外す（パスが変わったあとも、その文書を外す）。外したら `true`。
    pub fn remove(&self, document: &Arc<Document>) -> bool {
        let mut documents = self.documents();
        let before = documents.len();
        documents.retain(|d| !Arc::ptr_eq(d, document));
        documents.len() != before
    }

    /// 開いている文書を開いた順に返す。
    pub fn list(&self) -> Vec<Arc<Document>> {
        self.documents().clone()
    }

    /// `path`（絶対パス）を解決し、開いている文書を探す。
    pub fn find(&self, path: impl AsRef<Path>) -> Option<Arc<Document>> {
        self.find_resolved(&resolve(path.as_ref()))
    }

    /// 文書の ID が `id` の開いている文書を探す。
    pub fn find_by_id(&self, id: &str) -> Option<Arc<Document>> {
        self.documents().iter().find(|d| d.id() == id).cloned()
    }

    fn find_resolved(&self, resolved: &Path) -> Option<Arc<Document>> {
        self.documents().iter().find(|d| d.is_at(resolved)).cloned()
    }
}

/// 控えから復元するとき・ウィンドウを開き直すときに、ファイルの中身 `bytes` を読む（`docs/spec/files.md` の「復元」・
/// `docs/spec/app.md` の「開き直す」）。控え・記録の文字コード `charset` として正しく読めればそれで読み
/// （[`text::decode_with`]。文字コードを指定して開き直した文書を推測し直して文字化けさせない）、読めなければ「開く」と
/// 同じに推測する。バイナリの判定は推測の前にし、`charset` が UTF-16 ならしない。
fn decode_preferring(bytes: Vec<u8>, charset: Charset) -> Result<Decoded, NotText> {
    if !charset.is_utf16() && text::is_binary(&bytes) {
        return Err(NotText::Binary);
    }
    match text::decode_with(bytes.clone(), charset) {
        Ok(decoded) => Ok(decoded),
        Err(_) => text::decode(bytes),
    }
}

/// 登録簿のパスと比べるためにパスを解決する。シンボリックリンクをたどれればたどった先、
/// たどれなければ `.`・`..` を字句的に畳んだパス（の、たどれればたどった先）にする。
pub fn resolve(path: &Path) -> PathBuf {
    if let Ok(resolved) = fs::canonicalize(path) {
        return resolved;
    }
    let normalized = normalize_lexically(path);
    fs::canonicalize(&normalized).unwrap_or(normalized)
}

/// `.`・`..` を字句的に畳む。ルートより上には上がらない。
pub fn normalize_lexically(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(
                    normalized.components().next_back(),
                    None | Some(Component::RootDir | Component::Prefix(_))
                ) {
                    normalized.pop();
                }
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &tempfile::TempDir, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn open_reads_content_and_registers_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(&dir, "a.md", "一\n二\n".as_bytes());
        let b = write(&dir, "b.md", b"b");
        let registry = Registry::new();

        let (doc_a, opened) = registry.open(&a).unwrap();
        registry.open(&b).unwrap();

        assert_eq!(opened, Opened::New);
        assert_eq!(doc_a.content(), "一\n二\n");
        assert_eq!(doc_a.name(), "a.md");
        assert_eq!(doc_a.path().unwrap(), fs::canonicalize(&a).unwrap());
        let names: Vec<_> = registry
            .list()
            .iter()
            .map(|d| d.name().to_owned())
            .collect();
        assert_eq!(names, ["a.md", "b.md"]);
    }

    #[test]
    fn documents_get_ids_in_opened_order_and_closed_ids_are_not_reused() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(&dir, "a.md", b"a");
        let b = write(&dir, "b.md", b"b");
        let registry = Registry::new();

        let (doc_a, _) = registry.open(&a).unwrap();
        let (doc_b, _) = registry.open(&b).unwrap();
        let (again, _) = registry.open(&a).unwrap();
        assert_eq!(
            (doc_a.id(), doc_b.id(), again.id()),
            ("doc-1", "doc-2", "doc-1")
        );
        assert!(Arc::ptr_eq(&registry.find_by_id("doc-2").unwrap(), &doc_b));

        assert!(registry.close(&b));
        assert!(registry.find_by_id("doc-2").is_none());
        let (reopened, _) = registry.open(&b).unwrap();
        assert_eq!(reopened.id(), "doc-3");
        assert!(registry.find_by_id("x-1").is_none());
    }

    #[test]
    fn open_same_path_returns_existing_document() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(&dir, "a.md", b"a");
        let registry = Registry::new();

        let (first, _) = registry.open(&a).unwrap();
        let (second, opened) = registry.open(dir.path().join("./a.md")).unwrap();

        assert_eq!(opened, Opened::AlreadyOpen);
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(registry.list().len(), 1);
    }

    #[test]
    fn open_strips_bom_and_normalizes_crlf() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "crlf.md", b"\xEF\xBB\xBFa\r\nb\rc\r\n");
        let registry = Registry::new();

        let (doc, _) = registry.open(&path).unwrap();

        assert_eq!(doc.content(), "a\nb\rc\n");
        let state = doc.lock();
        assert!(state.bom());
        assert_eq!(state.line_ending(), LineEnding::CrLf);
        assert_eq!(state.last_written(), "a\nb\rc\n");
    }

    #[test]
    fn open_detects_lf_from_first_newline() {
        let dir = tempfile::tempdir().unwrap();
        let lf = write(&dir, "lf.md", b"a\nb\r\n");
        let none = write(&dir, "none.md", b"a");
        let registry = Registry::new();

        let (lf, _) = registry.open(&lf).unwrap();
        let (none, _) = registry.open(&none).unwrap();

        assert_eq!(lf.lock().line_ending(), LineEnding::Lf);
        assert!(!lf.lock().bom());
        assert_eq!(none.lock().line_ending(), LineEnding::Lf);
    }

    #[test]
    fn open_guesses_the_encoding_and_rejects_undetermined() {
        let dir = tempfile::tempdir().unwrap();
        // 「日本語\n二行目\n」の Shift_JIS。
        let sjis = write(
            &dir,
            "sjis.txt",
            b"\x93\xFA\x96\x7B\x8C\xEA\n\x93\xF1\x8D\x73\x96\xDA\n",
        );
        let odd = write(&dir, "odd.txt", b"\xFF\xFEa");
        let registry = Registry::new();

        let (doc, _) = registry.open(&sjis).unwrap();
        assert_eq!(doc.content(), "日本語\n二行目\n");
        assert_eq!(doc.lock().charset(), Charset::SHIFT_JIS);
        assert!(!doc.lock().bom());

        let error = registry.open(&odd).unwrap_err();
        assert!(matches!(error, OpenError::Undetermined { .. }));
        assert_eq!(registry.list().len(), 1);
    }

    #[test]
    fn open_rejects_binary_and_opens_any_extension() {
        let dir = tempfile::tempdir().unwrap();
        let binary = write(&dir, "a.txt", b"abc\0def\n");
        let json = write(&dir, "a.json", b"{\"a\": 1}\n");
        let makefile = write(&dir, "Makefile", b"all:\n");
        let registry = Registry::new();

        let error = registry.open(&binary).unwrap_err();
        assert!(matches!(error, OpenError::Binary { .. }));
        assert!(registry.list().is_empty());

        let (json, _) = registry.open(&json).unwrap();
        assert_eq!(json.lock().content(), "{\"a\": 1}\n");
        let (makefile, _) = registry.open(&makefile).unwrap();
        assert_eq!(makefile.lock().content(), "all:\n");
    }

    #[test]
    fn open_missing_file_is_io_error() {
        let dir = tempfile::tempdir().unwrap();
        let registry = Registry::new();

        let error = registry.open(dir.path().join("none.md")).unwrap_err();

        assert!(matches!(error, OpenError::Io { .. }));
    }

    #[test]
    fn close_removes_document() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(&dir, "a.md", b"a");
        let registry = Registry::new();
        registry.open(&a).unwrap();

        assert!(registry.close(&a));
        assert!(registry.find(&a).is_none());
        assert!(!registry.close(&a));
    }

    #[test]
    fn find_resolves_dot_dot_and_deleted_files() {
        let dir = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(dir.path()).unwrap();
        let a = write(&dir, "a.md", b"a");
        let registry = Registry::new();
        registry.open(&a).unwrap();

        assert!(registry.find(base.join("x/../a.md")).is_some());
        assert!(registry.find(dir.path().join("x/../a.md")).is_some());
        fs::remove_file(&a).unwrap();
        assert!(registry.find(base.join("x/../a.md")).is_some());
        assert!(registry.find(base.join("b.md")).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn find_follows_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(&dir, "a.md", b"a");
        let link = dir.path().join("link.md");
        std::os::unix::fs::symlink(&a, &link).unwrap();
        let registry = Registry::new();
        registry.open(&a).unwrap();

        let found = registry.find(&link).unwrap();

        assert_eq!(found.path().unwrap(), fs::canonicalize(&a).unwrap());
    }

    fn editor() -> Editor {
        Editor {
            session_id: Some("s".into()),
            name: "claude-code".into(),
            color: "#2563eb",
        }
    }

    /// `content` の文書を開き、`edit` をエージェントの編集として入れる。
    fn edited(content: &str, edit: &Edit) -> (tempfile::TempDir, Arc<Document>) {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "a.md", content.as_bytes());
        let (document, _) = Registry::new().open(&path).unwrap();
        document.lock().apply_agent_edit(
            document.path().as_deref(),
            "edit-1".into(),
            editor(),
            EditTool::ReplaceText,
            edit,
        );
        (dir, document)
    }

    /// `document` の最初の記録の今の範囲のテキスト。
    fn range_text(document: &Document) -> String {
        let state = document.lock();
        // `content` は書き込みのトランザクションを取りうるので、読み取りのトランザクションより先に呼ぶ。
        let utf16: Vec<u16> = state.content().encode_utf16().collect();
        let range = state.agent_edits()[0]
            .range(&state.doc().transact())
            .unwrap();
        String::from_utf16(&utf16[range.start as usize..range.end as usize]).unwrap()
    }

    fn insert_at(document: &Document, index: u32, chunk: &str) {
        let state = document.lock();
        let text = state.doc().get_or_insert_text(CONTENT);
        text.insert(&mut state.doc().transact_mut(), index, chunk);
    }

    #[test]
    fn apply_agent_edit_changes_content_and_records_the_edit() {
        let edit = crate::edit::replace_text("一\n古い文\n", "古い文", "新しい文").unwrap();
        let (_dir, document) = edited("一\n古い文\n", &edit);

        assert_eq!(document.content(), "一\n新しい文\n");
        let state = document.lock();
        let [record] = state.agent_edits() else {
            panic!("記録が 1 つ");
        };
        assert_eq!(record.id, "edit-1");
        assert_eq!(record.path, document.path());
        assert_eq!(record.editor, editor());
        assert_eq!(record.tool, EditTool::ReplaceText);
        assert_eq!(record.deleted, "古い文");
        assert_eq!(record.inserted, "新しい文");
        // 「一\n」は UTF-16 で 2。
        assert_eq!(record.range(&state.doc().transact()), Some(2..6));
    }

    #[test]
    fn range_follows_text_and_excludes_characters_at_its_borders() {
        let edit = crate::edit::replace_text("ab", "b", "新しい").unwrap();
        let (_dir, document) = edited("ab", &edit);

        insert_at(&document, 0, "前前");
        assert_eq!(range_text(&document), "新しい");
        // 始まりのすぐ前と、終わりのすぐ後ろ。
        insert_at(&document, 3, "x");
        let len = document.content().encode_utf16().count() as u32;
        insert_at(&document, len, "y");
        assert_eq!(document.content(), "前前ax新しいy");
        assert_eq!(range_text(&document), "新しい");
        // 中に入った文字は範囲に入る。
        insert_at(&document, 5, "と");
        assert_eq!(range_text(&document), "新としい");
    }

    #[test]
    fn subscribers_are_notified_of_added_records() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "a.md", "古い文\n".as_bytes());
        let (document, _) = Registry::new().open(&path).unwrap();
        let mut events = document.subscribe_agent_edits();
        let edit = crate::edit::replace_text("古い文\n", "古い文", "新しい文").unwrap();

        document.lock().apply_agent_edit(
            document.path().as_deref(),
            "edit-1".into(),
            editor(),
            EditTool::ReplaceText,
            &edit,
        );

        let event = events.try_recv().expect("記録の通知が届く");
        assert_eq!(event.id, "edit-1");
        assert_eq!(event.inserted, "新しい文");
        assert!(events.try_recv().is_err(), "通知は 1 つだけ");
    }

    /// base64 を戻す（テスト用）。
    fn unbase64(text: &str) -> Vec<u8> {
        const ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let values: Vec<u32> = text
            .trim_end_matches('=')
            .chars()
            .map(|c| ALPHABET.find(c).unwrap() as u32)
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

    #[test]
    fn payload_positions_decode_to_the_range() {
        use yrs::{StickyIndex, updates::decoder::Decode};
        let edit = crate::edit::replace_text("一\n古い文\n", "古い文", "新しい文").unwrap();
        let (_dir, document) = edited("一\n古い文\n", &edit);
        insert_at(&document, 0, "前");

        let state = document.lock();
        let payload = state.agent_edits()[0].payload();
        assert_eq!(payload.edit_id, "edit-1");
        assert_eq!(payload.session_id.as_deref(), Some("s"));
        assert_eq!(payload.agent_name, "claude-code");
        assert_eq!(payload.tool, "replace_text");
        assert_eq!(payload.deleted_text, "古い文");
        assert_eq!(payload.inserted_text, "新しい文");
        assert!(payload.at.ends_with('Z'));
        let txn = state.doc().transact();
        let offset = |encoded: &str| {
            StickyIndex::decode_v1(&unbase64(encoded))
                .unwrap()
                .get_offset(&txn)
                .unwrap()
                .index
        };
        // 「前一\n」は UTF-16 で 3。
        assert_eq!(offset(&payload.start), 3);
        assert_eq!(offset(&payload.end), 7);
    }

    #[test]
    fn snapshot_and_subscription_miss_no_record() {
        let edit = crate::edit::replace_text("ab", "b", "c").unwrap();
        let (_dir, document) = edited("ab", &edit);

        let (records, mut events) = document.agent_edits_and_subscribe();
        let edit = crate::edit::replace_text("ac", "a", "d").unwrap();
        document.lock().apply_agent_edit(
            document.path().as_deref(),
            "edit-2".into(),
            editor(),
            EditTool::ReplaceText,
            &edit,
        );

        assert_eq!(
            records.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["edit-1"]
        );
        assert_eq!(events.try_recv().unwrap().id, "edit-2");
    }

    #[test]
    fn deleting_edit_is_a_single_point() {
        let edit = crate::edit::replace_text("a消す文b", "消す文", "").unwrap();
        let (_dir, document) = edited("a消す文b", &edit);

        assert_eq!(document.content(), "ab");
        insert_at(&document, 0, "前");
        let state = document.lock();
        let range = state.agent_edits()[0].range(&state.doc().transact());
        assert_eq!(range, Some(2..2));
        assert_eq!(state.agent_edits()[0].deleted, "消す文");
    }

    #[test]
    fn import_external_keeps_unsaved_text_and_becomes_last_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "a.md", "一\n二\n三\n".as_bytes());
        let (document, _) = Registry::new().open(&path).unwrap();
        insert_at(&document, 1, "追記");

        let imported = document
            .lock()
            .import_external(document.path().as_deref(), "一\n二\n変更済み\n");

        assert!(imported);
        assert_eq!(document.content(), "一追記\n二\n変更済み\n");
        let state = document.lock();
        assert_eq!(state.last_written(), "一\n二\n変更済み\n");
        let [edit] = state.agent_edits() else {
            panic!("アプリの外の編集が 1 件");
        };
        assert_eq!(edit.deleted, "三");
        assert_eq!(edit.inserted, "変更済み");
    }

    #[test]
    fn import_external_records_external_edits_per_hunk() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "a.md", "一\n二\n三\n四\n五\n".as_bytes());
        let registry = Registry::new();
        let (document, _) = registry.open(&path).unwrap();
        let mut events = document.subscribe_agent_edits();

        document
            .lock()
            .import_external(document.path().as_deref(), "一\n🎉二\n三\n四\n変更\n");

        let state = document.lock();
        let ids: Vec<_> = state.agent_edits().iter().map(|e| e.id.as_str()).collect();
        assert_eq!(
            ids,
            ["ext-1", "ext-2"],
            "前から順に、MCP の番号と別に数える"
        );
        let [first, second] = state.agent_edits() else {
            panic!("2 件");
        };
        assert_eq!(first.editor, Editor::external());
        assert_eq!(first.tool, EditTool::ExternalChange);
        assert_eq!(first.path, document.path());
        assert_eq!(
            (first.deleted.as_str(), first.inserted.as_str()),
            ("", "🎉")
        );
        assert_eq!(
            (second.deleted.as_str(), second.inserted.as_str()),
            ("五", "変更")
        );
        assert_eq!(first.at, second.at);
        let txn = state.doc().transact();
        // 「一\n」は 2、「🎉」は UTF-16 で 2。「一\n🎉二\n三\n四\n」は 10。
        assert_eq!(first.range(&txn), Some(2..4));
        assert_eq!(second.range(&txn), Some(10..12));
        assert!(second.payload().external);
        assert_eq!(second.payload().tool, "ファイルの変更");
        drop(txn);
        assert_eq!(events.try_recv().unwrap().id, "ext-1");
        assert_eq!(events.try_recv().unwrap().id, "ext-2");
        assert_eq!(registry.edit_ids().next(), "edit-1");
    }

    #[test]
    fn external_edit_ids_continue_across_documents() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(&dir, "a.md", b"a\n");
        let b = write(&dir, "b.md", b"b\n");
        let registry = Registry::new();
        let (doc_a, _) = registry.open(&a).unwrap();
        let (doc_b, _) = registry.open(&b).unwrap();

        doc_a.lock().import_external(doc_a.path().as_deref(), "A\n");
        doc_b.lock().import_external(doc_b.path().as_deref(), "B\n");

        assert_eq!(doc_a.lock().agent_edits()[0].id, "ext-1");
        assert_eq!(doc_b.lock().agent_edits()[0].id, "ext-2");
    }

    #[test]
    fn import_external_deleting_only_is_a_single_point() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "a.md", "一\n消す\n三\n".as_bytes());
        let (document, _) = Registry::new().open(&path).unwrap();

        document
            .lock()
            .import_external(document.path().as_deref(), "一\n三\n");

        let state = document.lock();
        let [edit] = state.agent_edits() else {
            panic!("1 件");
        };
        assert_eq!(edit.inserted, "");
        assert_eq!(edit.deleted, "消す\n");
        assert_eq!(edit.range(&state.doc().transact()), Some(2..2));
    }

    #[test]
    fn import_external_without_change_to_content_records_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "a.md", b"a");
        let (document, _) = Registry::new().open(&path).unwrap();
        insert_at(&document, 1, "b");

        document
            .lock()
            .import_external(document.path().as_deref(), "ab");

        assert!(document.lock().agent_edits().is_empty());
    }

    #[test]
    fn reload_external_records_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "a.md", "一\n二\n".as_bytes());
        let (document, _) = Registry::new().open(&path).unwrap();
        insert_at(&document, 0, "人間");

        document.lock().reload_external("一\n外\n");

        assert!(document.lock().agent_edits().is_empty());
    }

    #[test]
    fn unsaved_while_content_differs_from_last_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "a.md", "一\n".as_bytes());
        let (document, _) = Registry::new().open(&path).unwrap();
        assert!(!document.lock().unsaved(), "開いたときは保存済み");

        insert_at(&document, 1, "追記");
        assert!(document.lock().unsaved());

        document.lock().set_last_written("一追記\n".to_owned());
        assert!(!document.lock().unsaved(), "書いた内容と同じなら保存済み");
        // 外部の変更を入れたあとも、今の内容と最後に書いた内容で決める。
        insert_at(&document, 0, "前");
        document
            .lock()
            .import_external(document.path().as_deref(), "一追記\n後\n");
        assert_eq!(document.content(), "前一追記\n後\n");
        assert!(document.lock().unsaved());
    }

    #[test]
    fn import_external_uses_external_origin() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "a.md", "a\n".as_bytes());
        let (document, _) = Registry::new().open(&path).unwrap();
        let origins = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&origins);
        document
            .lock()
            .doc()
            .observe_update_v1("test", move |txn: &yrs::TransactionMut<'_>, _| {
                seen.lock()
                    .unwrap()
                    .push(txn.origin().map(|o| o.as_ref().to_vec()));
            })
            .unwrap();

        document
            .lock()
            .import_external(document.path().as_deref(), "🎉b\n");

        assert_eq!(document.content(), "🎉b\n");
        assert_eq!(
            *origins.lock().unwrap(),
            [Some(EXTERNAL_ORIGIN.as_bytes().to_vec())]
        );
    }

    #[test]
    fn import_external_same_as_last_written_does_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "a.md", b"a");
        let (document, _) = Registry::new().open(&path).unwrap();
        insert_at(&document, 1, "b");

        assert!(
            !document
                .lock()
                .import_external(document.path().as_deref(), "a")
        );
        assert_eq!(document.content(), "ab");
        // 今の内容と同じなら、文書は変えずに最後に書いた内容だけを進める。
        assert!(
            document
                .lock()
                .import_external(document.path().as_deref(), "ab")
        );
        assert_eq!(document.content(), "ab");
        assert_eq!(document.lock().last_written(), "ab");
    }

    #[test]
    fn reload_external_makes_the_disk_content_in_one_external_transaction() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "a.md", "一\n二\n三\n".as_bytes());
        let (document, _) = Registry::new().open(&path).unwrap();
        insert_at(&document, 1, "人間");
        let origins = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&origins);
        document
            .lock()
            .doc()
            .observe_update_v1("test", move |txn: &yrs::TransactionMut<'_>, _| {
                seen.lock()
                    .unwrap()
                    .push(txn.origin().map(|o| o.as_ref().to_vec()));
            })
            .unwrap();

        document.lock().reload_external("一\n二\n外の変更\n");

        assert_eq!(document.content(), "一\n二\n外の変更\n");
        assert_eq!(document.lock().last_written(), "一\n二\n外の変更\n");
        assert_eq!(
            *origins.lock().unwrap(),
            [Some(EXTERNAL_ORIGIN.as_bytes().to_vec())]
        );
    }

    #[test]
    fn reload_external_keeps_agent_edit_ranges_in_unchanged_text() {
        let (_dir, document) = edited(
            "一\n古い文\n三\n",
            &Edit {
                start: "一\n".len(),
                end: "一\n古い文".len(),
                insert: "新しい文".into(),
                lead: 0,
            },
        );
        insert_at(&document, 0, "人間");

        document.lock().reload_external("一\n新しい文\n外\n");

        assert_eq!(document.content(), "一\n新しい文\n外\n");
        assert_eq!(range_text(&document), "新しい文");
    }

    #[test]
    fn decode_backup_reads_with_the_backup_encoding_and_guesses_only_if_invalid() {
        // 推測なら windows-1250 になる短い Shift_JIS を、控えの Shift_JIS で読む。
        let short = b"\x93\xFA\x96\x7B\x8C\xEA\n".to_vec();
        let decoded = decode_preferring(short.clone(), Charset::SHIFT_JIS).unwrap();
        assert_eq!(
            (decoded.content.as_str(), decoded.charset),
            ("日本語\n", Charset::SHIFT_JIS)
        );
        // 控えの文字コードで読めなければ推測する。
        let guessed = decode_preferring("あ".as_bytes().to_vec(), Charset::SHIFT_JIS).unwrap();
        assert_eq!(guessed.charset, Charset::UTF_8);
        // BOM は控えの文字コードの BOM があるかで決める。
        let bom = decode_preferring(b"\xEF\xBB\xBFa".to_vec(), Charset::UTF_8).unwrap();
        assert_eq!((bom.content.as_str(), bom.bom), ("a", true));
        // UTF-16 の控えならバイナリの判定をしない。ほかの控えではする。
        let le = decode_preferring(b"a\0".to_vec(), Charset::UTF_16_LE).unwrap();
        assert_eq!((le.content.as_str(), le.bom), ("a", false));
        assert_eq!(
            decode_preferring(b"a\0".to_vec(), Charset::UTF_8),
            Err(NotText::Binary)
        );
    }

    #[test]
    fn set_path_changes_path_name_and_lookup() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(&dir, "a.md", b"a");
        let b = write(&dir, "b.md", b"a");
        let registry = Registry::new();
        let (document, _) = registry.open(&a).unwrap();

        document.set_path(fs::canonicalize(&b).unwrap());

        assert_eq!(document.name(), "b.md");
        assert!(registry.find(&a).is_none());
        assert!(Arc::ptr_eq(&registry.find(&b).unwrap(), &document));
        assert!(registry.remove(&document));
        assert!(registry.list().is_empty());
        assert!(!registry.remove(&document));
    }

    #[test]
    fn edit_ids_are_shared_by_registry_clones() {
        let registry = Registry::new();

        assert_eq!(registry.edit_ids().next(), "edit-1");
        assert_eq!(registry.clone().edit_ids().next(), "edit-2");
    }

    #[test]
    fn normalize_lexically_folds_dots() {
        assert_eq!(
            normalize_lexically(Path::new("/u/./x/../a.md")),
            Path::new("/u/a.md")
        );
        assert_eq!(
            normalize_lexically(Path::new("/../a.md")),
            Path::new("/a.md")
        );
    }
}
