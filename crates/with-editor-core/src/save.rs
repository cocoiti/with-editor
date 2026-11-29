//! 保存と、アプリの外での変更の取り込み（`docs/spec/files.md` の「改行コード」「保存」「外部の変更」
//! 「ファイルがなくなったとき」）。
//!
//! ファイルに書くのは人間が保存したとき（メニューの「保存」「すべて保存」・閉じる・終了の確かめの「保存」「すべて保存」・
//! 帯の「元の場所に保存」「別の場所に保存」・メニューの「別名で保存…」「複製…」）だけで、呼んだスレッドで書く
//! （[`Saver::save`]・[`Saver::save_unsaved`]・[`Saver::write_for_close`]・[`Saver::save_as`]・[`Saver::write_copy`]）。
//! 人間の編集・エージェントの編集・外部の変更の取り込み・時間の経過では書かない
//! （`docs/adr/2026-11-29-explicit-save-with-save-as-and-duplicate.md`）。
//!
//! 未保存は、文書の本文（LF）と「最後に書いた内容」を比べて決める。正本が変わるたびに比べ直し、取り消しなどで
//! 同じに戻れば未保存でなくなる。同期が途切れて画面にまだ送れていない変更がある間（[`Saver::set_unsent`]）も
//! 未保存の印を出す。
//!
//! 書くときは、書き込みの権限を先に確かめ、同じフォルダの一時ファイル（[`temp_path`]）に元のファイルの権限を写して
//! 書き、ディスクに書き切ってから置き換える（[`write_file`]）。未保存か・書けなかった理由・ファイルがないか・
//! 文書の文字コードとして正しくない内容に変わったか（[`SaveStatus`]）が変わったら、作るときに渡した関数で知らせる。
//! 書く内容は文書の文字コードで書き（[`text::encode`]）、表せない文字があれば書かない（ファイルを読む前に確かめる）。
//! ファイルを読むときは文書の文字コードで読み、推測し直さない（[`text::decode_as`]）。
//!
//! ファイルは `crate::watch` で監視し、変化を知ったら読んで確かめる（[`Saver::check_file`]）。読むのも書き込みと
//! 同じく 1 つずつにし、自分が書いている途中の内容を外部の変更と取り違えない。読んだ時点の文書が未保存でなければ
//! 取り込み、作るときに渡した関数で知らせる。未保存でも、未保存の変更と行の単位で重ならなければ
//! （[`merge::overlaps`]）同じく取り込む。重なれば取り込まず、読んだ内容を「ディスクの内容」として覚えて
//! 外部の変更の帯を出させ（[`SaveStatus::external_change`]）、人間が [`Saver::use_disk`]・[`Saver::keep_mine`] で
//! 選ぶのを待つ。重なるかは、読んだのと同じロック（書き込みと文書のロック）の中で決め、取り込み終えるまで離さない
//! （`docs/adr/2026-11-29-external-change-merge-unless-overlapping.md`）。
//!
//! メニューの「保存」と閉じる・終了の確かめの「保存」では、書く前に書き込みと同じロックの中でファイルを読み、
//! 未保存で最後に書いた内容とも今の本文とも違えば、重ならなくても書かずに [`Saved::NeedsConfirmation`] を返す
//! （上書きの確かめ）。帯が出ていなかったときにシートで「キャンセル」されたら（[`Saver::cancel_overwrite`]）、
//! 読んだ内容を監視で知ったときと同じに扱う。
//! メニューの「すべて保存」では、尋ねずに書かずに飛ばし、外部の変更の帯を出す（[`SavedUnsaved::ExternalChange`]）。
//! 監視の知らせを待っている（[`watch::DEBOUNCE`]）間の変更もここで見つける。
//!
//! 文字コードを指定して開き直すとき（[`Saver::reopen`]）も、書き込みと同じロックの中でファイルを読み、文書のロックの
//! 中で今の本文から読んだ内容への差分を出どころ external の 1 つのトランザクションで入れる（エージェントの編集の記録には
//! 入れない）。読んだ内容を最後に書いた内容にし、文書の文字コード・BOM・改行コードを変え、帯を消す。最後に保存した版に
//! 戻すとき（[`Saver::revert`]）も、文書の文字コードで読んで同じように入れる
//! （`docs/adr/2026-11-29-revert-to-saved-as-external-diff.md`）。
//!
//! 作るときに追いかけ方（[`Following`]）を渡すと、開いたとき・書けたとき・ファイルを読めたときにファイルの手がかり
//! （`crate::follow::Bookmark`）を覚え、監視の知らせで読んだときにパスにファイルがなければ、手がかりから今の場所を
//! 得て、条件を満たせば文書をそのパスの文書に付け替える（[`Checked::Followed`]。`docs/spec/files.md` の「名前の変更・
//! 移動を追いかける」。`docs/adr/2026-11-30-follow-renamed-file-by-bookmark.md`）。付け替えは「名称変更…」「移動…」
//! （[`Saver::relocate`]）と同じく書き込みのロックの中で行い、そのあと新しいパスのファイルを外部の変更と同じに扱う。
//!
//! 作るときに控え（[`Backups`]）を渡すと、本文が変わったら・未保存でなくなったら控えに知らせる
//! （`docs/spec/files.md` の「未保存の変更の控え」）。知らせは文書のロックの中で送り、本文の変更と同じ順に届ける。
//! 文書を閉じたら（[`Saver::stop`]）控えを消す。
//!
//! ロックは「書き込み → 文書（`Document::lock`）→ 保存の状態」の順にだけ取る。正本の変更の通知は文書の
//! ロックの中で届くので、そこでは文書のロックを取らず、通知のトランザクションから本文を読む。

use std::{
    fmt, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, Weak,
        atomic::{AtomicU64, Ordering},
    },
};

use serde::Serialize;
use yrs::{GetString, TextRef};

use crate::{
    document::{CONTENT, Document, LineEnding},
    follow::{Bookmark, Follow},
    merge,
    recovery::{Backups, DocumentBackup},
    relocate::Relocated,
    reopen::ReopenError,
    revert::RevertError,
    text::{self, Charset, MixedLineEndings, NotText, Unrepresentable},
    watch::{self, FileWatcher},
};

/// 未保存の印。題名のファイル名の後ろに付ける。
pub const DIRTY_MARK: &str = "●";

/// ファイルがなくなったときの帯の文言と、そのまま閉じるときのダイアログの本文。
pub const MISSING_MESSAGE: &str = "ファイルが見つかりません";

/// アプリの外で、文字コードの名前が `name` の文書の文字コードとして正しくない内容に変わったときの帯の文言。
pub fn invalid_encoding_message(name: &str) -> String {
    format!("アプリの外で {name} として正しくない内容に変わったため、取り込みませんでした")
}

/// アプリの外でテキストでない内容（バイナリ。`docs/spec/files.md` の「バイナリの判定」）に変わったときの帯の文言。
pub const NOT_TEXT_MESSAGE: &str =
    "アプリの外でテキストでない内容に変わったため、取り込みませんでした";

/// 読んだファイルの LF と CRLF が混ざっていたときの帯の文言（`docs/spec/files.md` の「混ざっているとき」）。
/// `line_ending` は文書の改行コード（保存のときにそろえる先）。
pub fn mixed_line_endings_message(mixed: MixedLineEndings, line_ending: LineEnding) -> String {
    let to = match line_ending {
        LineEnding::Lf => "LF",
        LineEnding::CrLf => "CRLF",
    };
    format!(
        "改行コードが混ざっています（LF {} 行・CRLF {} 行）。保存すると、すべて {to} にそろえます。",
        mixed.lf, mixed.crlf
    )
}

/// 改行コードが混ざっていることの帯の、帯を消すボタン。
pub const DISMISS: &str = "閉じる";

/// 未保存の変更がある文書のファイルがアプリの外で変わったときの帯の文言。
pub const EXTERNAL_CHANGE_MESSAGE: &str =
    "アプリの外でファイルが変更されました。保存していない変更があります。";

/// 外部の変更の帯・上書きの確かめの、文書をファイルの内容にするボタン。
pub const USE_DISK: &str = "ディスクの内容にする";

/// 外部の変更の帯の、文書を変えずに帯を消すボタン。
pub const KEEP_MINE: &str = "自分の内容を残す";

/// 上書きの確かめの、今の本文を書くボタン。
pub const OVERWRITE: &str = "上書き保存";

/// 上書きの確かめの、何も書かないボタン（既定。Return・Esc）。
pub const OVERWRITE_CANCEL: &str = "キャンセル";

/// 上書きの確かめの本文。
pub const OVERWRITE_BODY: &str = "最後に読み込んでから、別のプログラムがこのファイルを変更しました。上書きすると、その変更は失われます。";

/// 上書きの確かめのシート（`docs/spec/files.md` の「上書きの確かめ」）。ボタンは右から `cancel`（既定。Return・Esc）・
/// `overwrite`・左端に `use_disk`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverwriteConfirmation {
    pub title: String,
    pub body: &'static str,
    pub cancel: &'static str,
    pub overwrite: &'static str,
    pub use_disk: &'static str,
}

/// ファイル名 `file_name` の文書の上書きの確かめ。
pub fn overwrite_confirmation(file_name: &str) -> OverwriteConfirmation {
    OverwriteConfirmation {
        title: format!("“{file_name}” はアプリの外で変更されています"),
        body: OVERWRITE_BODY,
        cancel: OVERWRITE_CANCEL,
        overwrite: OVERWRITE,
        use_disk: USE_DISK,
    }
}

/// 上書きの確かめで押したボタン。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverwriteAnswer {
    /// 「キャンセル」。何も書かない。
    Cancel,
    /// 「上書き保存」。今の本文を書く。
    Overwrite,
    /// 「ディスクの内容にする」。文書をファイルの内容にし、書かない。
    UseDisk,
}

/// 上書きの確かめ付きの保存（[`Saver::save`]・[`Saver::write_for_close`]）の結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saved {
    /// 書いた（やめたあとで何もしなかったときも）。
    Written,
    /// ファイルが最後に書いた内容とも今の本文とも違うので書かなかった。上書きの確かめを出す。
    NeedsConfirmation,
}

/// 未保存なら書く（[`Saver::save_unsaved`]。メニューの「すべて保存」）の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavedUnsaved {
    /// 書いた。
    Written,
    /// 未保存でないので書かなかった（ファイルの更新日時を変えない）。
    NotUnsaved,
    /// ファイルがない（`ファイルが見つかりません` の帯が出ている・読んだらなかった）ので書かなかった。
    Missing,
    /// ファイルが最後に書いた内容とも今の本文とも違うので書かずに、外部の変更の帯を出した。
    ExternalChange,
    /// 書けなかった・読めなかった（`保存できません: {理由}` の帯を出した）。
    Failed(SaveError),
}

/// 文書のウィンドウの題名。未保存のときはファイル名の後ろに [`DIRTY_MARK`] を付ける（例 `a.md ●`）。
pub fn window_title(name: &str, dirty: bool) -> String {
    if dirty {
        format!("{name} {DIRTY_MARK}")
    } else {
        name.to_owned()
    }
}

/// `path` を置き換えるために書く一時ファイル（同じフォルダの `.{ファイル名}.with-editor.tmp`）。
pub fn temp_path(path: &Path) -> PathBuf {
    let mut name = std::ffi::OsString::from(".");
    name.push(path.file_name().unwrap_or(path.as_os_str()));
    name.push(".with-editor.tmp");
    path.with_file_name(name)
}

/// `path` に `bytes` を書く。書き込みの権限を先に確かめ（ないときは書かずに権限のエラー。読み取り専用のファイルを
/// 置き換えで書き換えない）、同じフォルダの一時ファイルに元のファイルの権限を写して書き、ディスクに書き切ってから
/// 置き換える。書けなかったときは一時ファイルを消す。ファイルがなければ作らない。
pub fn write_file(path: &Path, bytes: &[u8]) -> Result<(), SaveError> {
    write(path, bytes, false)
}

/// [`write_file`] と同じに書く。ただしファイルがなければ作る（「元の場所に保存」「別名で保存…」「複製…」）。
pub fn create_file(path: &Path, bytes: &[u8]) -> Result<(), SaveError> {
    write(path, bytes, true)
}

fn write(path: &Path, bytes: &[u8], create: bool) -> Result<(), SaveError> {
    let permissions = match fs::metadata(path) {
        Ok(metadata) => {
            // 開くだけで書かない。書き込みの権限がなければここで失敗する。
            fs::OpenOptions::new()
                .write(true)
                .open(path)
                .map_err(SaveError::from)?;
            Some(metadata.permissions())
        }
        Err(e) if create && e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(SaveError::from(e)),
    };
    let temp = temp_path(path);
    let written = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&temp)?;
        if let Some(permissions) = permissions {
            file.set_permissions(permissions)?;
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if let Err(e) = written {
        let _ = fs::remove_file(&temp);
        return Err(SaveError::from(e));
    }
    Ok(())
}

/// 書けなかった理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveError {
    kind: io::ErrorKind,
    reason: String,
    /// ファイルがなくなったため書かなかった（[`MISSING_MESSAGE`]）。
    missing: bool,
}

impl From<io::Error> for SaveError {
    fn from(error: io::Error) -> Self {
        let kind = error.kind();
        let reason = match kind {
            io::ErrorKind::PermissionDenied => "書き込みの権限がありません".to_owned(),
            io::ErrorKind::StorageFull => "ディスクの空きがありません".to_owned(),
            _ => error.to_string(),
        };
        Self {
            kind,
            reason,
            missing: false,
        }
    }
}

impl From<Unrepresentable> for SaveError {
    fn from(error: Unrepresentable) -> Self {
        Self {
            kind: io::ErrorKind::InvalidData,
            reason: error.to_string(),
            missing: false,
        }
    }
}

impl SaveError {
    /// 名称未設定の文書（パスがない）なので書かなかったこと。名称未設定の文書は最初の保存（保存先の画面）でだけ書く
    /// （`docs/spec/files.md` の「新しく作る」の「最初の保存」）。
    pub fn untitled() -> Self {
        Self {
            kind: io::ErrorKind::NotFound,
            reason: "まだ保存していない文書です".to_owned(),
            missing: false,
        }
    }

    /// ファイルがなくなったため書かなかったこと。
    pub fn missing() -> Self {
        Self {
            kind: io::ErrorKind::NotFound,
            reason: MISSING_MESSAGE.to_owned(),
            missing: true,
        }
    }

    /// ファイルがなくなったため書かなかったか。
    pub fn is_missing(&self) -> bool {
        self.missing
    }

    /// 理由（帯とダイアログの `{理由}`）。
    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// OS のエラーの種類。
    pub fn kind(&self) -> io::ErrorKind {
        self.kind
    }

    /// 帯の文言とダイアログの本文（`保存できません: {理由}`。ファイルがなくなったときは [`MISSING_MESSAGE`]）。
    pub fn message(&self) -> String {
        if self.missing {
            MISSING_MESSAGE.to_owned()
        } else {
            format!("保存できません: {}", self.reason)
        }
    }
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for SaveError {}

/// 文書の保存の状態。ウィンドウの題名・タブの未保存の印と、帯の欄の帯に出す。下端の欄の文字コードの要素にも出す。
/// 既定は、帯のない、未保存でない BOM のない `UTF-8` の文書の状態。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveStatus {
    /// 未保存（本文が最後に書いた内容と違う。同期が途切れて画面にまだ送れていない変更があるときも）。
    pub dirty: bool,
    /// 最後に書けなかったときの帯の文言（`保存できません: {理由}`）。書けたら `None`。
    pub error: Option<String>,
    /// ファイルがなくなった（[`MISSING_MESSAGE`] の帯を出す）。
    pub missing: bool,
    /// アプリの外で文書の文字コードとして正しくない内容に変わったときの、その文字コードの名前
    /// （[`invalid_encoding_message`] の帯を出す）。`not_text` と同時には立たない。
    pub invalid_encoding: Option<String>,
    /// アプリの外でテキストでない内容に変わった（[`NOT_TEXT_MESSAGE`] の帯を出す）。`invalid_encoding` と同時には
    /// 立たない。
    pub not_text: bool,
    /// 未保存の間にアプリの外でファイルが未保存の変更と重なる内容に変わり、取り込んでいない
    /// （[`EXTERNAL_CHANGE_MESSAGE`] の帯を出す）。
    pub external_change: bool,
    /// 文書の文字コードの名前（下端の欄の文字コードの要素と、開き直す一覧の ✓）。BOM の有無は `bom`。
    pub encoding: String,
    /// 文書の文字コードが BOM 付きか（BOM のある文字コードのときだけ立つ）。
    pub bom: bool,
    /// 保存するときに書く改行コード（下端の欄の改行コードの要素）。
    pub line_ending: LineEnding,
    /// 読んだファイルの LF と CRLF が混ざっていたときの、その数（[`mixed_line_endings_message`] の帯を出す）。
    /// 保存を書き終えたとき・「閉じる」で消したとき・数え直して混ざっていなかったときは `None`。
    pub mixed_line_endings: Option<MixedLineEndings>,
}

