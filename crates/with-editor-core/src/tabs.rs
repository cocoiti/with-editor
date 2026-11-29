//! 文書のウィンドウのタブ（`docs/spec/app.md` の「タブ」）の並びと、どのタブを選んでいるか。
//!
//! 1 つの文書のウィンドウ（ラベル `window-{連番}`）は、文書（ID `doc-{連番}`。[`crate::sync::DocumentWindows`]）の
//! タブを左から順に持ち、タブがあればいつも 1 つを選んでいる。文書は 1 つのタブでだけ開く。新しく開く文書は、最後に
//! 前面にあった文書のウィンドウの、選んでいるタブのすぐ右に入れる。
//!
//! フォルダのウィンドウ（`docs/spec/folders.md`）も文書のウィンドウの 1 つで、開いたフォルダを持ち、タブが 0 個でも
//! なくならない。
//!
//! Tauri には依存しない。ウィンドウを作る・壊す・題名を変える・画面に知らせるのは `src-tauri/src/tabs.rs`。

use std::path::{Path, PathBuf};

/// 同じ名前のタブの区別に、名前の後ろに足すフォルダの名前の区切り（`src/document/tab-bar.ts` と同じ）。
pub const FOLDER_SEPARATOR: &str = " — ";

/// 文書のウィンドウのラベルの頭（`src-tauri/src/windows.rs`・`src/app.ts` と同じ）。
pub const WINDOW_LABEL_PREFIX: &str = "window-";

/// 文書のウィンドウのラベルか。
pub fn is_window_label(label: &str) -> bool {
    label.starts_with(WINDOW_LABEL_PREFIX)
}

/// 1 つの文書のウィンドウのタブ。フォルダのウィンドウでなければ、タブは 1 つ以上ある。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabWindow {
    label: String,
    tabs: Vec<String>,
    /// 選んでいるタブの位置。タブが 0 個（フォルダのウィンドウだけ）なら使わない。
    selected: usize,
    /// フォルダのウィンドウなら、開いたフォルダ（シンボリックリンクを解いた先の絶対パス）。
    folder: Option<PathBuf>,
}

impl TabWindow {
    /// ウィンドウのラベル。
    pub fn label(&self) -> &str {
        &self.label
    }

    /// タブの文書の ID。左から順。
    pub fn tabs(&self) -> &[String] {
        &self.tabs
    }

    /// 選んでいるタブの文書の ID。タブが 0 個のフォルダのウィンドウなら `None`。
    pub fn selected(&self) -> Option<&str> {
        self.tabs.get(self.selected).map(String::as_str)
    }

    /// フォルダのウィンドウなら、開いたフォルダ。
    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    fn position(&self, document: &str) -> Option<usize> {
        self.tabs.iter().position(|d| d == document)
    }
}

/// [`Tabs::place`] で文書のタブをどこに置いたか。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Placement {
    /// すでにそのウィンドウのタブにあったので、選んだ。
    Selected { window: String },
    /// そのウィンドウに新しいタブとして入れて選んだ。
    Added { window: String },
    /// 文書のウィンドウがなかったので、新しいウィンドウを作ってタブを 1 つ入れた（まだ OS のウィンドウはない）。
    NewWindow { window: String },
}

impl Placement {
    /// 置いた先のウィンドウのラベル。
    pub fn window(&self) -> &str {
        match self {
            Self::Selected { window } | Self::Added { window } | Self::NewWindow { window } => {
                window
            }
        }
    }
}

/// [`Tabs::open_folder`] でフォルダのウィンドウをどうしたか。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderPlacement {
    /// 同じフォルダのウィンドウがすでにあった。
    Existing { window: String },
    /// 新しいフォルダのウィンドウを作った（まだ OS のウィンドウはない）。
    NewWindow { window: String },
}

impl FolderPlacement {
    /// フォルダのウィンドウのラベル。
    pub fn window(&self) -> &str {
        match self {
            Self::Existing { window } | Self::NewWindow { window } => window,
        }
    }
}

/// [`Tabs::close`] でタブを閉じた結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Closed {
    /// タブがあったウィンドウのラベル。
    pub window: String,
    /// 最後のタブだったので、ウィンドウもなくなった（フォルダのウィンドウはなくならない）。
    pub window_closed: bool,
}

/// 人間が選んでいる文書の ID（[`Tabs::selected_documents`]）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectedDocuments {
    /// 文書のウィンドウごとの、選んでいるタブの文書。ウィンドウを作った順。
    pub active: Vec<String>,
    /// 最後に前面にあった文書のウィンドウの、選んでいるタブの文書。それがタブ 0 個のフォルダのウィンドウなら、
    /// タブのある文書のウィンドウのうちいちばん最近に前面になったもの（`docs/spec/folders.md`）。タブが 1 つも
    /// なければ `None`。
    pub focused: Option<String>,
}

