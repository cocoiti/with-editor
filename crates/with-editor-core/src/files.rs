//! ファイルを開く・新しく作る・別の場所に保存する（`docs/spec/files.md` の「開く」「新しく作る」「知らせのダイアログ」
//! 「ファイルがなくなったとき」）のうち、OS の画面に依らない部分: 新しく作るファイルの名前、
//! 空のファイルを作ること、開けない・作れない・保存できないときに知らせるダイアログの題名と本文。
//!
//! ファイルは拡張子で絞らない（どの拡張子も開ける・作れる。テキストかどうかは中身で決める [`crate::text`]）。
//! OS のファイルを選ぶ画面・保存先を決める画面とダイアログを出すのは `src-tauri/src/files.rs`。

use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
};

use crate::{document::OpenError, save::SaveError};

/// 拡張子のない名前に足す拡張子。
pub const DEFAULT_EXTENSION: &str = "md";

/// 保存先を決める画面の、名前の欄の既定。
pub const DEFAULT_NEW_FILE_NAME: &str = "untitled.md";

/// 開けないときのダイアログの題名。
pub const CANNOT_OPEN_TITLE: &str = "開けません";

/// 作れないときのダイアログの題名。
pub const CANNOT_CREATE_TITLE: &str = "作れません";

/// 「別の場所に保存」で保存できないときのダイアログの題名。
pub const CANNOT_SAVE_TITLE: &str = "保存できません";

/// 「別の場所に保存」で、ほかのウィンドウで開いている文書を決めたときのダイアログの本文。
pub const ALREADY_OPEN_MESSAGE: &str = "すでに開いている文書です";

/// 開けない・作れないことを知らせる OS の警告のダイアログ（ボタンは「OK」の 1 つ）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: &'static str,
    pub body: String,
}

impl OpenError {
    /// 開けなかったことを知らせるダイアログ。
    pub fn notice(&self) -> Notice {
        let body = match self {
            Self::Binary { .. } => "テキストのファイルではないため開けません".to_owned(),
            Self::Undetermined { .. } => "文字コードを判別できないため開けません".to_owned(),
            Self::Io { source, .. } => format!("開けません: {source}"),
        };
        Notice {
            title: CANNOT_OPEN_TITLE,
            body,
        }
    }
}

/// 新しく作れなかった理由。
#[derive(Debug)]
pub enum CreateError {
    /// 拡張子を足した名前のファイルが既にある。OS の置き換えの確かめは足す前の名前にしか出ていないので、
    /// 空にせずに止める。
    Exists { path: PathBuf },
    /// ファイルを作れない（フォルダに書き込みの権限がない、など）。
    Io { path: PathBuf, source: io::Error },
    /// 作ったファイルを開けない。
    Open(OpenError),
}

impl fmt::Display for CreateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exists { path } => write!(f, "{} は既にあります", path.display()),
            Self::Io { path, source } => write!(f, "{} を作れません: {source}", path.display()),
            Self::Open(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for CreateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Exists { .. } => None,
            Self::Io { source, .. } => Some(source),
            Self::Open(e) => Some(e),
        }
    }
}

impl CreateError {
    /// 作れなかったことを知らせるダイアログ。
    pub fn notice(&self) -> Notice {
        let body = match self {
            Self::Exists { path } => format!(
                "{} は既にあります",
                path.file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
            ),
            Self::Io { source, .. } => format!("作れません: {source}"),
            Self::Open(OpenError::Io { source, .. }) => format!("作れません: {source}"),
            Self::Open(e @ (OpenError::Binary { .. } | OpenError::Undetermined { .. })) => {
                format!("作れません: {e}")
            }
        };
        Notice {
            title: CANNOT_CREATE_TITLE,
            body,
        }
    }
}