impl Default for SaveStatus {
    fn default() -> Self {
        Self {
            dirty: false,
            error: None,
            missing: false,
            invalid_encoding: None,
            not_text: false,
            external_change: false,
            encoding: Charset::UTF_8.name().to_owned(),
            bom: false,
            line_ending: LineEnding::Lf,
            mixed_line_endings: None,
        }
    }
}

/// 保存の状態が変わったことを受け取る。
pub type StatusListener = Arc<dyn Fn(&SaveStatus) + Send + Sync>;

/// 外部の変更を取り込んだことを受け取る。
pub type ImportListener = Arc<dyn Fn() + Send + Sync>;

/// アプリの外で名前・場所が変わったファイルを追いかけたことを受け取る。引数は元のパスと新しいパス。
pub type FollowListener = Arc<dyn Fn(&Path, &Path) + Send + Sync>;

/// 保存の知らせを受け取る関数。
#[derive(Clone, Default)]
pub struct Listeners {
    pub status: Option<StatusListener>,
    /// 外部の変更を取り込んだとき。追いかけたときに取り込んだのは知らせない（`followed` だけを知らせる）。
    pub imported: Option<ImportListener>,
    pub followed: Option<FollowListener>,
}

/// 新しいパスをアプリで開いているほかの文書のパスか（追いかけない）を答える関数。
pub type TakenCheck = Arc<dyn Fn(&Path) -> bool + Send + Sync>;

/// 名前の変更・移動の追いかけ方（[`Saver::start_following`]）。
#[derive(Clone)]
pub struct Following {
    pub follow: Follow,
    pub taken: TakenCheck,
}

impl fmt::Debug for Following {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Following")
            .field("follow", &self.follow)
            .finish_non_exhaustive()
    }
}

/// ファイルを読んで確かめた結果（[`Saver::check_file`]）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checked {
    /// 最後に書いた内容と同じ（自分が書いたことによる変化を含む）か、未保存の間に今の本文と同じ内容に変わったので、
    /// 文書を変えずにそれを最後に書いた内容にした。
    Unchanged,
    /// 外部の変更を取り込んだ（未保存でなかったか、未保存の変更と重ならなかった）。
    Imported,
    /// 未保存の間に、未保存の変更と重なる内容に変わったので、取り込まずに外部の変更の帯を出した（上書きの確かめでは、
    /// 重ならなくても取り込まずに尋ねた）。
    Asked,
    /// 文書の文字コードとして正しくない内容に変わっていたので取り込まなかった。
    InvalidEncoding,
    /// テキストでない（バイナリの）内容に変わっていたので取り込まなかった。
    NotText,
    /// ファイルがない。
    Missing,
    /// パスにファイルがなかったので、手がかりから得た新しいパスに文書を付け替えた（新しいパスのファイルは外部の変更と
    /// 同じに扱った）。
    Followed,
    /// 読めなかった（権限がない、など）。何も変えない。
    Unreadable,
}

/// 「複製…」で書いた内容（[`Saver::write_copy`]）。新しい文書はこれで始める。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copied {
    /// 書いた本文（改行は LF）。
    pub content: String,
    pub line_ending: LineEnding,
    pub charset: Charset,
    pub bom: bool,
}

/// 1 つの文書の保存。捨てると（[`Saver::stop`]）、それ以後は書かず、監視もやめる。
pub struct Saver {
    shared: Arc<Shared>,
    observer: String,
}

struct Shared {
    document: Arc<Document>,
    state: Mutex<State>,
    /// 書き込みと、ファイルを読んで確かめることを 1 つずつにする。
    writing: Mutex<()>,
    /// 最後に知らせた状態。知らせる順と状態の順を合わせるため、このロックの中で今の状態を読んで知らせる。
    published: Mutex<SaveStatus>,
    listeners: Listeners,
    /// 未保存の変更の控え。
    backup: Option<DocumentBackup>,
    /// 名前の変更・移動の追いかけ方（なければ追いかけない）。
    following: Option<Following>,
    /// ファイルの監視（監視しないときは `None`）。
    watcher: Mutex<Option<FileWatcher>>,
}

#[derive(Debug)]
struct State {
    /// 最後に書いた内容（文書の `last_written` の写し）。正本の変更の通知は文書のロックの中で届くので、そこで
    /// 比べられるよう、ここにも持つ。
    written: String,
    /// 本文が `written` と違う。
    changed: bool,
    /// 同期が途切れて、画面にまだ正本へ送れていない変更がある。
    unsent: bool,
    error: Option<SaveError>,
    /// ファイルがなくなった。
    missing: bool,
    /// アプリの外で文書の文字コードとして正しくない内容に変わったときの、その文字コードの名前。
    invalid_encoding: Option<&'static str>,
    /// アプリの外でテキストでない内容に変わった。
    not_text: bool,
    /// 文書の文字コードと BOM の有無と改行コード（文書の `charset`・`bom`・`line_ending` の写し。知らせる状態に入れる）。
    charset: Charset,
    bom: bool,
    line_ending: LineEnding,
    /// 改行コードが混ざっていることの帯に出す数（帯が出ていなければ `None`）。
    mixed: Option<MixedLineEndings>,
    /// 最後に数えたときの数（混ざっていなければ `None`）。読んだファイルが最後に書いた内容と同じだったときは、
    /// これと数が変わったときだけ帯を出し直す（同じファイルを読み直しても「閉じる」で消した帯を出し直さない）。
    counted: Option<MixedLineEndings>,
    /// 外部の変更の帯が出ている間の、ディスクの内容（最後に読んだファイルの内容。改行は LF）。上書きの確かめの
    /// シートで尋ねている間も持つ（`confirming`）。
    disk: Option<String>,
    /// `disk` は帯が出ていないときに上書きの確かめで読んだもので、シートの答えを待っている（帯はまだ出さない）。
    confirming: bool,
    /// `disk` を読んだときに数えた、LF と CRLF が混ざった数（「ディスクの内容にする」で帯に出す）。
    disk_mixed: Option<MixedLineEndings>,
    /// 最後に開いた・書いた・読めたときのファイルの手がかり（追いかけるとき）。
    bookmark: Option<Bookmark>,
    stopped: bool,
}

/// 読んだファイルの内容が、最後に書いた内容とも今の本文とも違い、未保存だったときの扱い。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reading {
    /// 監視の知らせ・シートの「キャンセル」: 未保存の変更と重ならなければ取り込み、重なれば帯を出す。
    Watch,
    /// メニューの「保存」・閉じる・終了の確かめの「保存」の上書きの確かめ: 取り込まずにシートで尋ねる。
    Sheet,
    /// メニューの「すべて保存」の上書きの確かめ: 取り込まずに帯を出す。
    Banner,
}

impl State {
    fn status(&self) -> SaveStatus {
        SaveStatus {
            dirty: self.changed || self.unsent,
            error: self.error.as_ref().map(SaveError::message),
            missing: self.missing,
            invalid_encoding: self.invalid_encoding.map(str::to_owned),
            not_text: self.not_text,
            external_change: self.disk.is_some() && !self.confirming,
            encoding: self.charset.name().to_owned(),
            bom: self.bom,
            line_ending: self.line_ending,
            mixed_line_endings: self.mixed,
        }
    }

    /// 読んだ内容を文書に入れたので、数えた `mixed` で改行コードが混ざっていることの帯を出し直す（混ざっていなければ
    /// 消す。「閉じる」で消したあとでも出す）。
    fn count(&mut self, mixed: Option<MixedLineEndings>) {
        self.mixed = mixed;
        self.counted = mixed;
    }

    /// 読んだファイルが文書に入れた内容と同じだった（文書は変えない）ときに数えた `mixed`。前に数えたときと数が
    /// 変わったときだけ帯を出し直す。
    fn recount(&mut self, mixed: Option<MixedLineEndings>) {
        if mixed != self.counted {
            self.count(mixed);
        }
    }

    /// 未保存か（`content` は今の本文）。
    fn unsaved(&self, content: &str) -> bool {
        content != self.written || self.unsent
    }
}

impl fmt::Debug for Saver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Saver")
            .field("document", &self.shared.document.path())
            .field("state", &*self.shared.state())
            .finish_non_exhaustive()
    }
}

/// 正本の変更を受け取る観測の名前を、保存ごとに違うものにする。
static NEXT_OBSERVER: AtomicU64 = AtomicU64::new(1);

impl Saver {
    /// `document` の保存の状態の追跡とファイルの監視を始める。状態が変わったら・外部の変更を取り込んだら
    /// `listeners` で知らせる。
    pub fn start(document: Arc<Document>, listeners: Listeners) -> Self {
        Self::start_with(document, listeners, true)
    }

    /// [`Saver::start`] と同じ。ただし `watching` が偽ならファイルを監視しない（ファイルを読んで確かめるのは
    /// [`Saver::check_file`] を呼んだときだけ。テストで監視の知らせを差し替える）。
    pub fn start_with(document: Arc<Document>, listeners: Listeners, watching: bool) -> Self {
        Self::start_backed(document, listeners, watching, None)
    }

    /// [`Saver::start_with`] と同じ。ただし `backups` があれば、未保存の間は本文の控えを書かせ、未保存でなくなったら・
    /// 閉じたら消させる。
    pub fn start_backed(
        document: Arc<Document>,
        listeners: Listeners,
        watching: bool,
        backups: Option<&Backups>,
    ) -> Self {
        Self::start_following(document, listeners, watching, backups, None)
    }

    /// [`Saver::start_backed`] と同じ。ただし `following` があれば、アプリの外で名前・場所が変わったファイルを追いかける
    /// （[`Checked::Followed`]）。
    pub fn start_following(
        document: Arc<Document>,
        listeners: Listeners,
        watching: bool,
        backups: Option<&Backups>,
        following: Option<Following>,
    ) -> Self {
        // 名称未設定の文書（パスがない）は控えず、監視も追いかけもしない（`docs/spec/files.md` の「新しく作る」）。
        let file = document.path();
        let bookmark = following
            .as_ref()
            .zip(file.as_deref())
            .and_then(|(f, path)| f.follow.remember(path));
        let backup = backups.and_then(|backups| backups.watch(&document));
        let observer = format!("save:{}", NEXT_OBSERVER.fetch_add(1, Ordering::Relaxed));
        let shared = {
            let state = document.lock();
            let written = state.last_written().to_owned();
            let changed = state.content() != written;
            let (charset, bom, line_ending) = (state.charset(), state.bom(), state.line_ending());
            let mixed = state.mixed_line_endings();
            let text: TextRef = state.doc().get_or_insert_text(CONTENT);
            let shared = Arc::new(Shared {
                document: Arc::clone(&document),
                state: Mutex::new(State {
                    written,
                    changed,
                    unsent: false,
                    error: None,
                    missing: false,
                    invalid_encoding: None,
                    not_text: false,
                    charset,
                    bom,
                    line_ending,
                    mixed,
                    counted: mixed,
                    disk: None,
                    confirming: false,
                    disk_mixed: None,
                    bookmark,
                    stopped: false,
                }),
                writing: Mutex::new(()),
                published: Mutex::new(SaveStatus {
                    dirty: changed,
                    encoding: charset.name().to_owned(),
                    bom,
                    line_ending,
                    mixed_line_endings: mixed,
                    ..SaveStatus::default()
                }),
                listeners,
                backup,
                following,
                watcher: Mutex::new(None),
            });
            if changed {
                shared.backup(true);
            }
            // 観測の関数が保存を持ち続けないよう、弱い参照にする。
            let weak: Weak<Shared> = Arc::downgrade(&shared);
            state
                .doc()
                .observe_update_v1(observer.as_str(), move |txn, _| {
                    if let Some(shared) = weak.upgrade() {
                        shared.changed(&text.get_string(txn));
                    }
                })
                .expect("文書のロックの中では、ほかのトランザクションはない");
            shared
        };
        if let Some(file) = file.filter(|_| watching) {
            let weak: Weak<Shared> = Arc::downgrade(&shared);
            let watcher = FileWatcher::start(&file, watch::DEBOUNCE, move || {
                if let Some(shared) = weak.upgrade() {
                    shared.check_file();
                }
            })
            .map_err(|e| {
                eprintln!("{} の監視を始められない: {e}", file.display());
            })
            .ok();
            *shared.watcher() = watcher;
        }
        Self { shared, observer }
    }

    /// 保存する文書。
    pub fn document(&self) -> &Arc<Document> {
        &self.shared.document
    }

    /// 今の保存の状態。
    pub fn status(&self) -> SaveStatus {
        self.shared.state().status()
    }

    /// 今の内容を書く（メニューの「保存」・帯の「元の場所に保存」）。変更がないときも書き、ファイルがなくなっていれば
    /// 作る。書く前に上書きの確かめをし、未保存でファイルが最後に書いた内容とも今の本文とも違えば書かずに
    /// [`Saved::NeedsConfirmation`] を返す。未保存でなければ外部の変更として取り込んでから書く
    /// （`ファイルが見つかりません` の帯が出ている間は確かめない）。
    pub fn save(&self) -> Result<Saved, SaveError> {
        self.shared.save(Mode::Create, Some(Reading::Sheet))
    }

    /// 未保存なら今の内容を書く（メニューの「すべて保存」。`docs/spec/files.md` の「すべて保存」）。未保存でなければ
    /// 書かない。`ファイルが見つかりません` の帯が出ていれば書かずに帯を残し、ファイルがなくなっていても作らない。
    /// 書く前に上書きの確かめをし、要れば書かずに外部の変更の帯を出す（シートは出さない）。書けなかったときは
    /// [`Saver::save`] と同じに帯を出す。
    pub fn save_unsaved(&self) -> SavedUnsaved {
        self.shared.save_unsaved()
    }

    /// 上書きの確かめの「上書き保存」: 確かめずに今の内容を書く。ファイルがなくなっていれば作る。書けなかったときは、
    /// シートを出す前に帯が出ていなかったら、シートのために読んだ内容を [`Saver::cancel_overwrite`] と同じに扱う。
    pub fn overwrite(&self) -> Result<(), SaveError> {
        self.shared.save(Mode::Create, None).map(|_| ())
    }

    /// 今の内容を書く（閉じる・終了の確かめの「保存」「すべて保存」）。ファイルがなくなっていれば、作らずに
    /// [`SaveError::missing`] を返す。上書きの確かめは [`Saver::save`] と同じ。
    pub fn write_for_close(&self) -> Result<Saved, SaveError> {
        if self.status().missing {
            return Err(SaveError::missing());
        }
        self.shared.save(Mode::Existing, Some(Reading::Sheet))
    }

    /// 閉じる・終了の確かめから出した上書きの確かめの「上書き保存」: 確かめずに今の内容を書く。ファイルがなくなって
    /// いれば作らない。書けなかったときは [`Saver::overwrite`] と同じ。
    pub fn overwrite_for_close(&self) -> Result<(), SaveError> {
        if self.status().missing {
            return Err(SaveError::missing());
        }
        self.shared.save(Mode::Existing, None).map(|_| ())
    }

    /// 外部の変更の帯・上書きの確かめの「ディスクの内容にする」: 文書を今の本文からディスクの内容への差分で
    /// ディスクの内容にし、それを最後に書いた内容にする。帯と未保存の印が消える。ファイルには書かない。
    /// 帯が出ていないとき（その間にファイルが元に戻った、など）は何もしない。
    pub fn use_disk(&self) {
        self.shared.resolve(true);
    }

    /// 外部の変更の帯の「自分の内容を残す」: 文書は変えず、ディスクの内容を最後に書いた内容にして帯を消す。
    /// 帯が出ていないときは何もしない。
    pub fn keep_mine(&self) {
        self.shared.resolve(false);
    }

    /// 改行コードが混ざっていることの帯の「閉じる」: 帯を消す。文書・ファイル・未保存の印は変えない。
    pub fn dismiss_mixed_line_endings(&self) {
        self.shared.state().mixed = None;
        self.shared.publish(false);
    }

    /// 上書きの確かめのシートの「キャンセル」: 何も書かない。シートを出す前に帯が出ていなかったら、シートのために
    /// 読んだ内容を監視で知ったときと同じに扱う（未保存の変更と重なれば帯を出し、重ならなければ取り込んで知らせる）。
    /// 帯が出ていたとき・シートで尋ねていないときは何もしない。
    pub fn cancel_overwrite(&self) {
        self.shared.cancel_overwrite();
    }

    /// 今の内容を `path`（シンボリックリンクを解決したパス）に書き、文書をそのパスの文書にする（メニューの「別名で保存…」と
    /// 帯の「別の場所に保存」）。上書きの確かめはしない。ウィンドウの題名・監視の先が変わり、帯をすべて消す。
    /// 書けなかったときはパスを変えない（`保存できません: {理由}` の帯を出す）。
    pub fn save_as(&self, path: &Path) -> Result<(), SaveError> {
        self.shared.save_as(path)?;
        self.shared.watch_current_path();
        Ok(())
    }

