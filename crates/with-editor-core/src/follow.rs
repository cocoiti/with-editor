//! アプリの外で名前・場所が変わった文書のファイルを追いかける（`docs/spec/files.md` の「名前の変更・移動を追いかける」）
//! のうち、ファイルの今の場所を得ることと、追いかける条件。
//!
//! 文書を開いたとき・保存したとき・外部の変更を読んだときに、そのときのファイルを指す手がかり（[`Bookmark`]。macOS では
//! NSURL のブックマーク）を [`Locator::remember`] で作って覚え、監視の知らせで読んだときにパスにファイルがなければ、
//! [`Follow::target`] でその手がかりから今の場所を得て、条件（ファイルがある・ゴミ箱の中でない）を確かめる。ほかの開いて
//! いる文書のパスでないかは、開いている文書を知っている側（`crate::sync::DocumentWindows`）が確かめる。文書を新しい
//! パスに付け替えるのは `crate::save::Saver`（`docs/adr/2026-11-30-follow-renamed-file-by-bookmark.md`）。
//!
//! macOS のほかの OS では場所を得られないものとして扱う（[`SystemLocator`] はいつも `None`）。テストでは
//! [`Locator`] を差し替える。

use std::{
    fmt, fs,
    path::{Path, PathBuf},
    sync::Arc,
};

/// 追いかけたときの知らせの頭。後ろに新しいファイル名を付ける（[`followed_message`]）。
pub const FOLLOWED_MESSAGE_PREFIX: &str = "ファイルの名前または場所が変わりました: ";

/// 追いかけたときにウィンドウの右下に出す知らせ（`ファイルの名前または場所が変わりました: {新しいファイル名}`）。
pub fn followed_message(name: &str) -> String {
    format!("{FOLLOWED_MESSAGE_PREFIX}{name}")
}

/// ファイルを指す手がかり（中身は [`Locator`] ごとに決める。macOS では NSURL のブックマークのバイト列）。
#[derive(Clone, PartialEq, Eq)]
pub struct Bookmark(Vec<u8>);

impl Bookmark {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for Bookmark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Bookmark({} bytes)", self.0.len())
    }
}

/// ファイルの手がかりを作り、手がかりから今の場所を得る。
pub trait Locator: Send + Sync {
    /// `path` のファイルの手がかり。作れないとき（ファイルがない、など）は `None`。
    fn remember(&self, path: &Path) -> Option<Bookmark>;

    /// 手がかり `bookmark` のファイルの今のパス。得られないとき（消された、別のボリュームに写された、など）は `None`。
    fn locate(&self, bookmark: &Bookmark) -> Option<PathBuf>;
}

/// OS の手がかり。macOS では NSURL のブックマーク、ほかの OS では作らない（追いかけない）。
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemLocator;

impl Locator for SystemLocator {
    fn remember(&self, path: &Path) -> Option<Bookmark> {
        #[cfg(target_os = "macos")]
        {
            macos::bookmark(path).map(Bookmark)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = path;
            None
        }
    }

    fn locate(&self, bookmark: &Bookmark) -> Option<PathBuf> {
        #[cfg(target_os = "macos")]
        {
            macos::resolve(&bookmark.0)
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = bookmark;
            None
        }
    }
}

/// 追いかけ方: 手がかりの作り方と、ゴミ箱を決めるホームのフォルダ。`clone` しても同じ手がかりの作り方を指す。
#[derive(Clone)]
pub struct Follow {
    locator: Arc<dyn Locator>,
    /// ホームのフォルダ（`~/.Trash` をゴミ箱とする）。シンボリックリンクを解いたものと解く前のものを持つ。
    homes: Vec<PathBuf>,
}

impl fmt::Debug for Follow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Follow")
            .field("homes", &self.homes)
            .finish_non_exhaustive()
    }
}

impl Default for Follow {
    fn default() -> Self {
        Self::system()
    }
}

impl Follow {
    /// OS の手がかり（[`SystemLocator`]）と、環境変数 `HOME` のホームのフォルダで追いかける。
    pub fn system() -> Self {
        Self::new(
            Arc::new(SystemLocator),
            std::env::var_os("HOME").map(PathBuf::from),
        )
    }