/// 開いている文書のウィンドウとそのタブ。ウィンドウは作った順に持つ。
#[derive(Debug, Default)]
pub struct Tabs {
    next: u64,
    revision: u64,
    windows: Vec<TabWindow>,
    /// 前面になった（キーウィンドウになった）順の文書のウィンドウ。いちばん後ろが最後に前面にあったもの。
    focus: Vec<String>,
}

impl Tabs {
    pub fn new() -> Self {
        Self::default()
    }

    /// 変えるたびに増える番号。画面は古い知らせを捨てるのに使う。
    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn changed(&mut self) {
        self.revision += 1;
    }

    /// 文書のウィンドウが 1 つもないか。
    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }

    /// ウィンドウ `label`。
    pub fn window(&self, label: &str) -> Option<&TabWindow> {
        self.windows.iter().find(|w| w.label == label)
    }

    fn window_mut(&mut self, label: &str) -> Option<&mut TabWindow> {
        self.windows.iter_mut().find(|w| w.label == label)
    }

    /// 開いている文書のウィンドウ。作った順。
    pub fn windows(&self) -> &[TabWindow] {
        &self.windows
    }

    /// 文書 `document` のタブがあるウィンドウのラベル。
    pub fn window_of(&self, document: &str) -> Option<&str> {
        self.windows
            .iter()
            .find(|w| w.position(document).is_some())
            .map(|w| w.label.as_str())
    }

    /// すべてのタブの文書の ID。ウィンドウを作った順に、ウィンドウの中は左から順。
    pub fn documents(&self) -> Vec<String> {
        self.windows
            .iter()
            .flat_map(|w| w.tabs.iter().cloned())
            .collect()
    }

    /// 開いている文書のウィンドウ。いちばん前のものから順（前面になったことのないウィンドウは、そのあとに作った順）。
    pub fn windows_front_to_back(&self) -> Vec<&TabWindow> {
        let mut windows: Vec<&TabWindow> = self
            .focus
            .iter()
            .rev()
            .filter_map(|label| self.window(label))
            .collect();
        for window in &self.windows {
            if !self.focus.contains(&window.label) {
                windows.push(window);
            }
        }
        windows
    }

    /// すべてのタブの文書の ID。いちばん前のウィンドウから順に、ウィンドウの中は左から順（`docs/spec/files.md` の
    /// 「確かめのダイアログ」の並び）。
    pub fn documents_front_to_back(&self) -> Vec<String> {
        self.windows_front_to_back()
            .into_iter()
            .flat_map(|w| w.tabs.iter().cloned())
            .collect()
    }

    /// 最後に前面にあった文書のウィンドウ（`docs/spec/app.md` の用語）のラベル。そのウィンドウを閉じたら、残った
    /// ウィンドウのうちいちばん最近に前面になったもの。前面になったことのあるウィンドウが残っていなければ、最後に
    /// 作ったウィンドウ。文書のウィンドウがなければ `None`。
    pub fn last_focused(&self) -> Option<&str> {
        self.focus
            .last()
            .or_else(|| self.windows.last().map(|w| &w.label))
            .map(String::as_str)
    }

    /// 人間が選んでいる文書（`docs/spec/mcp.md` の「`active` と `focused`」）。
    pub fn selected_documents(&self) -> SelectedDocuments {
        SelectedDocuments {
            active: self
                .windows
                .iter()
                .filter_map(|w| w.selected().map(str::to_owned))
                .collect(),
            focused: self
                .focus
                .iter()
                .rev()
                .filter_map(|label| self.window(label))
                .chain(
                    self.windows
                        .iter()
                        .rev()
                        .filter(|w| !self.focus.contains(&w.label)),
                )
                .find_map(|w| w.selected().map(str::to_owned)),
        }
    }

    /// 文書のウィンドウ `label` が前面になった（キーウィンドウになった）。知らないウィンドウなら何もしない。
    pub fn focused(&mut self, label: &str) {
        if self.window(label).is_none() {
            return;
        }
        self.focus.retain(|l| l != label);
        self.focus.push(label.to_owned());
    }

    /// 文書 `document` のタブを置いて選ぶ（`docs/spec/app.md` の「開く先」）。すでにタブがあればそれを選ぶ。
    /// なければ、最後に前面にあった文書のウィンドウの、選んでいるタブのすぐ右に入れる。文書のウィンドウが
    /// なければ、新しいウィンドウ（ラベル `window-{連番}`）を作る。
    pub fn place(&mut self, document: &str) -> Placement {
        let target = self.last_focused().map(str::to_owned);
        self.place_in(target.as_deref(), document)
    }

    /// [`Tabs::place`] と同じだが、新しいタブを入れる先を文書のウィンドウ `label` にする（プレビューのリンクを
    /// 押したウィンドウ。`docs/spec/preview.md` の「リンク」）。`label` がない・知らないウィンドウなら
    /// [`Tabs::place`] と同じく最後に前面にあった文書のウィンドウに入れる。
    pub fn place_in(&mut self, label: Option<&str>, document: &str) -> Placement {
        if let Some(window) = self.window_of(document).map(str::to_owned) {
            self.select(document);
            return Placement::Selected { window };
        }
        self.changed();
        let target = label
            .filter(|label| self.window(label).is_some())
            .or_else(|| self.last_focused())
            .map(str::to_owned)
            .or_else(|| self.windows.last().map(|w| w.label.clone()));
        if let Some(label) = target
            && let Some(window) = self.window_mut(&label)
        {
            let at = if window.tabs.is_empty() {
                0
            } else {
                window.selected + 1
            };
            window.tabs.insert(at, document.to_owned());
            window.selected = at;
            return Placement::Added { window: label };
        }
        self.new_window(document)
    }

    /// 文書 `document` のタブを 1 つ持つ新しいウィンドウを作る。新しいウィンドウは前に出して開く。
    fn new_window(&mut self, document: &str) -> Placement {
        self.next += 1;
        let label = format!("{WINDOW_LABEL_PREFIX}{}", self.next);
        self.windows.push(TabWindow {
            label: label.clone(),
            tabs: vec![document.to_owned()],
            selected: 0,
            folder: None,
        });
        self.focus.push(label.clone());
        Placement::NewWindow { window: label }
    }

    /// フォルダ `folder`（シンボリックリンクを解いた先の絶対パス）を開いているフォルダのウィンドウのラベル。
    pub fn folder_window(&self, folder: &Path) -> Option<&str> {
        self.windows
            .iter()
            .find(|w| w.folder.as_deref() == Some(folder))
            .map(|w| w.label.as_str())
    }

    /// フォルダ `folder`（シンボリックリンクを解いた先の絶対パス）をフォルダのウィンドウで開く
    /// （`docs/spec/folders.md` の「フォルダを開く」）。同じフォルダのウィンドウがあればそれを返す。なければ、タブが
    /// 0 個の新しいフォルダのウィンドウ（ラベル `window-{連番}`）を作り、前に出したことにする。
    pub fn open_folder(&mut self, folder: &Path) -> FolderPlacement {
        if let Some(window) = self.folder_window(folder) {
            return FolderPlacement::Existing {
                window: window.to_owned(),
            };
        }
        self.changed();
        self.next += 1;
        let label = format!("{WINDOW_LABEL_PREFIX}{}", self.next);
        self.windows.push(TabWindow {
            label: label.clone(),
            tabs: Vec::new(),
            selected: 0,
            folder: Some(folder.to_owned()),
        });
        self.focus.push(label.clone());
        FolderPlacement::NewWindow { window: label }
    }

    /// 文書 `document` のタブを 1 つだけ持つ新しい文書のウィンドウ（ラベル `window-{連番}`）を作り、前に出す。
    /// すでにタブがあれば、[`Tabs::place`] と同じくそのタブを選ぶ。
    ///
    /// 2 つ以上を一度に開くときに文書のウィンドウがなかったら、最初に開けたファイルをこれで新しいウィンドウに置き、
    /// 残りもそのウィンドウのタブにする（`crate::opening::open_paths`）。複数の文書のウィンドウでの振る舞いを確かめる
    /// 受け入れテストが、フォルダのウィンドウでない 2 つ目のウィンドウを作るのにも使う。
    pub fn place_in_new_window(&mut self, document: &str) -> Placement {
        if let Some(window) = self.window_of(document).map(str::to_owned) {
            self.select(document);
            return Placement::Selected { window };
        }
        self.changed();
        self.new_window(document)
    }

    /// 起動のときに開き直すウィンドウ（`docs/spec/app.md` の「ウィンドウの復元」）を作る。タブ `tabs`（左から順。
    /// ほかのウィンドウのタブにある文書は入れない）を持ち、`selected` の位置のタブを選び、`folder` があればフォルダの
    /// ウィンドウにする。前に出したことにする（奥のウィンドウから順に呼ぶと、最後に呼んだものが最後に前面にあった
    /// 文書のウィンドウになる）。タブが 0 個でフォルダもなければ作らずに `None`。
    pub fn restore_window(
        &mut self,
        tabs: Vec<String>,
        selected: usize,
        folder: Option<PathBuf>,
    ) -> Option<String> {
        let tabs: Vec<String> = tabs
            .into_iter()
            .filter(|document| self.window_of(document).is_none())
            .collect();
        if tabs.is_empty() && folder.is_none() {
            return None;
        }
        self.changed();
        self.next += 1;
        let label = format!("{WINDOW_LABEL_PREFIX}{}", self.next);
        let selected = selected.min(tabs.len().saturating_sub(1));
        self.windows.push(TabWindow {
            label: label.clone(),
            tabs,
            selected,
            folder,
        });
        self.focus.push(label.clone());
        Some(label)
    }

    /// 文書 `document` のタブを選ぶ。そのタブのあるウィンドウのラベルを返す（選び直していなくても返す）。
    pub fn select(&mut self, document: &str) -> Option<String> {
        let window = self
            .windows
            .iter_mut()
            .find(|w| w.position(document).is_some())?;
        let at = window.position(document)?;
        let label = window.label.clone();
        if window.selected != at {
            window.selected = at;
            self.changed();
        }
        Some(label)
    }

    /// ウィンドウ `label` の、左から `number` 番目（1〜8）のタブを選ぶ。`number` が 9 ならいちばん右のタブを選ぶ
    /// （Cmd+1〜Cmd+9）。そのタブがなければ何もしない。選んでいるタブが変わったら `true`。
    pub fn select_number(&mut self, label: &str, number: usize) -> bool {
        let Some(window) = self.window(label) else {
            return false;
        };
        let at = match number {
            9 if !window.tabs.is_empty() => window.tabs.len() - 1,
            1..=8 if number <= window.tabs.len() => number - 1,
            _ => return false,
        };
        let document = window.tabs[at].clone();
        let before = window.selected;
        self.select(&document);
        before != at
    }

    /// ウィンドウ `label` で、`forward` なら右の、そうでなければ左のタブを選ぶ。端のタブからは反対の端へ回る。
    /// タブが 1 つなら何もしない。選んでいるタブが変わったら `true`。
    pub fn step(&mut self, label: &str, forward: bool) -> bool {
        let Some(window) = self.window_mut(label) else {
            return false;
        };
        let count = window.tabs.len();
        if count < 2 {
            return false;
        }
        window.selected = if forward {
            (window.selected + 1) % count
        } else {
            (window.selected + count - 1) % count
        };
        self.changed();
        true
    }

    /// ウィンドウ `label` で、次・前のタブに移れるか（タブが 2 つ以上あるか）。
    pub fn can_step(&self, label: &str) -> bool {
        self.window(label).is_some_and(|w| w.tabs.len() > 1)
    }

    /// 文書 `document` のタブを閉じる。選んでいるタブなら、その右のタブを、右になければ左のタブを選ぶ。選んでいない
    /// タブなら、選んでいるタブを変えない。最後のタブならウィンドウもなくす（フォルダのウィンドウは、タブが 0 個の
    /// まま残す）。タブがなければ `None`。
    pub fn close(&mut self, document: &str) -> Option<Closed> {
        let index = self
            .windows
            .iter()
            .position(|w| w.position(document).is_some())?;
        self.changed();
        let window = &mut self.windows[index];
        let label = window.label.clone();
        let at = window.position(document)?;
        window.tabs.remove(at);
        if window.tabs.is_empty() && window.folder.is_some() {
            window.selected = 0;
            return Some(Closed {
                window: label,
                window_closed: false,
            });
        }
        if window.tabs.is_empty() {
            self.windows.remove(index);
            self.focus.retain(|l| l != &label);
            return Some(Closed {
                window: label,
                window_closed: true,
            });
        }
        if at < window.selected || window.selected == window.tabs.len() {
            // 左のタブを閉じたら、選んでいるタブの位置が 1 つ左にずれる。右端の選んでいるタブを閉じたら左を選ぶ。
            window.selected -= 1;
        }
        Some(Closed {
            window: label,
            window_closed: false,
        })
    }

    /// ウィンドウ `label` をなくし、そのタブの文書の ID を左から順に返す。
    pub fn remove_window(&mut self, label: &str) -> Vec<String> {
        let Some(index) = self.windows.iter().position(|w| w.label == label) else {
            return Vec::new();
        };
        self.changed();
        self.focus.retain(|l| l != label);
        self.windows.remove(index).tabs
    }
}

