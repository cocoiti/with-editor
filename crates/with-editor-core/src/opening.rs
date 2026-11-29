//! 「開く…」のほかの開く手段と、2 つ以上を一度に開くとき（`docs/spec/files.md` の「ほかの開く手段」「複数を開くとき」）の
//! うち、ウィンドウに依らない部分: 渡されたパスを渡された順に開き、開く先のウィンドウを開き始める時点で 1 つに決め、
//! 開けなかったものをまとめて知らせるダイアログを作る。起動の途中に macOS から届いた頼みを、起動の順
//! （`docs/spec/app.md` の「起動と終了」）を守るために控えておく [`LaunchRequests`] もここに置く。
//!
//! タブを置いてウィンドウを出すこと・フォルダのウィンドウを作ることは [`Presenter`] で受け取る（アプリでは
//! `src-tauri/src/opening.rs`、受け入れテストでは `Tabs` を直に使う）。

use std::{
    io, mem,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

use crate::{
    document::{Document, OpenError, Registry},
    files::{CANNOT_OPEN_TITLE, Notice},
    folders,
    sync::{DocumentWindows, OpenedWindow},
};

/// 2 つ以上を一度に開き、開けたものが 1 つ以上あり、開けなかったものもあるときのダイアログの題名。
pub const SOME_CANNOT_OPEN_TITLE: &str = "一部のファイルを開けません";

/// 2 つ以上を一度に開き、1 つも開けなかったときのダイアログの題名。
pub const NONE_OPENED_TITLE: &str = "ファイルを開けません";

/// まとめたダイアログの、バイナリのファイルの理由。
pub const NOT_TEXT_REASON: &str = "テキストのファイルではありません";

/// まとめたダイアログの、文字コードを判別できないファイルの理由。
pub const UNDETERMINED_REASON: &str = "文字コードを判別できません";

/// まとめたダイアログの本文に出す、開けなかったものの数の上限。超えた分は最後の行 `ほか {k} 個` にまとめる。
pub const LISTED_FAILURES: usize = 10;

/// 開いた文書のタブを置いてウィンドウを出すことと、フォルダのウィンドウを開くこと。
pub trait Presenter {
    /// 開いた文書 `opened` のタブを置いて選び、そのウィンドウを出す。`window` があればその文書のウィンドウの新しい
    /// タブにし、なければ新しい文書のウィンドウを開く（すでにタブがある文書は、そのタブを選ぶ）。タブを置いた
    /// ウィンドウのラベルを返す。出せなかったときは理由を返す（その文書は開いたままにしない）。
    fn present(&mut self, opened: &OpenedWindow, window: Option<&str>) -> Result<String, String>;

    /// フォルダ `folder`（シンボリックリンクを解いた先）を、新しいフォルダのウィンドウで開く（同じフォルダの
    /// ウィンドウがあれば前に出す）。開けなかったときは理由を返す。
    fn open_folder(&mut self, folder: &Path) -> io::Result<()>;
}

/// 開けなかった 1 つのもの。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// 渡されたパスのファイル名（フォルダならフォルダの名前）。
    pub name: String,
    /// まとめたダイアログの 1 行の理由。
    pub reason: String,
    /// 渡されたものが 1 つだけのときのダイアログ（「開く」と同じ）。
    pub notice: Notice,
}

impl Failure {
    fn new(path: &Path, reason: String, notice: Notice) -> Self {
        Self {
            name: folders::folder_name(path),
            reason,
            notice,
        }
    }

    fn of_open(path: &Path, error: &OpenError) -> Self {
        let reason = match error {
            OpenError::Binary { .. } => NOT_TEXT_REASON.to_owned(),
            OpenError::Undetermined { .. } => UNDETERMINED_REASON.to_owned(),
            OpenError::Io { source, .. } => source.to_string(),
        };
        Self::new(path, reason, error.notice())
    }

    fn of_folder(path: &Path, error: &io::Error) -> Self {
        Self::new(path, error.to_string(), folders::open_error_notice(error))
    }
}

