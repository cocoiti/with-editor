//! Markdown のプレビューの中のリンクと画像のうち、ファイルのパスを指すもの（`docs/spec/preview.md` の「リンクと画像」）。
//!
//! 画面はリンク・画像の行き先を書いたままの文字で渡し、本体が文書のフォルダから解いて確かめる。手元の画像は
//! 画像の拡張子と大きさを確かめてから読み、画面はその中身を Blob の URL で出す（画面にはファイルを直に読ませない。
//! `docs/adr/2026-11-29-preview-local-images-via-backend.md`）。リンクの先をタブで開くのは `src-tauri` の
//! `commands::preview`。

use std::{
    fs,
    io::{self, Read},
    path::{Component, Path, PathBuf},
};

/// 出す手元の画像の大きさの上限（20 MB）。これを超えるファイルは読まない。
pub const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;

/// 出す手元の画像の拡張子（小文字）。
pub const IMAGE_EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "svg"];

/// 行き先の先頭がスキーム（`{英字}{英字・数字・+・-・.}*:`）か。
pub fn has_scheme(target: &str) -> bool {
    let mut chars = target.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    for c in chars {
        if c == ':' {
            return true;
        }
        if !(c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) {
            return false;
        }
    }
    false
}

/// パーセントの符号を UTF-8 として戻す。戻せない符号（`%zz`、UTF-8 として正しくない並び）は、そのままの文字にする。
pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        // 続けて並んだ符号をまとめて戻し、UTF-8 として正しい部分だけを文字にする。
        let start = i;
        let mut decoded = Vec::new();
        while i + 2 < bytes.len() && bytes[i] == b'%' {
            match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                (Some(h), Some(l)) => {
                    decoded.push(h << 4 | l);
                    i += 3;
                }
                _ => break,
            }
        }
        if decoded.is_empty() {
            let c = text[i..].chars().next().unwrap_or_default();
            out.push(c);
            i += c.len_utf8().max(1);
            continue;
        }
        push_decoded(&mut out, &decoded, &text[start..i]);
    }
    out
}

/// `decoded`（`raw` の符号を戻したバイト列）のうち UTF-8 として正しい部分を文字にし、正しくない部分は元の符号のまま足す。
fn push_decoded(out: &mut String, decoded: &[u8], raw: &str) {
    let mut rest = decoded;
    let mut offset = 0;
    while !rest.is_empty() {
        match std::str::from_utf8(rest) {
            Ok(text) => {
                out.push_str(text);
                return;
            }
            Err(e) => {
                let valid = e.valid_up_to();
                // valid_up_to までは正しい UTF-8。
                out.push_str(std::str::from_utf8(&rest[..valid]).unwrap_or_default());
                let bad = e.error_len().unwrap_or(rest.len() - valid);
                let from = (offset + valid) * 3;
                out.push_str(&raw[from..from + bad * 3]);
                offset += valid + bad;
                rest = &rest[valid + bad..];
            }
        }
    }
}

fn hex(b: u8) -> Option<u8> {
    (b as char).to_digit(16).map(|d| d as u8)
}

/// 行き先 `target`（スキームのないもの）を、文書 `document`（シンボリックリンクを解いた先のパス）のフォルダから
/// 解いたパスにする（`docs/spec/preview.md` の「パスの解き方」）。`?`・`#` から後ろは無視し、パーセントの符号を戻し、
/// `/` で始まれば絶対パス、それ以外は文書のフォルダからの相対パスとする。`.`・`..` はパスの上で畳む（シンボリック
/// リンクはたどらない。たどるのは確かめるとき）。`~` は解かない。名称未設定の文書（`document` が `None`。文書の
/// フォルダがない）では相対パスを解かずに `None`（解いた先にファイルがないものとして扱う）。
pub fn resolve(document: Option<&Path>, target: &str) -> Option<PathBuf> {
    let end = target.find(['?', '#']).unwrap_or(target.len());
    let decoded = percent_decode(&target[..end]);
    let joined = if decoded.starts_with('/') {
        PathBuf::from(&decoded)
    } else {
        document?.parent().unwrap_or(Path::new("/")).join(&decoded)
    };
    let mut path = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                path.pop();
            }
            other => path.push(other),
        }
    }
    Some(path)
}

/// 手元の画像を出せなかった理由（`docs/spec/preview.md` の「出せないときの枠」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageError {
    /// 解いた先にファイルがない。
    NotFound,
    /// 画像の拡張子でないファイル・フォルダ。
    Unsupported,
    /// 20 MB を超える。
    TooLarge,
    /// 読めない（権限がない、など）。
    Unreadable,
}

impl ImageError {
    /// 画面に渡す名前（`src/preview/images.ts` の文言と対応する）。
    pub fn code(self) -> &'static str {
        match self {
            Self::NotFound => "notFound",
            Self::Unsupported => "unsupported",
            Self::TooLarge => "tooLarge",
            Self::Unreadable => "unreadable",
        }
    }
}

