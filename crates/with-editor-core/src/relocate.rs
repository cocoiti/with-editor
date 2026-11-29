//! 開いている文書のファイルの名前・場所を変える（`docs/spec/files.md` の「名称変更と移動」）のうち、画面に依らない
//! 部分: 名称変更の名前の確かめ、ファイルを動かすこと、名称変更の枠の理由の文と移動のダイアログの題名と本文。
//!
//! ファイルの中身は書き換えない。同じボリュームの中ならファイルの名前を変える形（`rename`）で動かし、別のボリュームなら
//! 移動先のフォルダの一時ファイルに中身と権限を写してから置き換え、元のファイルを消す（[`relocate_file`]）。
//! 文書を新しいパスの文書に付け替えるのは `crate::save::Saver::relocate`（書き込みと同じロックの中で動かす）、
//! 名前・移動先を確かめるのは `crate::sync::DocumentWindows::rename`・`crate::sync::DocumentWindows::move_to`。

use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
};

use crate::{
    files::{ALREADY_OPEN_MESSAGE, Notice},
    save::{SaveError, temp_path},
};

/// 名称変更の枠の題名。
pub const RENAME_TITLE: &str = "名称変更";

/// 移動できないときのダイアログの題名。
pub const CANNOT_MOVE_TITLE: &str = "移動できません";

/// 名称変更で使えない名前の理由の文。
pub const INVALID_NAME_MESSAGE: &str = "この名前は使えません";

/// 移動のフォルダを選ぶ画面の、決めるボタンの文言。
pub const MOVE_PROMPT: &str = "移動";

/// 名称変更の枠に入れた `input` から、新しいファイル名を決める。前後の空白を除き、空・`.`・`..`・`/` か `:` を含む
/// 名前は [`RenameError::InvalidName`]。拡張子は絞らず、拡張子のない名前に `.md` を足さない。
pub fn rename_name(input: &str) -> Result<&str, RenameError> {
    let name = input.trim();
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', ':']) {
        return Err(RenameError::InvalidName);
    }
    Ok(name)
}

/// 名称変更で名前を変えなかった理由。どれも名称変更の枠の入力欄の下に出す（[`RenameError::message`]）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenameError {
    /// 使えない名前。
    InvalidName,
    /// 同じフォルダに同じ名前のファイル・フォルダがある。
    Exists { name: String },
    /// 新しいパスの文書を、アプリで開いている。
    AlreadyOpen { path: PathBuf },
    /// 動かせなかった（フォルダに書き込みの権限がない、ファイルがなくなった、など）。
    Io(SaveError),
}

impl RenameError {
    /// 名称変更の枠の入力欄の下に出す理由の文。
    pub fn message(&self) -> String {
        match self {
            Self::InvalidName => INVALID_NAME_MESSAGE.to_owned(),
            Self::Exists { name } => {
                format!("“{name}” はすでにあります。別の名前にしてください。")
            }
            Self::AlreadyOpen { .. } => ALREADY_OPEN_MESSAGE.to_owned(),
            Self::Io(e) => format!("名称変更できません: {}", e.reason()),
        }
    }
}

impl fmt::Display for RenameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for RenameError {}

/// 移動で動かさなかった理由。どれも題名 `移動できません` のダイアログで知らせる（[`MoveError::notice`]）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoveError {
    /// 移動先のフォルダ `folder`（フォルダ名）に同じ名前 `name` のファイル・フォルダがある。
    Exists { folder: String, name: String },
    /// 移動先のパスの文書を、アプリで開いている。
    AlreadyOpen { path: PathBuf },
    /// 動かせなかった（移動先のフォルダに書き込みの権限がない、など）。
    Io(SaveError),
}

impl MoveError {
    /// 知らせるダイアログ（題名 `移動できません`）。
    pub fn notice(&self) -> Notice {
        let body = match self {
            Self::Exists { folder, name } => format!("{folder} に “{name}” がすでにあります"),
            Self::AlreadyOpen { .. } => ALREADY_OPEN_MESSAGE.to_owned(),
            Self::Io(e) => format!("移動できません: {}", e.reason()),
        };
        Notice {
            title: CANNOT_MOVE_TITLE,
            body,
        }
    }
}

