//! 開いている文書の正本と、その登録簿。
//!
//! 文書の内容の正本は yrs の `Doc` の `Y.Text`（名前は [`CONTENT`]。画面の Yjs と同じ名前）に置く
//! （`docs/adr/2026-11-28-crdt-yjs-yrs.md`）。エージェントが扱えるのは、ここに登録した（アプリで開いている）
//! 文書だけ（`docs/adr/2026-11-28-single-human-local-agents.md`）。

use std::{
    fmt, fs, io,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};

use yrs::{Doc, GetString, OffsetKind, Options, Text, Transact};

/// 文書の内容を入れる `Y.Text` の名前。画面の Yjs と同じ名前にする。
pub const CONTENT: &str = "content";

const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

/// ファイルの改行コード。文書の中では LF にそろえ、保存のときに戻す。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    CrLf,
}

/// 文書を開けなかった理由。
#[derive(Debug)]
pub enum OpenError {
    /// ファイルを読めない（ない・権限がないなど）。
    Io { path: PathBuf, source: io::Error },
    /// 中身が UTF-8 として正しくない。
    NotUtf8 { path: PathBuf },
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{} を読めません: {source}", path.display()),
            Self::NotUtf8 { path } => {
                write!(f, "{} は UTF-8 のテキストではありません", path.display())
            }
        }
    }
}

impl std::error::Error for OpenError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::NotUtf8 { .. } => None,
        }
    }
}

/// [`Registry::open`] で、新しく開いたか、すでに開いていたか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opened {
    New,
    AlreadyOpen,
}

/// 開いている 1 つの文書。
pub struct Document {
    path: PathBuf,
    name: String,
    state: Mutex<DocumentState>,
}

/// 文書のロックの中で触る状態。
pub struct DocumentState {
    doc: Doc,
    line_ending: LineEnding,
    bom: bool,
    last_written: String,
}

impl fmt::Debug for Document {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Document")
            .field("path", &self.path)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl Document {
    fn new(path: PathBuf, content: &str, line_ending: LineEnding, bom: bool) -> Self {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        // Yjs の位置は UTF-16 の単位なので、合わせないと日本語・絵文字で位置がずれる。
        let doc = Doc::with_options(Options {
            offset_kind: OffsetKind::Utf16,
            ..Options::default()
        });
        {
            let text = doc.get_or_insert_text(CONTENT);
            let mut txn = doc.transact_mut();
            text.insert(&mut txn, 0, content);
        }
        Self {
            path,
            name,
            state: Mutex::new(DocumentState {
                doc,
                line_ending,
                bom,
                last_written: content.to_owned(),
            }),
        }
    }

    /// 解決したパス（登録簿のパス）。
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// ファイル名。
    pub fn name(&self) -> &str {
        &self.name
    }

    /// 文書のロックを取る。
    pub fn lock(&self) -> MutexGuard<'_, DocumentState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 今の内容（改行は LF）。
    pub fn content(&self) -> String {
        self.lock().content()
    }
}

impl DocumentState {
    /// 正本の yrs の `Doc`。
    pub fn doc(&self) -> &Doc {
        &self.doc
    }

    /// 今の内容（改行は LF）。
    pub fn content(&self) -> String {
        let text = self.doc.get_or_insert_text(CONTENT);
        text.get_string(&self.doc.transact())
    }

    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    pub fn bom(&self) -> bool {
        self.bom
    }