/// 「別の場所に保存」で保存しなかった理由。
#[derive(Debug)]
pub enum SaveAsError {
    /// 名前が「新しく作る」と同じ決まりで使えない（`.md` を足した名前が既にある）。
    Create(CreateError),
    /// 決めたパスの文書を、ほかのウィンドウで開いている。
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
    /// 知らせるダイアログ。書けなかったとき（帯で知らせる）は `None`。
    pub fn notice(&self) -> Option<Notice> {
        match self {
            Self::Create(e) => Some(e.notice()),
            Self::AlreadyOpen { .. } => Some(Notice {
                title: CANNOT_SAVE_TITLE,
                body: ALREADY_OPEN_MESSAGE.to_owned(),
            }),
            Self::Save(_) => None,
        }
    }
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

/// `path` に空のファイル（0 バイト、BOM なし）を作る。すでにあれば中身を空にする。
/// OS の置き換えの確かめを経たパスにだけ使う。
pub fn create_empty(path: &Path) -> Result<(), CreateError> {
    fs::File::create(path)
        .map(drop)
        .map_err(|source| CreateError::Io {
            path: path.to_owned(),
            source,
        })
}

/// `path` に空のファイル（0 バイト、BOM なし）を新しく作る。すでにあれば中身に触れず [`CreateError::Exists`]。
pub fn create_new_empty(path: &Path) -> Result<(), CreateError> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(drop)
        .map_err(|source| {
            if source.kind() == io::ErrorKind::AlreadyExists {
                CreateError::Exists {
                    path: path.to_owned(),
                }
            } else {
                CreateError::Io {
                    path: path.to_owned(),
                    source,
                }
            }
        })
}

#[cfg(test)]
mod tests {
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
    fn 空のファイルを作り_すでにあれば空にする() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("b.md");

        create_empty(&path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"");

        fs::write(&path, "中身\n").unwrap();
        create_empty(&path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"");
    }

    #[test]
    fn 作れないときは理由を本文に出す() {
        let dir = tempfile::tempdir().unwrap();
        let error = create_empty(&dir.path().join("none/a.md")).unwrap_err();

        let notice = error.notice();
        assert_eq!(notice.title, "作れません");
        assert!(notice.body.starts_with("作れません: "), "{}", notice.body);
        assert!(notice.body.len() > "作れません: ".len());
    }

    #[test]
    fn 開けないときの本文() {
        let binary = OpenError::Binary {
            path: "/d/a.png".into(),
        };
        assert_eq!(
            binary.notice(),
            Notice {
                title: "開けません",
                body: "テキストのファイルではないため開けません".into(),
            }
        );

        let undetermined = OpenError::Undetermined {
            path: "/d/broken.txt".into(),
        };
        assert_eq!(
            undetermined.notice(),
            Notice {
                title: "開けません",
                body: "文字コードを判別できないため開けません".into(),
            }
        );

        let io = OpenError::Io {
            path: "/d/noread.md".into(),
            source: io::Error::from(io::ErrorKind::PermissionDenied),
        };
        let notice = io.notice();
        assert_eq!(notice.title, "開けません");
        assert_eq!(
            notice.body,
            format!(
                "開けません: {}",
                io::Error::from(io::ErrorKind::PermissionDenied)
            )
        );
    }

    #[test]
    fn 別の場所に保存できないときの知らせ() {
        let open = SaveAsError::AlreadyOpen {
            path: "/d/b.md".into(),
        };
        assert_eq!(
            open.notice(),
            Some(Notice {
                title: "保存できません",
                body: "すでに開いている文書です".into(),
            })
        );
        let exists = SaveAsError::from(CreateError::Exists {
            path: "/d/memo.md".into(),
        });
        assert_eq!(
            exists.notice(),
            Some(Notice {
                title: "作れません",
                body: "memo.md は既にあります".into(),
            })
        );
        let save = SaveAsError::Save(SaveError::from(io::Error::from(
            io::ErrorKind::PermissionDenied,
        )));
        assert_eq!(save.notice(), None);
    }

    #[test]
    fn 名前の欄の既定() {
        assert_eq!(DEFAULT_NEW_FILE_NAME, "untitled.md");
    }
}