    /// 名称未設定の文書の今の内容を `path`（シンボリックリンクを解決したパス）に、改行 LF・BOM のない UTF-8（名称未設定の
    /// 文書の改行コード・文字コード）で書き、文書をそのパスの文書にする（`docs/spec/files.md` の「新しく作る」の
    /// 「最初の保存」）。書き方は「別名で保存…」と同じ（[`create_file`]）。書けなかったときは文書を変えず、帯も出さない
    /// （呼ぶ側がダイアログで知らせる）。書いたら `true`、やめたあとは書かずに `false`。この保存は監視も控えもしないので、
    /// 書けたら呼ぶ側が保存を始め直す。
    pub fn save_first(&self, path: &Path) -> Result<bool, SaveError> {
        self.shared.save_first(path)
    }

    /// 文書のファイルを `to`（新しいパス）に動かし、文書をそのパスの文書にする（メニューの「名称変更…」「移動…」。
    /// `docs/spec/files.md` の「名称変更と移動」）。ファイルの中身は書かない。最後に書いた内容・未保存の印・帯はそのまま
    /// にし、ウィンドウの題名・監視の先が変わる。控えは、元のパスの控えを消し、未保存なら 1 秒後に新しいパスの控えを書く。
    /// 動かせなかったときは何も変えない。やめたあとは動かさずに `None`。
    pub fn relocate(&self, to: &Path) -> Result<Option<Relocated>, SaveError> {
        let relocated = self.shared.relocate(to)?;
        if relocated.is_some() {
            self.shared.watch_current_path();
        }
        Ok(relocated)
    }

    /// 今の内容を `path`（シンボリックリンクを解決したパス）に、文書の改行コード・文字コード・BOM で書く（メニューの
    /// 「複製…」）。文書は変えない（パス・最後に書いた内容・帯・未保存の印はそのまま）。上書きの確かめはしない。書いた
    /// 内容を返す。やめたあとは書かずに `None`。
    pub fn write_copy(&self, path: &Path) -> Result<Option<Copied>, SaveError> {
        self.shared.write_copy(path)
    }

    /// 文字コードを指定して開き直す（`docs/spec/files.md` の「文字コード」の「開き直す」）。ファイルを `charset` で読み
    /// （推測もバイナリの判定もしない。先頭が `charset` の BOM なら除いて BOM 付きにする）、今の本文から読んだ内容への
    /// 差分を外部の変更と同じ出どころで入れ（エージェントの編集の記録・人間の取り消しには入らない）、それを最後に書いた
    /// 内容にして、文書の文字コード・BOM・改行コードを変え、帯を消す。未保存かは確かめない（確かめは呼ぶ側）。
    /// 読めない・`charset` として正しくない・`ファイルが見つかりません` の帯が出ているときは何も変えない。
    pub fn reopen(&self, charset: Charset) -> Result<(), ReopenError> {
        self.shared.reopen(charset)
    }

    /// 最後に保存した版に戻す（`docs/spec/files.md` の「最後に保存した版に戻す」）。ディスクのファイルの今の内容を文書の
    /// 文字コードで読み（推測し直さない。バイナリの判定は外部の変更と同じ。BOM はその文字コードの BOM があるかで決める）、
    /// [`Saver::reopen`] と同じく今の本文からの差分を外部の変更と同じ出どころで入れ、それを最後に書いた内容にして、
    /// 改行コード・BOM を決め直し、帯を消す。ファイルには書かない。未保存かは確かめない（確かめは呼ぶ側）。
    /// ファイルがなければ `ファイルが見つかりません` の帯を出して [`RevertError::Missing`]。読めない・テキストでない・
    /// 文書の文字コードとして正しくない・帯が出ているときは文書を変えない。
    pub fn revert(&self) -> Result<(), RevertError> {
        self.shared.revert()
    }

    /// ファイルを読み、最後に書いた内容と比べる。違えば、未保存でないか未保存の変更と重ならなければ外部の変更として
    /// 取り込み、重なれば外部の変更の帯を出す（ファイルの監視から呼ぶ）。ファイルがなければ、追いかけられれば新しい
    /// パスに付け替えて [`Checked::Followed`]、追いかけられなければ `ファイルが見つかりません` の帯を出す。
    pub fn check_file(&self) -> Checked {
        self.shared.check_file()
    }

    /// 今の本文が未保存なら控えを書かせ（待ち直す）、そうでなければ消させる（控えから復元して開いたあと）。
    pub(crate) fn sync_backup(&self) {
        let _document = self.shared.document.lock();
        let changed = self.shared.state().changed;
        self.shared.backup(changed);
    }

    /// 画面にまだ正本へ送れていない変更があるか（同期が途切れている間）を受け取る。ある間は未保存の印を出す。
    pub fn set_unsent(&self, unsent: bool) {
        self.shared.state().unsent = unsent;
        self.shared.publish(false);
    }

    /// 保存の状態の追跡とファイルの監視をやめる。それ以後は書かない（書いている途中なら書き終わるのを待つ）。
    /// 何度呼んでもよい。
    pub fn stop(&self) {
        {
            let _writing = self.shared.writing();
            let mut state = self.shared.state();
            if state.stopped {
                return;
            }
            state.stopped = true;
        }
        if let Some(backup) = &self.shared.backup {
            backup.stop();
        }
        // 監視のロックを外してから捨てる。
        let watcher = self.shared.watcher().take();
        drop(watcher);
        let state = self.shared.document.lock();
        let _ = state.doc().unobserve_update_v1(self.observer.as_str());
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        self.stop();
    }
}

