//! ファイルを開く・新しく作る・別名で保存する・複製する（`docs/spec/files.md` の「開く」「新しく作る」「知らせのダイアログ」
//! 「別名で保存と複製」）のうち、OS の画面に依らない部分: 書くファイルの名前、保存先の画面の名前の欄の既定、
//! 開けない・作れない・保存できないときに知らせるダイアログの題名と本文。
//!
//! 「新規作成」はファイルを作らず、名称未設定の文書を開く（[`crate::document::Registry::open_untitled`]）。ファイルを
//! 作るのは人間の最初の保存だけ（`docs/adr/2026-11-30-untitled-document-before-first-save.md`）。
//!
//! ファイルは拡張子で絞らない（どの拡張子も開ける・作れる。テキストかどうかは中身で決める [`crate::text`]）。
//! OS のファイルを選ぶ画面・保存先を決める画面とダイアログを出すのは `src-tauri/src/files.rs`。

use std::{
    fmt, io,
    path::{Path, PathBuf},
};

use crate::{document::OpenError, save::SaveError};

/// 拡張子のない名前に足す拡張子。
pub const DEFAULT_EXTENSION: &str = "md";

/// 読む権限がないときの開けない理由（`docs/spec/files.md` の「知らせのダイアログ」の「開けないときの文」）。
pub const NO_READ_PERMISSION_REASON: &str = "読み込む権限がありません。";

/// ないとき（選んだあとになくなった、など）の開けない理由。
pub const NOT_FOUND_REASON: &str = "ファイルが見つかりません。";

/// バイナリのファイルの開けない理由。
pub const NOT_TEXT_REASON: &str = "テキストのファイルではありません。";

/// 文字コードを判別できないファイルの開けない理由。
pub const UNDETERMINED_REASON: &str = "文字コードを判別できません。";

/// 作れないときのダイアログの題名。
pub const CANNOT_CREATE_TITLE: &str = "作れません";

/// 「別名で保存…」（帯の「別の場所に保存」を含む）で保存できないときのダイアログの題名。
pub const CANNOT_SAVE_TITLE: &str = "保存できません";

/// 「別名で保存…」「複製…」で、アプリで開いている文書を決めたときのダイアログの本文。
pub const ALREADY_OPEN_MESSAGE: &str = "すでに開いている文書です";

/// 「複製…」の名前の欄の既定で、名前の後ろに足す語（Finder の「複製」と同じ）。
pub const COPY_SUFFIX: &str = " のコピー";

/// 開けない・作れないことを知らせる OS の警告のダイアログ（ボタンは「OK」の 1 つ）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

impl Notice {
    /// 題名 `title`・本文 `body` の知らせ。
    pub fn new(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
        }
    }
}

/// ファイルを開けないときのダイアログの題名 `書類“{ファイル名}”を開けませんでした。`（ファイル名はパスでなく名前だけ）。
pub fn cannot_open_title(name: &str) -> String {
    format!("書類“{name}”を開けませんでした。")
}

/// パス `path` の名前（ダイアログに出す名前。名前がなければパスのまま）。
pub fn display_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// 読めないときの開けない理由: 読む権限がなければ `読み込む権限がありません。`、なければ `ファイルが見つかりません。`、
/// そのほかは OS のエラーの文（`docs/spec/files.md` の「開けないときの文」）。フォルダ・開き直す・戻すも同じ文にする。
pub fn unreadable_reason(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::PermissionDenied => NO_READ_PERMISSION_REASON.to_owned(),
        io::ErrorKind::NotFound => NOT_FOUND_REASON.to_owned(),
        _ => error.to_string(),
    }
}

/// ファイル `path` を理由 `reason` で開けなかったことを知らせるダイアログ（題名 [`cannot_open_title`]）。
pub fn cannot_open_notice(path: &Path, reason: impl Into<String>) -> Notice {
    Notice::new(cannot_open_title(&display_name(path)), reason)
}

impl OpenError {
    /// 開けなかったファイルのパス。
    pub fn path(&self) -> &Path {
        match self {
            Self::Io { path, .. } | Self::Binary { path } | Self::Undetermined { path } => path,
        }
    }

