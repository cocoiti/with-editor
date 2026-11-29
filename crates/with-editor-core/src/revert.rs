//! 最後に保存した版に戻す（`docs/spec/files.md` の「最後に保存した版に戻す」）のうち、OS の画面に依らない部分:
//! 未保存のときの確かめのシートと、戻せないときのシートの文言、戻せなかった理由。
//!
//! ファイルを読み直して文書に入れるのは [`crate::save::Saver::revert`]（書き込みと同じロックの中で読む）。
//! シートを出すのは `src-tauri/src/revert.rs`。入れ方は文字コードを指定して開き直すとき（[`crate::reopen`]）と同じ
//! （`docs/adr/2026-11-29-revert-to-saved-as-external-diff.md`）。

use std::{fmt, io};

use crate::{
    reopen::{ReopenConfirmation, ReopenFailure},
    text::Charset,
};

/// 確かめの本文。
pub const CONFIRM_BODY: &str = "保存していない変更は失われます。この操作は取り消せません。";

/// 確かめの、何もしないボタン（既定。Return・Esc）。
pub const CONFIRM_CANCEL: &str = "キャンセル";

/// 確かめの、戻すボタン。
pub const CONFIRM_REVERT: &str = "戻す";

/// メニューの「ファイル」の項目の名前。
pub const MENU_LABEL: &str = "最後に保存した版に戻す";

/// テキストのファイルでないときの、戻せないシートの本文。
pub const NOT_TEXT_BODY: &str = "テキストのファイルではないため戻せません。";

/// ファイル名 `file_name` の文書を最後に保存した版に戻す前の確かめ。ボタンは右に「キャンセル」（既定。Return・Esc）、
/// その左に「戻す」（シートの形は開き直すときの確かめと同じなので、同じ型にする。`reopen` が「戻す」のボタン）。
pub fn confirmation(file_name: &str) -> ReopenConfirmation {
    ReopenConfirmation {
        title: format!("“{file_name}” を最後に保存した版に戻しますか？"),
        body: CONFIRM_BODY,
        cancel: CONFIRM_CANCEL,
        reopen: CONFIRM_REVERT,
    }
}

/// 戻せなかった理由（[`crate::save::Saver::revert`]）。どの場合も文書は変えていない。
#[derive(Debug)]
pub enum RevertError {
    /// 読んだファイルに、文書の文字コードとして正しくない並びがある。
    Invalid(Charset),
    /// 読んだファイルがテキストでない（バイナリ。`docs/spec/files.md` の「バイナリの判定」）。
    NotText,
    /// ファイルを読めない（権限がない・ファイルでなくなった、など）。
    Unreadable(io::Error),
    /// ファイルがない。`ファイルが見つかりません` の帯を出す（出していた）。シートは出さない。
    Missing,
    /// 文書を閉じたあと。シートは出さない。
    Closed,
}

impl RevertError {
    /// ファイル名 `file_name` の文書の、戻せないことを知らせるシート（ボタンは「OK」）。出さないときは `None`。
    pub fn failure(&self, file_name: &str) -> Option<ReopenFailure> {
        let body = match self {
            // 開き直せないときのシートと同じ文（`crate::reopen`）。
            Self::Invalid(charset) => {
                format!("{} として正しくない部分があります。", charset.name())
            }
            Self::NotText => NOT_TEXT_BODY.to_owned(),
            // 理由は「開く」の `開けません: {理由}` と同じ文（`crate::files`）。
            Self::Unreadable(source) => source.to_string(),
            Self::Missing | Self::Closed => return None,
        };
        Some(ReopenFailure {
            title: format!("“{file_name}” を最後に保存した版に戻せません"),
            body,
        })
    }
}

impl fmt::Display for RevertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(charset) => write!(f, "{charset} として正しくない部分があります"),
            Self::NotText => f.write_str("テキストのファイルではありません"),
            Self::Unreadable(source) => write!(f, "読めません: {source}"),
            Self::Missing => f.write_str("ファイルが見つかりません"),
            Self::Closed => f.write_str("文書を閉じました"),
        }
    }
}

impl std::error::Error for RevertError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 確かめの文言() {
        assert_eq!(
            confirmation("a.md"),
            ReopenConfirmation {
                title: "“a.md” を最後に保存した版に戻しますか？".into(),
                body: "保存していない変更は失われます。この操作は取り消せません。",
                cancel: "キャンセル",
                reopen: "戻す",
            }
        );
        assert_eq!(MENU_LABEL, "最後に保存した版に戻す");
    }

    #[test]
    fn 戻せないときのシートの文言() {
        let title = "“a.md” を最後に保存した版に戻せません";
        assert_eq!(
            RevertError::Invalid(Charset::SHIFT_JIS).failure("a.md"),
            Some(ReopenFailure {
                title: title.into(),
                body: "Shift_JIS として正しくない部分があります。".into(),
            })
        );
        assert_eq!(
            RevertError::NotText.failure("a.md"),
            Some(ReopenFailure {
                title: title.into(),
                body: "テキストのファイルではないため戻せません。".into(),
            })
        );
        let denied = io::Error::from(io::ErrorKind::PermissionDenied);
        let failure = RevertError::Unreadable(denied).failure("a.md").unwrap();
        assert_eq!(failure.title, title);
        assert_eq!(
            failure.body,
            io::Error::from(io::ErrorKind::PermissionDenied).to_string()
        );
        assert_eq!(RevertError::Missing.failure("a.md"), None);
        assert_eq!(RevertError::Closed.failure("a.md"), None);
    }
}