impl fmt::Display for MoveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.notice().body)
    }
}

impl std::error::Error for MoveError {}

/// 動かした結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Relocated {
    /// 動かした。
    Moved,
    /// 移動先に写したが、元のファイルを消せなかった（別のボリュームへの移動）。文書は移動先に付け替える。
    OriginalLeft(SaveError),
}

impl Relocated {
    /// 元のファイルを消せなかったときに知らせるダイアログ（題名 `移動できません`）。
    pub fn notice(&self) -> Option<Notice> {
        match self {
            Self::Moved => None,
            Self::OriginalLeft(e) => Some(Notice {
                title: CANNOT_MOVE_TITLE,
                body: format!("元のファイルを削除できません: {}", e.reason()),
            }),
        }
    }
}

/// ファイル `from` を `to` に動かす（中身は変えない）。同じボリュームの中なら名前を変える形で動かし、別のボリューム
/// なら [`copy_then_remove`] で写してから元を消す。動かせなかったときは `from` も `to` も変えない。
pub fn relocate_file(from: &Path, to: &Path) -> Result<Relocated, SaveError> {
    match fs::rename(from, to) {
        Ok(()) => Ok(Relocated::Moved),
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => copy_then_remove(from, to),
        Err(e) => Err(SaveError::from(e)),
    }
}

/// 別のボリュームへの移動: `to` のフォルダの一時ファイルに `from` の中身と権限を写し、ディスクに書き切ってから `to` に
/// 置き換え、`from` を消す。写せなかったときは一時ファイルを残さない。`from` を消せなかったときは `to` を残したまま
/// [`Relocated::OriginalLeft`]。
pub fn copy_then_remove(from: &Path, to: &Path) -> Result<Relocated, SaveError> {
    let temp = temp_path(to);
    let copied = (|| {
        let permissions = fs::metadata(from)?.permissions();
        let mut source = fs::File::open(from)?;
        let mut target = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        io::copy(&mut source, &mut target)?;
        target.set_permissions(permissions)?;
        target.sync_all()?;
        drop(target);
        fs::rename(&temp, to)
    })();
    if let Err(e) = copied {
        let _ = fs::remove_file(&temp);
        return Err(SaveError::from(e));
    }
    match fs::remove_file(from) {
        Ok(()) => Ok(Relocated::Moved),
        Err(e) => Ok(Relocated::OriginalLeft(SaveError::from(e))),
    }
}

