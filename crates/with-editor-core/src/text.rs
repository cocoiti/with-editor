//! ファイルの中身をテキストとして読み書きする（`docs/spec/files.md` の「バイナリの判定」「文字コード」）。
//!
//! 開く・外部の変更・上書きの確かめ・なくなったファイルが戻ってきたとき・控えからの復元のどれも、ここで読む
//! （`docs/adr/2026-11-29-open-any-text-file.md`）。順は「読めるか（呼ぶ側）→ バイナリか（[`is_binary`]）→
//! 文字コード」。開くとき・控えから復元するときは文字コードを推測し（[`decode`]）、外部の変更・上書きの確かめ・
//! 戻ってきたファイルでは文書の文字コードで読む（[`decode_as`]）。文字コードを指定して開き直すときと、控えの
//! `encoding` で復元するときは、指定した文字コードで読み、BOM はその文字コードの BOM があるかで決める
//! （[`decode_with`]）。推測の順と読み書きのしかたは `docs/adr/2026-11-29-detect-encoding-and-reopen-by-choice.md`。

use crate::i18n::tf;
use std::fmt;

use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::{
    BIG5, EUC_JP, EUC_KR, EncoderResult, Encoding, GBK, ISO_2022_JP, SHIFT_JIS, UTF_8, UTF_16BE,
    UTF_16LE, WINDOWS_1252,
};

use crate::document::LineEnding;

/// バイナリかどうかを見る、ファイルの先頭のバイト数（git と同じ）。
pub const BINARY_CHECK_LEN: usize = 8000;

const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";
const UTF16_LE_BOM: &[u8] = b"\xFF\xFE";
const UTF16_BE_BOM: &[u8] = b"\xFE\xFF";

/// ISO-2022-JP のエスケープ（`ESC $ @`・`ESC $ B`・`ESC ( J`・`ESC ( I`）。
const ISO_2022_JP_ESCAPES: [&[u8]; 4] = [b"\x1B$@", b"\x1B$B", b"\x1B(J", b"\x1B(I"];

