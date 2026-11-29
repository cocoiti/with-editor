//! 閉じる・終了のときの確かめ（`docs/spec/files.md` の「閉じる」「確かめのダイアログ」「ファイルがなくなったとき」、
//! `docs/spec/app.md` の「起動と終了」、`docs/spec/sync.md` の「ウィンドウと正本の同期が途切れたとき」）。
//!
//! 1 回の閉じる（タブ・ウィンドウ）・終了を [`CloseFlow`] で進める。呼ぶ側は、閉じる対象の今の文書（[`Target`]）を
//! 渡して [`CloseFlow::next`] で次に出すダイアログを受け取り、押されたボタンを [`CloseFlow::confirmed`]・
//! [`CloseFlow::cannot_close_answered`] で返す。[`Step::Close`] になったら対象の文書を書かずに閉じ（書くものは
//! 確かめの「保存」で書いてある）、[`Step::Cancelled`] ならやめる。ダイアログを出す・ウィンドウを閉じるのは呼ぶ側
//! （`src-tauri/src/closing.rs`）。
//!
//! 対象を毎回受け取るのは、ダイアログが出ている間にも MCP の編集・外部の変更・開いた文書で、未保存の文書や対象が
//! 変わるため。押したあとに数え直し、まだ確かめていない文書が未保存なら、その文書だけで確かめ直す。

use std::collections::{HashMap, HashSet};

use crate::{save::MISSING_MESSAGE, sync::DocumentWindows};

/// 1 個の文書の確かめのダイアログの、書いてから閉じるボタン。
pub const SAVE: &str = "保存";

/// 2 個以上の文書の確かめのダイアログの、書いてから閉じるボタン。
pub const SAVE_ALL: &str = "すべて保存";

/// 確かめのダイアログの、書かずに閉じるボタン。
pub const DONT_SAVE: &str = "保存しない";

/// ダイアログの、閉じないボタン。
pub const CANCEL: &str = "キャンセル";

/// 確かめのダイアログの本文（2 個以上のときは、このあとに空行と文書の名前が続く）。
pub const CONFIRM_BODY: &str = "保存しないと、変更は失われます。";

/// 2 個以上の文書の確かめのダイアログに名前を出す文書の数。これより多いときは最後の行を `ほか {k} 個` にする。
pub const LISTED_NAMES: usize = 10;

/// 書けなかった・ファイルがない・同期できていない文書を閉じるときのダイアログの題名。
pub const CANNOT_CLOSE_TITLE: &str = "閉じられません";

/// 閉じられないときのダイアログの、書かずに閉じるボタン。
pub const CLOSE_WITHOUT_SAVING: &str = "保存せずに閉じる";

/// 送り切りの返事が来なかった（画面に正本へ送れていない変更があるかもしれない）文書の、閉じられないときの本文。
pub const UNSYNCED_MESSAGE: &str =
    "本体と同期できていない変更があります。つながってから保存してください。";

/// 確かめのダイアログ。ボタンは右から `save`（既定。Return）・`cancel`（Esc）・左端に `dont_save`（Cmd+D）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirmation {
    pub title: String,
    pub body: String,
    pub save: &'static str,
    pub dont_save: &'static str,
    pub cancel: &'static str,
}

/// 未保存の文書 `targets`（出す順に並べて渡す）から、確かめのダイアログを作る。1 個のときの題名にはファイル名
/// （同じ名前のタブがあってもフォルダの名前を足さない）を、2 個以上のときの本文にはタブの名前を出す。
pub fn confirmation(targets: &[Target]) -> Confirmation {
    if let [target] = targets {
        return Confirmation {
            title: format!("“{}” への変更を保存しますか？", target.file_name),
            body: CONFIRM_BODY.to_owned(),
            save: SAVE,
            dont_save: DONT_SAVE,
            cancel: CANCEL,
        };
    }
    let names: Vec<String> = targets.iter().map(|t| t.name.clone()).collect();
    let mut lines: Vec<String> = Vec::new();
    if names.len() > LISTED_NAMES {
        lines.extend(names.iter().take(LISTED_NAMES).cloned());
        lines.push(format!("ほか {} 個", names.len() - LISTED_NAMES));
    } else {
        lines.extend(names.iter().cloned());
    }
    Confirmation {
        title: format!("保存していない変更のある文書が {} 個あります", names.len()),
        body: format!("{CONFIRM_BODY}\n\n{}", lines.join("\n")),
        save: SAVE_ALL,
        dont_save: DONT_SAVE,
        cancel: CANCEL,
    }
}