    /// 手がかりを `locator` で作り、`home` の `.Trash` をゴミ箱とする。
    pub fn new(locator: Arc<dyn Locator>, home: Option<PathBuf>) -> Self {
        let mut homes = Vec::new();
        if let Some(home) = home {
            let resolved = crate::document::resolve(&home);
            if resolved != home {
                homes.push(resolved);
            }
            homes.push(home);
        }
        Self { locator, homes }
    }

    /// `path` のファイルの手がかり（開いたとき・保存したとき・外部の変更を読んだとき）。
    pub fn remember(&self, path: &Path) -> Option<Bookmark> {
        self.locator.remember(path)
    }

    /// 手がかり `bookmark` から今の場所を得て（シンボリックリンクを解いたパス）、追いかける条件のうち、そこにファイルが
    /// あり、ゴミ箱の中でなく、今のパス `current` と違うことを確かめる。満たさなければ `None`。
    pub fn target(&self, bookmark: &Bookmark, current: &Path) -> Option<PathBuf> {
        let found = crate::document::resolve(&self.locator.locate(bookmark)?);
        if found == current || !fs::metadata(&found).is_ok_and(|m| m.is_file()) {
            return None;
        }
        if self.in_trash(&found) {
            return None;
        }
        Some(found)
    }

    /// `path` がゴミ箱（ホームのフォルダの `.Trash`、ボリュームの `.Trashes`）の中か。
    pub fn in_trash(&self, path: &Path) -> bool {
        self.homes
            .iter()
            .any(|home| path.starts_with(home.join(".Trash")))
            || path
                .components()
                .any(|c| c.as_os_str() == std::ffi::OsStr::new(".Trashes"))
    }
}

#[cfg(target_os = "macos")]
mod macos {
    //! NSURL のブックマーク（`bookmarkDataWithOptions:…`・`URLByResolvingBookmarkData:…`）。ファイルの ID とパスを
    //! 持ち、名前を変えても・同じボリュームの中で動かしても今の場所を得られる。

    use std::path::{Path, PathBuf};

    use objc2::{rc::autoreleasepool, runtime::Bool};
    use objc2_foundation::{
        NSData, NSURL, NSURLBookmarkCreationOptions, NSURLBookmarkResolutionOptions,
    };

    pub fn bookmark(path: &Path) -> Option<Vec<u8>> {
        autoreleasepool(|_| {
            let url = NSURL::from_file_path(path)?;
            let data = url
                .bookmarkDataWithOptions_includingResourceValuesForKeys_relativeToURL_error(
                    NSURLBookmarkCreationOptions::empty(),
                    None,
                    None,
                )
                .ok()?;
            Some(data.to_vec())
        })
    }