/// 文書の文字コード（BOM の有無は持たない）。読み書きは encoding_rs で行い、UTF-16 の書き込みだけは自前で行う
/// （encoding_rs の UTF-16 のエンコーダは UTF-8 を書くため）。
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Charset(&'static Encoding);

impl Charset {
    /// `UTF-8`。新しく作った文書と、`encoding` のない控えの文字コード。
    pub const UTF_8: Self = Self(UTF_8);
    pub const UTF_16_LE: Self = Self(UTF_16LE);
    pub const UTF_16_BE: Self = Self(UTF_16BE);
    pub const SHIFT_JIS: Self = Self(SHIFT_JIS);
    pub const EUC_JP: Self = Self(EUC_JP);
    pub const ISO_2022_JP: Self = Self(ISO_2022_JP);
    pub const WINDOWS_1252: Self = Self(WINDOWS_1252);
    pub const GBK: Self = Self(GBK);
    pub const BIG5: Self = Self(BIG5);
    pub const EUC_KR: Self = Self(EUC_KR);

    /// 文字コードを指定して開き直す一覧（`docs/spec/files.md` の「開き直す」の「入口と一覧」）。この順に並べ、
    /// [`REOPEN_SEPARATOR_BEFORE`] 番目の前に区切りを置く。
    pub const REOPEN_CHOICES: [Self; 10] = [
        Self::UTF_8,
        Self::UTF_16_LE,
        Self::UTF_16_BE,
        Self::SHIFT_JIS,
        Self::EUC_JP,
        Self::ISO_2022_JP,
        Self::WINDOWS_1252,
        Self::GBK,
        Self::BIG5,
        Self::EUC_KR,
    ];

    /// UTF-16（LE・BE）か。BOM のない UTF-16 は `00` を含むので、この文字コードの文書ではバイナリの判定をしない。
    pub fn is_utf16(self) -> bool {
        self == Self::UTF_16_LE || self == Self::UTF_16_BE
    }

    /// 表示の名前（`docs/spec/files.md` の用語）。`bom` で、BOM のある文字コードなら名前に `（BOM 付き）` を続ける。
    pub fn display_name(self, bom: bool) -> String {
        if bom && !self.bom().is_empty() {
            tf("encoding.withBom", &[("name", &self.name())])
        } else {
            self.name().to_owned()
        }
    }

    /// 文字コードの名前（`docs/spec/files.md` の「文字コード」の「名前」）。UTF-16 は `UTF-16 LE`・`UTF-16 BE`、
    /// ほかは WHATWG の Encoding Standard の名前（`Shift_JIS`・`EUC-JP`・`windows-1252` など）。
    pub fn name(self) -> &'static str {
        if self == Self::UTF_16_LE {
            "UTF-16 LE"
        } else if self == Self::UTF_16_BE {
            "UTF-16 BE"
        } else {
            self.0.name()
        }
    }

    /// 名前 [`Charset::name`] の文字コード（控えの `encoding` を読むとき）。名前の一覧にない名前（ラベルの別名・
    /// WHATWG の `UTF-16LE` の綴り・`replacement` を含む）なら `None`。
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "UTF-16 LE" => Some(Self::UTF_16_LE),
            "UTF-16 BE" => Some(Self::UTF_16_BE),
            _ => Encoding::for_label_no_replacement(name.as_bytes())
                .filter(|e| e.name() == name && *e != UTF_16LE && *e != UTF_16BE)
                .map(Self),
        }
    }

    /// この文字コードの BOM（BOM のない文字コードなら空）。
    fn bom(self) -> &'static [u8] {
        if self == Self::UTF_8 {
            UTF8_BOM
        } else if self == Self::UTF_16_LE {
            UTF16_LE_BOM
        } else if self == Self::UTF_16_BE {
            UTF16_BE_BOM
        } else {
            &[]
        }
    }

    /// `bytes`（BOM を除いたもの）をこの文字コードで読む。正しくない並びが 1 つでもあれば `None`（置き換えない）。
    fn read(self, bytes: &[u8]) -> Option<String> {
        self.0
            .decode_without_bom_handling_and_without_replacement(bytes)
            .map(|text| text.into_owned())
    }

    /// `text` をこの文字コードで書いたバイト列（BOM を含まない）。表せない文字があれば、最初のその文字と `text` の中の
    /// バイトの位置を返す（`?` や数値文字参照に置き換えない）。encoding_rs のエンコーダが黙って別の文字のバイトに
    /// 書き換える文字（Shift_JIS・EUC-JP の `¥`・`‾`・`−`、ISO-2022-JP の半角カナなど）も、読み戻すと元の文字に
    /// ならないので表せない文字とする。
    pub fn write(self, text: &str) -> Result<Vec<u8>, Unmappable> {
        if self == Self::UTF_8 {
            return Ok(text.as_bytes().to_vec());
        }
        if self == Self::UTF_16_LE {
            return Ok(text.encode_utf16().flat_map(u16::to_le_bytes).collect());
        }
        if self == Self::UTF_16_BE {
            return Ok(text.encode_utf16().flat_map(u16::to_be_bytes).collect());
        }
        let mut encoder = self.0.new_encoder();
        let capacity = encoder
            .max_buffer_length_from_utf8_without_replacement(text.len())
            .unwrap_or(text.len());
        let mut bytes = Vec::with_capacity(capacity);
        let mut read = 0;
        loop {
            let (result, n) = encoder.encode_from_utf8_to_vec_without_replacement(
                &text[read..],
                &mut bytes,
                true,
            );
            read += n;
            match result {
                EncoderResult::InputEmpty => return self.check_round_trip(text, bytes),
                EncoderResult::OutputFull => bytes.reserve(text.len() - read + 16),
                EncoderResult::Unmappable(ch) => {
                    return Err(Unmappable {
                        offset: read - ch.len_utf8(),
                        ch,
                    });
                }
            }
        }
    }
}

/// [`Charset::REOPEN_CHOICES`] の中で、前に区切りを置く項目の番号（`windows-1252` の前）。
pub const REOPEN_SEPARATOR_BEFORE: usize = 6;

impl Charset {
    /// 書いた `bytes` を同じ文字コードで読み戻し、`text` と同じなら `bytes` を返す。違えば最初に違う `text` の文字を
    /// 表せない文字として返す。
    fn check_round_trip(self, text: &str, bytes: Vec<u8>) -> Result<Vec<u8>, Unmappable> {
        let back = self.read(&bytes).unwrap_or_default();
        if back == text {
            return Ok(bytes);
        }
        let mut theirs = back.chars();
        for (offset, ch) in text.char_indices() {
            if theirs.next() != Some(ch) {
                return Err(Unmappable { offset, ch });
            }
        }
        // `text` が読み戻した文字列の先頭と同じで、読み戻した方が長い（起きないはず）。最後の文字とする。
        let (offset, ch) = text.char_indices().last().unwrap_or((0, '\u{FFFD}'));
        Err(Unmappable { offset, ch })
    }
}