    /// 開けない理由。読めるか（権限・ない・そのほか）→ バイナリか → 文字コードの順に決めた結果（[`crate::text`]）。
    pub fn reason(&self) -> String {
        match self {
            Self::Binary { .. } => NOT_TEXT_REASON.to_owned(),
            Self::Undetermined { .. } => UNDETERMINED_REASON.to_owned(),
            Self::Io { source, .. } => unreadable_reason(source),
        }
    }

    /// 開けなかったことを知らせるダイアログ（題名 `書類“{ファイル名}”を開けませんでした。`・本文は開けない理由）。
    pub fn notice(&self) -> Notice {
        cannot_open_notice(self.path(), self.reason())
    }
}

/// 決めた名前のファイルを書けなかった理由（最初の保存・「別名で保存…」・「複製…」で名前が使えないとき）。
#[derive(Debug)]
pub enum CreateError {
    /// 拡張子を足した名前のファイルが既にある。OS の置き換えの確かめは足す前の名前にしか出ていないので、
    /// 置き換えずに止める。
    Exists { path: PathBuf },
}

impl fmt::Display for CreateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exists { path } => write!(f, "{} は既にあります", path.display()),
        }
    }
}

impl std::error::Error for CreateError {}

impl CreateError {
    /// 作れなかったことを知らせるダイアログ（題名 `作れません`）。
    pub fn notice(&self) -> Notice {
        let body = match self {
            Self::Exists { path } => exists_message(path),
        };
        Notice::new(CANNOT_CREATE_TITLE, body)
    }
}

/// 「別名で保存…」（帯の「別の場所に保存」を含む）で保存しなかった理由。
#[derive(Debug)]
pub enum SaveAsError {
    /// 名前が使えない（`.md` を足した名前が既にある）。
    Create(CreateError),
    /// 決めたパスの文書を、アプリで開いている。
    AlreadyOpen { path: PathBuf },
    /// 書けなかった。理由は保存の状態の帯（`保存できません: {理由}`）に出す。
    Save(SaveError),
}

impl From<CreateError> for SaveAsError {
    fn from(error: CreateError) -> Self {
        Self::Create(error)
    }
}

impl fmt::Display for SaveAsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Create(e) => e.fmt(f),
            Self::AlreadyOpen { path } => write!(f, "{} はすでに開いています", path.display()),
            Self::Save(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for SaveAsError {}

impl SaveAsError {
    /// 名称未設定の文書の最初の保存で書かなかったことを知らせるダイアログ（題名 `保存できません`。
    /// `docs/spec/files.md` の「新しく作る」の「書けないとき」）。書けなかったときも帯ではなく、本文
    /// `保存できません: {理由}` のこのダイアログで知らせる。
    pub fn first_save_notice(&self) -> Notice {
        match self {
            Self::Save(e) => Notice::new(CANNOT_SAVE_TITLE, e.message()),
            _ => self
                .notice()
                .expect("書けなかったとき以外はダイアログで知らせる"),
        }
    }

    /// 知らせるダイアログ（題名 `保存できません`）。書けなかったとき（帯で知らせる）は `None`。
    pub fn notice(&self) -> Option<Notice> {
        let body = match self {
            Self::Create(CreateError::Exists { path }) => exists_message(path),
            Self::AlreadyOpen { .. } => ALREADY_OPEN_MESSAGE.to_owned(),
            Self::Save(_) => return None,
        };
        Some(Notice::new(CANNOT_SAVE_TITLE, body))
    }
}

/// 「複製…」で作らなかった理由（`docs/spec/files.md` の「複製」）。どれも題名 `作れません` のダイアログで知らせる。
#[derive(Debug)]
pub enum DuplicateError {
    /// 名前が使えない（`.md` を足した名前が既にある）。
    Create(CreateError),
    /// 決めたパスの文書を、アプリで開いている（元の文書のパスを含む）。
    AlreadyOpen { path: PathBuf },
    /// 書けなかった。
    Save(SaveError),
}

impl From<CreateError> for DuplicateError {
    fn from(error: CreateError) -> Self {
        Self::Create(error)
    }
}

impl fmt::Display for DuplicateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Create(e) => e.fmt(f),
            Self::AlreadyOpen { path } => write!(f, "{} はすでに開いています", path.display()),
            Self::Save(e) => write!(f, "作れません: {}", e.reason()),
        }
    }
}