/// `a` と `b` が同じファイルか（大文字・小文字だけが違う名前で同じファイルを指すとき。`a.md` を `A.md` にする）。
pub fn same_file(a: &Path, b: &Path) -> bool {
    let (Ok(a), Ok(b)) = (fs::metadata(a), fs::metadata(b)) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        a.dev() == b.dev() && a.ino() == b.ino()
    }
    #[cfg(not(unix))]
    {
        let _ = (a, b);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 使えない名前は理由の文になり_前後の空白は除く() {
        for input in ["", "   ", ".", "..", "x/y.md", "a:b.md", " / "] {
            assert_eq!(
                rename_name(input),
                Err(RenameError::InvalidName),
                "{input:?}"
            );
        }
        assert_eq!(RenameError::InvalidName.message(), "この名前は使えません");
        assert_eq!(rename_name(" b.md "), Ok("b.md"));
        assert_eq!(rename_name("memo"), Ok("memo"));
        assert_eq!(rename_name(".env"), Ok(".env"));
        assert_eq!(rename_name("a.csv"), Ok("a.csv"));
    }

    #[test]
    fn 名称変更の理由の文() {
        assert_eq!(
            RenameError::Exists {
                name: "c.md".into()
            }
            .message(),
            "“c.md” はすでにあります。別の名前にしてください。"
        );
        assert_eq!(
            RenameError::AlreadyOpen {
                path: PathBuf::from("/x/b.md")
            }
            .message(),
            "すでに開いている文書です"
        );
        let denied = SaveError::from(io::Error::from(io::ErrorKind::PermissionDenied));
        assert_eq!(
            RenameError::Io(denied).message(),
            "名称変更できません: 書き込みの権限がありません"
        );
    }

    #[test]
    fn 移動のダイアログの題名と本文() {
        let notice = MoveError::Exists {
            folder: "y".into(),
            name: "a.md".into(),
        }
        .notice();
        assert_eq!(notice.title, "移動できません");
        assert_eq!(notice.body, "y に “a.md” がすでにあります");
        let denied = SaveError::from(io::Error::from(io::ErrorKind::PermissionDenied));
        assert_eq!(
            MoveError::Io(denied.clone()).notice().body,
            "移動できません: 書き込みの権限がありません"
        );
        assert_eq!(
            MoveError::AlreadyOpen {
                path: PathBuf::from("/y/a.md")
            }
            .notice()
            .body,
            "すでに開いている文書です"
        );
        assert_eq!(
            Relocated::OriginalLeft(denied).notice().unwrap().body,
            "元のファイルを削除できません: 書き込みの権限がありません"
        );
        assert_eq!(Relocated::Moved.notice(), None);
    }

    #[test]
    fn 動かすと中身はそのままで元のファイルはなくなる() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("a.md");
        fs::write(&from, "一\n").unwrap();
        let to = dir.path().join("b.md");

        assert_eq!(relocate_file(&from, &to), Ok(Relocated::Moved));

        assert!(!from.exists());
        assert_eq!(fs::read_to_string(&to).unwrap(), "一\n");
    }

    #[cfg(unix)]
    #[test]
    fn 別のボリュームへは中身と権限を写して元を消し_一時ファイルを残さない() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("a.md");
        fs::write(&from, "一\n").unwrap();
        fs::set_permissions(&from, fs::Permissions::from_mode(0o640)).unwrap();
        let other = dir.path().join("v");
        fs::create_dir(&other).unwrap();
        let to = other.join("a.md");

        assert_eq!(copy_then_remove(&from, &to), Ok(Relocated::Moved));

        assert!(!from.exists());
        assert_eq!(fs::read_to_string(&to).unwrap(), "一\n");
        assert_eq!(
            fs::metadata(&to).unwrap().permissions().mode() & 0o777,
            0o640
        );
        assert_eq!(fs::read_dir(&other).unwrap().count(), 1);
    }

    #[test]
    fn 写せなかったら元のファイルも移動先も変えない() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("a.md");
        fs::write(&from, "一\n").unwrap();
        let to = dir.path().join("none/a.md");

        assert!(copy_then_remove(&from, &to).is_err());
        assert!(relocate_file(&from, &to).is_err());

        assert_eq!(fs::read_to_string(&from).unwrap(), "一\n");
        assert!(!dir.path().join("none").exists());
    }

    #[cfg(unix)]
    #[test]
    fn 書き込みの権限のないフォルダでは動かせない() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let ro = dir.path().join("ro");
        fs::create_dir(&ro).unwrap();
        let from = ro.join("a.md");
        fs::write(&from, "一\n").unwrap();
        fs::set_permissions(&ro, fs::Permissions::from_mode(0o555)).unwrap();

        let result = relocate_file(&from, &ro.join("b.md"));

        fs::set_permissions(&ro, fs::Permissions::from_mode(0o755)).unwrap();
        // root で動かすと権限を無視して動かせる。
        if result.is_ok() {
            return;
        }
        assert_eq!(result.unwrap_err().reason(), "書き込みの権限がありません");
        assert!(from.exists());
    }

    #[test]
    fn 同じファイルか() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.md");
        fs::write(&a, "").unwrap();
        let c = dir.path().join("c.md");
        fs::write(&c, "").unwrap();
        assert!(!same_file(&a, &c));
        assert!(!same_file(&a, &dir.path().join("none.md")));
        #[cfg(unix)]
        assert!(same_file(&a, &a));
    }
}