impl fmt::Debug for Charset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl fmt::Display for Charset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// 文字コードで表せない文字（[`Charset::write`]）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unmappable {
    /// 書こうとした文字列の中の、その文字のバイトの位置。
    pub offset: usize,
    pub ch: char,
}

/// テキストとして読めなかった理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotText {
    /// 中身がバイナリ（先頭の [`BINARY_CHECK_LEN`] バイトに `00` がある）。
    Binary,
    /// バイナリでないが、推測した文字コード（[`decode`]）・文書の文字コード（[`decode_as`]）として正しくない。
    Invalid,
}

/// 推測して読んだ中身。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    /// BOM を外し、改行を LF にそろえた本文。
    pub content: String,
    /// 最初の改行の改行コード（改行がなければ LF）。
    pub line_ending: LineEnding,
    /// 推測した文字コード。
    pub charset: Charset,
    /// BOM があった（`UTF-8`・`UTF-16 LE`・`UTF-16 BE` のときだけ）。
    pub bom: bool,
    /// LF と CRLF が混ざっていれば、その数（[`mixed_line_endings`]）。
    pub mixed: Option<MixedLineEndings>,
}

/// LF と CRLF が混ざった改行の数（`docs/spec/files.md` の「改行コード」の「混ざっているとき」）。画面へは
/// `{ "lf": …, "crlf": … }` で渡す（帯の文言）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct MixedLineEndings {
    /// 前に `\r` の付かない `\n` の数。
    pub lf: usize,
    /// `\r\n` の数。
    pub crlf: usize,
}

/// 読んだ内容 `text`（文書の文字コードで読み、BOM を除いたもの。`\r\n` を `\n` にする前）の改行を、`\r\n` と、
/// 前に `\r` の付かない `\n` に分けて数え、両方 1 つ以上あればその数を返す。単独の `\r` は数えない。
pub fn mixed_line_endings(text: &str) -> Option<MixedLineEndings> {
    let bytes = text.as_bytes();
    let (mut lf, mut crlf) = (0, 0);
    for (i, _) in text.match_indices('\n') {
        if i > 0 && bytes[i - 1] == b'\r' {
            crlf += 1;
        } else {
            lf += 1;
        }
    }
    (lf > 0 && crlf > 0).then_some(MixedLineEndings { lf, crlf })
}

/// 中身がバイナリか。先頭の [`BINARY_CHECK_LEN`] バイト（短ければ全体）に `00` があればバイナリ。ただし先頭が
/// UTF-16 の BOM ならバイナリとしない。空ならバイナリでない。
pub fn is_binary(bytes: &[u8]) -> bool {
    if bytes.starts_with(UTF16_LE_BOM) || bytes.starts_with(UTF16_BE_BOM) {
        return false;
    }
    bytes[..bytes.len().min(BINARY_CHECK_LEN)].contains(&0)
}

/// 読んだファイルの中身の文字コードを推測して、テキストにする（開くとき・控えから復元するとき）。バイナリなら
/// [`NotText::Binary`]、推測した文字コードで正しく読めなければ [`NotText::Invalid`]（文字コードを判別できない）。
pub fn decode(bytes: Vec<u8>) -> Result<Decoded, NotText> {
    decode_guessing(bytes, guess_legacy)
}

/// [`decode`] の中身。BOM・ISO-2022-JP・UTF-8 のどれでもないときの推測を `legacy` にする（テストで差し替える）。
fn decode_guessing(
    bytes: Vec<u8>,
    legacy: impl FnOnce(&[u8]) -> &'static Encoding,
) -> Result<Decoded, NotText> {
    if is_binary(&bytes) {
        return Err(NotText::Binary);
    }
    let (charset, bom) = guess(&bytes, legacy);
    let body = if bom {
        &bytes[charset.bom().len()..]
    } else {
        &bytes[..]
    };
    let text = if charset == Charset::UTF_8 && !bom {
        String::from_utf8(bytes).ok()
    } else {
        charset.read(body)
    }
    .ok_or(NotText::Invalid)?;
    Ok(Decoded {
        line_ending: line_ending_of(&text),
        mixed: mixed_line_endings(&text),
        content: to_lf(text),
        charset,
        bom,
    })
}