    /// 最後にファイルに書いた（開いたときは読んだ）内容（改行は LF）。
    pub fn last_written(&self) -> &str {
        &self.last_written
    }
}

/// 開いている文書を開いた順に持つ登録簿。`clone` しても同じ登録簿を指す。
#[derive(Debug, Clone, Default)]
pub struct Registry {
    documents: Arc<Mutex<Vec<Arc<Document>>>>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    fn documents(&self) -> MutexGuard<'_, Vec<Arc<Document>>> {
        self.documents.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `path` のファイルを開いて登録する。同じパスがすでに開いていれば、その文書を返す。
    pub fn open(&self, path: impl AsRef<Path>) -> Result<(Arc<Document>, Opened), OpenError> {
        let path = path.as_ref();
        let io_error = |source| OpenError::Io {
            path: path.to_owned(),
            source,
        };
        let resolved = fs::canonicalize(path).map_err(io_error)?;
        if let Some(document) = self.find_resolved(&resolved) {
            return Ok((document, Opened::AlreadyOpen));
        }
        let bytes = fs::read(&resolved).map_err(io_error)?;
        let (content, line_ending, bom) = decode(bytes).ok_or_else(|| OpenError::NotUtf8 {
            path: path.to_owned(),
        })?;

        let mut documents = self.documents();
        // 読んでいる間にほかから同じパスが開かれていれば、そちらを返す。
        if let Some(document) = documents.iter().find(|d| d.path == resolved) {
            return Ok((Arc::clone(document), Opened::AlreadyOpen));
        }
        let document = Arc::new(Document::new(resolved, &content, line_ending, bom));
        documents.push(Arc::clone(&document));
        Ok((document, Opened::New))
    }

    /// `path` の文書を登録簿から外す。外したら `true`。
    pub fn close(&self, path: impl AsRef<Path>) -> bool {
        let resolved = resolve(path.as_ref());
        let mut documents = self.documents();
        let before = documents.len();
        documents.retain(|d| d.path != resolved);
        documents.len() != before
    }

    /// 開いている文書を開いた順に返す。
    pub fn list(&self) -> Vec<Arc<Document>> {
        self.documents().clone()
    }

    /// `path`（絶対パス）を解決し、開いている文書を探す。
    pub fn find(&self, path: impl AsRef<Path>) -> Option<Arc<Document>> {
        self.find_resolved(&resolve(path.as_ref()))
    }

    fn find_resolved(&self, resolved: &Path) -> Option<Arc<Document>> {
        self.documents()
            .iter()
            .find(|d| d.path == resolved)
            .cloned()
    }
}

/// ファイルの中身を、BOM を外して LF にそろえた文字列にする。UTF-8 でなければ `None`。
fn decode(mut bytes: Vec<u8>) -> Option<(String, LineEnding, bool)> {
    let bom = bytes.starts_with(UTF8_BOM);
    if bom {
        bytes.drain(..UTF8_BOM.len());
    }
    let text = String::from_utf8(bytes).ok()?;
    let line_ending = match text.find('\n') {
        Some(i) if text[..i].ends_with('\r') => LineEnding::CrLf,
        _ => LineEnding::Lf,
    };
    let text = if text.contains("\r\n") {
        text.replace("\r\n", "\n")
    } else {
        text
    };
    Some((text, line_ending, bom))
}

/// 登録簿のパスと比べるためにパスを解決する。シンボリックリンクをたどれればたどった先、
/// たどれなければ `.`・`..` を字句的に畳んだパス（の、たどれればたどった先）にする。
pub fn resolve(path: &Path) -> PathBuf {
    if let Ok(resolved) = fs::canonicalize(path) {
        return resolved;
    }
    let normalized = normalize_lexically(path);
    fs::canonicalize(&normalized).unwrap_or(normalized)
}

/// `.`・`..` を字句的に畳む。ルートより上には上がらない。
pub fn normalize_lexically(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(
                    normalized.components().next_back(),
                    None | Some(Component::RootDir | Component::Prefix(_))
                ) {
                    normalized.pop();
                }
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &tempfile::TempDir, name: &str, bytes: &[u8]) -> PathBuf {
        let path = dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn open_reads_content_and_registers_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(&dir, "a.md", "一\n二\n".as_bytes());
        let b = write(&dir, "b.md", b"b");
        let registry = Registry::new();

        let (doc_a, opened) = registry.open(&a).unwrap();
        registry.open(&b).unwrap();

        assert_eq!(opened, Opened::New);
        assert_eq!(doc_a.content(), "一\n二\n");
        assert_eq!(doc_a.name(), "a.md");
        assert_eq!(doc_a.path(), fs::canonicalize(&a).unwrap());
        let names: Vec<_> = registry
            .list()
            .iter()
            .map(|d| d.name().to_owned())
            .collect();
        assert_eq!(names, ["a.md", "b.md"]);
    }