impl std::error::Error for DuplicateError {}

impl DuplicateError {
    /// 知らせるダイアログ（題名 `作れません`）。
    pub fn notice(&self) -> Notice {
        match self {
            Self::Create(e) => e.notice(),
            Self::AlreadyOpen { .. } => Notice::new(CANNOT_CREATE_TITLE, ALREADY_OPEN_MESSAGE),
            Self::Save(e) => {
                Notice::new(CANNOT_CREATE_TITLE, format!("作れません: {}", e.reason()))
            }
        }
    }
}

/// `{ファイル名} は既にあります`。
fn exists_message(path: &Path) -> String {
    format!("{} は既にあります", display_name(path))
}

/// 名前 `name` に拡張子があるか（`memo.` の空の拡張子と、`.env` の先頭の `.` は拡張子としない）。
fn has_extension(name: &Path) -> bool {
    name.extension().is_some_and(|e| !e.is_empty())
}

/// 保存先を決める画面で決めたパスから、作るファイルのパスを決める。拡張子がなければ `.md` を足し
/// （`memo.` のように空の拡張子も足す。`.env` のように名前の先頭の `.` は区切りとしない）、拡張子があれば
/// どの拡張子でもそのまま使う。
pub fn new_file_path(chosen: &Path) -> PathBuf {
    match chosen.extension() {
        None => {
            let mut name = chosen.as_os_str().to_owned();
            name.push(".");
            name.push(DEFAULT_EXTENSION);
            PathBuf::from(name)
        }
        Some(e) if e.is_empty() => chosen.with_extension(DEFAULT_EXTENSION),
        Some(_) => chosen.to_owned(),
    }
}

/// 「別名で保存…」「複製…」の保存先の画面で決めたパス `chosen` から、書くファイルのパスを決める。名前に拡張子が
/// なければ、今の文書のパス `current` の名前に拡張子があるときだけ `.md` を足し（[`new_file_path`]）、`current` にも
/// 拡張子がなければそのまま使う（`Makefile` を別名で保存して `Makefile2` を決めたら `Makefile2`）。名前に拡張子が
/// あれば、どの拡張子でもそのまま使う。
pub fn save_as_path(chosen: &Path, current: &Path) -> PathBuf {
    if has_extension(chosen) || !has_extension(current) {
        chosen.to_owned()
    } else {
        new_file_path(chosen)
    }
}

/// 「複製…」の名前の欄の既定。`{拡張子を除いた名前} のコピー.{拡張子}`（`a.md` は `a のコピー.md`、`data.tar.gz` は
/// `data.tar のコピー.gz`）。拡張子のない名前は `{名前} のコピー`（`Makefile` は `Makefile のコピー`、`.env` は
/// `.env のコピー`）。
pub fn copy_name(name: &str) -> String {
    let path = Path::new(name);
    match (path.file_stem(), path.extension()) {
        (Some(stem), Some(extension)) if !extension.is_empty() => format!(
            "{}{COPY_SUFFIX}.{}",
            stem.to_string_lossy(),
            extension.to_string_lossy()
        ),
        _ => format!("{name}{COPY_SUFFIX}"),
    }
}

/// 名称未設定の文書 `name`（`名称未設定` など）の最初の保存の、保存先の画面の名前の欄の既定（`{名前}.md`。
/// `docs/spec/files.md` の「新しく作る」の「保存先の画面」）。
pub fn untitled_file_name(name: &str) -> String {
    format!("{name}.{DEFAULT_EXTENSION}")
}