/// パスの拡張子が画像のものか（大文字と小文字を区別しない）。
fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// 文書 `document` のプレビューの手元の画像 `target`（書いたままの行き先）の中身を読む。書いたパスとシンボリック
/// リンクをたどった先のどちらかが画像の拡張子でない・フォルダ・[`MAX_IMAGE_BYTES`] を超えるときは中身を読まない。
/// 名称未設定の文書（`None`）の相対パスは [`ImageError::NotFound`]。
pub fn read_image(document: Option<&Path>, target: &str) -> Result<Vec<u8>, ImageError> {
    if has_scheme(target) {
        return Err(ImageError::Unsupported);
    }
    let written = resolve(document, target).ok_or(ImageError::NotFound)?;
    let resolved = fs::canonicalize(&written).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => ImageError::NotFound,
        _ => ImageError::Unreadable,
    })?;
    let metadata = fs::metadata(&resolved).map_err(|_| ImageError::Unreadable)?;
    if !metadata.is_file() || !is_image_path(&written) || !is_image_path(&resolved) {
        return Err(ImageError::Unsupported);
    }
    if metadata.len() > MAX_IMAGE_BYTES {
        return Err(ImageError::TooLarge);
    }
    let file = fs::File::open(&resolved).map_err(|_| ImageError::Unreadable)?;
    // 確かめてから読むまでの間にファイルが大きくなっても、上限より多くは読まない。
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_IMAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ImageError::Unreadable)?;
    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        return Err(ImageError::TooLarge);
    }
    Ok(bytes)
}

/// ファイルへのパスのリンクをタブで開けなかった理由（`docs/spec/preview.md` の「リンク」）。バイナリのファイルは
/// 開くとき（`Registry::open`）に分かる。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkError {
    /// 解いた先にファイルもフォルダもない。
    NotFound,
    /// 解いた先がフォルダ、または普通のファイルでないもの（デバイス・名前付きパイプなど。読み切れない・読むと
    /// 止まるので開かない）。`name` はファイル名。
    NotAFile { name: String },
}

/// 文書 `document` のプレビューのファイルへのパスのリンク `target` を解き、開くファイルのパスを返す。名称未設定の
/// 文書（`None`）の相対パスは [`LinkError::NotFound`]。
pub fn link_target(document: Option<&Path>, target: &str) -> Result<PathBuf, LinkError> {
    let path = resolve(document, target).ok_or(LinkError::NotFound)?;
    match fs::metadata(&path) {
        Ok(metadata) if !metadata.is_file() => Err(LinkError::NotAFile {
            name: file_name(&path),
        }),
        Ok(_) => Ok(path),
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            Err(LinkError::NotFound)
        }
        // 権限がないなどは、開くとき（Cmd+O と同じダイアログ）に知らせる。
        Err(_) => Ok(path),
    }
}