/// 文字コードと BOM の有無を推測する（`docs/spec/files.md` の「推測」の 1〜4）。
fn guess(bytes: &[u8], legacy: impl FnOnce(&[u8]) -> &'static Encoding) -> (Charset, bool) {
    for charset in [Charset::UTF_8, Charset::UTF_16_LE, Charset::UTF_16_BE] {
        if bytes.starts_with(charset.bom()) {
            return (charset, true);
        }
    }
    if bytes.is_ascii()
        && ISO_2022_JP_ESCAPES
            .iter()
            .any(|escape| bytes.windows(escape.len()).any(|w| w == *escape))
    {
        return (Charset::ISO_2022_JP, false);
    }
    if std::str::from_utf8(bytes).is_ok() {
        return (Charset::UTF_8, false);
    }
    (Charset(legacy(bytes)), false)
}

/// UTF-8 を候補から除き、ドメインの手がかりを使わずに chardetng で推測する（Firefox と同じ仕組み）。
/// ISO-2022-JP は [`guess`] で先に見るので候補に入れない。
fn guess_legacy(bytes: &[u8]) -> &'static Encoding {
    let mut detector = EncodingDetector::new(Iso2022JpDetection::Deny);
    detector.feed(bytes, true);
    detector.guess(None, Utf8Detection::Deny)
}

/// 読んだファイルの中身を、文書の文字コード `charset` で読んでテキスト（改行は LF）にする（外部の変更・上書きの
/// 確かめ・戻ってきたファイル。推測し直さない）。`bom` なら先頭のその文字コードの BOM を除く。バイナリなら
/// [`NotText::Binary`]、文書の文字コードとして正しくなければ [`NotText::Invalid`]。UTF-16 の文書ではバイナリの
/// 判定をしない（BOM のない UTF-16 は `00` を含む）。
pub fn decode_as(bytes: Vec<u8>, charset: Charset, bom: bool) -> Result<String, NotText> {
    decode_counting(bytes, charset, bom).map(|(content, _)| content)
}

/// [`decode_as`] と同じに読み、LF と CRLF が混ざっていればその数（[`mixed_line_endings`]）も返す（外部の変更・
/// 上書きの確かめ・戻ってきたファイル）。
pub fn decode_counting(
    bytes: Vec<u8>,
    charset: Charset,
    bom: bool,
) -> Result<(String, Option<MixedLineEndings>), NotText> {
    if !charset.is_utf16() && is_binary(&bytes) {
        return Err(NotText::Binary);
    }
    let body = match bytes.strip_prefix(charset.bom()) {
        Some(rest) if bom => rest,
        _ => &bytes[..],
    };
    let text = charset.read(body).ok_or(NotText::Invalid)?;
    let mixed = mixed_line_endings(&text);
    Ok((to_lf(text), mixed))
}

/// 読んだファイルの中身を、指定した文字コード `charset` で読む（文字コードを指定して開き直すとき・控えの
/// `encoding` で復元するとき）。推測もバイナリの判定もしない。先頭が `charset` の BOM なら除いて BOM 付きにし、
/// なければ BOM なしにする（BOM のない文字コードでは除かない）。`charset` として正しくなければ [`NotText::Invalid`]。
pub fn decode_with(bytes: Vec<u8>, charset: Charset) -> Result<Decoded, NotText> {
    let bom = !charset.bom().is_empty() && bytes.starts_with(charset.bom());
    let body = if bom {
        &bytes[charset.bom().len()..]
    } else {
        &bytes[..]
    };
    let text = charset.read(body).ok_or(NotText::Invalid)?;
    Ok(Decoded {
        line_ending: line_ending_of(&text),
        mixed: mixed_line_endings(&text),
        content: to_lf(text),
        charset,
        bom,
    })
}

/// 最初の改行の改行コード（改行がなければ LF）。
fn line_ending_of(text: &str) -> LineEnding {
    match text.find('\n') {
        Some(i) if text[..i].ends_with('\r') => LineEnding::CrLf,
        _ => LineEnding::Lf,
    }
}

fn to_lf(text: String) -> String {
    if text.contains("\r\n") {
        text.replace("\r\n", "\n")
    } else {
        text
    }
}