/// [`open_paths`] で開いた結果。
#[derive(Debug, Default)]
pub struct OpenedPaths {
    /// 開けた（すでに開いていたものを含む）文書。開いた順。最近使った項目にこの順で足す。
    pub documents: Vec<Arc<Document>>,
    /// 最後に開けたファイルの文書の ID。開き終えたらこのタブを選び、そのウィンドウを前に出す。
    pub last: Option<String>,
    /// 開けたフォルダの数。
    pub folders: usize,
    /// 開けなかったもの。渡された順。
    pub failures: Vec<Failure>,
    /// 渡されたものの数。
    pub requested: usize,
}

impl OpenedPaths {
    /// 開けたものが 1 つ以上あるか。
    pub fn any_opened(&self) -> bool {
        !self.documents.is_empty() || self.folders > 0
    }

    /// 開けなかったことを知らせるダイアログ。開けなかったものがなければ `None`。
    pub fn notice(&self) -> Option<Notice> {
        match self.failures.as_slice() {
            [] => None,
            [only] if self.requested == 1 => Some(only.notice.clone()),
            failures => Some(many_notice(failures, self.any_opened())),
        }
    }
}

/// 2 つ以上を一度に開いて `failures` を開けなかったときのダイアログ（`docs/spec/files.md` の「複数を開くとき」）。
/// `any_opened` は開けたものが 1 つ以上あるか。本文は 1 行に 1 つずつ `{ファイル名}: {理由}`、
/// [`LISTED_FAILURES`] 個を超えた分は最後の行 `ほか {k} 個`。
pub fn many_notice(failures: &[Failure], any_opened: bool) -> Notice {
    let mut lines: Vec<String> = failures
        .iter()
        .take(LISTED_FAILURES)
        .map(|failure| format!("{}: {}", failure.name, failure.reason))
        .collect();
    let rest = failures.len().saturating_sub(LISTED_FAILURES);
    if rest > 0 {
        lines.push(format!("ほか {rest} 個"));
    }
    Notice {
        title: if any_opened {
            SOME_CANNOT_OPEN_TITLE
        } else {
            NONE_OPENED_TITLE
        },
        body: lines.join("\n"),
    }
}

/// `paths` を渡された順に開く（`docs/spec/files.md` の「ほかの開く手段」「複数を開くとき」）。
///
/// ファイルは、開き始める時点で決めた開く先のウィンドウ `target`（「開く…」・macOS からの頼みでは最後に前面に
/// あった文書のウィンドウ、ドロップではドロップしたウィンドウ）のタブにする。`target` がなければ、最初に開けた
/// ファイルで新しい文書のウィンドウを開き、残りもそのウィンドウのタブにする。すでに開いているパスはタブを増やさず
/// そのタブを選ぶ。フォルダはフォルダのウィンドウで開き、開く先のウィンドウにしない。開けなかったものは
/// [`OpenedPaths::failures`] に渡された順に残す。
pub fn open_paths(
    windows: &DocumentWindows,
    registry: &Registry,
    paths: &[PathBuf],
    target: Option<&str>,
    presenter: &mut impl Presenter,
) -> OpenedPaths {
    let mut target = target.map(str::to_owned);
    let mut result = OpenedPaths {
        requested: paths.len(),
        ..OpenedPaths::default()
    };
    for path in paths {
        if path.is_dir() {
            let opened = folders::resolve(path).and_then(|folder| presenter.open_folder(&folder));
            match opened {
                Ok(()) => result.folders += 1,
                Err(e) => result.failures.push(Failure::of_folder(path, &e)),
            }
            continue;
        }
        let opened = match windows.open(registry, path) {
            Ok(opened) => opened,
            Err(e) => {
                result.failures.push(Failure::of_open(path, &e));
                continue;
            }
        };
        match presenter.present(&opened, target.as_deref()) {
            Ok(window) => {
                // 文書のウィンドウがなかったときは、最初に開けたファイルのウィンドウを残りの開く先にする。
                target.get_or_insert(window);
                result.last = Some(opened.label.clone());
                result.documents.push(opened.document);
            }
            Err(e) => result.failures.push(Failure::new(
                path,
                e.clone(),
                Notice {
                    title: CANNOT_OPEN_TITLE,
                    body: format!("開けません: {e}"),
                },
            )),
        }
    }
    result
}