/// 書くときに、ファイルがなければ作るか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// 閉じる・終了の確かめ。ファイルがなければ作らず、なくなったことにする。
    Existing,
    /// 「保存」・「元の場所に保存」。ファイルがなければ作る。
    Create,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn writing(&self) -> MutexGuard<'_, ()> {
        self.writing.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn watcher(&self) -> MutexGuard<'_, Option<FileWatcher>> {
        self.watcher.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 監視の先を文書の今のパスにする。
    fn watch_current_path(&self) {
        if let Some(watcher) = &*self.watcher()
            && let Some(path) = self.document.path()
        {
            watcher.set_path(&path);
        }
    }

    /// 文書の今のパスのファイルの手がかりを覚え直す（追いかけるとき。書き込みのロックの中で呼ぶ）。
    fn remember(&self) {
        if let Some(following) = &self.following
            && let Some(path) = self.document.path()
        {
            let bookmark = following.follow.remember(&path);
            self.state().bookmark = bookmark;
        }
    }

    /// 正本が変わって本文が `content` になった（文書のロックの中から呼ばれる）。
    fn changed(&self, content: &str) {
        let changed = {
            let mut state = self.state();
            state.changed = content != state.written;
            state.changed
        };
        self.backup(changed);
        self.publish(false);
    }

    /// 控えに、本文が未保存のまま変わったか（`changed`）、未保存でなくなったかを知らせる（文書のロックの中で呼び、
    /// 本文の変更と同じ順に届ける）。
    fn backup(&self, changed: bool) {
        if let Some(backup) = &self.backup {
            if changed {
                backup.touch();
            } else {
                backup.clean();
            }
        }
    }

    /// 今の状態が最後に知らせたものと違えば（`force` なら同じでも）知らせる。
    fn publish(&self, force: bool) {
        let mut published = self.published.lock().unwrap_or_else(|e| e.into_inner());
        let status = self.state().status();
        if force || *published != status {
            *published = status.clone();
            if let Some(listener) = &self.listeners.status {
                listener(&status);
            }
        }
    }

    /// 今の内容と、書くバイト列（本文に文書の改行コードを当て、文書の文字コードと BOM で書いたもの）。表せない文字が
    /// あれば、その理由のエラー（`保存できません: {文字コードの名前} で表せない文字があります（…）`）。
    fn snapshot(&self) -> Result<(String, Vec<u8>), SaveError> {
        let document = self.document.lock();
        let content = document.content();
        let bytes = text::encode(
            &content,
            document.line_ending(),
            document.charset(),
            document.bom(),
        )?;
        Ok((content, bytes))
    }

    /// 書こうとした結果を状態に入れる。書けたら `content` を最後に書いた内容にし、帯（書けなかった・なくなった・
    /// 文字コードとして正しくない・テキストでない）を消す。`moved` は書けたときに文書のパスを変える先。
    fn record(&self, content: String, result: &Result<(), SaveError>, moved: Option<PathBuf>) {
        match result {
            Ok(()) => {
                // 書いている間に変わった分は未保存のまま残すよう、文書のロックの中で今の本文と比べ直す。
                let mut document = self.document.lock();
                if let Some(path) = moved {
                    self.document.set_path(path);
                }
                let current = document.content();
                document.set_last_written(content.clone());
                let changed = current != content;
                {
                    let mut state = self.state();
                    state.changed = changed;
                    state.written = content;
                    state.error = None;
                    state.missing = false;
                    state.invalid_encoding = None;
                    state.not_text = false;
                    state.disk = None;
                    state.confirming = false;
                    // ファイルの改行が文書の改行コードにそろった。
                    state.count(None);
                }
                self.backup(changed);
                drop(document);
                self.remember();
            }
            Err(e) if e.is_missing() => {
                let mut state = self.state();
                if !state.missing {
                    state.error = None;
                }
                state.missing = true;
            }
            Err(e) => self.state().error = Some(e.clone()),
        }
    }

    /// 今の内容を書く。`check` があれば、書く前に上書きの確かめをする（要るときの扱いは `check`）。
    fn save(&self, mode: Mode, check: Option<Reading>) -> Result<Saved, SaveError> {
        let _writing = self.writing();
        self.save_locked(mode, check)
    }

    /// 未保存なら、上書きの確かめをしてから書く（メニューの「すべて保存」）。ファイルがなくなっていれば作らない。
    fn save_unsaved(&self) -> SavedUnsaved {
        let _writing = self.writing();
        {
            let state = self.state();
            let status = state.status();
            if state.stopped || !status.dirty {
                return SavedUnsaved::NotUnsaved;
            }
            if status.missing {
                return SavedUnsaved::Missing;
            }
        }
        match self.save_locked(Mode::Existing, Some(Reading::Banner)) {
            Ok(Saved::Written) => SavedUnsaved::Written,
            Ok(Saved::NeedsConfirmation) => SavedUnsaved::ExternalChange,
            Err(e) if e.is_missing() => SavedUnsaved::Missing,
            Err(e) => SavedUnsaved::Failed(e),
        }
    }

    /// [`Shared::save`] の中身（書き込みのロックの中で呼ぶ）。
    fn save_locked(&self, mode: Mode, check: Option<Reading>) -> Result<Saved, SaveError> {
        if self.state().stopped {
            return Ok(Saved::Written);
        }
        if let Some(reading) = check
            && !self.state().missing
        {
            // 表せない文字は、ファイルを読む前（上書きの確かめより先）に見つけ、シートを出さない。
            if let Err(e) = self.snapshot() {
                self.record(String::new(), &Err(e.clone()), None);
                self.publish(false);
                return Err(e);
            }
            match self.check_before_writing(reading) {
                Ok(true) => {}
                Ok(false) => return Ok(Saved::NeedsConfirmation),
                Err(e) => return Err(e),
            }
        }
        let Some(path) = self.document.path() else {
            return Err(SaveError::untitled());
        };
        let (content, result) = match self.snapshot() {
            Ok((content, bytes)) => {
                let result = match mode {
                    Mode::Existing => write_file(&path, &bytes).map_err(|e| {
                        if e.kind() == io::ErrorKind::NotFound {
                            SaveError::missing()
                        } else {
                            e
                        }
                    }),
                    Mode::Create => create_file(&path, &bytes),
                };
                (content, result)
            }
            Err(e) => (String::new(), Err(e)),
        };
        self.record(content, &result, None);
        // シートの「上書き保存」で書けなかったら、シートのために読んだ内容を「キャンセル」と同じに扱う。
        let checked = match &result {
            Err(e) if check.is_none() => self.settle_sheet(e.is_missing()),
            _ => None,
        };
        self.publish(false);
        if checked == Some(Checked::Imported) {
            self.notify_imported();
        }
        result.map(|()| Saved::Written)
    }

    /// シートで尋ねていて帯が出ていなかったら、シートの答え（「キャンセル」・書けなかった「上書き保存」）のあとに、
    /// シートのために読んだ内容を監視で知ったときと同じに扱う（書き込みのロックの中で呼ぶ。知らせはしない）。
    /// `missing` ならファイルがなくなったので読んだ内容は捨てる。尋ねていなければ `None`。
    fn settle_sheet(&self, missing: bool) -> Option<Checked> {
        let disk = {
            let mut state = self.state();
            if !std::mem::take(&mut state.confirming) {
                return None;
            }
            let disk_mixed = state.disk_mixed.take();
            state.disk.take().map(|disk| (disk, disk_mixed))
        }?;
        if missing {
            return None;
        }
        Some(self.external(disk.0, disk.1, Reading::Watch))
    }

    /// 上書きの確かめ（書き込みのロックの中で呼ぶ）。ファイルを文書の文字コードで読み、最後に書いた内容か今の本文と
    /// 同じなら（バイナリ・文書の文字コードとして正しくないときも）書いてよいとして `true` を返す。違えば外部の変更として扱い（未保存なら `reading` のとおり
    /// シートか帯で尋ねる）、未保存なら `false` を返す。未保存でなければ取り込んだあとの本文がファイルと同じになるので、
    /// 書いてよい。ファイルがない・読めないときは書かずに、その帯を出してエラーを返す。
    fn check_before_writing(&self, reading: Reading) -> Result<bool, SaveError> {
        let path = self.document.path().ok_or_else(SaveError::untitled)?;
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.mark_missing();
                self.publish(false);
                return Err(SaveError::missing());
            }
            Err(e) => {
                let error = SaveError::from(e);
                self.state().error = Some(error.clone());
                self.publish(false);
                return Err(error);
            }
        };
        let Ok((theirs, mixed)) = self.decode(bytes) else {
            return Ok(true);
        };
        let checked = self.external(theirs, mixed, reading);
        self.publish(false);
        match checked {
            Checked::Asked => Ok(false),
            Checked::Imported => {
                self.notify_imported();
                Ok(true)
            }
            _ => Ok(true),
        }
    }

    /// 外部の変更の帯への答え。`use_disk` なら文書をディスクの内容にし、そうでなければ文書を変えない。どちらも
    /// ディスクの内容を最後に書いた内容にして帯を消す。
    fn resolve(&self, use_disk: bool) {
        let _writing = self.writing();
        {
            let mut document = self.document.lock();
            let Some(disk) = self.state().disk.take() else {
                return;
            };
            self.state().confirming = false;
            let disk_mixed = self.state().disk_mixed.take();
            // 入れる変更の通知（`changed`）で比べる相手を先にディスクの内容にし、途中の状態を知らせない。
            self.state().written = disk.clone();
            if use_disk {
                document.reload_external(&disk);
            } else {
                document.set_last_written(disk.clone());
            }
            let changed = document.content() != disk;
            {
                let mut state = self.state();
                state.changed = changed;
                state.written = disk;
                if use_disk {
                    state.count(disk_mixed);
                } else {
                    // 帯の表示は変えずに、最後に数えた数だけ読んだディスクの内容のものにそろえる（内容の変わらない
                    // 読み直しで、閉じた帯を出し直さない）。
                    state.counted = disk_mixed;
                }
            }
            self.backup(changed);
        }
        self.publish(false);
    }

    /// ファイルがなくなったことにする。外部の変更の帯は消す（比べるディスクの内容がない）。
    fn mark_missing(&self) {
        let mut state = self.state();
        if !state.missing {
            state.error = None;
        }
        state.missing = true;
        state.disk = None;
        state.confirming = false;
    }

    /// 上書きの確かめのシートの「キャンセル」（[`Saver::cancel_overwrite`]）。
    fn cancel_overwrite(&self) {
        let _writing = self.writing();
        if self.state().stopped {
            return;
        }
        let Some(checked) = self.settle_sheet(false) else {
            return;
        };
        self.publish(false);
        if checked == Checked::Imported {
            self.notify_imported();
        }
    }

    fn notify_imported(&self) {
        if let Some(imported) = &self.listeners.imported {
            imported();
        }
    }

    /// 今の内容を `path` に書き、書けたら文書のパスを変える。
    fn save_as(&self, path: &Path) -> Result<(), SaveError> {
        let _writing = self.writing();
        if self.state().stopped {
            return Ok(());
        }
        let (content, result) = match self.snapshot() {
            Ok((content, bytes)) => (content, create_file(path, &bytes)),
            Err(e) => (String::new(), Err(e)),
        };
        let moved = result.is_ok().then(|| crate::document::resolve(path));
        self.record(content, &result, moved);
        // 題名（ファイル名）が変わるので、状態が同じでも知らせる。
        self.publish(result.is_ok());
        result
    }

    /// [`Saver::save_first`] の中身。
    fn save_first(&self, path: &Path) -> Result<bool, SaveError> {
        let _writing = self.writing();
        if self.state().stopped {
            return Ok(false);
        }
        let (content, bytes) = self.snapshot()?;
        create_file(path, &bytes)?;
        self.record(content, &Ok(()), Some(crate::document::resolve(path)));
        // 題名（ファイル名）が変わるので、状態が同じでも知らせる。
        self.publish(true);
        Ok(true)
    }

    /// 文書のファイルを `to` に動かし、動かせたら文書のパスを変える。動かしたことによるファイルの変化は、書き込みの
    /// ロックの中でパスを変えるので、監視の知らせで読むときには新しいパスを読む（外部の変更とも、なくなったこととも
    /// 扱わない）。
    fn relocate(&self, to: &Path) -> Result<Option<Relocated>, SaveError> {
        let _writing = self.writing();
        if self.state().stopped {
            return Ok(None);
        }
        let from = self.document.path().ok_or_else(SaveError::untitled)?;
        let relocated = crate::relocate::relocate_file(&from, to)?;
        self.repoint(to.to_owned());
        self.remember();
        // 題名（ファイル名）が変わるので、状態が同じでも知らせる。
        self.publish(true);
        Ok(Some(relocated))
    }

    /// 今の内容を `path` に書き、文書は変えない。
    fn write_copy(&self, path: &Path) -> Result<Option<Copied>, SaveError> {
        let _writing = self.writing();
        if self.state().stopped {
            return Ok(None);
        }
        let (copied, bytes) = {
            let document = self.document.lock();
            let copied = Copied {
                content: document.content(),
                line_ending: document.line_ending(),
                charset: document.charset(),
                bom: document.bom(),
            };
            let bytes = text::encode(
                &copied.content,
                copied.line_ending,
                copied.charset,
                copied.bom,
            )?;
            (copied, bytes)
        };
        create_file(path, &bytes)?;
        Ok(Some(copied))
    }

    /// ファイルを読んで確かめる。
    fn check_file(&self) -> Checked {
        let _writing = self.writing();
        if self.state().stopped {
            return Checked::Unchanged;
        }
        let Some(path) = self.document.path() else {
            return Checked::Unchanged;
        };
        let checked = match fs::read(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => match self.follow(&path) {
                Some(followed) => followed,
                None => {
                    self.mark_missing();
                    Checked::Missing
                }
            },
            Err(e) => {
                eprintln!("{} を読めない: {e}", path.display());
                Checked::Unreadable
            }
            Ok(bytes) => {
                self.remember();
                self.take_read(bytes)
            }
        };
        if checked == Checked::Followed {
            // 題名（ファイル名）が変わるので、状態が同じでも知らせる。内容を取り込んだときも、追いかけた知らせだけを出す。
            self.publish(true);
            if let Some(followed) = &self.listeners.followed
                && let Some(to) = self.document.path()
            {
                followed(&path, &to);
            }
            return checked;
        }
        self.publish(false);
        if checked == Checked::Imported {
            self.notify_imported();
        }
        checked
    }

    /// 読めたファイルの中身 `bytes` を外部の変更として扱う（書き込みのロックの中で呼ぶ。知らせはしない）。
    fn take_read(&self, bytes: Vec<u8>) -> Checked {
        match self.decode(bytes) {
            Err(reason) => {
                // 外で書かれた内容を、人間が保存するまで上書きしない。最後に書いた内容も変えない。帯は後に読んだ
                // 内容に合う方だけを出す。
                let charset = self.document.lock().charset();
                let mut state = self.state();
                state.missing = false;
                state.invalid_encoding = (reason == NotText::Invalid).then(|| charset.name());
                state.not_text = reason == NotText::Binary;
                state.disk = None;
                state.confirming = false;
                match reason {
                    NotText::Binary => Checked::NotText,
                    NotText::Invalid => Checked::InvalidEncoding,
                }
            }
            Ok((content, mixed)) => self.external(content, mixed, Reading::Watch),
        }
    }

    /// パス `from` にファイルがないとき: 手がかりから今の場所を得て、条件（ファイルがある・ゴミ箱の中でない・ほかの
    /// 開いている文書のパスでない）を満たせば、「名称変更…」と同じく文書をそのパスの文書にし（控えの書き先・監視の先も
    /// 変える）、新しいパスのファイルを外部の変更と同じに扱って [`Checked::Followed`] を返す。追いかけられなければ何も
    /// 変えずに `None`（書き込みのロックの中で呼ぶ。知らせはしない）。
    fn follow(&self, from: &Path) -> Option<Checked> {
        let following = self.following.as_ref()?;
        let bookmark = self.state().bookmark.clone()?;
        let to = following.follow.target(&bookmark, from)?;
        if (following.taken)(&to) {
            return None;
        }
        let bytes = fs::read(&to)
            .map_err(|e| eprintln!("追いかけた {} を読めない: {e}", to.display()))
            .ok()?;
        // アプリの中の名称変更・移動（`relocate`）と同じ付け替え。
        self.repoint(to);
        self.watch_current_path();
        self.remember();
        self.take_read(bytes);
        Some(Checked::Followed)
    }

    /// 文書のパスを `to` に付け替え、控えの書き先を新しいパスにする（未保存なら待ってから新しいパスに書き、元のパスの
    /// 控えを消す）。書き込みのロックの中で呼ぶ。アプリの中の名称変更・移動（`relocate`）とアプリの外の名前の変更・移動の
    /// 追いかけ（`follow`）で同じ付け替えにする。監視の先・ブックマークは呼ぶ側が張り直す。
    fn repoint(&self, to: PathBuf) {
        let document = self.document.lock();
        self.document.set_path(to);
        let changed = document.content() != self.state().written;
        self.backup(changed || self.state().unsent);
    }

    /// [`Saver::reopen`] の中身。
    fn reopen(&self, charset: Charset) -> Result<(), ReopenError> {
        let _writing = self.writing();
        {
            let state = self.state();
            if state.stopped {
                return Err(ReopenError::Closed);
            }
            if state.missing {
                return Err(ReopenError::Missing);
            }
        }
        // ファイルがなくなっていたときの帯は、監視の知らせ（`check_file`）で出す。
        // 名称未設定の文書には読み直すファイルがない（シートは出さない）。
        let path = self.document.path().ok_or(ReopenError::Closed)?;
        let bytes = fs::read(path).map_err(ReopenError::Unreadable)?;
        let decoded =
            text::decode_with(bytes, charset).map_err(|_| ReopenError::Invalid(charset))?;
        self.take_reloaded(decoded);
        Ok(())
    }

    /// [`Saver::revert`] の中身。
    fn revert(&self) -> Result<(), RevertError> {
        let _writing = self.writing();
        {
            let state = self.state();
            if state.stopped {
                return Err(RevertError::Closed);
            }
            if state.missing {
                return Err(RevertError::Missing);
            }
        }
        // 名称未設定の文書には戻すファイルがない（シートは出さない）。
        let path = self.document.path().ok_or(RevertError::Closed)?;
        let bytes = match fs::read(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                // 監視の知らせを待たずに帯を出す（以後は監視で知ったときと同じ）。
                self.mark_missing();
                self.publish(false);
                return Err(RevertError::Missing);
            }
            Err(e) => return Err(RevertError::Unreadable(e)),
            Ok(bytes) => bytes,
        };
        // 文書の文字コードで読み、推測し直さない。バイナリの判定は外部の変更と同じ（UTF-16 の文書ではしない）。
        let charset = self.document.lock().charset();
        if !charset.is_utf16() && text::is_binary(&bytes) {
            return Err(RevertError::NotText);
        }
        let decoded =
            text::decode_with(bytes, charset).map_err(|_| RevertError::Invalid(charset))?;
        self.take_reloaded(decoded);
        Ok(())
    }

    /// 読み直した内容 `decoded` を、今の本文からの差分で出どころ external の 1 つの変更として入れ（エージェントの編集の
    /// 記録・人間の取り消しには入らない）、最後に書いた内容にし、文書の文字コード・BOM・改行コードを `decoded` のものに
    /// して、帯を消す（開き直す・最後に保存した版に戻す。書き込みのロックの中で呼ぶ）。
    fn take_reloaded(&self, decoded: text::Decoded) {
        {
            // 決めてから入れ終えるまで文書のロックを離さないので、間にほかの変更は割り込まない。
            let mut document = self.document.lock();
            // 入れる変更の通知（`changed`）で比べる相手を先に読んだ内容にし、途中の状態を知らせない。
            self.state().written = decoded.content.clone();
            document.reload_external(&decoded.content);
            document.set_encoding(decoded.charset, decoded.bom, decoded.line_ending);
            let changed = document.content() != decoded.content;
            {
                let mut state = self.state();
                state.written = decoded.content;
                state.changed = changed;
                state.charset = decoded.charset;
                state.bom = decoded.bom;
                state.line_ending = decoded.line_ending;
                state.count(decoded.mixed);
                state.error = None;
                state.invalid_encoding = None;
                state.not_text = false;
                state.disk = None;
                state.confirming = false;
            }
            self.backup(changed);
        }
        self.publish(false);
    }

    /// 読んだファイルの中身を、文書の文字コードで読む（推測し直さない）。LF と CRLF が混ざっていれば、その数も返す。
    fn decode(&self, bytes: Vec<u8>) -> Result<(String, Option<MixedLineEndings>), NotText> {
        let (charset, bom) = {
            let document = self.document.lock();
            (document.charset(), document.bom())
        };
        text::decode_counting(bytes, charset, bom)
    }

    /// 読んだ内容 `theirs`（文書の文字コードで読み、改行は LF にしたもの）を、読んだ時点の文書が未保存かどうかと、未保存なら `reading` で扱う
    /// （書き込みのロックの中で呼ぶ）。知らせはしない。`mixed` は読んだ内容の LF と CRLF が混ざった数で、取り込んだら
    /// 改行コードが混ざっていることの帯を出し直す。
    fn external(
        &self,
        theirs: String,
        mixed: Option<MixedLineEndings>,
        reading: Reading,
    ) -> Checked {
        // 文書のロックの中で比べ、重なるかを決めて入れ、最後に書いた内容と未保存かをそろえる。決めてから入れ終える
        // までロックを離さないので、間にほかの変更は割り込まない。入れた変更の通知（`changed`）も、このロックの中で届く。
        let mut document = self.document.lock();
        let content = document.content();
        {
            let mut state = self.state();
            state.missing = false;
            state.invalid_encoding = None;
            state.not_text = false;
            if theirs == state.written {
                // 帯が出ていれば、ファイルが元に戻ったので消す。未保存の印はそのまま。
                state.disk = None;
                state.disk_mixed = None;
                state.confirming = false;
                state.recount(mixed);
                return Checked::Unchanged;
            }
            if theirs == content {
                // 未保存の間に今の本文と同じ内容に書かれた（エージェントが同じ変更をファイルにも書いた、など）。
                document.set_last_written(theirs.clone());
                state.written = theirs;
                state.changed = false;
                state.disk = None;
                state.disk_mixed = None;
                state.confirming = false;
                state.recount(mixed);
                drop(state);
                self.backup(false);
                return Checked::Unchanged;
            }
            if state.unsaved(&content) {
                if state.disk.is_some() {
                    // 帯が出ている（シートで尋ねている）間は、重ならなくなっても取り込まずにディスクの内容を差し替える。
                    state.disk = Some(theirs);
                    state.disk_mixed = mixed;
                    return Checked::Asked;
                }
                let ask = match reading {
                    // 今の本文は上で読んだもの（保存の状態のロックの中では正本のトランザクションを取らない）。
                    Reading::Watch => merge::overlaps(document.last_written(), &content, &theirs),
                    Reading::Sheet | Reading::Banner => true,
                };
                if ask {
                    state.confirming = reading == Reading::Sheet;
                    state.disk = Some(theirs);
                    state.disk_mixed = mixed;
                    return Checked::Asked;
                }
            }
            // 取り込みの通知で比べる相手を先に読んだ内容にし、途中の状態（未保存）を知らせない。
            state.written = theirs.clone();
            state.disk = None;
            state.disk_mixed = None;
            state.confirming = false;
            state.count(mixed);
        }
        document.import_external(self.document.path().as_deref(), &theirs);
        let written = document.last_written().to_owned();
        let changed = document.content() != written;
        let mut state = self.state();
        state.written = written;
        state.changed = changed;
        Checked::Imported
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };

    use yrs::{Text, Transact};

    use super::*;
    use crate::document::Registry;

    fn open(bytes: &[u8]) -> (tempfile::TempDir, PathBuf, Arc<Document>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        fs::write(&path, bytes).unwrap();
        let (document, _) = Registry::new().open(&path).unwrap();
        (dir, path, document)
    }

    fn append(document: &Document, chunk: &str) {
        let state = document.lock();
        let text = state.doc().get_or_insert_text(CONTENT);
        let len = text.len(&state.doc().transact());
        text.insert(&mut state.doc().transact_mut(), len, chunk);
    }

    fn status_only(listener: StatusListener) -> Listeners {
        Listeners {
            status: Some(listener),
            ..Listeners::default()
        }
    }

    fn statuses() -> (StatusListener, mpsc::Receiver<SaveStatus>) {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let listener: StatusListener = Arc::new(move |status: &SaveStatus| {
            let _ = tx.lock().unwrap().send(status.clone());
        });
        (listener, rx)
    }

    fn wait_until(mut condition: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if condition() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        condition()
    }

    #[cfg(unix)]
    fn set_mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    /// 権限を外しても書けてしまう（root で動いている）か。
    #[cfg(unix)]
    fn writable_anyway(path: &Path) -> bool {
        fs::OpenOptions::new().write(true).open(path).is_ok()
    }

    /// 帯のない、未保存でない Shift_JIS の文書の状態。
    fn sjis_status() -> SaveStatus {
        SaveStatus {
            encoding: "Shift_JIS".into(),
            ..SaveStatus::default()
        }
    }

    #[test]
    fn 画面へは改行コードを_lf_か_crlf_で渡す() {
        let status = SaveStatus {
            line_ending: LineEnding::CrLf,
            ..SaveStatus::default()
        };
        let json = serde_json::to_value(&status).unwrap();
        assert_eq!(json["lineEnding"], "CRLF");
        assert_eq!(json["encoding"], "UTF-8");
        let json = serde_json::to_value(SaveStatus::default()).unwrap();
        assert_eq!(json["lineEnding"], "LF");
    }

    #[test]
    fn 題名は未保存のときだけファイル名の後ろに印を付ける() {
        assert_eq!(window_title("a.md", true), "a.md ●");
        assert_eq!(window_title("a.md", false), "a.md");
    }

    #[test]
    fn 開いたときの文字コードと改行コードで書く() {
        // 「日本語\r\n」の Shift_JIS。
        let (_dir, path, document) =
            open(b"\x93\xFA\x96\x7B\x8C\xEA\r\n\x93\xF1\x8D\x73\x96\xDA\r\n");
        let saver = Saver::start_with(Arc::clone(&document), Listeners::default(), false);
        append(&document, "あ");

        saver.save().unwrap();

        assert_eq!(
            fs::read(&path).unwrap(),
            b"\x93\xFA\x96\x7B\x8C\xEA\r\n\x93\xF1\x8D\x73\x96\xDA\r\n\x82\xA0"
        );
        assert_eq!(
            saver.status(),
            SaveStatus {
                line_ending: LineEnding::CrLf,
                ..sjis_status()
            },
            "下端の欄の改行コードの要素に CRLF を出させる"
        );
    }

    #[test]
    fn 表せない文字があればファイルを読まずに書かず_消して保存したら書いて帯を消す() {
        let sjis = b"\x93\xFA\x96\x7B\x8C\xEA\n\x93\xF1\x8D\x73\x96\xDA\n";
        let (_dir, path, document) = open(sjis);
        let saver = Saver::start_with(Arc::clone(&document), Listeners::default(), false);
        append(&document, "😀");
        // 上書きの確かめより先に見つけるので、ファイルが変わっていてもシートを出さない。
        let changed = b"\x93\xFA\x96\x7B\n";
        fs::write(&path, changed).unwrap();

        let error = saver.save().unwrap_err();

        let message = "保存できません: Shift_JIS で表せない文字があります（3 行 1 列の「😀」）";
        assert_eq!(error.message(), message);
        assert_eq!(fs::read(&path).unwrap(), changed);
        assert_eq!(
            saver.status(),
            SaveStatus {
                dirty: true,
                error: Some(message.to_owned()),
                ..sjis_status()
            }
        );
        assert_eq!(saver.write_for_close().unwrap_err().message(), message);
        assert_eq!(fs::read(&path).unwrap(), changed);

        fs::write(&path, sjis).unwrap();
        {
            let state = document.lock();
            let text = state.doc().get_or_insert_text(CONTENT);
            let len = text.len(&state.doc().transact());
            text.remove_range(&mut state.doc().transact_mut(), len - 2, 2);
        }
        append(&document, "追記");
        saver.save().unwrap();
        assert_eq!(
            fs::read(&path).unwrap(),
            [sjis.as_slice(), b"\x92\xC7\x8B\x4C"].concat()
        );
        assert_eq!(saver.status(), sjis_status());
    }

    #[test]
    fn 一時ファイルは同じフォルダのドットで始まる名前() {
        assert_eq!(
            temp_path(Path::new("/d/a.md")),
            Path::new("/d/.a.md.with-editor.tmp")
        );
    }

    #[test]
    fn 理由の文言() {
        let denied = SaveError::from(io::Error::from(io::ErrorKind::PermissionDenied));
        assert_eq!(
            denied.message(),
            "保存できません: 書き込みの権限がありません"
        );
        let full = SaveError::from(io::Error::from(io::ErrorKind::StorageFull));
        assert_eq!(full.reason(), "ディスクの空きがありません");
        let other = io::Error::other("ほかの理由");
        assert_eq!(SaveError::from(other).reason(), "ほかの理由");
    }

    #[test]
    fn write_file_は置き換えて一時ファイルを残さない() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        fs::write(&path, "古い").unwrap();

        write_file(&path, "新しい".as_bytes()).unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "新しい");
        assert!(!temp_path(&path).exists());
    }

    #[test]
    fn write_file_はないファイルを作らない() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("none.md");

        let error = write_file(&path, b"x").unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(!path.exists());
        assert!(!temp_path(&path).exists());
    }

    #[cfg(unix)]
    #[test]
    fn write_file_は権限を写す() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        fs::write(&path, "古い").unwrap();
        set_mode(&path, 0o640);

        write_file(&path, b"new").unwrap();

        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }

    #[cfg(unix)]
    #[test]
    fn write_file_は書き込みの権限がなければ書かない() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        fs::write(&path, "古い").unwrap();
        set_mode(&path, 0o444);
        if writable_anyway(&path) {
            eprintln!("root で動いているので飛ばす");
            return;
        }

        let error = write_file(&path, b"new").unwrap_err();

        assert_eq!(error.reason(), "書き込みの権限がありません");
        assert_eq!(fs::read_to_string(&path).unwrap(), "古い");
        assert!(!temp_path(&path).exists());
    }

    #[cfg(unix)]
    #[test]
    fn write_file_はフォルダに書けなければ一時ファイルを残さない() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        fs::write(&path, "古い").unwrap();
        set_mode(dir.path(), 0o555);
        if fs::write(dir.path().join("probe"), "").is_ok() {
            set_mode(dir.path(), 0o755);
            eprintln!("root で動いているので飛ばす");
            return;
        }

        let error = write_file(&path, b"new").unwrap_err();
        set_mode(dir.path(), 0o755);

        assert_eq!(error.reason(), "書き込みの権限がありません");
        assert_eq!(fs::read_to_string(&path).unwrap(), "古い");
        assert!(!temp_path(&path).exists());
    }

    fn remove_last_char(document: &Document) {
        let state = document.lock();
        let text = state.doc().get_or_insert_text(CONTENT);
        let len = text.len(&state.doc().transact());
        text.remove_range(&mut state.doc().transact_mut(), len - 1, 1);
    }

    /// 更新日時を古くする。
    fn make_old(path: &Path) -> std::time::SystemTime {
        let old = std::time::SystemTime::now() - Duration::from_secs(3600);
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(old)
            .unwrap();
        old
    }

    fn dirty() -> SaveStatus {
        SaveStatus {
            dirty: true,
            ..SaveStatus::default()
        }
    }

    #[test]
    fn 編集しても書かず_未保存になり_保存で書いて印を消す() {
        let (_dir, path, document) = open(b"a");
        let (listener, rx) = statuses();
        let saver = Saver::start(Arc::clone(&document), status_only(listener));

        append(&document, "b");
        std::thread::sleep(Duration::from_millis(300));

        assert_eq!(fs::read_to_string(&path).unwrap(), "a");
        assert_eq!(saver.status(), dirty());
        saver.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "ab");
        assert_eq!(saver.status(), SaveStatus::default());
        assert_eq!(document.lock().last_written(), "ab");
        let got: Vec<_> = rx.try_iter().collect();
        assert_eq!(got, [dirty(), SaveStatus::default()]);
    }

    #[test]
    fn 取り消して最後に書いた内容に戻ったら未保存でなくなる() {
        let (_dir, path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        let old = make_old(&path);

        append(&document, "x");
        assert!(saver.status().dirty);
        remove_last_char(&document);

        assert!(!saver.status().dirty);
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), old);
    }

    #[test]
    fn 開いたときの内容が空でも比べる() {
        let (_dir, _path, document) = open(b"");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());

        append(&document, "1\n2\n");

        assert!(saver.status().dirty);
    }

    #[test]
    fn crlf_と_bom_のファイルはそのまま戻して書く() {
        let (_dir, path, document) = open(b"\xEF\xBB\xBFa\r\nb\r\n");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());

        append(&document, "c\n");
        saver.save().unwrap();

        assert_eq!(fs::read(&path).unwrap(), b"\xEF\xBB\xBFa\r\nb\r\nc\r\n");
    }

    #[test]
    fn save_は変更がなくても書く() {
        let (_dir, path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        let old = make_old(&path);

        saver.save().unwrap();

        assert!(fs::metadata(&path).unwrap().modified().unwrap() > old);
        assert_eq!(fs::read_to_string(&path).unwrap(), "a");
    }

    #[test]
    fn 同期が途切れて送れていない変更がある間は未保存にする() {
        let (_dir, _path, document) = open(b"a");
        let (listener, rx) = statuses();
        let saver = Saver::start(Arc::clone(&document), status_only(listener));

        saver.set_unsent(true);
        assert!(saver.status().dirty);
        saver.set_unsent(false);

        assert!(!saver.status().dirty);
        let got: Vec<_> = rx.try_iter().collect();
        assert_eq!(got, [dirty(), SaveStatus::default()]);
    }

    #[cfg(unix)]
    #[test]
    fn 書けなかったら理由を知らせ_編集し直しても書かず_次の保存で書けたら消す() {
        let (_dir, path, document) = open(b"a");
        set_mode(&path, 0o444);
        if writable_anyway(&path) {
            eprintln!("root で動いているので飛ばす");
            return;
        }
        let saver = Saver::start(Arc::clone(&document), Listeners::default());

        append(&document, "b");
        assert_eq!(saver.status(), dirty(), "保存するまで帯は出ない");
        let error = saver.save().unwrap_err();
        let failed = SaveStatus {
            dirty: true,
            error: Some("保存できません: 書き込みの権限がありません".into()),
            ..SaveStatus::default()
        };
        assert_eq!(
            error.message(),
            "保存できません: 書き込みの権限がありません"
        );
        assert_eq!(saver.status(), failed);
        assert!(!temp_path(&path).exists());
        set_mode(&path, 0o644);
        append(&document, "c");
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(fs::read_to_string(&path).unwrap(), "a");
        assert_eq!(saver.status(), failed);

        saver.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "abc");
        assert_eq!(saver.status(), SaveStatus::default());
    }

    #[test]
    fn やめたあとは書かない() {
        let (_dir, path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());

        append(&document, "b");
        saver.stop();
        saver.stop();

        saver.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "a");
    }

    /// 取り込んだ回数を数える知らせの関数。
    fn counting_imports() -> (Listeners, Arc<AtomicU64>) {
        let count = Arc::new(AtomicU64::new(0));
        let counted = Arc::clone(&count);
        let listeners = Listeners {
            status: None,
            imported: Some(Arc::new(move || {
                counted.fetch_add(1, Ordering::SeqCst);
            })),
            followed: None,
        };
        (listeners, count)
    }

    /// 別のプログラムの書き方（同じフォルダの一時ファイルに書いて置き換える）で書く。
    fn replace_externally(path: &Path, content: &[u8]) {
        let temp = path.with_file_name("external.tmp");
        fs::write(&temp, content).unwrap();
        fs::rename(&temp, path).unwrap();
    }

    #[test]
    fn 置き換えで書き換えられたら監視で知って取り込み_未保存にしない() {
        let (_dir, path, document) = open("一\n二\n".as_bytes());
        let (imports_listeners, imports) = counting_imports();
        let (listener, rx) = statuses();
        let saver = Saver::start(
            Arc::clone(&document),
            Listeners {
                status: Some(listener),
                ..imports_listeners
            },
        );
        std::thread::sleep(Duration::from_millis(300));

        replace_externally(&path, "一\n変更済み\n".as_bytes());

        assert!(wait_until(|| document.content() == "一\n変更済み\n"));
        assert!(wait_until(|| imports.load(Ordering::SeqCst) == 1));
        assert_eq!(document.lock().last_written(), "一\n変更済み\n");
        {
            let state = document.lock();
            let [edit] = state.agent_edits() else {
                panic!("アプリの外の編集が 1 件");
            };
            assert_eq!(edit.editor, crate::agent_edits::Editor::external());
            assert_eq!(edit.inserted, "変更済み");
        }
        assert_eq!(saver.status(), SaveStatus::default());
        assert_eq!(rx.try_iter().count(), 0, "途中で未保存の印を出さない");
    }

    #[test]
    fn 自分が書いた変化は取り込まない() {
        let (_dir, path, document) = open(b"a");
        let (listeners, imports) = counting_imports();
        let saver = Saver::start(Arc::clone(&document), listeners);

        append(&document, "b");
        saver.save().unwrap();
        std::thread::sleep(watch::DEBOUNCE * 3);

        assert_eq!(fs::read_to_string(&path).unwrap(), "ab");
        assert_eq!(saver.check_file(), Checked::Unchanged);
        assert_eq!(imports.load(Ordering::SeqCst), 0);
        assert_eq!(document.content(), "ab");
    }

    /// 監視せずに保存を始める（監視の知らせは `check_file` を呼ぶことに差し替える）。
    fn unwatched(document: &Arc<Document>, listeners: Listeners) -> Saver {
        Saver::start_with(Arc::clone(document), listeners, false)
    }

    fn mixed(lf: usize, crlf: usize) -> Option<MixedLineEndings> {
        Some(MixedLineEndings { lf, crlf })
    }

    #[test]
    fn 混ざった改行は開いたときに数え_保存を書き終えたら消し_書けなければ残す() {
        let (_dir, path, document) = open(b"a\r\nb\n");
        let saver = unwatched(&document, Listeners::default());
        assert_eq!(saver.status().mixed_line_endings, mixed(1, 1));
        assert_eq!(
            serde_json::to_value(saver.status()).unwrap()["mixedLineEndings"],
            serde_json::json!({ "lf": 1, "crlf": 1 })
        );
        assert_eq!(
            mixed_line_endings_message(MixedLineEndings { lf: 1, crlf: 1 }, LineEnding::CrLf),
            "改行コードが混ざっています（LF 1 行・CRLF 1 行）。保存すると、すべて CRLF にそろえます。"
        );

        // 編集しても数え直さない。
        append(&document, "c");
        assert_eq!(saver.status().mixed_line_endings, mixed(1, 1));
        // 表せない文字で書けなかったときは残す。
        let (_sjis_dir, _, sjis) = open(b"\x93\xFA\r\n\x96\x7B\n");
        let sjis_saver = unwatched(&sjis, Listeners::default());
        append(&sjis, "😀");
        assert!(sjis_saver.save().is_err());
        assert_eq!(sjis_saver.status().mixed_line_endings, mixed(1, 1));

        saver.save().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"a\r\nb\r\nc");
        assert_eq!(saver.status().mixed_line_endings, None);
    }

    #[test]
    fn 閉じたら消し_同じファイルを読み直しても出さず_数が変われば出す() {
        let (_dir, path, document) = open(b"a\r\nb\n");
        let saver = unwatched(&document, Listeners::default());

        saver.dismiss_mixed_line_endings();
        assert_eq!(
            saver.status(),
            SaveStatus {
                line_ending: LineEnding::CrLf,
                ..SaveStatus::default()
            }
        );
        assert_eq!(saver.check_file(), Checked::Unchanged);
        assert_eq!(saver.status().mixed_line_endings, None);

        // 文書に入れた内容は同じでも、ファイルの混ざり方が変われば出し直す。
        fs::write(&path, b"a\r\nb\r\n").unwrap();
        assert_eq!(saver.check_file(), Checked::Unchanged);
        assert_eq!(saver.status().mixed_line_endings, None);
        fs::write(&path, b"a\nb\r\n").unwrap();
        assert_eq!(saver.check_file(), Checked::Unchanged);
        assert_eq!(saver.status().mixed_line_endings, mixed(1, 1));
        // 取り込んだら、閉じたあとでも出す。
        saver.dismiss_mixed_line_endings();
        fs::write(&path, b"a\nb\r\nc\n").unwrap();
        assert_eq!(saver.check_file(), Checked::Imported);
        assert_eq!(saver.status().mixed_line_endings, mixed(2, 1));
    }

    #[test]
    fn 外部の変更の帯のディスクの内容にするでは読んだときの数で出し_自分の内容を残すでは変えない() {
        let (_dir, path, document) = open("一\n二\n三\n".as_bytes());
        let saver = unwatched(&document, Listeners::default());
        append(&document, "四\n");
        fs::write(&path, "一\r\n二\n外の変更\n").unwrap();
        assert_eq!(saver.check_file(), Checked::Asked);
        assert_eq!(
            saver.status().mixed_line_endings,
            None,
            "取り込むまでは出さない"
        );

        saver.keep_mine();
        assert_eq!(saver.status().mixed_line_endings, None);

        fs::write(&path, "一\r\n二\n別の変更\n").unwrap();
        assert_eq!(saver.check_file(), Checked::Asked);
        saver.use_disk();
        assert_eq!(document.content(), "一\n二\n別の変更\n");
        assert_eq!(saver.status().mixed_line_endings, mixed(2, 1));
    }

    #[test]
    fn 閉じてから自分の内容を残しても_同じファイルを読み直して帯を出さない() {
        let (_dir, path, document) = open(b"a\r\nb\n");
        let saver = unwatched(&document, Listeners::default());
        saver.dismiss_mixed_line_endings();
        append(&document, "c\n");
        fs::write(&path, b"x\r\nb\r\nd\n").unwrap();
        assert_eq!(saver.check_file(), Checked::Asked);

        saver.keep_mine();
        assert_eq!(saver.status().mixed_line_endings, None);

        // 内容の変わらない知らせ（同じバイト列の書き直し）では出さない。
        fs::write(&path, b"x\r\nb\r\nd\n").unwrap();
        assert_eq!(saver.check_file(), Checked::Unchanged);
        assert_eq!(saver.status().mixed_line_endings, None);
    }

    #[test]
    fn 開き直したとき_最後に保存した版に戻したときに数え直す() {
        let (_dir, path, document) = open(b"a\nb\n");
        let saver = unwatched(&document, Listeners::default());
        fs::write(&path, b"a\r\nb\nc\r\n").unwrap();

        saver.reopen(Charset::UTF_8).unwrap();
        assert_eq!(saver.status().mixed_line_endings, mixed(1, 2));
        assert_eq!(saver.status().line_ending, LineEnding::CrLf);

        fs::write(&path, b"a\r\nb\r\n").unwrap();
        saver.revert().unwrap();
        assert_eq!(saver.status().mixed_line_endings, None);
    }

    fn asking() -> SaveStatus {
        SaveStatus {
            dirty: true,
            external_change: true,
            ..SaveStatus::default()
        }
    }

    #[test]
    fn 未保存の間に変わったら取り込まずに帯を出し_知らせない() {
        let (_dir, path, document) = open("一\n二\n三\n".as_bytes());
        let (listeners, imports) = counting_imports();
        let saver = unwatched(&document, listeners);
        append(&document, "四\n");

        fs::write(&path, "一\n二\n外の変更\n").unwrap();
        assert_eq!(saver.check_file(), Checked::Asked);

        assert_eq!(document.content(), "一\n二\n三\n四\n");
        assert_eq!(document.lock().last_written(), "一\n二\n三\n");
        assert_eq!(saver.status(), asking());
        assert_eq!(imports.load(Ordering::SeqCst), 0);
        assert_eq!(fs::read_to_string(&path).unwrap(), "一\n二\n外の変更\n");
        // 帯が出ている間に打っても帯は残る。最後に書いた内容と同じに戻っても消さない。
        remove_last_char(&document);
        remove_last_char(&document);
        assert_eq!(document.content(), "一\n二\n三\n");
        assert!(saver.status().external_change);
    }

    #[test]
    fn ディスクの内容にすると差分で入れて最後に書いた内容にし_ファイルには書かない() {
        let (_dir, path, document) = open("一\n二\n三\n".as_bytes());
        let (listeners, imports) = counting_imports();
        let saver = unwatched(&document, listeners);
        append(&document, "四\n");
        fs::write(&path, "一\n二\n外の変更\n").unwrap();
        saver.check_file();
        let old = make_old(&path);

        saver.use_disk();

        assert_eq!(document.content(), "一\n二\n外の変更\n");
        assert_eq!(document.lock().last_written(), "一\n二\n外の変更\n");
        assert_eq!(saver.status(), SaveStatus::default());
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), old);
        assert_eq!(imports.load(Ordering::SeqCst), 0, "知らせは出さない");
        // 帯が出ていなければ何もしない。
        append(&document, "x");
        saver.use_disk();
        assert_eq!(document.content(), "一\n二\n外の変更\nx");
    }

    #[test]
    fn 自分の内容を残すと帯を消して未保存のまま_次の保存は確かめずに書く() {
        let (_dir, path, document) = open("一\n二\n三\n".as_bytes());
        let saver = unwatched(&document, Listeners::default());
        append(&document, "四\n");
        fs::write(&path, "一\n二\n外の変更\n").unwrap();
        saver.check_file();

        saver.keep_mine();

        assert_eq!(document.content(), "一\n二\n三\n四\n");
        assert_eq!(document.lock().last_written(), "一\n二\n外の変更\n");
        assert_eq!(saver.status(), dirty());
        assert_eq!(saver.save(), Ok(Saved::Written));
        assert_eq!(fs::read_to_string(&path).unwrap(), "一\n二\n三\n四\n");
        assert_eq!(saver.status(), SaveStatus::default());
    }

    #[test]
    fn 帯が出ている間の保存は書かずに確かめ_上書き保存で書いて帯を消す() {
        let (_dir, path, document) = open("一\n二\n三\n".as_bytes());
        let saver = unwatched(&document, Listeners::default());
        append(&document, "四\n");
        fs::write(&path, "一\n二\n外の変更\n").unwrap();
        saver.check_file();

        assert_eq!(saver.save(), Ok(Saved::NeedsConfirmation));
        assert_eq!(fs::read_to_string(&path).unwrap(), "一\n二\n外の変更\n");
        assert_eq!(saver.status(), asking(), "キャンセルなら帯と印はそのまま");

        saver.overwrite().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "一\n二\n三\n四\n");
        assert_eq!(saver.status(), SaveStatus::default());
    }

    #[test]
    fn すべて保存は未保存の文書だけを書く() {
        let (_dir, path, document) = open(b"a");
        let saver = unwatched(&document, Listeners::default());
        let old = fs::metadata(&path).unwrap().modified().unwrap();

        assert_eq!(saver.save_unsaved(), SavedUnsaved::NotUnsaved);
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), old);

        append(&document, "b");
        assert_eq!(saver.save_unsaved(), SavedUnsaved::Written);
        assert_eq!(fs::read_to_string(&path).unwrap(), "ab");
        assert_eq!(saver.status(), SaveStatus::default());
        let written = fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(saver.save_unsaved(), SavedUnsaved::NotUnsaved);
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), written);
    }

    #[test]
    fn すべて保存は外で変わった文書を書かずに外部の変更の帯を出す() {
        let (_dir, path, document) = open(b"a");
        let saver = unwatched(&document, Listeners::default());
        append(&document, "b");
        // 監視の知らせを読む前。
        fs::write(&path, "外").unwrap();

        assert_eq!(saver.save_unsaved(), SavedUnsaved::ExternalChange);
        assert_eq!(fs::read_to_string(&path).unwrap(), "外");
        assert_eq!(saver.status(), asking());
        // 帯が出たあとも同じ。帯は残る。
        assert_eq!(saver.save_unsaved(), SavedUnsaved::ExternalChange);
        assert_eq!(fs::read_to_string(&path).unwrap(), "外");
        assert_eq!(saver.status(), asking());
        assert_eq!(document.content(), "ab");
    }

    #[test]
    fn すべて保存はファイルがなくなった文書を作らず_帯と印を残す() {
        let (_dir, path, document) = open(b"a");
        let saver = unwatched(&document, Listeners::default());
        append(&document, "b");
        fs::remove_file(&path).unwrap();

        // 知らせを読む前でも作らない。
        assert_eq!(saver.save_unsaved(), SavedUnsaved::Missing);
        assert!(!path.exists());
        let status = saver.status();
        assert!(status.missing && status.dirty);
        // 帯が出たあとも作らない。
        assert_eq!(saver.save_unsaved(), SavedUnsaved::Missing);
        assert!(!path.exists());
        assert!(saver.status().missing);
    }

    #[cfg(unix)]
    #[test]
    fn すべて保存で書けなかったら帯と印を残す() {
        let (_dir, path, document) = open(b"a");
        let saver = unwatched(&document, Listeners::default());
        set_mode(&path, 0o444);
        if writable_anyway(&path) {
            return;
        }
        append(&document, "b");

        let saved = saver.save_unsaved();

        set_mode(&path, 0o644);
        assert!(matches!(saved, SavedUnsaved::Failed(_)), "{saved:?}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "a");
        let status = saver.status();
        assert!(status.dirty);
        assert_eq!(
            status.error.as_deref(),
            Some("保存できません: 書き込みの権限がありません")
        );
    }

    #[test]
    fn 監視の知らせを読む前の保存も確かめ_帯を出す() {
        let (_dir, path, document) = open(b"a");
        let (listeners, imports) = counting_imports();
        let saver = unwatched(&document, listeners);
        append(&document, "b");
        // 監視の知らせはまだ届いていない（check_file を呼ばない）。
        fs::write(&path, "外").unwrap();

        assert_eq!(saver.save(), Ok(Saved::NeedsConfirmation));
        assert_eq!(saver.write_for_close(), Ok(Saved::NeedsConfirmation));

        assert_eq!(fs::read_to_string(&path).unwrap(), "外");
        assert_eq!(document.content(), "ab");
        assert_eq!(
            saver.status(),
            dirty(),
            "シートの答えを待つ間は帯を出さない"
        );
        assert_eq!(imports.load(Ordering::SeqCst), 0);
        saver.overwrite_for_close().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "ab");
    }

    /// `一\n二\n三\n四\n五\n` の文書を開き、`line` 行目（1 から）の末尾に `人間` と打つ。
    fn five_typed(line: usize) -> (tempfile::TempDir, PathBuf, Arc<Document>) {
        let (dir, path, document) = open(FIVE.as_bytes());
        {
            let state = document.lock();
            let text = state.doc().get_or_insert_text(CONTENT);
            let at: usize = FIVE
                .split_inclusive('\n')
                .take(line)
                .map(|l| l.chars().count())
                .sum();
            let at = u32::try_from(at - 1).unwrap();
            text.insert(&mut state.doc().transact_mut(), at, "人間");
        }
        (dir, path, document)
    }

    const FIVE: &str = "一\n二\n三\n四\n五\n";

    #[test]
    fn 未保存でも重ならなければ取り込み_未保存のまま知らせ_次の保存は確かめずに書く() {
        let (_dir, path, document) = five_typed(1);
        let (listeners, imports) = counting_imports();
        let saver = unwatched(&document, listeners);
        let before = document.lock().version();

        fs::write(&path, "一\n二\n三\n外の変更\n五\n").unwrap();
        assert_eq!(saver.check_file(), Checked::Imported);

        assert_eq!(document.content(), "一人間\n二\n三\n外の変更\n五\n");
        assert_eq!(document.lock().last_written(), "一\n二\n三\n外の変更\n五\n");
        assert_eq!(saver.status(), dirty(), "帯は出ず、印は残る");
        assert_eq!(imports.load(Ordering::SeqCst), 1);
        {
            let state = document.lock();
            let [edit] = state.agent_edits() else {
                panic!("アプリの外の編集が 1 件");
            };
            assert_eq!(edit.editor, crate::agent_edits::Editor::external());
            assert_eq!(edit.inserted, "外の変更");
            // 版の記録にもアプリの外の変更として残る（`docs/spec/mcp.md` の「版と重なりの確かめ」）。
            let at = "一人間\n二\n三\n".len();
            assert_eq!(
                state.check_since(before, None, at..at + "外の変更".len()),
                Err(crate::versions::Conflict::Overlap {
                    author: crate::versions::Author::External
                })
            );
            assert_eq!(state.check_since(before, None, 0..0), Ok(()));
        }
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "一\n二\n三\n外の変更\n五\n"
        );

        assert_eq!(saver.save(), Ok(Saved::Written));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "一人間\n二\n三\n外の変更\n五\n"
        );
        assert_eq!(saver.status(), SaveStatus::default());
    }

    #[test]
    fn 未保存の変更と同じ行か隣の行が変わったら帯を出す() {
        for (typed, theirs) in [
            (3, "一\n二\n外の変更\n四\n五\n"),
            (2, "一\n二\n外の変更\n四\n五\n"),
        ] {
            let (_dir, path, document) = five_typed(typed);
            let (listeners, imports) = counting_imports();
            let saver = unwatched(&document, listeners);
            let mine = document.content();

            fs::write(&path, theirs).unwrap();
            assert_eq!(saver.check_file(), Checked::Asked, "{typed} 行目");

            assert_eq!(document.content(), mine);
            assert_eq!(document.lock().last_written(), FIVE);
            assert!(document.lock().agent_edits().is_empty());
            assert_eq!(saver.status(), asking());
            assert_eq!(imports.load(Ordering::SeqCst), 0);
        }
    }

    #[test]
    fn 帯が出ている間は重ならなくなっても取り込まない() {
        let (_dir, path, document) = five_typed(3);
        let saver = unwatched(&document, Listeners::default());
        fs::write(&path, "一\n二\n外\n四\n五\n").unwrap();
        saver.check_file();

        fs::write(&path, "一\n二\n三\n四\n外\n").unwrap();
        assert_eq!(saver.check_file(), Checked::Asked);

        assert_eq!(document.content(), "一\n二\n三人間\n四\n五\n");
        assert_eq!(saver.status(), asking());
        saver.use_disk();
        assert_eq!(document.content(), "一\n二\n三\n四\n外\n");
    }

    #[test]
    fn シートのキャンセルは読んだ内容を監視で知ったときと同じに扱う() {
        // 重ならなければ取り込んで知らせる。
        let (_dir, path, document) = five_typed(1);
        let (listeners, imports) = counting_imports();
        let saver = unwatched(&document, listeners);
        fs::write(&path, "一\n二\n三\n外\n五\n").unwrap();
        assert_eq!(
            saver.save(),
            Ok(Saved::NeedsConfirmation),
            "重ならなくても尋ねる"
        );
        assert_eq!(saver.status(), dirty());
        assert_eq!(document.content(), "一人間\n二\n三\n四\n五\n");

        saver.cancel_overwrite();

        assert_eq!(document.content(), "一人間\n二\n三\n外\n五\n");
        assert_eq!(saver.status(), dirty());
        assert_eq!(imports.load(Ordering::SeqCst), 1);
        assert_eq!(fs::read_to_string(&path).unwrap(), "一\n二\n三\n外\n五\n");
        // もう尋ねていないので、もう一度呼んでも何もしない。
        saver.cancel_overwrite();
        assert_eq!(imports.load(Ordering::SeqCst), 1);

        // 重なれば帯を出す。
        let (_dir, path, document) = five_typed(1);
        let saver = unwatched(&document, Listeners::default());
        fs::write(&path, "外\n二\n三\n四\n五\n").unwrap();
        assert_eq!(saver.write_for_close(), Ok(Saved::NeedsConfirmation));
        // 答えを待つ間に監視の知らせが届いても、帯は出さずに待つ。
        assert_eq!(saver.check_file(), Checked::Asked);
        assert_eq!(saver.status(), dirty());

        saver.cancel_overwrite();

        assert_eq!(saver.status(), asking());
        assert_eq!(document.content(), "一人間\n二\n三\n四\n五\n");
    }

    #[cfg(unix)]
    #[test]
    fn シートの上書き保存で書けなかったら読んだ内容を監視で知ったときと同じに扱う() {
        let denied = || SaveStatus {
            dirty: true,
            error: Some("保存できません: 書き込みの権限がありません".into()),
            ..SaveStatus::default()
        };

        // 重ならなければ取り込んで知らせ、書けなかった帯は残す（メニューの「保存」のシート）。
        let (_dir, path, document) = five_typed(1);
        let (listeners, imports) = counting_imports();
        let saver = unwatched(&document, listeners);
        fs::write(&path, "一\n二\n三\n外\n五\n").unwrap();
        assert_eq!(saver.save(), Ok(Saved::NeedsConfirmation));
        set_mode(&path, 0o444);
        if writable_anyway(&path) {
            eprintln!("root で動いているので飛ばす");
            return;
        }

        assert!(saver.overwrite().is_err());

        assert_eq!(document.content(), "一人間\n二\n三\n外\n五\n");
        assert_eq!(saver.status(), denied());
        assert_eq!(imports.load(Ordering::SeqCst), 1);
        assert_eq!(fs::read_to_string(&path).unwrap(), "一\n二\n三\n外\n五\n");
        // もう尋ねていないので、次の監視の知らせで重ならない変更は取り込む。
        set_mode(&path, 0o644);
        fs::write(&path, "一\n二\n三\n外\n外\n").unwrap();
        set_mode(&path, 0o444);
        assert_eq!(saver.check_file(), Checked::Imported);
        assert_eq!(document.content(), "一人間\n二\n三\n外\n外\n");

        // 重なれば帯を出す（閉じる・終了の確かめから出したシート）。
        let (_dir, path, document) = five_typed(1);
        let saver = unwatched(&document, Listeners::default());
        fs::write(&path, "外\n二\n三\n四\n五\n").unwrap();
        assert_eq!(saver.write_for_close(), Ok(Saved::NeedsConfirmation));
        set_mode(&path, 0o444);

        assert!(saver.overwrite_for_close().is_err());

        assert_eq!(
            saver.status(),
            SaveStatus {
                external_change: true,
                ..denied()
            }
        );
        assert_eq!(document.content(), "一人間\n二\n三\n四\n五\n");
        saver.use_disk();
        assert_eq!(document.content(), "外\n二\n三\n四\n五\n");
    }

    #[test]
    fn シートの上書き保存でファイルがなくなっていたら読んだ内容を捨てる() {
        let (_dir, path, document) = five_typed(1);
        let saver = unwatched(&document, Listeners::default());
        fs::write(&path, "外\n二\n三\n四\n五\n").unwrap();
        assert_eq!(saver.write_for_close(), Ok(Saved::NeedsConfirmation));
        fs::remove_file(&path).unwrap();

        assert_eq!(saver.overwrite_for_close(), Err(SaveError::missing()));

        assert_eq!(
            saver.status(),
            SaveStatus {
                dirty: true,
                missing: true,
                ..SaveStatus::default()
            }
        );
        // ファイルが戻ったら、監視の知らせで確かめ直す。
        fs::write(&path, "一\n二\n三\n外\n五\n").unwrap();
        assert_eq!(saver.check_file(), Checked::Imported);
        assert_eq!(document.content(), "一人間\n二\n三\n外\n五\n");
    }

    #[test]
    fn 帯が出ている間のシートのキャンセルは帯を残す() {
        let (_dir, path, document) = five_typed(3);
        let saver = unwatched(&document, Listeners::default());
        fs::write(&path, "一\n二\n外\n四\n五\n").unwrap();
        saver.check_file();
        assert_eq!(saver.save(), Ok(Saved::NeedsConfirmation));
        assert_eq!(saver.status(), asking());

        saver.cancel_overwrite();

        assert_eq!(saver.status(), asking());
        assert_eq!(document.content(), "一\n二\n三人間\n四\n五\n");
    }

    #[test]
    fn すべて保存は重ならなくても取り込まずに帯を出す() {
        let (_dir, path, document) = five_typed(1);
        let saver = unwatched(&document, Listeners::default());
        fs::write(&path, "一\n二\n三\n外\n五\n").unwrap();

        assert_eq!(saver.save_unsaved(), SavedUnsaved::ExternalChange);

        assert_eq!(saver.status(), asking());
        assert_eq!(document.content(), "一人間\n二\n三\n四\n五\n");
        assert_eq!(fs::read_to_string(&path).unwrap(), "一\n二\n三\n外\n五\n");
    }

    #[test]
    fn 未保存でないときに保存の前に変わっていたら取り込んでから書く() {
        let (_dir, path, document) = open(b"a");
        let (listeners, imports) = counting_imports();
        let saver = unwatched(&document, listeners);
        fs::write(&path, "外").unwrap();

        assert_eq!(saver.save(), Ok(Saved::Written));

        assert_eq!(document.content(), "外");
        assert_eq!(fs::read_to_string(&path).unwrap(), "外");
        assert_eq!(imports.load(Ordering::SeqCst), 1);
        assert_eq!(saver.status(), SaveStatus::default());
    }

    #[test]
    fn 保存の前に読んだファイルが今の本文と同じなら確かめずに書く() {
        let (_dir, path, document) = open(b"a");
        let saver = unwatched(&document, Listeners::default());
        append(&document, "b");
        fs::write(&path, "ab").unwrap();

        assert_eq!(saver.save(), Ok(Saved::Written));
        assert_eq!(saver.status(), SaveStatus::default());
    }

    #[test]
    fn 保存の前に読んだらファイルがなければ書かずになくなったことにする() {
        let (_dir, path, document) = open(b"a");
        let saver = unwatched(&document, Listeners::default());
        append(&document, "b");
        fs::remove_file(&path).unwrap();

        assert_eq!(saver.save(), Err(SaveError::missing()));
        assert!(!path.exists());
        assert!(saver.status().missing);
        // 帯が出たあとの保存は「元の場所に保存」と同じに作る。
        assert_eq!(saver.save(), Ok(Saved::Written));
        assert_eq!(fs::read_to_string(&path).unwrap(), "ab");
    }

    #[test]
    fn 帯が出ている間にファイルが元に戻ったら帯を消し_印は残す() {
        let (_dir, path, document) = open(b"a");
        let saver = unwatched(&document, Listeners::default());
        append(&document, "b");
        fs::write(&path, "外").unwrap();
        saver.check_file();

        fs::write(&path, "a").unwrap();
        assert_eq!(saver.check_file(), Checked::Unchanged);

        assert_eq!(saver.status(), dirty());
        assert_eq!(document.content(), "ab");
        assert_eq!(document.lock().last_written(), "a");
    }

    #[test]
    fn 帯が出ている間にまた変わったらディスクの内容を差し替える() {
        let (_dir, path, document) = open(b"a");
        let saver = unwatched(&document, Listeners::default());
        append(&document, "b");
        fs::write(&path, "外1").unwrap();
        saver.check_file();
        fs::write(&path, "外2").unwrap();
        assert_eq!(saver.check_file(), Checked::Asked);

        saver.use_disk();

        assert_eq!(document.content(), "外2");
    }

    #[test]
    fn 未保存の間に今の本文と同じ内容に変わったら印を消し_帯も知らせも出さない() {
        let (_dir, path, document) = open(b"a");
        let (listeners, imports) = counting_imports();
        let saver = unwatched(&document, listeners);
        append(&document, "x");
        fs::write(&path, "ax").unwrap();

        assert_eq!(saver.check_file(), Checked::Unchanged);

        assert_eq!(saver.status(), SaveStatus::default());
        assert_eq!(document.lock().last_written(), "ax");
        assert_eq!(imports.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn 帯が出ている間にファイルがなくなったら帯をなくなった帯にする() {
        let (_dir, path, document) = open(b"a");
        let saver = unwatched(&document, Listeners::default());
        append(&document, "b");
        fs::write(&path, "外").unwrap();
        saver.check_file();

        fs::remove_file(&path).unwrap();
        saver.check_file();

        let status = saver.status();
        assert!(status.missing && !status.external_change);
    }

    #[test]
    fn 上書きの確かめの文言() {
        let dialog = overwrite_confirmation("a.md");
        assert_eq!(dialog.title, "“a.md” はアプリの外で変更されています");
        assert_eq!(
            dialog.body,
            "最後に読み込んでから、別のプログラムがこのファイルを変更しました。上書きすると、その変更は失われます。"
        );
        assert_eq!(
            (dialog.cancel, dialog.overwrite, dialog.use_disk),
            ("キャンセル", "上書き保存", "ディスクの内容にする")
        );
    }

    #[test]
    fn 文書の文字コードとして正しくない内容は上書きせず_保存で書いて帯を消す() {
        let (_dir, path, document) = open("本文\n".as_bytes());
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        let sjis = b"\x93\xfa\x96\x7b\x8c\xea\n";
        fs::write(&path, sjis).unwrap();

        assert_eq!(saver.check_file(), Checked::InvalidEncoding);
        assert_eq!(
            saver.status(),
            SaveStatus {
                invalid_encoding: Some("UTF-8".to_owned()),
                ..SaveStatus::default()
            },
            "最後に書いた内容は変えないので未保存でない"
        );
        append(&document, "!");
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(fs::read(&path).unwrap(), sjis);

        saver.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "本文\n!");
        assert_eq!(saver.status(), SaveStatus::default());
    }

    #[test]
    fn 文書の文字コードとして正しくない内容から正しい内容に戻ったら帯を消す() {
        let (_dir, path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        fs::write(&path, b"\xff").unwrap();
        assert_eq!(saver.check_file(), Checked::InvalidEncoding);

        fs::write(&path, b"a").unwrap();

        assert_eq!(saver.check_file(), Checked::Unchanged);
        assert_eq!(saver.status().invalid_encoding, None);
    }

    #[test]
    fn 外部の変更は文書の文字コードで読み_推測し直さない() {
        // 「日本語\n二行目\n」の Shift_JIS。
        let (_dir, path, document) = open(b"\x93\xFA\x96\x7B\x8C\xEA\n\x93\xF1\x8D\x73\x96\xDA\n");
        let saver = Saver::start_with(Arc::clone(&document), Listeners::default(), false);

        // 「日本語\n変更済み\n」の Shift_JIS。
        fs::write(
            &path,
            b"\x93\xFA\x96\x7B\x8C\xEA\n\x95\xCF\x8D\x58\x8D\xCF\x82\xDD\n",
        )
        .unwrap();
        assert_eq!(saver.check_file(), Checked::Imported);
        assert_eq!(document.content(), "日本語\n変更済み\n");

        // UTF-8 として正しい内容でも、Shift_JIS として正しくなければ取り込まない。
        fs::write(&path, "日本語\n".as_bytes()).unwrap();
        assert_eq!(saver.check_file(), Checked::InvalidEncoding);
        assert_eq!(
            saver.status().invalid_encoding.as_deref(),
            Some("Shift_JIS")
        );
        assert_eq!(document.content(), "日本語\n変更済み\n");
        assert_eq!(
            invalid_encoding_message("Shift_JIS"),
            "アプリの外で Shift_JIS として正しくない内容に変わったため、取り込みませんでした"
        );
    }

    #[test]
    fn テキストでない内容は上書きせず_保存で書いて帯を消す() {
        let (_dir, path, document) = open("本文\n".as_bytes());
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
        fs::write(&path, png).unwrap();

        assert_eq!(saver.check_file(), Checked::NotText);
        assert_eq!(
            saver.status(),
            SaveStatus {
                not_text: true,
                ..SaveStatus::default()
            },
            "最後に書いた内容は変えないので未保存でない"
        );
        assert_eq!(document.lock().content(), "本文\n");
        append(&document, "!");
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(fs::read(&path).unwrap(), png);

        saver.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "本文\n!");
        assert_eq!(saver.status(), SaveStatus::default());
    }

    #[test]
    fn テキストでない内容と_utf_8_でない内容の帯は後に読んだ方だけを出す() {
        let (_dir, path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        fs::write(&path, b"a\0").unwrap();
        assert_eq!(saver.check_file(), Checked::NotText);

        fs::write(&path, b"\x93\xfa\x96\x7b").unwrap();
        assert_eq!(saver.check_file(), Checked::InvalidEncoding);
        let status = saver.status();
        assert!(status.invalid_encoding.is_some() && !status.not_text);

        fs::write(&path, b"a\0").unwrap();
        assert_eq!(saver.check_file(), Checked::NotText);
        let status = saver.status();
        assert!(status.not_text && status.invalid_encoding.is_none());

        fs::write(&path, b"a").unwrap();
        assert_eq!(saver.check_file(), Checked::Unchanged);
        assert_eq!(saver.status(), SaveStatus::default());
    }

    #[test]
    fn なくなったファイルがテキストでない内容で戻ったら_その帯だけを出す() {
        let (_dir, path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        fs::remove_file(&path).unwrap();
        assert_eq!(saver.check_file(), Checked::Missing);

        fs::write(&path, b"\0").unwrap();

        assert_eq!(saver.check_file(), Checked::NotText);
        let status = saver.status();
        assert!(status.not_text && !status.missing);
        assert_eq!(document.lock().content(), "a");
    }

    #[test]
    fn なくなったら作らず_閉じるときはなくなったことを返す() {
        let (_dir, path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        fs::remove_file(&path).unwrap();

        assert_eq!(saver.check_file(), Checked::Missing);
        append(&document, "b");

        let status = saver.status();
        assert!(status.missing && status.dirty);
        assert_eq!(saver.write_for_close(), Err(SaveError::missing()));
        assert_eq!(SaveError::missing().message(), "ファイルが見つかりません");
        assert!(!path.exists());
    }

    #[test]
    fn 閉じるときの保存でなくなったと知ったときも作らない() {
        let (_dir, path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        drop(saver.shared.watcher().take());
        fs::remove_file(&path).unwrap();
        append(&document, "b");

        assert_eq!(saver.write_for_close(), Err(SaveError::missing()));

        assert!(saver.status().missing);
        assert_eq!(saver.status().error, None);
        assert!(!path.exists());
    }

    #[test]
    fn 元の場所に保存で作り直す() {
        let (_dir, path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        fs::remove_file(&path).unwrap();
        saver.check_file();
        append(&document, "b");

        saver.save().unwrap();

        assert_eq!(fs::read_to_string(&path).unwrap(), "ab");
        assert_eq!(saver.status(), SaveStatus::default());
    }

    #[test]
    fn フォルダもなくなったら保存できない帯となくなった帯の両方を出す() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("x")).unwrap();
        let path = dir.path().join("x/a.md");
        fs::write(&path, "a").unwrap();
        let (document, _) = Registry::new().open(&path).unwrap();
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        fs::remove_dir_all(dir.path().join("x")).unwrap();
        saver.check_file();

        let error = saver.save().unwrap_err();

        assert!(!error.is_missing());
        let status = saver.status();
        assert!(status.missing);
        assert_eq!(status.error, Some(error.message()));
        assert!(error.message().starts_with("保存できません: "));
        // 次に確かめたときも、保存できない帯は消さない。
        saver.check_file();
        assert_eq!(saver.status().error, Some(error.message()));
    }

    #[test]
    fn なくなったファイルが戻ってきたら取り込み_そのあとの編集は書かない() {
        let (_dir, path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        std::thread::sleep(Duration::from_millis(300));
        fs::remove_file(&path).unwrap();
        assert!(wait_until(|| saver.status().missing));

        fs::write(&path, "戻ってきた").unwrap();

        assert!(wait_until(|| !saver.status().missing));
        assert_eq!(document.content(), "戻ってきた");
        assert!(!saver.status().dirty);
        append(&document, "!");
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(fs::read_to_string(&path).unwrap(), "戻ってきた");
        saver.save().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "戻ってきた!");
    }

    #[test]
    fn 別の場所に保存したらパスと監視の先が変わる() {
        let dir = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(dir.path()).unwrap();
        fs::create_dir(base.join("x")).unwrap();
        fs::create_dir(base.join("y")).unwrap();
        let a = base.join("x/a.md");
        let b = base.join("y/b.md");
        fs::write(&a, "a").unwrap();
        let (document, _) = Registry::new().open(&a).unwrap();
        let (listener, rx) = statuses();
        let saver = Saver::start(Arc::clone(&document), status_only(listener));
        fs::remove_file(&a).unwrap();
        saver.check_file();
        append(&document, "b");

        saver.save_as(&b).unwrap();

        assert_eq!(fs::read_to_string(&b).unwrap(), "ab");
        assert_eq!(document.path().unwrap(), b);
        assert_eq!(document.name(), "b.md");
        assert_eq!(saver.status(), SaveStatus::default());
        assert_eq!(rx.try_iter().last(), Some(SaveStatus::default()));
        append(&document, "c");
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(fs::read_to_string(&b).unwrap(), "ab");
        saver.save().unwrap();
        assert_eq!(fs::read_to_string(&b).unwrap(), "abc");
        assert!(!a.exists());
        std::thread::sleep(Duration::from_millis(300));
        replace_externally(&b, b"external");
        assert!(wait_until(|| document.content() == "external"));
    }

    #[test]
    fn 別の場所に書けなければパスを変えない() {
        let (dir, path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());

        let error = saver.save_as(&dir.path().join("none/b.md")).unwrap_err();

        assert_eq!(saver.status().error, Some(error.message()));
        assert_eq!(document.path().unwrap(), fs::canonicalize(&path).unwrap());
    }

    #[test]
    fn 複製は今の内容を元の改行コードと_bom_で書き_文書は変えない() {
        let (dir, path, document) = open(b"\xEF\xBB\xBFa\r\n");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());
        append(&document, "b");
        let copy = dir.path().join("c.md");

        let copied = saver.write_copy(&copy).unwrap().unwrap();

        assert_eq!(fs::read(&copy).unwrap(), b"\xEF\xBB\xBFa\r\nb");
        assert_eq!(
            copied,
            Copied {
                content: "a\nb".into(),
                line_ending: LineEnding::CrLf,
                charset: Charset::UTF_8,
                bom: true,
            }
        );
        assert_eq!(fs::read(&path).unwrap(), b"\xEF\xBB\xBFa\r\n");
        assert_eq!(document.path().unwrap(), fs::canonicalize(&path).unwrap());
        assert!(saver.status().dirty);
        assert_eq!(saver.status().error, None);
    }

    #[test]
    fn 動かすと中身は書かずに文書のパスだけを変え_未保存と帯は残す() {
        let (dir, path, document) = open(b"a\n");
        let saver = Saver::start_with(Arc::clone(&document), Listeners::default(), false);
        append(&document, "b");
        fs::write(&path, "theirs\n").unwrap();
        assert_eq!(saver.check_file(), Checked::Asked);
        let to = fs::canonicalize(dir.path()).unwrap().join("b.md");

        let relocated = saver.relocate(&to).unwrap();

        assert_eq!(relocated, Some(Relocated::Moved));
        assert_eq!(document.path().unwrap(), to);
        assert_eq!(fs::read(&to).unwrap(), b"theirs\n");
        assert!(!path.exists());
        let status = saver.status();
        assert!(status.dirty);
        assert!(status.external_change, "外部の変更の帯は残る");
    }

    #[test]
    fn 動かせなければ文書を変えない() {
        let (dir, path, document) = open(b"a");
        let saver = Saver::start_with(Arc::clone(&document), Listeners::default(), false);

        let error = saver.relocate(&dir.path().join("none/b.md")).unwrap_err();

        assert!(!error.reason().is_empty());
        assert_eq!(document.path().unwrap(), fs::canonicalize(&path).unwrap());
        assert_eq!(saver.status(), SaveStatus::default());
    }

    #[test]
    fn 複製で書けなければ文書の帯を出さない() {
        let (dir, _path, document) = open(b"a");
        let saver = Saver::start(Arc::clone(&document), Listeners::default());

        let error = saver.write_copy(&dir.path().join("none/b.md")).unwrap_err();

        assert!(error.message().starts_with("保存できません: "), "{error}");
        assert_eq!(saver.status(), SaveStatus::default());
        assert!(!dir.path().join("none").exists());
    }

    /// Shift_JIS で `日本語\n` と書いた 7 バイト（推測では `windows-1250` になる）。
    const SHORT_SJIS: &[u8] = b"\x93\xFA\x96\x7B\x8C\xEA\n";

    #[test]
    fn 指定した文字コードで開き直すと差分を外部の変更として入れ_記録せずに文字コードを変える() {
        let (_dir, path, document) = open(SHORT_SJIS);
        assert_eq!(document.lock().charset().name(), "windows-1250");
        let (listener, rx) = statuses();
        let saver = unwatched(&document, status_only(listener));

        saver.reopen(Charset::SHIFT_JIS).unwrap();

        assert_eq!(document.content(), "日本語\n");
        assert_eq!(document.lock().last_written(), "日本語\n");
        assert_eq!(document.lock().charset(), Charset::SHIFT_JIS);
        assert!(
            document.lock().agent_edits().is_empty(),
            "エージェントの編集の記録に入れない"
        );
        assert_eq!(saver.status(), sjis_status());
        assert_eq!(rx.try_iter().last(), Some(sjis_status()));
        // そのあとの保存は Shift_JIS で書く。
        append(&document, "追記");
        saver.save().unwrap();
        assert_eq!(
            fs::read(&path).unwrap(),
            [SHORT_SJIS, b"\x92\xC7\x8B\x4C"].concat()
        );
        assert_eq!(saver.status(), sjis_status());
    }

    #[test]
    fn 開き直す文字コードとして正しくなければ何も変えない() {
        let (_dir, _path, document) = open("あ".as_bytes());
        let saver = unwatched(&document, Listeners::default());
        append(&document, "x");

        let error = saver.reopen(Charset::SHIFT_JIS).unwrap_err();

        assert!(matches!(error, ReopenError::Invalid(c) if c == Charset::SHIFT_JIS));
        assert_eq!(document.content(), "あx");
        assert_eq!(document.lock().charset(), Charset::UTF_8);
        assert_eq!(saver.status(), dirty());
    }

    #[test]
    fn 未保存でも開き直すと本文がディスクの内容になり未保存でなくなる() {
        let (_dir, path, document) = open(b"abc\n");
        let saver = unwatched(&document, Listeners::default());
        append(&document, "x");
        assert!(saver.status().dirty);

        saver.reopen(Charset::UTF_8).unwrap();

        assert_eq!(document.content(), "abc\n");
        assert_eq!(saver.status(), SaveStatus::default());
        assert_eq!(fs::read(&path).unwrap(), b"abc\n", "ファイルは変えない");
    }

    #[test]
    fn 開き直すと文字コードとして正しくない内容の帯を消して読んだ内容にする() {
        let (_dir, path, document) = open(&Charset::SHIFT_JIS.write("日本語\n二行目\n").unwrap());
        let saver = unwatched(&document, Listeners::default());
        replace_externally(&path, "あ\n".as_bytes());
        assert_eq!(saver.check_file(), Checked::InvalidEncoding);

        saver.reopen(Charset::UTF_8).unwrap();

        assert_eq!(document.content(), "あ\n");
        assert_eq!(saver.status(), SaveStatus::default());
    }

    #[test]
    fn bom_のない_utf_16_で開き直すとバイナリとせずに読み_bom_なしで書き_監視でも帯を出さない() {
        let (_dir, path, document) = open(b"a\n");
        let saver = unwatched(&document, Listeners::default());
        replace_externally(&path, b"a\0\n\0");
        assert_eq!(saver.check_file(), Checked::NotText);

        saver.reopen(Charset::UTF_16_LE).unwrap();

        assert_eq!(document.content(), "a\n");
        assert_eq!(
            saver.status(),
            SaveStatus {
                encoding: "UTF-16 LE".into(),
                ..SaveStatus::default()
            }
        );
        append(&document, "あ");
        saver.save().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"a\0\n\0\x42\x30");
        assert_eq!(saver.check_file(), Checked::Unchanged);
        assert!(!saver.status().not_text);
    }

    #[test]
    fn bom_付きは_bom_付きのまま保ち_bom_のない文字コードでは_bom_を除かない() {
        let (_dir, path, document) = open(b"\xEF\xBB\xBFa\n");
        let saver = unwatched(&document, Listeners::default());
        let with_bom = SaveStatus {
            bom: true,
            ..SaveStatus::default()
        };
        assert_eq!(saver.status(), with_bom);

        saver.reopen(Charset::UTF_8).unwrap();
        assert_eq!(saver.status(), with_bom);
        assert_eq!(document.content(), "a\n");

        saver.reopen(Charset::WINDOWS_1252).unwrap();
        assert_eq!(document.content(), "ï»¿a\n");
        assert_eq!(
            saver.status(),
            SaveStatus {
                encoding: "windows-1252".into(),
                ..SaveStatus::default()
            }
        );
        saver.save().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"\xEF\xBB\xBFa\n");
    }

    #[test]
    fn 開き直すと改行コードを読んだ内容で決め直す() {
        let (_dir, path, document) = open(b"a\nb\n");
        let saver = unwatched(&document, Listeners::default());
        fs::write(&path, b"a\r\nb\r\n").unwrap();

        assert_eq!(saver.status().line_ending, LineEnding::Lf);
        saver.reopen(Charset::UTF_8).unwrap();

        assert_eq!(document.content(), "a\nb\n");
        assert_eq!(
            document.lock().line_ending(),
            crate::document::LineEnding::CrLf
        );
        assert_eq!(
            saver.status().line_ending,
            LineEnding::CrLf,
            "知らせる状態も変える"
        );
    }

    #[test]
    fn ファイルを読めない・なくなった帯が出ているときは開き直さない() {
        let (_dir, path, document) = open(b"abc\n");
        let saver = unwatched(&document, Listeners::default());
        fs::remove_file(&path).unwrap();

        let error = saver.reopen(Charset::SHIFT_JIS).unwrap_err();
        assert!(
            matches!(&error, ReopenError::Unreadable(e) if e.kind() == io::ErrorKind::NotFound)
        );
        assert_eq!(document.lock().charset(), Charset::UTF_8);
        assert!(!saver.status().missing, "帯は監視の知らせで出す");

        assert_eq!(saver.check_file(), Checked::Missing);
        assert!(matches!(
            saver.reopen(Charset::UTF_8).unwrap_err(),
            ReopenError::Missing
        ));
        saver.stop();
        assert!(matches!(
            saver.reopen(Charset::UTF_8).unwrap_err(),
            ReopenError::Closed
        ));
    }

    #[test]
    fn 最後に保存した版に戻すと未保存の変更を捨て_記録せずに未保存でなくなり_ファイルは変えない() {
        let (_dir, path, document) = open("一\n".as_bytes());
        let (listener, rx) = statuses();
        let saver = unwatched(&document, status_only(listener));
        append(&document, "追記");
        assert_eq!(saver.status(), dirty());

        saver.revert().unwrap();

        assert_eq!(document.content(), "一\n");
        assert_eq!(document.lock().last_written(), "一\n");
        assert!(document.lock().agent_edits().is_empty(), "記録に入れない");
        assert_eq!(saver.status(), SaveStatus::default());
        assert_eq!(rx.try_iter().last(), Some(SaveStatus::default()));
        assert_eq!(fs::read(&path).unwrap(), "一\n".as_bytes());
    }

    #[test]
    fn 戻すとそれまでのエージェントの編集の記録は消さない() {
        let (_dir, path, document) = open("一\n二\n三\n四\n五\n".as_bytes());
        let saver = unwatched(&document, Listeners::default());
        fs::write(&path, "一\n二\n三\n外の変更\n五\n").unwrap();
        assert_eq!(saver.check_file(), Checked::Imported);
        assert_eq!(document.lock().agent_edits().len(), 1);
        append(&document, "追記");

        saver.revert().unwrap();

        assert_eq!(document.content(), "一\n二\n三\n外の変更\n五\n");
        assert_eq!(
            document.lock().agent_edits().len(),
            1,
            "件数は増えも減りもしない"
        );
        assert_eq!(saver.status(), SaveStatus::default());
    }

    #[test]
    fn 外部の変更の帯が出ているときに戻すとディスクの今の内容にして帯を消す() {
        let (_dir, path, document) = open("一\n二\n三\n".as_bytes());
        let saver = unwatched(&document, Listeners::default());
        append(&document, "人間");
        fs::write(&path, "一\n二\n外の変更\n").unwrap();
        assert_eq!(saver.check_file(), Checked::Asked);
        assert!(saver.status().external_change);

        saver.revert().unwrap();

        assert_eq!(document.content(), "一\n二\n外の変更\n");
        assert_eq!(saver.status(), SaveStatus::default());
        assert_eq!(fs::read(&path).unwrap(), "一\n二\n外の変更\n".as_bytes());
    }

    #[test]
    fn 戻すと文書の文字コードで読み_改行コードを決め直し_保存はその文字コードと改行で書く() {
        let (_dir, path, document) = open(SHORT_SJIS);
        let saver = unwatched(&document, Listeners::default());
        saver.reopen(Charset::SHIFT_JIS).unwrap();
        fs::write(
            &path,
            Charset::SHIFT_JIS.write("日本語\r\n二行目\r\n").unwrap(),
        )
        .unwrap();
        append(&document, "追記");

        saver.revert().unwrap();

        assert_eq!(document.content(), "日本語\n二行目\n");
        assert_eq!(document.lock().charset(), Charset::SHIFT_JIS);
        assert_eq!(
            document.lock().line_ending(),
            crate::document::LineEnding::CrLf
        );
        assert_eq!(
            saver.status(),
            SaveStatus {
                line_ending: LineEnding::CrLf,
                ..sjis_status()
            }
        );
        append(&document, "三");
        saver.save().unwrap();
        assert_eq!(
            fs::read(&path).unwrap(),
            Charset::SHIFT_JIS.write("日本語\r\n二行目\r\n三").unwrap()
        );
    }

    #[test]
    fn 戻すと_bom_はその文字コードの_bom_があるかで決める() {
        let (_dir, path, document) = open(b"a\n");
        let saver = unwatched(&document, Listeners::default());
        fs::write(&path, b"\xEF\xBB\xBFb\n").unwrap();

        saver.revert().unwrap();

        assert_eq!(document.content(), "b\n");
        assert!(saver.status().bom);
        fs::write(&path, b"c\n").unwrap();
        saver.revert().unwrap();
        assert_eq!(document.content(), "c\n");
        assert!(!saver.status().bom);
    }

    #[test]
    fn 戻せないときは文書を変えない() {
        let (_dir, path, document) = open(&Charset::SHIFT_JIS.write("日本語\n二行目\n").unwrap());
        let saver = unwatched(&document, Listeners::default());
        saver.reopen(Charset::SHIFT_JIS).unwrap();
        append(&document, "追記");

        fs::write(&path, "あ\n").unwrap();
        let error = saver.revert().unwrap_err();
        assert!(matches!(error, RevertError::Invalid(c) if c == Charset::SHIFT_JIS));

        fs::write(&path, b"a\0b").unwrap();
        assert!(matches!(saver.revert().unwrap_err(), RevertError::NotText));

        assert_eq!(document.content(), "日本語\n二行目\n追記");
        assert_eq!(document.lock().charset(), Charset::SHIFT_JIS);
        assert_eq!(
            saver.status(),
            SaveStatus {
                dirty: true,
                ..sjis_status()
            }
        );
    }

    #[test]
    fn utf_16_の文書ではバイナリの判定をせずに戻す() {
        let (_dir, path, document) = open(b"a\n");
        let saver = unwatched(&document, Listeners::default());
        replace_externally(&path, b"a\0\n\0");
        saver.reopen(Charset::UTF_16_LE).unwrap();
        append(&document, "x");
        fs::write(&path, b"b\0\n\0").unwrap();

        saver.revert().unwrap();

        assert_eq!(document.content(), "b\n");
        assert!(!saver.status().dirty);
    }

    #[test]
    fn ファイルがなければ帯を出して文書を変えず_帯が出ている間と閉じたあとは戻さない() {
        let (_dir, path, document) = open(b"abc\n");
        let (listener, rx) = statuses();
        let saver = unwatched(&document, status_only(listener));
        append(&document, "x");
        fs::remove_file(&path).unwrap();

        assert!(matches!(saver.revert().unwrap_err(), RevertError::Missing));
        assert_eq!(document.content(), "abc\nx");
        let status = saver.status();
        assert!(status.missing, "監視の知らせを待たずに帯を出す");
        assert!(status.dirty);
        assert!(rx.try_iter().last().is_some_and(|s| s.missing));

        assert!(matches!(saver.revert().unwrap_err(), RevertError::Missing));
        saver.stop();
        assert!(matches!(saver.revert().unwrap_err(), RevertError::Closed));
    }

    #[cfg(unix)]
    #[test]
    fn 読めなければ理由を返して文書を変えない() {
        use std::os::unix::fs::PermissionsExt;
        let (_dir, path, document) = open(b"abc\n");
        let saver = unwatched(&document, Listeners::default());
        append(&document, "x");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o200)).unwrap();
        // root では権限を外しても読めるので確かめない。
        if fs::read(&path).is_ok() {
            return;
        }

        let error = saver.revert().unwrap_err();

        assert!(
            matches!(&error, RevertError::Unreadable(e) if e.kind() == io::ErrorKind::PermissionDenied)
        );
        assert_eq!(document.content(), "abc\nx");
        assert_eq!(saver.status(), dirty());
    }

    /// テストが決めた場所を返す手がかり。
    #[derive(Default)]
    struct MovedTo(Mutex<Option<PathBuf>>);

    impl crate::follow::Locator for MovedTo {
        fn remember(&self, path: &Path) -> Option<Bookmark> {
            path.exists().then(|| Bookmark::new(Vec::new()))
        }

        fn locate(&self, _bookmark: &Bookmark) -> Option<PathBuf> {
            self.0.lock().unwrap().clone()
        }
    }

    /// 追いかけた・取り込んだ知らせの記録。
    #[derive(Clone, Default)]
    struct Heard {
        followed: Arc<Mutex<Vec<(PathBuf, PathBuf)>>>,
        imported: Arc<AtomicU64>,
        names: Arc<Mutex<Vec<String>>>,
    }

    /// `document` を監視せずに、`locator` で追いかける保存を始める。`taken` を返すパスは開いているほかの文書のパスとする。
    fn following(
        document: &Arc<Document>,
        locator: Arc<MovedTo>,
        taken: Option<PathBuf>,
    ) -> (Saver, Heard) {
        let heard = Heard::default();
        let listeners = Listeners {
            status: Some(Arc::new({
                let names = heard.names.clone();
                let document = Arc::downgrade(document);
                move |_: &SaveStatus| {
                    if let Some(document) = document.upgrade() {
                        names.lock().unwrap().push(document.name());
                    }
                }
            })),
            imported: Some(Arc::new({
                let imported = heard.imported.clone();
                move || {
                    imported.fetch_add(1, Ordering::SeqCst);
                }
            })),
            followed: Some(Arc::new({
                let followed = heard.followed.clone();
                move |from: &Path, to: &Path| {
                    followed
                        .lock()
                        .unwrap()
                        .push((from.to_owned(), to.to_owned()));
                }
            })),
        };
        let saver = Saver::start_following(
            Arc::clone(document),
            listeners,
            false,
            None,
            Some(Following {
                follow: Follow::new(locator, None),
                taken: Arc::new(move |path: &Path| taken.as_deref() == Some(path)),
            }),
        );
        (saver, heard)
    }

    #[test]
    fn 名称未設定の文書は追いかけない_最初の保存のあとは追いかける() {
        let dir = tempfile::tempdir().unwrap();
        let registry = Registry::new();
        let document = registry.open_untitled();
        let locator = Arc::new(MovedTo::default());
        *locator.0.lock().unwrap() = Some(dir.path().join("elsewhere.md"));
        let (saver, heard) = following(&document, Arc::clone(&locator), None);
        append(&document, "x");

        assert_eq!(saver.check_file(), Checked::Unchanged);
        assert_eq!(document.path(), None);
        assert!(heard.followed.lock().unwrap().is_empty());

        let n = dir.path().join("n.md");
        assert!(saver.save_first(&n).unwrap());
        drop(saver);
        let n = fs::canonicalize(&n).unwrap();
        let (saver, heard) = following(&document, Arc::clone(&locator), None);
        let b = n.with_file_name("b.md");
        fs::rename(&n, &b).unwrap();
        *locator.0.lock().unwrap() = Some(b.clone());

        assert_eq!(saver.check_file(), Checked::Followed);
        assert_eq!(document.path().as_deref(), Some(b.as_path()));
        assert_eq!(*heard.followed.lock().unwrap(), [(n, b)]);
    }

    #[test]
    fn ファイルがなく手がかりの場所にあれば付け替えて知らせ_書くのは新しいパス() {
        let (_dir, a, document) = open(b"one\n");
        let a = fs::canonicalize(a).unwrap();
        let locator = Arc::new(MovedTo::default());
        let (saver, heard) = following(&document, Arc::clone(&locator), None);
        append(&document, "x");
        let b = a.with_file_name("b.md");
        fs::rename(&a, &b).unwrap();
        *locator.0.lock().unwrap() = Some(b.clone());

        assert_eq!(saver.check_file(), Checked::Followed);

        assert_eq!(document.path().as_deref(), Some(b.as_path()));
        assert_eq!(heard.names.lock().unwrap().last().unwrap(), "b.md");
        assert_eq!(*heard.followed.lock().unwrap(), [(a.clone(), b.clone())]);
        let status = saver.status();
        assert!(!status.missing);
        assert!(status.dirty);
        assert_eq!(document.content(), "one\nx");
        assert!(matches!(saver.save(), Ok(Saved::Written)));
        assert_eq!(fs::read_to_string(&b).unwrap(), "one\nx");
        assert!(!a.exists());
    }

    #[test]
    fn 追いかけた先の内容が違えば取り込むが_取り込みの知らせは出さない() {
        let (_dir, a, document) = open(b"one\ntwo\n");
        let a = fs::canonicalize(a).unwrap();
        let locator = Arc::new(MovedTo::default());
        let (saver, heard) = following(&document, Arc::clone(&locator), None);
        let b = a.with_file_name("b.md");
        fs::rename(&a, &b).unwrap();
        fs::write(&b, "one\nchanged\n").unwrap();
        *locator.0.lock().unwrap() = Some(b.clone());

        assert_eq!(saver.check_file(), Checked::Followed);

        assert_eq!(document.content(), "one\nchanged\n");
        assert!(!saver.status().dirty);
        assert_eq!(heard.imported.load(Ordering::SeqCst), 0);
        assert_eq!(heard.followed.lock().unwrap().len(), 1);
    }

    #[test]
    fn ほかの開いている文書のパス_場所を得られない_手がかりがないときは帯を出す() {
        let (_dir, a, document) = open(b"one\n");
        let a = fs::canonicalize(a).unwrap();
        let b = a.with_file_name("b.md");
        let locator = Arc::new(MovedTo::default());
        let (saver, heard) = following(&document, Arc::clone(&locator), Some(b.clone()));
        fs::rename(&a, &b).unwrap();

        // 場所を得られない。
        assert_eq!(saver.check_file(), Checked::Missing);
        // ほかの開いている文書のパス。
        *locator.0.lock().unwrap() = Some(b.clone());
        assert_eq!(saver.check_file(), Checked::Missing);
        assert_eq!(document.path().as_deref(), Some(a.as_path()));
        assert!(saver.status().missing);
        assert!(heard.followed.lock().unwrap().is_empty());

        // 開いたときにファイルがなかった（手がかりがない）文書は追いかけない。
        let c = a.with_file_name("c.md");
        let (other, _) = Registry::new().open(&b).unwrap();
        fs::rename(&b, &c).unwrap();
        let (gone, _) = following(&other, Arc::clone(&locator), None);
        *locator.0.lock().unwrap() = Some(c);
        // `MovedTo::remember` はファイルがないと手がかりを作らない。
        assert_eq!(gone.check_file(), Checked::Missing);
    }

    #[test]
    fn 帯が出たあとに追いかけられるようになれば付け替えて帯を消す() {
        let (_dir, a, document) = open(b"one\n");
        let a = fs::canonicalize(a).unwrap();
        let locator = Arc::new(MovedTo::default());
        let (saver, _heard) = following(&document, Arc::clone(&locator), None);
        let b = a.with_file_name("b.md");
        fs::rename(&a, &b).unwrap();
        assert_eq!(saver.check_file(), Checked::Missing);
        assert!(saver.status().missing);

        *locator.0.lock().unwrap() = Some(b.clone());
        assert_eq!(saver.check_file(), Checked::Followed);

        assert!(!saver.status().missing);
        assert_eq!(document.path().as_deref(), Some(b.as_path()));
    }
}