/// 本文 `content`（改行は LF）に改行コードを当て、文字コード `charset` で書いたバイト列（`bom` で、BOM のある
/// 文字コードなら先頭にその BOM を付ける）。表せない文字があれば書かず、最初のその文字の位置（[`Unrepresentable`]）を
/// 返す。
pub fn encode(
    content: &str,
    line_ending: LineEnding,
    charset: Charset,
    bom: bool,
) -> Result<Vec<u8>, Unrepresentable> {
    let text = match line_ending {
        LineEnding::Lf => std::borrow::Cow::Borrowed(content),
        LineEnding::CrLf => std::borrow::Cow::Owned(content.replace('\n', "\r\n")),
    };
    let body = charset.write(&text).map_err(|Unmappable { offset, ch }| {
        // `\r` は `\n` の前に入るので、改行を当てたあとの文字列で数えても行と列は本文と同じ。
        let before = &text[..offset];
        let line = before.matches('\n').count() + 1;
        let line_start = before.rfind('\n').map_or(0, |i| i + 1);
        Unrepresentable {
            charset,
            line,
            column: before[line_start..].chars().count() + 1,
            ch,
        }
    })?;
    if !bom || charset.bom().is_empty() {
        return Ok(body);
    }
    let mut bytes = Vec::with_capacity(charset.bom().len() + body.len());
    bytes.extend_from_slice(charset.bom());
    bytes.extend_from_slice(&body);
    Ok(bytes)
}

/// 本文に、文書の文字コードで表せない文字がある（[`encode`]）。行・列は 1 から数え、列は行の中の文字（コードポイント）の数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unrepresentable {
    pub charset: Charset,
    pub line: usize,
    pub column: usize,
    pub ch: char,
}