/// 閉じられないときのダイアログ。ボタンは `discard`（「保存せずに閉じる」）と `cancel`（「キャンセル」）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CannotClose {
    pub title: &'static str,
    pub body: String,
    pub discard: &'static str,
    pub cancel: &'static str,
}

impl CannotClose {
    fn new(body: String) -> Self {
        Self {
            title: CANNOT_CLOSE_TITLE,
            body,
            discard: CLOSE_WITHOUT_SAVING,
            cancel: CANCEL,
        }
    }
}

/// 閉じる対象の 1 つの文書。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// 文書の ID。
    pub document: String,
    /// ファイル名（1 個の文書の確かめのダイアログの題名に出す）。
    pub file_name: String,
    /// タブの名前（2 個以上の文書の確かめのダイアログの本文に出す。同じ名前のタブがあればフォルダの名前を足したもの）。
    pub name: String,
}

/// 確かめのダイアログで押したボタン。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// 「保存」「すべて保存」。
    Save,
    /// 「保存しない」。
    DontSave,
    /// 「キャンセル」。
    Cancel,
}

/// 次にすること。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// 確かめのダイアログを出す。`documents` はダイアログに出す文書（1 個のときはそのタブを選んでから出す）。
    Confirm {
        documents: Vec<String>,
        dialog: Confirmation,
    },
    /// 文書 `document` のタブを選んでから、閉じられないときのダイアログを出す。
    CannotClose {
        document: String,
        dialog: CannotClose,
    },
    /// 対象の文書を書かずに閉じる（終了なら終わる）。
    Close,
    /// やめる。何も閉じない。
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Waiting {
    Confirm(Vec<String>),
    CannotClose(String),
}

/// 1 回の閉じる・終了の確かめ。
#[derive(Debug, Default)]
pub struct CloseFlow {
    /// 送り切りの返事が来なかった文書。
    unsynced: HashSet<String>,
    /// 確かめのダイアログに出した文書。
    confirmed: HashSet<String>,
    /// 閉じられないときのダイアログで「保存せずに閉じる」を押した文書。
    discarded: HashSet<String>,
    /// 閉じられない理由（ダイアログの本文）。確かめの「保存」で書けなかった文書と、同期できていない文書。
    problems: HashMap<String, String>,
    waiting: Option<Waiting>,
    cancelled: bool,
}

impl CloseFlow {
    /// 送り切りの返事が来なかった文書 `unsynced` で始める。
    pub fn new(unsynced: impl IntoIterator<Item = String>) -> Self {
        Self {
            unsynced: unsynced.into_iter().collect(),
            ..Self::default()
        }
    }