    pub fn resolve(bytes: &[u8]) -> Option<PathBuf> {
        autoreleasepool(|_| {
            let data = NSData::with_bytes(bytes);
            let mut stale = Bool::NO;
            // SAFETY: `stale` は書ける `Bool` を指す。
            let url = unsafe {
                NSURL::URLByResolvingBookmarkData_options_relativeToURL_bookmarkDataIsStale_error(
                    &data,
                    NSURLBookmarkResolutionOptions::WithoutUI
                        | NSURLBookmarkResolutionOptions::WithoutMounting,
                    None,
                    &mut stale,
                )
            }
            .ok()?;
            url.to_file_path()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 決めた場所を返す手がかり。
    struct Fixed(Option<PathBuf>);

    impl Locator for Fixed {
        fn remember(&self, _path: &Path) -> Option<Bookmark> {
            Some(Bookmark::new(Vec::new()))
        }

        fn locate(&self, _bookmark: &Bookmark) -> Option<PathBuf> {
            self.0.clone()
        }
    }

    fn canonical_dir() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(dir.path()).unwrap();
        (dir, base)
    }

    #[test]
    fn 知らせの文言() {
        assert_eq!(
            followed_message("b.md"),
            "ファイルの名前または場所が変わりました: b.md"
        );
    }

    #[test]
    fn ファイルがあり_ゴミ箱でなく_今のパスと違えば追いかける() {
        let (_dir, base) = canonical_dir();
        let a = base.join("a.md");
        let b = base.join("b.md");
        fs::write(&b, "").unwrap();
        let follow = Follow::new(Arc::new(Fixed(Some(b.clone()))), Some(base.clone()));
        let bookmark = follow.remember(&a).unwrap();

        assert_eq!(follow.target(&bookmark, &a), Some(b.clone()));
        // 得た場所が今のパスなら追いかけない。
        assert_eq!(follow.target(&bookmark, &b), None);
    }

    #[test]
    fn ファイルがない_フォルダ_場所を得られないときは追いかけない() {
        let (_dir, base) = canonical_dir();
        let a = base.join("a.md");
        let bookmark = Bookmark::new(Vec::new());
        let gone = Follow::new(Arc::new(Fixed(Some(base.join("none.md")))), None);
        assert_eq!(gone.target(&bookmark, &a), None);
        let folder = Follow::new(Arc::new(Fixed(Some(base.clone()))), None);
        assert_eq!(folder.target(&bookmark, &a), None);
        let unknown = Follow::new(Arc::new(Fixed(None)), None);
        assert_eq!(unknown.target(&bookmark, &a), None);
    }

    #[test]
    fn ゴミ箱の中には追いかけない() {
        let (_dir, base) = canonical_dir();
        let trash = base.join(".Trash");
        fs::create_dir(&trash).unwrap();
        let trashed = trash.join("a.md");
        fs::write(&trashed, "").unwrap();
        let volume = base.join("v/.Trashes/501");
        fs::create_dir_all(&volume).unwrap();
        let on_volume = volume.join("a.md");
        fs::write(&on_volume, "").unwrap();
        let bookmark = Bookmark::new(Vec::new());
        let a = base.join("a.md");

        let follow = Follow::new(Arc::new(Fixed(Some(trashed.clone()))), Some(base.clone()));
        assert_eq!(follow.target(&bookmark, &a), None);
        let follow = Follow::new(Arc::new(Fixed(Some(on_volume))), Some(base.clone()));
        assert_eq!(follow.target(&bookmark, &a), None);
        // ホームのフォルダでないところの `.Trash` はゴミ箱としない。
        let follow = Follow::new(Arc::new(Fixed(Some(trashed.clone()))), None);
        assert_eq!(follow.target(&bookmark, &a), Some(trashed));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn macos_のほかでは手がかりを作らない() {
        let (_dir, base) = canonical_dir();
        let a = base.join("a.md");
        fs::write(&a, "").unwrap();
        assert_eq!(SystemLocator.remember(&a), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn ブックマークは名前の変更と移動を追い_削除と写して消したときは追わない() {
        let (_dir, base) = canonical_dir();
        fs::create_dir(base.join("x")).unwrap();
        fs::create_dir(base.join("y")).unwrap();
        let a = base.join("x/a.md");
        fs::write(&a, "一\n").unwrap();
        let follow = Follow::system();
        let bookmark = follow.remember(&a).expect("ブックマークを作れる");

        let b = base.join("x/b.md");
        fs::rename(&a, &b).unwrap();
        assert_eq!(follow.target(&bookmark, &a), Some(b.clone()));

        let moved = base.join("y/b.md");
        fs::rename(&b, &moved).unwrap();
        assert_eq!(follow.target(&bookmark, &a), Some(moved.clone()));

        // 写してから元を消す（別のボリュームへの移動と同じ）と、元のファイルはもうない。
        let copied = base.join("y/c.md");
        fs::copy(&moved, &copied).unwrap();
        fs::remove_file(&moved).unwrap();
        assert_eq!(follow.target(&bookmark, &a), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn ブックマークはフォルダの名前の変更も追い_消したら追わない() {
        let (_dir, base) = canonical_dir();
        fs::create_dir(base.join("x")).unwrap();
        let a = base.join("x/a.md");
        fs::write(&a, "一\n").unwrap();
        let follow = Follow::system();
        let bookmark = follow.remember(&a).expect("ブックマークを作れる");

        fs::rename(base.join("x"), base.join("z")).unwrap();
        let z = base.join("z/a.md");
        assert_eq!(follow.target(&bookmark, &a), Some(z.clone()));

        fs::remove_dir_all(base.join("z")).unwrap();
        assert_eq!(follow.target(&bookmark, &a), None);
    }
}