impl fmt::Display for Unrepresentable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&tf(
            "encoding.unrepresentable",
            &[
                ("charset", &self.charset),
                ("line", &self.line),
                ("column", &self.column),
                ("ch", &self.ch),
            ],
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sjis(text: &str) -> Vec<u8> {
        Charset::SHIFT_JIS.write(text).unwrap()
    }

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
    fn 空のファイルはテキストで_utf_8() {
        assert!(!is_binary(b""));
        assert_eq!(
            decode(Vec::new()).unwrap(),
            Decoded {
                content: String::new(),
                line_ending: LineEnding::Lf,
                charset: Charset::UTF_8,
                bom: false,
                mixed: None,
            }
        );
    }

    #[test]
    fn png_はバイナリ() {
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        assert_eq!(decode(png), Err(NotText::Binary));
        assert_eq!(
            decode_as(b"a\0b".to_vec(), Charset::UTF_8, false),
            Err(NotText::Binary)
        );
    }

    #[test]
    fn utf_16_の_bom_で始まればバイナリとせず_utf_16_として読む() {
        assert!(!is_binary(b"\xFF\xFEa\0"));
        assert!(!is_binary(b"\xFE\xFF\0a"));
        let le = decode(b"\xFF\xFEa\0\r\0\n\0".to_vec()).unwrap();
        assert_eq!(
            (le.content.as_str(), le.charset, le.bom, le.line_ending),
            ("a\n", Charset::UTF_16_LE, true, LineEnding::CrLf)
        );
        let be = decode(b"\xFE\xFF\0a\0\n".to_vec()).unwrap();
        assert_eq!(
            (be.content.as_str(), be.charset, be.bom),
            ("a\n", Charset::UTF_16_BE, true)
        );
    }

    #[test]
    fn bom_を外し改行を_lf_にそろえる() {
        assert_eq!(
            decode(b"\xEF\xBB\xBFa\r\nb\r\n".to_vec()).unwrap(),
            Decoded {
                content: "a\nb\n".into(),
                line_ending: LineEnding::CrLf,
                charset: Charset::UTF_8,
                bom: true,
                mixed: None,
            }
        );
        assert_eq!(
            decode(b"a\nb\r\n".to_vec()).unwrap().line_ending,
            LineEnding::Lf
        );
    }

    #[test]
    fn lf_と_crlf_が混ざっていれば数え_単独の_cr_は数えない() {
        assert_eq!(
            mixed_line_endings("a\r\nb\r\nc\n"),
            Some(MixedLineEndings { lf: 1, crlf: 2 })
        );
        assert_eq!(mixed_line_endings("a\r\nb\r\n"), None);
        assert_eq!(mixed_line_endings("a\nb\n"), None);
        assert_eq!(mixed_line_endings("a\rb\nc\n"), None);
        assert_eq!(
            mixed_line_endings("\r\r\n\n"),
            Some(MixedLineEndings { lf: 1, crlf: 1 })
        );
        assert_eq!(mixed_line_endings(""), None);
        let decoded = decode(b"\xEF\xBB\xBFa\r\nb\n".to_vec()).unwrap();
        assert_eq!(decoded.mixed, Some(MixedLineEndings { lf: 1, crlf: 1 }));
        // UTF-16 でも、読んだあとの文字で数える。
        let le = decode_with(b"a\0\r\0\n\0b\0\n\0".to_vec(), Charset::UTF_16_LE).unwrap();
        assert_eq!(le.mixed, Some(MixedLineEndings { lf: 1, crlf: 1 }));
        assert_eq!(
            decode_counting(b"a\r\nb\nc\n".to_vec(), Charset::UTF_8, false).unwrap(),
            (
                "a\nb\nc\n".to_owned(),
                Some(MixedLineEndings { lf: 2, crlf: 1 })
            )
        );
    }

    #[test]
    fn shift_jis_と_euc_jp_を推測して読む() {
        let decoded = decode(sjis("日本語\n二行目\n")).unwrap();
        assert_eq!(
            (decoded.content.as_str(), decoded.charset, decoded.bom),
            ("日本語\n二行目\n", Charset::SHIFT_JIS, false)
        );
        let euc = Charset::EUC_JP.write("日本語\n").unwrap();
        let decoded = decode(euc).unwrap();
        assert_eq!(
            (decoded.content.as_str(), decoded.charset),
            ("日本語\n", Charset::EUC_JP)
        );
    }

    #[test]
    fn iso_2022_jp_のエスケープがあれば_utf_8_より先に_iso_2022_jp() {
        let jis = Charset::ISO_2022_JP.write("日本語\n").unwrap();
        assert!(jis.is_ascii() && std::str::from_utf8(&jis).is_ok());
        let decoded = decode(jis).unwrap();
        assert_eq!(
            (decoded.content.as_str(), decoded.charset),
            ("日本語\n", Charset::ISO_2022_JP)
        );
        // エスケープのない 7 ビットの中身は UTF-8。
        assert_eq!(decode(b"abc\n".to_vec()).unwrap().charset, Charset::UTF_8);
        // 80 以上のバイトがあれば ISO-2022-JP としない。
        let mixed = [b"\x1B$B".as_slice(), "あ".as_bytes()].concat();
        assert_eq!(decode(mixed).unwrap().charset, Charset::UTF_8);
    }

    #[test]
    fn 推測した文字コードで正しく読めなければ判別できない() {
        // 「推測」の 4〜5: chardetng はどのバイトも読める windows-1252 などを返すので、推測を差し替えて分岐を確かめる。
        assert_eq!(
            decode_guessing(b"\x81\xFF\n".to_vec(), |_| SHIFT_JIS),
            Err(NotText::Invalid)
        );
        assert_eq!(
            decode_guessing(b"\x93\xFA\n".to_vec(), |_| SHIFT_JIS)
                .unwrap()
                .content,
            "日\n"
        );
        // 実際に起きる入力: BOM 付き UTF-16 の長さが奇数・対になっていないサロゲート、正しくない ISO-2022-JP。
        assert_eq!(decode(b"\xFF\xFEa\0b".to_vec()), Err(NotText::Invalid));
        assert_eq!(decode(b"\xFF\xFE\x00\xD8".to_vec()), Err(NotText::Invalid));
        assert_eq!(decode(b"\x1B$B\x21\n".to_vec()), Err(NotText::Invalid));
    }

    #[test]
    fn 文書の文字コードで読み_推測し直さない() {
        assert_eq!(
            decode_as(sjis("変更済み\r\n"), Charset::SHIFT_JIS, false).unwrap(),
            "変更済み\n"
        );
        // UTF-8 の文書は Shift_JIS の中身を読めない。
        assert_eq!(
            decode_as(sjis("日本語\n"), Charset::UTF_8, false),
            Err(NotText::Invalid)
        );
        assert_eq!(
            decode_as(b"\x81\xFF\n".to_vec(), Charset::SHIFT_JIS, false),
            Err(NotText::Invalid)
        );
        // BOM 付きの文書なら先頭の BOM を除き、BOM のない文書なら除かない。
        assert_eq!(
            decode_as(b"\xEF\xBB\xBFa".to_vec(), Charset::UTF_8, true).unwrap(),
            "a"
        );
        assert_eq!(decode_as(b"a".to_vec(), Charset::UTF_8, true).unwrap(), "a");
        assert_eq!(
            decode_as(b"\xEF\xBB\xBFa".to_vec(), Charset::UTF_8, false).unwrap(),
            "\u{FEFF}a"
        );
        assert_eq!(
            decode_as(b"\xFF\xFEa\0".to_vec(), Charset::UTF_16_LE, true).unwrap(),
            "a"
        );
    }

    #[test]
    fn utf_16_の文書ではバイナリの判定をしない() {
        assert_eq!(
            decode_as(b"a\0\n\0".to_vec(), Charset::UTF_16_LE, false).unwrap(),
            "a\n"
        );
        assert_eq!(
            decode_as(b"\0a\0\n".to_vec(), Charset::UTF_16_BE, false).unwrap(),
            "a\n"
        );
        assert_eq!(
            decode_as(b"a\0\n\0".to_vec(), Charset::UTF_8, false),
            Err(NotText::Binary)
        );
    }

    #[test]
    fn 指定した文字コードで読み_その_bom_があれば除いて_bom_付きにする() {
        let decoded =
            decode_with(b"\x93\xFA\x96\x7B\x8C\xEA\r\n".to_vec(), Charset::SHIFT_JIS).unwrap();
        assert_eq!(
            decoded,
            Decoded {
                content: "日本語\n".into(),
                line_ending: LineEnding::CrLf,
                charset: Charset::SHIFT_JIS,
                bom: false,
                mixed: None,
            }
        );
        // バイナリの判定をしない（BOM のない UTF-16 LE）。
        let le = decode_with(b"a\0\n\0".to_vec(), Charset::UTF_16_LE).unwrap();
        assert_eq!((le.content.as_str(), le.bom), ("a\n", false));
        let be = decode_with(b"\xFE\xFF\0a".to_vec(), Charset::UTF_16_BE).unwrap();
        assert_eq!((be.content.as_str(), be.bom), ("a", true));
        let utf8 = decode_with(b"\xEF\xBB\xBFa\n".to_vec(), Charset::UTF_8).unwrap();
        assert_eq!((utf8.content.as_str(), utf8.bom), ("a\n", true));
        // BOM のない文字コードでは除かない。
        let latin = decode_with(b"\xEF\xBB\xBFa\n".to_vec(), Charset::WINDOWS_1252).unwrap();
        assert_eq!((latin.content.as_str(), latin.bom), ("ï»¿a\n", false));
        // 正しくない並びがあれば読まない。
        assert_eq!(
            decode_with("あ".as_bytes().to_vec(), Charset::SHIFT_JIS),
            Err(NotText::Invalid)
        );
        // 別の文字コードの BOM は除かない（UTF-8 の BOM を UTF-16 LE として読む）。
        assert_eq!(
            decode_with(b"\xEF\xBB\xBF\0".to_vec(), Charset::UTF_16_LE),
            Ok(Decoded {
                content: "\u{BBEF}\u{00BF}".into(),
                line_ending: LineEnding::Lf,
                charset: Charset::UTF_16_LE,
                bom: false,
                mixed: None,
            })
        );
    }

    #[test]
    fn 開き直す一覧と表示の名前() {
        let names: Vec<_> = Charset::REOPEN_CHOICES.iter().map(|c| c.name()).collect();
        assert_eq!(
            names,
            [
                "UTF-8",
                "UTF-16 LE",
                "UTF-16 BE",
                "Shift_JIS",
                "EUC-JP",
                "ISO-2022-JP",
                "windows-1252",
                "GBK",
                "Big5",
                "EUC-KR"
            ]
        );
        assert_eq!(
            Charset::REOPEN_CHOICES[REOPEN_SEPARATOR_BEFORE],
            Charset::WINDOWS_1252
        );
        assert_eq!(Charset::UTF_8.display_name(true), "UTF-8（BOM 付き）");
        assert_eq!(Charset::UTF_16_LE.display_name(false), "UTF-16 LE");
        assert_eq!(
            Charset::UTF_16_BE.display_name(true),
            "UTF-16 BE（BOM 付き）"
        );
        assert_eq!(Charset::SHIFT_JIS.display_name(true), "Shift_JIS");
    }

    #[test]
    fn 文書の文字コードと_bom_と改行コードで書く() {
        assert_eq!(
            encode("a\nあ", LineEnding::Lf, Charset::UTF_8, false).unwrap(),
            "a\nあ".as_bytes()
        );
        assert_eq!(
            encode("a\n", LineEnding::CrLf, Charset::UTF_8, true).unwrap(),
            b"\xEF\xBB\xBFa\r\n"
        );
        assert_eq!(
            encode("a\nあ", LineEnding::Lf, Charset::UTF_16_LE, true).unwrap(),
            b"\xFF\xFEa\0\n\0\x42\x30"
        );
        assert_eq!(
            encode("a\nあ", LineEnding::Lf, Charset::UTF_16_BE, true).unwrap(),
            b"\xFE\xFF\0a\0\n\x30\x42"
        );
        assert_eq!(
            encode("😀", LineEnding::Lf, Charset::UTF_16_LE, false).unwrap(),
            b"\x3D\xD8\x00\xDE"
        );
        assert_eq!(
            encode("日本語\n追記", LineEnding::Lf, Charset::SHIFT_JIS, false).unwrap(),
            b"\x93\xFA\x96\x7B\x8C\xEA\n\x92\xC7\x8B\x4C"
        );
        // BOM のない文字コードには付けない。
        assert_eq!(
            encode("a", LineEnding::Lf, Charset::SHIFT_JIS, true).unwrap(),
            b"a"
        );
        let jis = encode("日本語\nあ", LineEnding::Lf, Charset::ISO_2022_JP, false).unwrap();
        assert_eq!(
            decode_as(jis, Charset::ISO_2022_JP, false).unwrap(),
            "日本語\nあ"
        );
    }

    #[test]
    fn 表せない文字があれば書かずに最初のその位置を返す() {
        let error = encode(
            "日本語\nab😀c🍣\n",
            LineEnding::CrLf,
            Charset::SHIFT_JIS,
            false,
        )
        .unwrap_err();
        assert_eq!(
            error,
            Unrepresentable {
                charset: Charset::SHIFT_JIS,
                line: 2,
                column: 3,
                ch: '😀',
            }
        );
        assert_eq!(
            error.to_string(),
            "Shift_JIS で表せない文字があります（2 行 3 列の「😀」）"
        );
        let first = encode("日本語😀", LineEnding::Lf, Charset::SHIFT_JIS, false).unwrap_err();
        assert_eq!((first.line, first.column), (1, 4));
    }

    #[test]
    fn 書き換えられて読み戻すと元に戻らない文字は表せない文字とする() {
        for charset in [Charset::SHIFT_JIS, Charset::EUC_JP] {
            for (text, column, ch) in [("a¥100", 2, '¥'), ("1 − 2", 3, '−'), ("x‾", 2, '‾')]
            {
                assert_eq!(
                    encode(text, LineEnding::Lf, charset, false).unwrap_err(),
                    Unrepresentable {
                        charset,
                        line: 1,
                        column,
                        ch,
                    },
                    "{charset} {text}"
                );
            }
        }
        assert_eq!(
            encode("日本\nｱｲ", LineEnding::Lf, Charset::ISO_2022_JP, false).unwrap_err(),
            Unrepresentable {
                charset: Charset::ISO_2022_JP,
                line: 2,
                column: 1,
                ch: 'ｱ',
            }
        );
        // 読み戻して同じになる文字はそのまま書く（バックスラッシュ・全角のマイナス・CP932 の拡張文字）。
        let sjis = encode("\\ － 纊 ≒", LineEnding::Lf, Charset::SHIFT_JIS, false).unwrap();
        assert_eq!(
            decode_as(sjis, Charset::SHIFT_JIS, false).unwrap(),
            "\\ － 纊 ≒"
        );
    }

    #[test]
    fn cp932_の同じ文字の別のバイト列は標準の形で書く() {
        // NEC 選定 IBM 拡張文字 `ED 40`（纊）と NEC 特殊文字 `87 90`（≒）。
        let text = decode_as(b"\xED\x40\x87\x90".to_vec(), Charset::SHIFT_JIS, false).unwrap();
        assert_eq!(text, "纊≒");
        assert_eq!(
            encode(&text, LineEnding::Lf, Charset::SHIFT_JIS, false).unwrap(),
            b"\xFA\x5C\x81\xE0"
        );
    }

    #[test]
    fn 文字コードの名前() {
        assert_eq!(Charset::UTF_8.name(), "UTF-8");
        assert_eq!(Charset::UTF_16_LE.name(), "UTF-16 LE");
        assert_eq!(Charset::UTF_16_BE.name(), "UTF-16 BE");
        assert_eq!(Charset::SHIFT_JIS.name(), "Shift_JIS");
        assert_eq!(Charset::EUC_JP.name(), "EUC-JP");
        assert_eq!(Charset::ISO_2022_JP.name(), "ISO-2022-JP");
        for name in [
            "UTF-8",
            "UTF-16 LE",
            "UTF-16 BE",
            "Shift_JIS",
            "EUC-JP",
            "ISO-2022-JP",
            "windows-1252",
            "GBK",
            "Big5",
            "EUC-KR",
        ] {
            assert_eq!(Charset::from_name(name).map(Charset::name), Some(name));
        }
        for name in ["UTF-16LE", "UTF-16BE", "utf-8", "sjis", "replacement", ""] {
            assert_eq!(Charset::from_name(name), None, "{name}");
        }
    }
}
