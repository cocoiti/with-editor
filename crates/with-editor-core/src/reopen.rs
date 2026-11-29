//! 文字コードを指定して開き直す（`docs/spec/files.md` の「文字コード」の「開き直す」）のうち、OS の画面に依らない
//! 部分: 開き直す一覧、未保存のときの確かめのシートと、開き直せないときのシートの文言、開き直せなかった理由。
//!
//! ファイルを読み直して文書に入れるのは [`crate::save::Saver::reopen`]（書き込みと同じロックの中で読む）。
//! シートを出すのは `src-tauri/src/reopen.rs`。

use std::{fmt, io};

use crate::text::{Charset, REOPEN_SEPARATOR_BEFORE};

/// 未保存のときの確かめの本文。
pub const CONFIRM_BODY: &str = "保存していない変更は失われます。";

/// 確かめの、何もしないボタン（既定。Return・Esc）。
pub const CONFIRM_CANCEL: &str = "キャンセル";

/// 確かめの、読み直すボタン。
pub const CONFIRM_REOPEN: &str = "開き直す";

/// 未保存の文書を開き直す前の確かめのシート。ボタンは右に `cancel`（既定。Return・Esc）、その左に `reopen`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReopenConfirmation {
    pub title: String,
    pub body: &'static str,
    pub cancel: &'static str,
    pub reopen: &'static str,
}

/// ファイル名 `file_name` の文書を `charset` で開き直す前の確かめ（題名の表示の名前は、選んだ文字コードの名前）。
pub fn confirmation(file_name: &str, charset: Charset) -> ReopenConfirmation {
    ReopenConfirmation {
        title: format!("“{file_name}”を {} で開き直しますか?", charset.name()),
        body: CONFIRM_BODY,
        cancel: CONFIRM_CANCEL,
        reopen: CONFIRM_REOPEN,
    }
}

/// 開き直せないことを知らせるシート（ボタンは「OK」の 1 つ）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReopenFailure {
    pub title: String,
    pub body: String,
}

/// 開き直せなかった理由（[`crate::save::Saver::reopen`]）。どの場合も文書は変えていない。
#[derive(Debug)]
pub enum ReopenError {
    /// 読んだファイルに、選んだ文字コードとして正しくない並びがある。
    Invalid(Charset),
    /// ファイルを読めない（なくなった・権限がない・ファイルでなくなった、など）。
    Unreadable(io::Error),
    /// `ファイルが見つかりません` の帯が出ている（読み直すファイルがない）。シートは出さない。
    Missing,
    /// 文書を閉じたあと。シートは出さない。
    Closed,
}

impl ReopenError {
    /// ファイル名 `file_name` の文書の、開き直せないことを知らせるシート。出さないときは `None`。
    pub fn failure(&self, file_name: &str) -> Option<ReopenFailure> {
        match self {
            Self::Invalid(charset) => Some(ReopenFailure {
                title: format!("“{file_name}”を {} で開き直せません", charset.name()),
                body: format!("{} として正しくない部分があります。", charset.name()),
            }),
            // 理由は「開く」の `開けません: {理由}` と同じ文（`crate::files`）。
            Self::Unreadable(source) => Some(ReopenFailure {
                title: format!("“{file_name}”を開き直せません"),
                body: source.to_string(),
            }),
            Self::Missing | Self::Closed => None,
        }
    }
}

impl fmt::Display for ReopenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(charset) => write!(f, "{charset} として正しくない部分があります"),
            Self::Unreadable(source) => write!(f, "読めません: {source}"),
            Self::Missing => f.write_str("ファイルが見つかりません"),
            Self::Closed => f.write_str("文書を閉じました"),
        }
    }
}

impl std::error::Error for ReopenError {}

/// 開き直す一覧の 1 つの項目（メニューの「文字コードを指定して開き直す」のサブメニューと、下端の欄のポップアップ）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub charset: Charset,
    /// 今の文書の文字コード（BOM の有無を除いて同じ）なら ✓ を付ける。
    pub checked: bool,
    /// 項目の前に区切りを置く。
    pub separator_before: bool,
}

/// 文書の文字コードが `current`（前に文書のウィンドウがなければ `None`）のときの、開き直す一覧。今の文字コードが
/// 一覧にないとき（推測で `windows-1250` になった、など）は、どの項目にも ✓ を付けない。
pub fn choices(current: Option<Charset>) -> Vec<Choice> {
    Charset::REOPEN_CHOICES
        .iter()
        .enumerate()
        .map(|(i, &charset)| Choice {
            charset,
            checked: current == Some(charset),
            separator_before: i == REOPEN_SEPARATOR_BEFORE,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 確かめの文言() {
        assert_eq!(
            confirmation("a.txt", Charset::UTF_8),
            ReopenConfirmation {
                title: "“a.txt”を UTF-8 で開き直しますか?".into(),
                body: "保存していない変更は失われます。",
                cancel: "キャンセル",
                reopen: "開き直す",
            }
        );
    }

    #[test]
    fn 開き直せないときのシートの文言() {
        assert_eq!(
            ReopenError::Invalid(Charset::SHIFT_JIS).failure("a.txt"),
            Some(ReopenFailure {
                title: "“a.txt”を Shift_JIS で開き直せません".into(),
                body: "Shift_JIS として正しくない部分があります。".into(),
            })
        );
        let denied = io::Error::from(io::ErrorKind::PermissionDenied);
        let failure = ReopenError::Unreadable(denied).failure("a.txt").unwrap();
        assert_eq!(failure.title, "“a.txt”を開き直せません");
        assert_eq!(
            failure.body,
            io::Error::from(io::ErrorKind::PermissionDenied).to_string()
        );
        assert_eq!(ReopenError::Missing.failure("a.txt"), None);
        assert_eq!(ReopenError::Closed.failure("a.txt"), None);
    }

    #[test]
    fn 一覧は今の文字コードに印を付け_windows_1252_の前に区切りを置く() {
        let list = choices(Some(Charset::SHIFT_JIS));
        let names: Vec<_> = list.iter().map(|c| c.charset.name()).collect();
        assert_eq!(names.len(), 10);
        assert_eq!(
            list.iter()
                .filter(|c| c.checked)
                .map(|c| c.charset)
                .collect::<Vec<_>>(),
            [Charset::SHIFT_JIS]
        );
        assert_eq!(
            list.iter()
                .filter(|c| c.separator_before)
                .map(|c| c.charset.name())
                .collect::<Vec<_>>(),
            ["windows-1252"]
        );
        let windows_1250 = Charset::from_name("windows-1250").unwrap();
        assert!(choices(Some(windows_1250)).iter().all(|c| !c.checked));
        assert!(choices(None).iter().all(|c| !c.checked));
    }
}