/// 起動の途中に macOS から届いた開く頼み（`docs/spec/app.md` の「起動と終了」）。起動の順（復元のダイアログ・
/// 前回のウィンドウの開き直し・控えの文書）を済ませるまでは [`LaunchRequests::request`] で控え、済ませたら
/// [`LaunchRequests::finish`] で一度に取り出す。そのあとに届いた頼みはすぐに開く。
#[derive(Debug, Default)]
pub struct LaunchRequests(Mutex<Launch>);

#[derive(Debug, Default)]
struct Launch {
    finished: bool,
    pending: Vec<PathBuf>,
}

impl LaunchRequests {
    fn lock(&self) -> MutexGuard<'_, Launch> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 開く頼み `paths` が届いた。起動の途中なら控えて `None` を、起動を済ませたあとなら今開くものを返す。
    pub fn request(&self, paths: Vec<PathBuf>) -> Option<Vec<PathBuf>> {
        let mut launch = self.lock();
        if launch.finished {
            return Some(paths);
        }
        launch.pending.extend(paths);
        None
    }

    /// 起動の途中に開く頼みが届いているか（ファイル・フォルダを渡されて起動したか）。
    pub fn has_pending(&self) -> bool {
        !self.lock().pending.is_empty()
    }

    /// 起動の順を済ませた。控えた頼みを届いた順に返し、以後の頼みはすぐに開くようにする。
    pub fn finish(&self) -> Vec<PathBuf> {
        let mut launch = self.lock();
        launch.finished = true;
        mem::take(&mut launch.pending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure(name: &str, reason: &str) -> Failure {
        Failure {
            name: name.to_owned(),
            reason: reason.to_owned(),
            notice: Notice {
                title: CANNOT_OPEN_TITLE,
                body: format!("開けません: {reason}"),
            },
        }
    }

    #[test]
    fn 開けなかったものを_1_行ずつ並べ_開けたものがあれば一部の題名にする() {
        let notice = many_notice(
            &[
                failure("x.png", NOT_TEXT_REASON),
                failure("y.txt", UNDETERMINED_REASON),
            ],
            true,
        );
        assert_eq!(notice.title, SOME_CANNOT_OPEN_TITLE);
        assert_eq!(
            notice.body,
            "x.png: テキストのファイルではありません\ny.txt: 文字コードを判別できません"
        );
    }

    #[test]
    fn 一つも開けなければファイルを開けませんの題名にする() {
        let notice = many_notice(&[failure("a.png", NOT_TEXT_REASON)], false);
        assert_eq!(notice.title, NONE_OPENED_TITLE);
    }

    #[test]
    fn 十個を超えた分はほか_k_個にまとめる() {
        let failures: Vec<Failure> = (1..=12)
            .map(|i| failure(&format!("{i}.png"), NOT_TEXT_REASON))
            .collect();
        let notice = many_notice(&failures, false);
        let lines: Vec<&str> = notice.body.lines().collect();
        assert_eq!(lines.len(), 11);
        assert_eq!(lines[0], "1.png: テキストのファイルではありません");
        assert_eq!(lines[9], "10.png: テキストのファイルではありません");
        assert_eq!(lines[10], "ほか 2 個");

        let ten: Vec<Failure> = failures.into_iter().take(10).collect();
        assert!(!many_notice(&ten, false).body.contains("ほか"));
    }

    #[test]
    fn 渡されたものが一つだけなら開くと同じダイアログにする() {
        let only = failure("a.png", NOT_TEXT_REASON);
        let opened = OpenedPaths {
            failures: vec![only.clone()],
            requested: 1,
            ..OpenedPaths::default()
        };
        assert_eq!(opened.notice(), Some(only.notice));
        assert_eq!(OpenedPaths::default().notice(), None);
    }

    #[test]
    fn 起動の途中の頼みは控え_済ませたらすぐに開く() {
        let requests = LaunchRequests::default();
        assert!(!requests.has_pending());
        assert_eq!(requests.request(vec![PathBuf::from("/a.md")]), None);
        assert_eq!(requests.request(vec![PathBuf::from("/b.md")]), None);
        assert!(requests.has_pending());
        assert_eq!(
            requests.finish(),
            vec![PathBuf::from("/a.md"), PathBuf::from("/b.md")]
        );
        assert!(!requests.has_pending());
        assert_eq!(
            requests.request(vec![PathBuf::from("/c.md")]),
            Some(vec![PathBuf::from("/c.md")])
        );
        assert!(requests.finish().is_empty());
    }
}