/// パスのファイル名（なければパスそのもの）。
pub fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn スキームは英字で始まりコロンまでが英字数字と記号() {
        assert!(has_scheme("https://example.com"));
        assert!(has_scheme("mailto:a@example.com"));
        assert!(has_scheme("x-y+z.1:"));
        assert!(!has_scheme("img/b.png"));
        assert!(!has_scheme("1a:b"));
        assert!(!has_scheme("a b:c"));
        assert!(!has_scheme("/abs/path"));
        assert!(!has_scheme(""));
    }

    #[test]
    fn パーセントの符号は_utf8_として戻し戻せないものはそのまま() {
        assert_eq!(percent_decode("img%20c/b.png"), "img c/b.png");
        assert_eq!(percent_decode("%E7%9B%AE%E7%9A%84.md"), "目的.md");
        assert_eq!(percent_decode("a%zzb"), "a%zzb");
        assert_eq!(percent_decode("a%FFb"), "a%FFb");
        assert_eq!(percent_decode("%FF%E7%9B%AE"), "%FF目");
        assert_eq!(percent_decode("end%2"), "end%2");
        assert_eq!(percent_decode("日本%20語"), "日本 語");
    }

    #[test]
    fn 相対パスは文書のフォルダから解き絶対パスはそのまま() {
        let doc = Some(Path::new("/x/a.md"));
        assert_eq!(
            resolve(doc, "img/b.png").as_deref(),
            Some(Path::new("/x/img/b.png"))
        );
        assert_eq!(
            resolve(doc, "./img/../b.png").as_deref(),
            Some(Path::new("/x/b.png"))
        );
        assert_eq!(
            resolve(doc, "../.ssh/id_rsa").as_deref(),
            Some(Path::new("/.ssh/id_rsa"))
        );
        assert_eq!(
            resolve(doc, "/etc/hosts").as_deref(),
            Some(Path::new("/etc/hosts"))
        );
        assert_eq!(
            resolve(doc, "~/b.md").as_deref(),
            Some(Path::new("/x/~/b.md"))
        );
        assert_eq!(
            resolve(doc, "b.md#目的").as_deref(),
            Some(Path::new("/x/b.md"))
        );
        assert_eq!(
            resolve(doc, "b.png?v=1#x").as_deref(),
            Some(Path::new("/x/b.png"))
        );
        assert_eq!(
            resolve(doc, "my file.md").as_deref(),
            Some(Path::new("/x/my file.md"))
        );
    }

    #[test]
    fn 名称未設定の文書では相対パスを解かず_絶対パスは解く() {
        assert_eq!(resolve(None, "b.png"), None);
        assert_eq!(resolve(None, "./img/b.png"), None);
        assert_eq!(
            resolve(None, "/etc/hosts").as_deref(),
            Some(Path::new("/etc/hosts"))
        );
        assert_eq!(read_image(None, "b.png"), Err(ImageError::NotFound));
        assert_eq!(link_target(None, "b.md"), Err(LinkError::NotFound));
    }

    fn folder() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn 手元の画像は画像の拡張子で上限までのものだけ読む() {
        let dir = folder();
        let root = fs::canonicalize(dir.path()).unwrap();
        let doc = root.join("a.md");
        fs::create_dir(root.join("img c")).unwrap();
        fs::write(root.join("img c/b.PNG"), b"png").unwrap();
        fs::write(root.join("id_rsa"), b"secret").unwrap();
        fs::create_dir(root.join("dir.png")).unwrap();
        assert_eq!(read_image(Some(&doc), "img%20c/b.PNG"), Ok(b"png".to_vec()));
        assert_eq!(
            read_image(Some(&doc), "none.png"),
            Err(ImageError::NotFound)
        );
        assert_eq!(
            read_image(Some(&doc), "id_rsa"),
            Err(ImageError::Unsupported)
        );
        assert_eq!(
            read_image(Some(&doc), "dir.png"),
            Err(ImageError::Unsupported)
        );
        assert_eq!(
            read_image(Some(&doc), "https://example.com/a.png"),
            Err(ImageError::Unsupported)
        );
    }

    #[test]
    fn 上限を超える画像は読まない() {
        let dir = folder();
        let doc = dir.path().join("a.md");
        let big = fs::File::create(dir.path().join("big.png")).unwrap();
        big.set_len(MAX_IMAGE_BYTES + 1).unwrap();
        let just = fs::File::create(dir.path().join("just.png")).unwrap();
        just.set_len(MAX_IMAGE_BYTES).unwrap();
        assert_eq!(read_image(Some(&doc), "big.png"), Err(ImageError::TooLarge));
        assert_eq!(
            read_image(Some(&doc), "just.png").map(|b| b.len() as u64),
            Ok(MAX_IMAGE_BYTES)
        );
    }

    #[cfg(unix)]
    #[test]
    fn シンボリックリンクはたどった先の拡張子も確かめる() {
        let dir = folder();
        let doc = dir.path().join("a.md");
        fs::write(dir.path().join("secret"), b"secret").unwrap();
        fs::write(dir.path().join("real.png"), b"png").unwrap();
        std::os::unix::fs::symlink(dir.path().join("secret"), dir.path().join("fake.png")).unwrap();
        std::os::unix::fs::symlink(dir.path().join("real.png"), dir.path().join("link.png"))
            .unwrap();
        std::os::unix::fs::symlink(dir.path().join("real.png"), dir.path().join("noext")).unwrap();
        assert_eq!(
            read_image(Some(&doc), "fake.png"),
            Err(ImageError::Unsupported)
        );
        assert_eq!(
            read_image(Some(&doc), "noext"),
            Err(ImageError::Unsupported)
        );
        assert_eq!(read_image(Some(&doc), "link.png"), Ok(b"png".to_vec()));
    }

    #[test]
    fn リンクの先がなければ見つからずフォルダなら開けない() {
        let dir = folder();
        let doc = dir.path().join("a.md");
        fs::write(dir.path().join("b.md"), "# b").unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        assert_eq!(
            link_target(Some(&doc), "b.md#目的"),
            Ok(dir.path().join("b.md"))
        );
        assert_eq!(link_target(Some(&doc), "none.md"), Err(LinkError::NotFound));
        assert_eq!(
            link_target(Some(&doc), "sub"),
            Err(LinkError::NotAFile { name: "sub".into() })
        );
    }

    #[cfg(unix)]
    #[test]
    fn リンクの先がデバイスや名前付きパイプなら読まずに開けない() {
        let dir = folder();
        let doc = dir.path().join("a.md");
        assert_eq!(
            link_target(Some(&doc), "/dev/zero"),
            Err(LinkError::NotAFile {
                name: "zero".into()
            })
        );
        let fifo = dir.path().join("pipe");
        let status = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap();
        assert!(status.success());
        assert_eq!(
            link_target(Some(&doc), "pipe"),
            Err(LinkError::NotAFile {
                name: "pipe".into()
            })
        );
        // シンボリックリンクはたどった先で確かめる。
        std::os::unix::fs::symlink("/dev/urandom", dir.path().join("rand.md")).unwrap();
        assert_eq!(
            link_target(Some(&doc), "rand.md"),
            Err(LinkError::NotAFile {
                name: "rand.md".into()
            })
        );
    }
}