/// 名称未設定の文書の最初の保存の、保存先の画面の場所の既定（`docs/spec/files.md` の「新しく作る」の「保存先の画面」）。
/// その文書のウィンドウがフォルダのウィンドウなら開いたフォルダ `folder`。そうでなければ最近使った項目の先頭のパス
/// `recent` のフォルダ。そのフォルダがない・一覧が空のときは `home` の `Documents`（`home` がなければ `None`。OS の
/// 既定の場所にする）。
pub fn first_save_directory(
    folder: Option<&Path>,
    recent: Option<&Path>,
    home: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(folder) = folder {
        return Some(folder.to_owned());
    }
    recent
        .and_then(Path::parent)
        .filter(|dir| dir.is_dir())
        .map(Path::to_owned)
        .or_else(|| home.map(|home| home.join("Documents")))
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    #[test]
    fn 拡張子のない名前には_md_を足す() {
        assert_eq!(new_file_path(Path::new("/d/memo")), Path::new("/d/memo.md"));
        assert_eq!(
            new_file_path(Path::new("/d/memo.")),
            Path::new("/d/memo.md")
        );
        // 先頭がドットの名前は拡張子がない。
        assert_eq!(
            new_file_path(Path::new("/d/.notes")),
            Path::new("/d/.notes.md")
        );
    }

    #[test]
    fn 拡張子があればどれでもそのまま使う() {
        for name in [
            "a.md",
            "a.markdown",
            "a.txt",
            "A.MD",
            "x.y.Txt",
            "a.csv",
            "b.tsv",
            "C.CSV",
            "a.json",
            "a.tar.gz",
            ".env.local",
        ] {
            let path = Path::new("/d").join(name);
            assert_eq!(new_file_path(&path), path);
        }
    }

    #[test]
    fn 開けないときは題名に書類の名前を_本文に理由を書く() {
        let binary = OpenError::Binary {
            path: "/d/a.png".into(),
        };
        assert_eq!(
            binary.notice(),
            Notice::new(
                "書類“a.png”を開けませんでした。",
                "テキストのファイルではありません。"
            )
        );

        let undetermined = OpenError::Undetermined {
            path: "/d/odd.txt".into(),
        };
        assert_eq!(
            undetermined.notice(),
            Notice::new(
                "書類“odd.txt”を開けませんでした。",
                "文字コードを判別できません。"
            )
        );

        let denied = OpenError::Io {
            path: "/d/noread.md".into(),
            source: io::Error::from(io::ErrorKind::PermissionDenied),
        };
        assert_eq!(
            denied.notice(),
            Notice::new(
                "書類“noread.md”を開けませんでした。",
                "読み込む権限がありません。"
            )
        );

        let missing = OpenError::Io {
            path: "/d/a.md".into(),
            source: io::Error::from(io::ErrorKind::NotFound),
        };
        assert_eq!(missing.notice().body, "ファイルが見つかりません。");
    }

    #[test]
    fn 読めないそのほかの理由は_os_のエラーの文にする() {
        let other = io::Error::other("Is a directory (os error 21)");
        assert_eq!(unreadable_reason(&other), "Is a directory (os error 21)");
        assert_eq!(
            cannot_open_notice(Path::new("/d/sub/x.md"), "理由"),
            Notice::new("書類“x.md”を開けませんでした。", "理由")
        );
    }

    #[test]
    fn 別名で保存できないときの知らせ() {
        let open = SaveAsError::AlreadyOpen {
            path: "/d/b.md".into(),
        };
        assert_eq!(
            open.notice(),
            Some(Notice::new("保存できません", "すでに開いている文書です"))
        );
        let exists = SaveAsError::from(CreateError::Exists {
            path: "/d/memo.md".into(),
        });
        assert_eq!(
            exists.notice(),
            Some(Notice::new("保存できません", "memo.md は既にあります"))
        );
        let save = SaveAsError::Save(SaveError::from(io::Error::from(
            io::ErrorKind::PermissionDenied,
        )));
        assert_eq!(save.notice(), None);
    }

    #[test]
    fn 最初の保存で書けないときは書けなかったときもダイアログで知らせる() {
        let save = SaveAsError::Save(SaveError::from(io::Error::from(
            io::ErrorKind::PermissionDenied,
        )));
        assert_eq!(
            save.first_save_notice(),
            Notice::new(
                "保存できません",
                "保存できません: 書き込みの権限がありません"
            )
        );
        let open = SaveAsError::AlreadyOpen {
            path: "/d/a.md".into(),
        };
        assert_eq!(open.first_save_notice().body, "すでに開いている文書です");
        let exists = SaveAsError::from(CreateError::Exists {
            path: "/d/memo.md".into(),
        });
        assert_eq!(exists.first_save_notice().body, "memo.md は既にあります");
    }

    #[test]
    fn 複製できないときの知らせ() {
        let open = DuplicateError::AlreadyOpen {
            path: "/d/b.md".into(),
        };
        assert_eq!(
            open.notice(),
            Notice::new("作れません", "すでに開いている文書です")
        );
        let exists = DuplicateError::from(CreateError::Exists {
            path: "/d/memo.md".into(),
        });
        assert_eq!(
            exists.notice(),
            Notice::new("作れません", "memo.md は既にあります")
        );
        let save = DuplicateError::Save(SaveError::from(io::Error::from(
            io::ErrorKind::PermissionDenied,
        )));
        assert_eq!(
            save.notice(),
            Notice::new("作れません", "作れません: 書き込みの権限がありません")
        );
    }

    #[test]
    fn 別名で保存と複製は今のファイル名に拡張子があるときだけ_md_を足す() {
        let current = Path::new("/d/a.md");
        assert_eq!(
            save_as_path(Path::new("/e/memo"), current),
            Path::new("/e/memo.md")
        );
        assert_eq!(
            save_as_path(Path::new("/e/b.txt"), current),
            Path::new("/e/b.txt")
        );
        assert_eq!(
            save_as_path(Path::new("/e/.env"), current),
            Path::new("/e/.env.md")
        );
        let makefile = Path::new("/d/Makefile");
        assert_eq!(
            save_as_path(Path::new("/d/Makefile2"), makefile),
            Path::new("/d/Makefile2")
        );
        assert_eq!(
            save_as_path(Path::new("/d/b.md"), makefile),
            Path::new("/d/b.md")
        );
        // 空の拡張子・先頭のドットは拡張子としない。
        assert_eq!(
            save_as_path(Path::new("/d/x"), Path::new("/d/memo.")),
            Path::new("/d/x")
        );
        assert_eq!(
            save_as_path(Path::new("/d/x"), Path::new("/d/.env")),
            Path::new("/d/x")
        );
    }

    #[test]
    fn 複製の名前の欄の既定() {
        assert_eq!(copy_name("a.md"), "a のコピー.md");
        assert_eq!(copy_name("data.tar.gz"), "data.tar のコピー.gz");
        assert_eq!(copy_name("Makefile"), "Makefile のコピー");
        assert_eq!(copy_name(".env"), ".env のコピー");
        assert_eq!(copy_name("sjis.txt"), "sjis のコピー.txt");
        assert_eq!(copy_name("memo."), "memo. のコピー");
    }

    #[test]
    fn 最初の保存の場所の既定はフォルダのウィンドウのフォルダ_最近使った項目の先頭のフォルダ_書類の順()
     {
        let dir = tempfile::tempdir().unwrap();
        let recent = dir.path().join("n.md");
        let home = Path::new("/Users/u");
        assert_eq!(
            first_save_directory(Some(Path::new("/p")), Some(&recent), Some(home)),
            Some(PathBuf::from("/p"))
        );
        assert_eq!(
            first_save_directory(None, Some(&recent), Some(home)),
            Some(dir.path().to_owned())
        );
        let gone = dir.path().join("gone/n.md");
        assert_eq!(
            first_save_directory(None, Some(&gone), Some(home)),
            Some(PathBuf::from("/Users/u/Documents"))
        );
        assert_eq!(
            first_save_directory(None, None, Some(home)),
            Some(PathBuf::from("/Users/u/Documents"))
        );
        assert_eq!(first_save_directory(None, None, None), None);
    }

    #[test]
    fn 最初の保存の名前の欄の既定は名前に_md_を足したもの() {
        assert_eq!(untitled_file_name("名称未設定"), "名称未設定.md");
        assert_eq!(untitled_file_name("名称未設定 2"), "名称未設定 2.md");
    }
}