    /// 閉じる対象の今の文書 `targets`（確かめのダイアログ・閉じられないときのダイアログを出す順）から、次にすることを
    /// 決める。返したダイアログへの答えを受け取るまで、同じものを返す。
    pub fn next(&mut self, windows: &DocumentWindows, targets: &[Target]) -> Step {
        if self.cancelled {
            return Step::Cancelled;
        }
        if let Some(waiting) = &self.waiting {
            return match waiting.clone() {
                Waiting::Confirm(documents) => {
                    let shown = targets_of(targets, &documents);
                    Step::Confirm {
                        documents,
                        dialog: confirmation(&shown),
                    }
                }
                Waiting::CannotClose(document) => self.cannot_close(windows, document),
            };
        }
        // ファイルが見つからない文書は数えず、閉じられないときのダイアログに回す。
        let unsaved: Vec<Target> = targets
            .iter()
            .filter(|t| !self.confirmed.contains(&t.document))
            .filter(|t| {
                windows.save_status(&t.document).is_some_and(|status| {
                    !status.missing && (status.dirty || self.unsynced.contains(&t.document))
                })
            })
            .cloned()
            .collect();
        if !unsaved.is_empty() {
            let documents: Vec<String> = unsaved.iter().map(|t| t.document.clone()).collect();
            self.waiting = Some(Waiting::Confirm(documents.clone()));
            return Step::Confirm {
                documents,
                dialog: confirmation(&unsaved),
            };
        }
        let problem = targets.iter().find(|t| {
            !self.discarded.contains(&t.document)
                && (self.problems.contains_key(&t.document)
                    || windows
                        .save_status(&t.document)
                        .is_some_and(|status| status.missing))
        });
        match problem {
            Some(target) => {
                let document = target.document.clone();
                self.waiting = Some(Waiting::CannotClose(document.clone()));
                self.cannot_close(windows, document)
            }
            None => Step::Close,
        }
    }

    fn cannot_close(&self, windows: &DocumentWindows, document: String) -> Step {
        let body = match self.problems.get(&document) {
            Some(body) => body.clone(),
            None => {
                let missing = windows
                    .save_status(&document)
                    .is_some_and(|status| status.missing);
                debug_assert!(missing, "閉じられない理由がない");
                MISSING_MESSAGE.to_owned()
            }
        };
        Step::CannotClose {
            document,
            dialog: CannotClose::new(body),
        }
    }

    /// 確かめのダイアログで `answer` が押された。「保存」「すべて保存」なら、ダイアログに出した文書を今の内容で書く
    /// （ファイルがなくなっていれば作らない）。書けなかった文書と同期できていない文書は、閉じられないときのダイアログに
    /// 回す。「保存しない」なら、同期できていない文書も書かずにそのまま閉じる。
    pub fn confirmed(&mut self, windows: &DocumentWindows, answer: Answer) {
        let Some(Waiting::Confirm(documents)) = self.waiting.take() else {
            return;
        };
        match answer {
            Answer::Cancel => self.cancelled = true,
            Answer::Save | Answer::DontSave => {
                for document in documents {
                    if answer == Answer::DontSave {
                        // 変更を捨てると決めたので、同期できていない分が含まれても尋ね直さずに閉じる（SYNC-015）。
                        self.discarded.insert(document.clone());
                    } else if let Err(e) = windows.write_for_close(&document) {
                        // 本文は `保存できません: {理由}`（ファイルがなくなっていれば「ファイルが見つかりません」）。
                        self.problems.insert(document.clone(), e.message());
                    } else if self.unsynced.contains(&document) {
                        self.problems
                            .insert(document.clone(), UNSYNCED_MESSAGE.to_owned());
                    }
                    self.confirmed.insert(document);
                }
            }
        }
    }

    /// 閉じられないときのダイアログで、「保存せずに閉じる」（`discard`）か「キャンセル」が押された。
    pub fn cannot_close_answered(&mut self, discard: bool) {
        let Some(Waiting::CannotClose(document)) = self.waiting.take() else {
            return;
        };
        if discard {
            self.problems.remove(&document);
            self.discarded.insert(document);
        } else {
            self.cancelled = true;
        }
    }
}

