//! ファイルの中身をテキストとして読めるかを決める（`docs/spec/files.md` の「バイナリの判定」と文字コードの規則）。
//!
//! 開く・外部の変更・上書きの確かめ・なくなったファイルが戻ってきたとき・控えからの復元のどれも、ここの [`decode`] で
//! 読む（`docs/adr/2026-11-29-open-any-text-file.md`）。順は「読めるか（呼ぶ側）→ バイナリか（[`is_binary`]）→
//! 文字コード（[`decode_encoding`]）」。文字コードの段だけを差し替えれば、UTF-8 でないテキストも読めるようにできる。

use std::fmt;

use crate::document::LineEnding;

/// バイナリかどうかを見る、ファイルの先頭のバイト数（git と同じ）。
pub const BINARY_CHECK_LEN: usize = 8000;

const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";
const UTF16_LE_BOM: &[u8] = b"\xFF\xFE";
const UTF16_BE_BOM: &[u8] = b"\xFE\xFF";

/// テキストとして読めなかった理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotText {
    /// 中身がバイナリ（先頭の [`BINARY_CHECK_LEN`] バイトに `00` がある）。
    Binary,
    /// バイナリでないが、文字コードの規則（UTF-8 として正しいか）に合わない。
    NotUtf8,
}

impl fmt::Display for NotText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Binary => f.write_str("テキストのファイルではありません"),
            Self::NotUtf8 => f.write_str("UTF-8 のテキストではありません"),
        }
    }
}

/// テキストとして読んだ中身。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    /// BOM を外し、改行を LF にそろえた本文。
    pub content: String,
    /// 最初の改行の改行コード（改行がなければ LF）。
    pub line_ending: LineEnding,
    /// UTF-8 の BOM があった。
    pub bom: bool,
}

/// 中身がバイナリか。先頭の [`BINARY_CHECK_LEN`] バイト（短ければ全体）に `00` があればバイナリ。ただし先頭が
/// UTF-16 の BOM ならバイナリとしない。空ならバイナリでない。
pub fn is_binary(bytes: &[u8]) -> bool {
    if bytes.starts_with(UTF16_LE_BOM) || bytes.starts_with(UTF16_BE_BOM) {
        return false;
    }
    bytes[..bytes.len().min(BINARY_CHECK_LEN)].contains(&0)
}

/// 読んだファイルの中身をテキストにする。バイナリなら [`NotText::Binary`]、そうでなく文字コードの規則に合わなければ
/// [`NotText::NotUtf8`]。
pub fn decode(bytes: Vec<u8>) -> Result<Decoded, NotText> {
    if is_binary(&bytes) {
        return Err(NotText::Binary);
    }
    decode_encoding(bytes).ok_or(NotText::NotUtf8)
}

/// 文字コードの段: バイナリでない中身を、BOM を外して LF にそろえた文字列にする。UTF-8 として正しくなければ `None`。
fn decode_encoding(mut bytes: Vec<u8>) -> Option<Decoded> {
    let bom = bytes.starts_with(UTF8_BOM);
    if bom {
        bytes.drain(..UTF8_BOM.len());
    }
    let text = String::from_utf8(bytes).ok()?;
    let line_ending = match text.find('\n') {
        Some(i) if text[..i].ends_with('\r') => LineEnding::CrLf,
        _ => LineEnding::Lf,
    };
    let content = if text.contains("\r\n") {
        text.replace("\r\n", "\n")
    } else {
        text
    };
    Some(Decoded {
        content,
        line_ending,
        bom,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 先頭の_8000_バイトに_00_があればバイナリ() {
        assert!(is_binary(b"abc\0def\n"));
        assert!(is_binary(b"\0"));
        let mut last = vec![b'a'; BINARY_CHECK_LEN - 1];
        last.push(0);
        assert!(is_binary(&last));
    }

    #[test]
    fn _8000_バイトより後ろの_00_は見ない() {
        let mut late = vec![b'a'; BINARY_CHECK_LEN];
        late.push(0);
        late.push(b'\n');
        assert!(!is_binary(&late));
        assert_eq!(decode(late).unwrap().content.len(), BINARY_CHECK_LEN + 2);
    }

    #[test]
    fn 空のファイルはテキスト() {
        assert!(!is_binary(b""));
        assert_eq!(
            decode(Vec::new()).unwrap(),
            Decoded {
                content: String::new(),
                line_ending: LineEnding::Lf,
                bom: false,
            }
        );
    }

    #[test]
    fn png_はバイナリ() {
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        assert_eq!(decode(png), Err(NotText::Binary));
    }

    #[test]
    fn utf_16_の_bom_で始まればバイナリとせず_utf_8_でないとする() {
        assert!(!is_binary(b"\xFF\xFEa\0"));
        assert!(!is_binary(b"\xFE\xFF\0a"));
        assert_eq!(decode(b"\xFF\xFEa\0".to_vec()), Err(NotText::NotUtf8));
        assert_eq!(decode(b"\xFE\xFF\0a".to_vec()), Err(NotText::NotUtf8));
    }

    #[test]
    fn shift_jis_はバイナリでなく_utf_8_でない() {
        // 「日本語」の Shift_JIS。
        let sjis = b"\x93\xFA\x96\x7B\x8C\xEA\n".to_vec();
        assert!(!is_binary(&sjis));
        assert_eq!(decode(sjis), Err(NotText::NotUtf8));
    }

    #[test]
    fn bom_を外し改行を_lf_にそろえる() {
        assert_eq!(
            decode(b"\xEF\xBB\xBFa\r\nb\r\n".to_vec()).unwrap(),
            Decoded {
                content: "a\nb\n".into(),
                line_ending: LineEnding::CrLf,
                bom: true,
            }
        );
        assert_eq!(
            decode(b"a\nb\r\n".to_vec()).unwrap().line_ending,
            LineEnding::Lf
        );
    }
}