    #[test]
    fn open_same_path_returns_existing_document() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(&dir, "a.md", b"a");
        let registry = Registry::new();

        let (first, _) = registry.open(&a).unwrap();
        let (second, opened) = registry.open(dir.path().join("./a.md")).unwrap();

        assert_eq!(opened, Opened::AlreadyOpen);
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(registry.list().len(), 1);
    }

    #[test]
    fn open_strips_bom_and_normalizes_crlf() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "crlf.md", b"\xEF\xBB\xBFa\r\nb\rc\r\n");
        let registry = Registry::new();

        let (doc, _) = registry.open(&path).unwrap();

        assert_eq!(doc.content(), "a\nb\rc\n");
        let state = doc.lock();
        assert!(state.bom());
        assert_eq!(state.line_ending(), LineEnding::CrLf);
        assert_eq!(state.last_written(), "a\nb\rc\n");
    }

    #[test]
    fn open_detects_lf_from_first_newline() {
        let dir = tempfile::tempdir().unwrap();
        let lf = write(&dir, "lf.md", b"a\nb\r\n");
        let none = write(&dir, "none.md", b"a");
        let registry = Registry::new();

        let (lf, _) = registry.open(&lf).unwrap();
        let (none, _) = registry.open(&none).unwrap();

        assert_eq!(lf.lock().line_ending(), LineEnding::Lf);
        assert!(!lf.lock().bom());
        assert_eq!(none.lock().line_ending(), LineEnding::Lf);
    }

    #[test]
    fn open_rejects_non_utf8() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(&dir, "bin.md", b"\xFF\xFE");
        let registry = Registry::new();

        let error = registry.open(&path).unwrap_err();

        assert!(matches!(error, OpenError::NotUtf8 { .. }));
        assert!(registry.list().is_empty());
    }

    #[test]
    fn open_missing_file_is_io_error() {
        let dir = tempfile::tempdir().unwrap();
        let registry = Registry::new();

        let error = registry.open(dir.path().join("none.md")).unwrap_err();

        assert!(matches!(error, OpenError::Io { .. }));
    }

    #[test]
    fn close_removes_document() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(&dir, "a.md", b"a");
        let registry = Registry::new();
        registry.open(&a).unwrap();

        assert!(registry.close(&a));
        assert!(registry.find(&a).is_none());
        assert!(!registry.close(&a));
    }

    #[test]
    fn find_resolves_dot_dot_and_deleted_files() {
        let dir = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(dir.path()).unwrap();
        let a = write(&dir, "a.md", b"a");
        let registry = Registry::new();
        registry.open(&a).unwrap();

        assert!(registry.find(base.join("x/../a.md")).is_some());
        assert!(registry.find(dir.path().join("x/../a.md")).is_some());
        fs::remove_file(&a).unwrap();
        assert!(registry.find(base.join("x/../a.md")).is_some());
        assert!(registry.find(base.join("b.md")).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn find_follows_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let a = write(&dir, "a.md", b"a");
        let link = dir.path().join("link.md");
        std::os::unix::fs::symlink(&a, &link).unwrap();
        let registry = Registry::new();
        registry.open(&a).unwrap();

        let found = registry.find(&link).unwrap();

        assert_eq!(found.path(), fs::canonicalize(&a).unwrap());
    }

    #[test]
    fn normalize_lexically_folds_dots() {
        assert_eq!(
            normalize_lexically(Path::new("/u/./x/../a.md")),
            Path::new("/u/a.md")
        );
        assert_eq!(
            normalize_lexically(Path::new("/../a.md")),
            Path::new("/a.md")
        );
    }
}