fn targets_of(targets: &[Target], documents: &[String]) -> Vec<Target> {
    documents
        .iter()
        .map(|document| {
            targets
                .iter()
                .find(|t| &t.document == document)
                .cloned()
                .unwrap_or_else(|| Target {
                    document: document.clone(),
                    file_name: document.clone(),
                    name: document.clone(),
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use yrs::{Text, Transact};

    use super::*;
    use crate::document::{CONTENT, Document, Registry};
    use crate::tabs::tab_names;

    fn target(name: &str) -> Target {
        Target {
            document: name.to_owned(),
            file_name: name.to_owned(),
            name: name.to_owned(),
        }
    }

    fn targets(names: &[String]) -> Vec<Target> {
        names.iter().map(|name| target(name)).collect()
    }

    fn append(document: &Document, chunk: &str) {
        let state = document.lock();
        let text = state.doc().get_or_insert_text(CONTENT);
        let len = text.len(&state.doc().transact());
        text.insert(&mut state.doc().transact_mut(), len, chunk);
    }

    struct Fixture {
        dir: tempfile::TempDir,
        _registry: Registry,
        windows: DocumentWindows,
        targets: Vec<Target>,
    }

    impl Fixture {
        fn new(names: &[&str]) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let registry = Registry::new();
            let windows = DocumentWindows::new();
            let paths: Vec<std::path::PathBuf> = names
                .iter()
                .map(|name| {
                    let path = dir.path().join(name);
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(&path, "a").unwrap();
                    path
                })
                .collect();
            let refs: Vec<&std::path::Path> = paths.iter().map(|p| p.as_path()).collect();
            let targets = paths
                .iter()
                .zip(tab_names(&refs))
                .map(|(path, name)| {
                    let document = windows.open(&registry, path).unwrap().label;
                    Target {
                        file_name: windows.document(&document).unwrap().name(),
                        document,
                        name,
                    }
                })
                .collect();
            Self {
                dir,
                _registry: registry,
                windows,
                targets,
            }
        }

        fn edit(&self, index: usize, chunk: &str) {
            append(
                &self
                    .windows
                    .document(&self.targets[index].document)
                    .unwrap(),
                chunk,
            );
        }

        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.dir.path().join(name)).unwrap()
        }

        fn id(&self, index: usize) -> String {
            self.targets[index].document.clone()
        }
    }

    #[test]
    fn 確かめのダイアログの文言() {
        let one = confirmation(&[target("a.md")]);
        assert_eq!(one.title, "“a.md” への変更を保存しますか？");
        assert_eq!(one.body, "保存しないと、変更は失われます。");
        assert_eq!(
            (one.save, one.dont_save, one.cancel),
            ("保存", "保存しない", "キャンセル")
        );

        let two = confirmation(&[target("a.md"), target("b.md")]);
        assert_eq!(two.title, "保存していない変更のある文書が 2 個あります");
        assert_eq!(two.body, "保存しないと、変更は失われます。\n\na.md\nb.md");
        assert_eq!(two.save, "すべて保存");
    }

    #[test]
    fn 名前は_10_個まで出し_それより多ければ_ほか_k_個_にする() {
        let names: Vec<String> = (1..=12).map(|i| format!("{i}.md")).collect();
        let dialog = confirmation(&targets(&names));
        let lines: Vec<&str> = dialog.body.lines().collect();
        assert_eq!(dialog.title, "保存していない変更のある文書が 12 個あります");
        assert_eq!(lines.len(), 2 + 10 + 1);
        assert_eq!(lines[2], "1.md");
        assert_eq!(lines[11], "10.md");
        assert_eq!(lines[12], "ほか 2 個");
        let ten: Vec<String> = (1..=10).map(|i| format!("{i}.md")).collect();
        assert!(!confirmation(&targets(&ten)).body.contains("ほか"));
    }

    #[test]
    fn 同じ名前のタブがあっても_1_個の題名はファイル名だけ_2_個以上の本文はタブの名前() {
        let f = Fixture::new(&["x/a.md", "y/a.md"]);
        assert_eq!(f.targets[0].name, "a.md — x");
        f.edit(0, "1");
        let mut flow = CloseFlow::new([]);
        let Step::Confirm { documents, dialog } = flow.next(&f.windows, &f.targets) else {
            panic!("確かめる");
        };
        assert_eq!(documents, [f.id(0)]);
        assert_eq!(dialog.title, "“a.md” への変更を保存しますか？");
        let again = flow.next(&f.windows, &f.targets);
        assert!(
            matches!(again, Step::Confirm { dialog, .. } if dialog.title == "“a.md” への変更を保存しますか？")
        );
        flow.confirmed(&f.windows, Answer::Cancel);

        f.edit(1, "2");
        let mut flow = CloseFlow::new([]);
        let Step::Confirm { dialog, .. } = flow.next(&f.windows, &f.targets) else {
            panic!("確かめる");
        };
        assert_eq!(
            dialog.body,
            "保存しないと、変更は失われます。\n\na.md — x\na.md — y"
        );
    }

    #[test]
    fn 未保存がなければ確かめずに閉じる() {
        let f = Fixture::new(&["a.md"]);
        let mut flow = CloseFlow::new([]);
        assert_eq!(flow.next(&f.windows, &f.targets), Step::Close);
    }

    #[test]
    fn 保存なら書いてから閉じ_保存しないなら書かずに閉じる() {
        let f = Fixture::new(&["a.md", "b.md", "c.md"]);
        f.edit(0, "1");
        f.edit(2, "3");
        let mut flow = CloseFlow::new([]);

        let Step::Confirm { documents, dialog } = flow.next(&f.windows, &f.targets) else {
            panic!("確かめる");
        };
        assert_eq!(documents, [f.id(0), f.id(2)]);
        assert_eq!(
            dialog.body,
            "保存しないと、変更は失われます。\n\na.md\nc.md"
        );
        assert_eq!(
            flow.next(&f.windows, &f.targets),
            Step::Confirm { documents, dialog }
        );
        flow.confirmed(&f.windows, Answer::Save);

        assert_eq!(flow.next(&f.windows, &f.targets), Step::Close);
        assert_eq!(
            (f.read("a.md"), f.read("b.md"), f.read("c.md")),
            ("a1".into(), "a".into(), "a3".into())
        );

        let g = Fixture::new(&["a.md"]);
        g.edit(0, "1");
        let mut flow = CloseFlow::new([]);
        assert!(matches!(
            flow.next(&g.windows, &g.targets),
            Step::Confirm { .. }
        ));
        flow.confirmed(&g.windows, Answer::DontSave);
        assert_eq!(flow.next(&g.windows, &g.targets), Step::Close);
        assert_eq!(g.read("a.md"), "a");
    }

    #[test]
    fn キャンセルなら何も閉じない() {
        let f = Fixture::new(&["a.md"]);
        f.edit(0, "1");
        let mut flow = CloseFlow::new([]);
        flow.next(&f.windows, &f.targets);
        flow.confirmed(&f.windows, Answer::Cancel);
        assert_eq!(flow.next(&f.windows, &f.targets), Step::Cancelled);
        assert_eq!(f.read("a.md"), "a");
    }

    #[test]
    fn 出している間に未保存になった文書はその文書だけで確かめ直す() {
        let f = Fixture::new(&["a.md", "b.md"]);
        f.edit(0, "1");
        let mut flow = CloseFlow::new([]);
        assert!(matches!(
            flow.next(&f.windows, &f.targets),
            Step::Confirm { .. }
        ));
        f.edit(1, "2");
        flow.confirmed(&f.windows, Answer::DontSave);

        let Step::Confirm { documents, dialog } = flow.next(&f.windows, &f.targets) else {
            panic!("b.md を確かめ直す");
        };
        assert_eq!(documents, [f.id(1)]);
        assert_eq!(dialog.title, "“b.md” への変更を保存しますか？");
        flow.confirmed(&f.windows, Answer::Save);
        assert_eq!(flow.next(&f.windows, &f.targets), Step::Close);
        assert_eq!((f.read("a.md"), f.read("b.md")), ("a".into(), "a2".into()));
    }

    #[cfg(unix)]
    #[test]
    fn 書けなかった文書は閉じられないと尋ね_保存せずに閉じるかキャンセル() {
        use std::os::unix::fs::PermissionsExt;
        let f = Fixture::new(&["a.md", "b.md"]);
        let a = f.dir.path().join("a.md");
        fs::set_permissions(&a, fs::Permissions::from_mode(0o444)).unwrap();
        if fs::OpenOptions::new().write(true).open(&a).is_ok() {
            eprintln!("root で動いているので飛ばす");
            return;
        }
        f.edit(0, "1");
        f.edit(1, "2");
        let mut flow = CloseFlow::new([]);
        flow.next(&f.windows, &f.targets);
        flow.confirmed(&f.windows, Answer::Save);

        let step = flow.next(&f.windows, &f.targets);
        assert_eq!(
            step,
            Step::CannotClose {
                document: f.id(0),
                dialog: CannotClose {
                    title: "閉じられません",
                    body: "保存できません: 書き込みの権限がありません".into(),
                    discard: "保存せずに閉じる",
                    cancel: "キャンセル",
                },
            }
        );
        assert_eq!(f.read("b.md"), "a2");
        flow.cannot_close_answered(true);
        assert_eq!(flow.next(&f.windows, &f.targets), Step::Close);

        let mut cancelled = CloseFlow::new([]);
        cancelled.next(&f.windows, &f.targets);
        cancelled.confirmed(&f.windows, Answer::Save);
        assert!(matches!(
            cancelled.next(&f.windows, &f.targets),
            Step::CannotClose { .. }
        ));
        cancelled.cannot_close_answered(false);
        assert_eq!(cancelled.next(&f.windows, &f.targets), Step::Cancelled);
        fs::set_permissions(&a, fs::Permissions::from_mode(0o644)).unwrap();
    }

    #[test]
    fn ファイルが見つからない文書は数えずに閉じられないと尋ねる() {
        let f = Fixture::new(&["a.md"]);
        fs::remove_file(f.dir.path().join("a.md")).unwrap();
        f.windows.check_file(&f.id(0));
        f.edit(0, "1");
        let mut flow = CloseFlow::new([]);

        let Step::CannotClose { dialog, .. } = flow.next(&f.windows, &f.targets) else {
            panic!("確かめずに尋ねる");
        };
        assert_eq!(dialog.body, "ファイルが見つかりません");
        flow.cannot_close_answered(true);
        assert_eq!(flow.next(&f.windows, &f.targets), Step::Close);
        assert!(!f.dir.path().join("a.md").exists());
    }

    #[test]
    fn 同期できていない文書は確かめの対象にし_保存のあとに閉じられないと尋ねる() {
        let f = Fixture::new(&["a.md"]);
        let mut flow = CloseFlow::new([f.id(0)]);

        assert!(matches!(
            flow.next(&f.windows, &f.targets),
            Step::Confirm { .. }
        ));
        flow.confirmed(&f.windows, Answer::Save);
        let Step::CannotClose { dialog, .. } = flow.next(&f.windows, &f.targets) else {
            panic!("尋ねる");
        };
        assert_eq!(
            dialog.body,
            "本体と同期できていない変更があります。つながってから保存してください。"
        );
        flow.cannot_close_answered(false);
        assert_eq!(flow.next(&f.windows, &f.targets), Step::Cancelled);
    }

    #[test]
    fn 同期できていない文書でも保存しないなら尋ね直さずに書かずに閉じる() {
        let f = Fixture::new(&["a.md"]);
        f.edit(0, "1");
        let mut flow = CloseFlow::new([f.id(0)]);

        assert!(matches!(
            flow.next(&f.windows, &f.targets),
            Step::Confirm { .. }
        ));
        flow.confirmed(&f.windows, Answer::DontSave);
        assert_eq!(flow.next(&f.windows, &f.targets), Step::Close);
        assert_eq!(f.read("a.md"), "a");
    }
}