/// パスのフォルダの名前を、近いものから順に返す（ファイル名は含めない）。
fn folders(path: &Path) -> Vec<String> {
    path.parent()
        .map(|parent| {
            parent
                .iter()
                .filter(|part| *part != "/")
                .map(|part| part.to_string_lossy().into_owned())
                .rev()
                .collect()
        })
        .unwrap_or_default()
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// 同じウィンドウのタブのパスから、タブの名前を決める（`docs/spec/app.md` の「タブの列」。`src/document/tab-bar.ts` の
/// `folderSuffixes` と同じ決め方）。同じファイル名のタブがほかになければファイル名。あれば ` — {親フォルダの名前}` を
/// 足し、それも同じなら違いが出るまで上のフォルダの名前を `/` でつないで足す（例 `a.md — x/notes`）。
pub fn tab_names(paths: &[&Path]) -> Vec<String> {
    let suffix = |index: usize, path: &Path| -> Option<String> {
        let name = file_name(path);
        let others: Vec<Vec<String>> = paths
            .iter()
            .enumerate()
            .filter(|(i, other)| *i != index && file_name(other) == name)
            .map(|(_, other)| folders(other))
            .collect();
        if others.is_empty() {
            return None;
        }
        let own = folders(path);
        let join = |parts: &[String], depth: usize| {
            let mut taken: Vec<&str> = parts.iter().take(depth).map(String::as_str).collect();
            taken.reverse();
            taken.join("/")
        };
        for depth in 1..=own.len() {
            let candidate = join(&own, depth);
            if others.iter().all(|other| join(other, depth) != candidate) {
                return Some(candidate);
            }
        }
        Some(join(&own, own.len()))
    };
    paths
        .iter()
        .enumerate()
        .map(|(index, path)| match suffix(index, path) {
            Some(folder) => format!("{}{FOLDER_SEPARATOR}{folder}", file_name(path)),
            None => file_name(path),
        })
        .collect()
}

/// 同じウィンドウのタブ（パスと文書の名前）から、タブの名前を決める。パスのあるタブは [`tab_names`] で決め、名称未設定の
/// 文書（パスが `None`）は文書の名前（`名称未設定` など。どれも違う名前）をそのまま使い、ほかのタブと比べない。
pub fn document_tab_names(tabs: &[(Option<&Path>, &str)]) -> Vec<String> {
    let paths: Vec<&Path> = tabs.iter().filter_map(|(path, _)| *path).collect();
    let mut named = tab_names(&paths).into_iter();
    tabs.iter()
        .map(|(path, name)| match path {
            Some(_) => named.next().unwrap_or_default(),
            None => (*name).to_owned(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 開き直すウィンドウは奥から作ると最後に作ったものが前面になる() {
        let mut tabs = Tabs::new();
        let back = tabs
            .restore_window(vec!["doc-2".into(), "doc-3".into()], 1, None)
            .unwrap();
        let front = tabs.restore_window(vec!["doc-1".into()], 0, None).unwrap();
        assert_eq!(tabs.last_focused(), Some(front.as_str()));
        assert_eq!(tabs.window(&back).unwrap().selected(), Some("doc-3"));
        assert_eq!(tabs.selected_documents().focused.as_deref(), Some("doc-1"));
        // ほかのウィンドウのタブにある文書は入れず、タブもフォルダもなければ作らない。
        assert_eq!(tabs.restore_window(vec!["doc-1".into()], 0, None), None);
        let folder = tabs
            .restore_window(Vec::new(), 0, Some(PathBuf::from("/notes")))
            .unwrap();
        assert_eq!(tabs.window(&folder).unwrap().selected(), None);
        assert_eq!(
            tabs.folder_window(Path::new("/notes")),
            Some(folder.as_str())
        );
        // 次に開く文書は、最後に前面にあったウィンドウに入る。
        assert_eq!(
            tabs.place("doc-9"),
            Placement::Added {
                window: folder.clone()
            }
        );
    }

    #[test]
    fn タブの名前は同じ名前のときだけ違いが出るまでフォルダの名前を足す() {
        let paths = [
            Path::new("/d/x/notes/a.md"),
            Path::new("/d/y/notes/a.md"),
            Path::new("/d/z/b.md"),
            Path::new("/d/w/a.md"),
        ];
        assert_eq!(
            tab_names(&paths),
            ["a.md — x/notes", "a.md — y/notes", "b.md", "a.md — w"]
        );
        assert_eq!(tab_names(&[Path::new("/a.md")]), ["a.md"]);
    }

    #[test]
    fn 名称未設定の文書のタブは名前をそのまま使いほかのタブと比べない() {
        let tabs = [
            (Some(Path::new("/d/x/a.md")), "a.md"),
            (None, "名称未設定"),
            (Some(Path::new("/d/y/a.md")), "a.md"),
            (None, "名称未設定 2"),
        ];
        assert_eq!(
            document_tab_names(&tabs),
            ["a.md — x", "名称未設定", "a.md — y", "名称未設定 2"]
        );
    }

    #[test]
    fn 前のウィンドウの文書から順に並べる() {
        let mut tabs = opened(&["doc-1", "doc-2"]);
        // いまの開き方では 2 つ目のウィンドウはできないので、じかに足す。
        tabs.windows.push(TabWindow {
            label: "window-9".into(),
            tabs: strings(&["doc-3"]),
            selected: 0,
            folder: None,
        });
        tabs.focused("window-9");
        assert_eq!(tabs.documents(), strings(&["doc-1", "doc-2", "doc-3"]));
        assert_eq!(
            tabs.documents_front_to_back(),
            strings(&["doc-3", "doc-1", "doc-2"])
        );
        tabs.focused("window-1");
        assert_eq!(
            tabs.documents_front_to_back(),
            strings(&["doc-1", "doc-2", "doc-3"])
        );
    }

    fn tabs_of(tabs: &Tabs, label: &str) -> (Vec<String>, String) {
        let window = tabs.window(label).unwrap();
        (
            window.tabs().to_vec(),
            window.selected().unwrap().to_owned(),
        )
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    /// ウィンドウ 1 つに `documents` をこの順に開いたもの。
    fn opened(documents: &[&str]) -> Tabs {
        let mut tabs = Tabs::new();
        for document in documents {
            tabs.place(document);
        }
        tabs
    }

    #[test]
    fn 入れる先のウィンドウを決めて開くと前面のウィンドウでなくそのウィンドウに入れる() {
        let mut tabs = opened(&["doc-1"]);
        tabs.windows.push(TabWindow {
            label: "window-9".into(),
            tabs: strings(&["doc-2"]),
            selected: 0,
            folder: None,
        });
        tabs.focused("window-9");
        assert_eq!(
            tabs.place_in(Some("window-1"), "doc-3"),
            Placement::Added {
                window: "window-1".into()
            }
        );
        assert_eq!(
            tabs.window("window-1").unwrap().tabs(),
            strings(&["doc-1", "doc-3"])
        );
        // すでにタブのある文書は、そのタブを選ぶ。
        assert_eq!(
            tabs.place_in(Some("window-1"), "doc-2"),
            Placement::Selected {
                window: "window-9".into()
            }
        );
        // 知らないウィンドウなら、最後に前面にあったウィンドウに入れる。
        assert_eq!(
            tabs.place_in(Some("window-404"), "doc-4"),
            Placement::Added {
                window: "window-9".into()
            }
        );
    }

    #[test]
    fn ウィンドウがなければ新しいウィンドウにタブを_1_つ作る() {
        let mut tabs = Tabs::new();
        assert!(tabs.is_empty());
        let placed = tabs.place("doc-1");
        assert_eq!(
            placed,
            Placement::NewWindow {
                window: "window-1".into()
            }
        );
        assert_eq!(
            tabs_of(&tabs, "window-1"),
            (strings(&["doc-1"]), "doc-1".into())
        );
        assert_eq!(tabs.last_focused(), Some("window-1"));
        assert!(is_window_label(placed.window()));
    }

    #[test]
    fn 次に開く文書は同じウィンドウの選んでいるタブのすぐ右に入って選ばれる() {
        let mut tabs = opened(&["doc-1", "doc-2"]);
        assert_eq!(
            tabs_of(&tabs, "window-1"),
            (strings(&["doc-1", "doc-2"]), "doc-2".into())
        );
        tabs.select("doc-1");
        let placed = tabs.place("doc-3");
        assert_eq!(
            placed,
            Placement::Added {
                window: "window-1".into()
            }
        );
        assert_eq!(
            tabs_of(&tabs, "window-1"),
            (strings(&["doc-1", "doc-3", "doc-2"]), "doc-3".into())
        );
        assert_eq!(tabs.windows().len(), 1);
    }

    #[test]
    fn 開いている文書をもう一度開くとタブを増やさずに選ぶ() {
        let mut tabs = opened(&["doc-1", "doc-2"]);
        let placed = tabs.place("doc-1");
        assert_eq!(
            placed,
            Placement::Selected {
                window: "window-1".into()
            }
        );
        assert_eq!(
            tabs_of(&tabs, "window-1"),
            (strings(&["doc-1", "doc-2"]), "doc-1".into())
        );
    }

    #[test]
    fn 開く先は最後に前面にあった文書のウィンドウ() {
        let mut tabs = Tabs::new();
        tabs.place("doc-1");
        // 1 つ目のウィンドウを閉じずに、2 つ目のウィンドウを作ったことにする。
        tabs.windows.push(TabWindow {
            label: "window-9".into(),
            tabs: strings(&["doc-2"]),
            selected: 0,
            folder: None,
        });
        tabs.focused("window-9");
        tabs.focused("window-1");
        // 知らないウィンドウ（設定のウィンドウなど）が前面になっても変わらない。
        tabs.focused("settings");
        assert_eq!(tabs.last_focused(), Some("window-1"));
        assert_eq!(tabs.place("doc-3").window(), "window-1");
        tabs.focused("window-9");
        assert_eq!(tabs.place("doc-4").window(), "window-9");
        assert_eq!(
            tabs_of(&tabs, "window-9"),
            (strings(&["doc-2", "doc-4"]), "doc-4".into())
        );
    }

    #[test]
    fn 選んでいるタブを閉じたら右を_右になければ左を選ぶ() {
        let mut tabs = opened(&["a", "b", "c"]);
        tabs.select("b");
        let closed = tabs.close("b").unwrap();
        assert_eq!(
            closed,
            Closed {
                window: "window-1".into(),
                window_closed: false
            }
        );
        assert_eq!(
            tabs_of(&tabs, "window-1"),
            (strings(&["a", "c"]), "c".into())
        );
        tabs.close("c");
        assert_eq!(tabs_of(&tabs, "window-1"), (strings(&["a"]), "a".into()));
    }

    #[test]
    fn 選んでいないタブを閉じても選んでいるタブは変わらない() {
        let mut tabs = opened(&["a", "b", "c"]);
        tabs.select("b");
        tabs.close("a");
        assert_eq!(
            tabs_of(&tabs, "window-1"),
            (strings(&["b", "c"]), "b".into())
        );
        tabs.close("c");
        assert_eq!(tabs_of(&tabs, "window-1"), (strings(&["b"]), "b".into()));
    }

    #[test]
    fn 最後のタブを閉じたらウィンドウもなくなる() {
        let mut tabs = opened(&["a"]);
        let closed = tabs.close("a").unwrap();
        assert!(closed.window_closed);
        assert!(tabs.is_empty());
        assert_eq!(tabs.last_focused(), None);
        assert_eq!(tabs.close("a"), None);
        // 次に開くと新しいウィンドウになる（番号は使い直さない）。
        assert_eq!(tabs.place("b").window(), "window-2");
    }

    #[test]
    fn 次と前のタブは端から反対の端へ回る() {
        let mut tabs = opened(&["a", "b", "c"]);
        tabs.select("a");
        assert!(tabs.step("window-1", true));
        assert_eq!(tabs.window("window-1").unwrap().selected(), Some("b"));
        tabs.step("window-1", true);
        tabs.step("window-1", true);
        assert_eq!(tabs.window("window-1").unwrap().selected(), Some("a"));
        tabs.step("window-1", false);
        assert_eq!(tabs.window("window-1").unwrap().selected(), Some("c"));
        tabs.step("window-1", false);
        assert_eq!(tabs.window("window-1").unwrap().selected(), Some("b"));
        assert!(tabs.can_step("window-1"));
    }

    #[test]
    fn タブが_1_つなら次と前のタブに移れない() {
        let mut tabs = opened(&["a"]);
        assert!(!tabs.can_step("window-1"));
        assert!(!tabs.step("window-1", true));
        assert!(!tabs.can_step("settings"));
    }

    #[test]
    fn 番号のタブを選び_9_はいちばん右_ない番号は何もしない() {
        let mut tabs = opened(&["a", "b", "c"]);
        assert!(tabs.select_number("window-1", 1));
        assert_eq!(tabs.window("window-1").unwrap().selected(), Some("a"));
        assert!(tabs.select_number("window-1", 9));
        assert_eq!(tabs.window("window-1").unwrap().selected(), Some("c"));
        assert!(!tabs.select_number("window-1", 5));
        assert!(!tabs.select_number("window-1", 0));
        assert_eq!(tabs.window("window-1").unwrap().selected(), Some("c"));
        assert!(!tabs.select_number("window-1", 3), "選び直さない");
    }

    #[test]
    fn ウィンドウをなくすとタブの文書を左から返す() {
        let mut tabs = opened(&["a", "b"]);
        assert_eq!(tabs.window_of("b"), Some("window-1"));
        assert_eq!(tabs.documents(), strings(&["a", "b"]));
        assert_eq!(tabs.remove_window("window-1"), strings(&["a", "b"]));
        assert!(tabs.is_empty());
        assert_eq!(tabs.window_of("b"), None);
        assert!(tabs.remove_window("window-1").is_empty());
    }

    #[test]
    fn 選んでいる文書はウィンドウごとの選んでいるタブと最後に前面にあったウィンドウのもの() {
        let mut tabs = Tabs::new();
        assert_eq!(tabs.selected_documents(), SelectedDocuments::default());
        tabs.place("a");
        tabs.place("b");
        tabs.select("a");
        let second = tabs.place_in_new_window("c");
        assert_eq!(second.window(), "window-2");
        assert_eq!(
            tabs.selected_documents(),
            SelectedDocuments {
                active: strings(&["a", "c"]),
                focused: Some("c".into()),
            }
        );
        // 文書のウィンドウでないウィンドウ（設定のウィンドウ）が前面になっても変わらない。
        tabs.focused("settings");
        assert_eq!(tabs.selected_documents().focused.as_deref(), Some("c"));
        tabs.focused("window-1");
        assert_eq!(tabs.selected_documents().focused.as_deref(), Some("a"));
        tabs.focused("window-2");
        tabs.remove_window("window-2");
        assert_eq!(
            tabs.selected_documents(),
            SelectedDocuments {
                active: strings(&["a"]),
                focused: Some("a".into()),
            }
        );
    }

    #[test]
    fn 前面になったことのあるウィンドウが残っていなければ最後に作ったウィンドウ() {
        let mut tabs = opened(&["a"]);
        tabs.windows.push(TabWindow {
            label: "window-8".into(),
            tabs: strings(&["b"]),
            selected: 0,
            folder: None,
        });
        tabs.windows.push(TabWindow {
            label: "window-9".into(),
            tabs: strings(&["c"]),
            selected: 0,
            folder: None,
        });
        tabs.remove_window("window-1");
        assert_eq!(tabs.last_focused(), Some("window-9"));
        assert_eq!(tabs.selected_documents().focused.as_deref(), Some("c"));
    }

    #[test]
    fn 新しいウィンドウに置く文書がすでにタブにあればそれを選ぶ() {
        let mut tabs = opened(&["a", "b"]);
        assert_eq!(
            tabs.place_in_new_window("a"),
            Placement::Selected {
                window: "window-1".into()
            }
        );
        assert_eq!(tabs.windows().len(), 1);
        assert_eq!(tabs.window("window-1").unwrap().selected(), Some("a"));
    }

    #[test]
    fn 変えるたびに番号が増える() {
        let mut tabs = opened(&["a", "b"]);
        let before = tabs.revision();
        tabs.select("b");
        assert_eq!(tabs.revision(), before, "選び直していなければ変えない");
        tabs.select("a");
        assert!(tabs.revision() > before);
    }

    #[test]
    fn フォルダのウィンドウはタブが_0_個で開き_同じフォルダは_1_つだけ() {
        let mut tabs = Tabs::new();
        let notes = Path::new("/x/notes");
        let placed = tabs.open_folder(notes);
        assert_eq!(
            placed,
            FolderPlacement::NewWindow {
                window: "window-1".into()
            }
        );
        let window = tabs.window("window-1").unwrap();
        assert!(window.tabs().is_empty());
        assert_eq!(window.selected(), None);
        assert_eq!(window.folder(), Some(notes));
        assert!(!tabs.is_empty());
        assert_eq!(tabs.last_focused(), Some("window-1"));
        assert_eq!(
            tabs.open_folder(notes),
            FolderPlacement::Existing {
                window: "window-1".into()
            }
        );
        assert_eq!(tabs.windows().len(), 1);
        assert_eq!(tabs.folder_window(notes), Some("window-1"));
        assert_eq!(tabs.folder_window(Path::new("/x/other")), None);
    }

    #[test]
    fn フォルダのウィンドウは最後のタブを閉じても残り_次に開く文書のタブはそこに入る() {
        let mut tabs = Tabs::new();
        tabs.open_folder(Path::new("/x/notes"));
        assert_eq!(
            tabs.place("a"),
            Placement::Added {
                window: "window-1".into()
            }
        );
        tabs.place("b");
        assert_eq!(
            tabs_of(&tabs, "window-1"),
            (strings(&["a", "b"]), "b".into())
        );
        tabs.close("a");
        let closed = tabs.close("b").unwrap();
        assert!(!closed.window_closed);
        let window = tabs.window("window-1").unwrap();
        assert!(window.tabs().is_empty());
        assert_eq!(window.selected(), None);
        assert!(!tabs.can_step("window-1"));
        assert!(!tabs.step("window-1", true));
        assert!(!tabs.select_number("window-1", 9));
        assert_eq!(tabs.place("c").window(), "window-1");
        assert_eq!(tabs_of(&tabs, "window-1"), (strings(&["c"]), "c".into()));
        assert_eq!(tabs.remove_window("window-1"), strings(&["c"]));
        assert!(tabs.is_empty());
    }

    #[test]
    fn タブが_0_個のフォルダのウィンドウが前でも人が選んでいる文書はタブのあるウィンドウのもの() {
        let mut tabs = opened(&["a"]);
        let folder = tabs.open_folder(Path::new("/x/notes")).window().to_owned();
        tabs.focused("window-1");
        tabs.focused(&folder);
        assert_eq!(tabs.last_focused(), Some(folder.as_str()));
        assert_eq!(
            tabs.selected_documents(),
            SelectedDocuments {
                active: strings(&["a"]),
                focused: Some("a".into()),
            }
        );
        // 開く先はタブが 0 個のフォルダのウィンドウのまま。
        assert_eq!(tabs.place("b").window(), folder);
        assert_eq!(tabs.selected_documents().focused.as_deref(), Some("b"));
        // ほかの文書のウィンドウのタブにある文書は、そのタブを選ぶ。
        assert_eq!(
            tabs.place_in(Some(&folder), "a"),
            Placement::Selected {
                window: "window-1".into()
            }
        );
    }
}
