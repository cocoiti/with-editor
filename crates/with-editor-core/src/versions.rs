//! 文書の版と、ほかの人の変更の記録（`docs/spec/mcp.md` の「版と重なりの確かめ」）。
//!
//! 版はアプリを起動してからのすべての文書の本文の変更の通し番号（[`Versions`]。登録簿が 1 つ持ち、文書が共有する）。
//! 文書ごとに、本文を変えた変更ごとに版・誰・変えた範囲を [`VersionLog`] に記録する。記録は正本の `Y.Text` の
//! 変更の知らせ（[`VersionLog::observe`]）から作るので、人間の同期・エージェントの編集・外部の変更の取り込みの
//! どれも同じに入る。範囲は yrs の `StickyIndex` で持ち、後の変更に追従させる
//! （`docs/adr/2026-11-29-mcp-edit-base-version-conflict.md`）。

use std::{
    collections::VecDeque,
    ops::Range,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
};

use yrs::{
    Assoc, IndexedSequence, Observable, Out, ReadTxn, StickyIndex, TextRef, TransactionMut,
    types::Delta,
};

use crate::{agent_edits::Editor, document::EXTERNAL_ORIGIN};

/// 文書ごとに持つ、ほかの人の変更の記録の数の上限。超えたら古いものから捨てる。
pub const MAX_CHANGES: usize = 10_000;

/// 変更の知らせを受け取るときの名前。
const OBSERVER: &str = "versions";

/// 版の通し番号。`clone` しても同じ番号を指す。
#[derive(Debug, Clone, Default)]
pub struct Versions(Arc<AtomicU64>);

impl Versions {
    /// 次の版の番号（1 から）を振る。
    pub fn next(&self) -> u64 {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// 今までに振った最も大きい番号（まだ振っていなければ 0）。
    pub fn current(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

/// 本文の変更をした側。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Author {
    /// 画面からの同期（人間がエージェントの編集を取り消したものを含む）。
    Human,
    /// エージェントの編集。
    Agent(Editor),
    /// 外部の変更の取り込みと「ディスクの内容にする」。
    External,
}

impl Author {
    /// エラーの文での言い方。
    pub fn describe(&self) -> String {
        match self {
            Self::Human => "人間".to_owned(),
            Self::Agent(editor) => format!("エージェント「{}」", editor.name),
            Self::External => crate::agent_edits::EXTERNAL_AGENT_NAME.to_owned(),
        }
    }
}

/// 1 回の本文の変更の記録。
#[derive(Debug, Clone)]
struct Change {
    version: u64,
    author: Author,
    /// 変えた範囲（か所ごと）。消しただけのか所は 1 点。
    ranges: Vec<(StickyIndex, StickyIndex)>,
}

/// `baseVersion` のあとの変更を確かめた結果、書けないとき。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Conflict {
    /// `baseVersion` が文書の開いたときの版より小さいか、そのあとの記録を捨てていて確かめられない。
    Unverifiable,
    /// `author` の変更が書く範囲に重なる（重なったもののうち最も古いもの）。
    Overlap { author: Author },
}

/// 1 つの文書の版と変更の記録。`clone` しても同じ記録を指す（正本の変更の知らせの中から書くため）。
#[derive(Debug, Clone)]
pub struct VersionLog(Arc<Mutex<LogState>>);

#[derive(Debug)]
struct LogState {
    versions: Versions,
    opened: u64,
    latest: u64,
    changes: VecDeque<Change>,
    /// 捨てた記録の最も大きい版（捨てていなければ 0）。
    dropped: u64,
    /// これから入れるエージェントの編集のトランザクションの出どころと、その編集の側・本文を変えないか。
    pending: Option<Pending>,
}

#[derive(Debug)]
struct Pending {
    origin: String,
    editor: Editor,
    unchanged: bool,
}

impl VersionLog {
    /// 文書を開いたときの記録。新しい番号を 1 つ振り、開いたときの版にする。
    pub fn open(versions: Versions) -> Self {
        let opened = versions.next();
        Self(Arc::new(Mutex::new(LogState {
            versions,
            opened,
            latest: opened,
            changes: VecDeque::new(),
            dropped: 0,
            pending: None,
        })))
    }

    fn state(&self) -> MutexGuard<'_, LogState> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `text` の変更の知らせを受け取り、本文を変えた変更ごとに版を振って記録する。
    pub fn observe(&self, text: &TextRef) {
        let log = self.clone();
        text.observe(OBSERVER, move |txn, event| {
            let ranges = changed_ranges(event.target(), txn, event.delta(txn));
            if !ranges.is_empty() {
                log.record(txn, ranges);
            }
        });
    }

    fn record(&self, txn: &TransactionMut<'_>, ranges: Vec<(StickyIndex, StickyIndex)>) {
        let mut state = self.state();
        let origin = txn.origin().map(|o| o.as_ref().to_vec());
        let author = match (&origin, state.pending.as_ref()) {
            (Some(o), Some(pending)) if o.as_slice() == pending.origin.as_bytes() => {
                if pending.unchanged {
                    return;
                }
                Author::Agent(pending.editor.clone())
            }
            (Some(o), _) if o.as_slice() == EXTERNAL_ORIGIN.as_bytes() => Author::External,
            _ => Author::Human,
        };
        let version = state.versions.next();
        state.latest = version;
        state.changes.push_back(Change {
            version,
            author,
            ranges,
        });
        while state.changes.len() > MAX_CHANGES {
            if let Some(dropped) = state.changes.pop_front() {
                state.dropped = dropped.version;
            }
        }
    }

    /// 出どころ `origin` のトランザクションで `editor` のエージェントの編集を入れる前に呼ぶ。`unchanged` なら
    /// 本文を変えない編集で、版を進めない。
    pub fn expect_agent_edit(&self, origin: &str, editor: Editor, unchanged: bool) {
        self.state().pending = Some(Pending {
            origin: origin.to_owned(),
            editor,
            unchanged,
        });
    }

    /// エージェントの編集を入れ終えたときに呼ぶ。
    pub fn finish_agent_edit(&self) {
        self.state().pending = None;
    }

    /// 文書の版（最後の変更の番号。変更がなければ開いたときの版）。
    pub fn version(&self) -> u64 {
        self.state().latest
    }

    /// アプリ全体で今までに振った最も大きい番号。
    pub fn current_overall(&self) -> u64 {
        self.state().versions.current()
    }

    /// `base` より大きい版の、`caller`（呼んだセッション）以外の変更の範囲が `target`（今の本文の上の UTF-16 の
    /// 範囲。空なら 1 点）に重なるか。`txn` は今の正本を読むトランザクション。
    pub fn check<T: ReadTxn>(
        &self,
        txn: &T,
        base: u64,
        caller: Option<&str>,
        target: Range<u32>,
    ) -> Result<(), Conflict> {
        self.check_any(txn, base, caller, std::slice::from_ref(&target))
            .map_err(|(_, conflict)| conflict)
    }

    /// [`Self::check`] を書く範囲 `targets` のどれか 1 つでも重なるかに広げたもの。重なるときは、`targets` の順で
    /// 最初に重なったものの番号（0 から）と、それに重なった変更のうち最も古いものを返す。確かめられないときの
    /// 番号は 0。
    pub fn check_any<T: ReadTxn>(
        &self,
        txn: &T,
        base: u64,
        caller: Option<&str>,
        targets: &[Range<u32>],
    ) -> Result<(), (usize, Conflict)> {
        let state = self.state();
        if base < state.opened || state.dropped > base {
            return Err((0, Conflict::Unverifiable));
        }
        // ほかの人の変更の範囲を、古い順に今の本文の上の位置にする。辿れない範囲は `None`（どこにでも重なるとみなす）。
        let mut changed: Vec<(Option<Range<u32>>, &Author)> = Vec::new();
        for change in state.changes.iter().filter(|c| c.version > base) {
            if matches!(&change.author, Author::Agent(editor) if editor.session_id.as_deref() == caller)
            {
                continue;
            }
            for (start, end) in &change.ranges {
                let range = match (start.get_offset(txn), end.get_offset(txn)) {
                    (Some(start), Some(end)) => Some(start.index..end.index.max(start.index)),
                    _ => None,
                };
                changed.push((range, &change.author));
            }
        }
        for (index, target) in targets.iter().enumerate() {
            let hit = changed
                .iter()
                .find(|(range, _)| range.as_ref().is_none_or(|range| overlap(range, target)));
            if let Some((_, author)) = hit {
                return Err((
                    index,
                    Conflict::Overlap {
                        author: (*author).clone(),
                    },
                ));
            }
        }
        Ok(())
    }
}

/// 2 つの範囲（空なら 1 点）が重なるか。1 文字以上どうしは共通の文字があるとき（端が接するだけでは重ならない）、
/// 1 点ともう一方は点がもう一方の中か端にあるとき、1 点どうしは同じ位置のとき。
pub fn overlap(a: &Range<u32>, b: &Range<u32>) -> bool {
    match (a.is_empty(), b.is_empty()) {
        (false, false) => a.start < b.end && b.start < a.end,
        (true, _) => b.start <= a.start && a.start <= b.end,
        (false, true) => a.start <= b.start && b.start <= a.end,
    }
}

/// 1 回の変更の `delta` から、変えたか所ごとの範囲（変更のあとの本文の位置）を `StickyIndex` にする。
/// 入れたテキストは始まりから終わりまで、消しただけのか所は 1 点。隣り合う消すと入れるは 1 か所にまとめる。
fn changed_ranges(
    text: &TextRef,
    txn: &TransactionMut<'_>,
    delta: &[Delta],
) -> Vec<(StickyIndex, StickyIndex)> {
    let mut spans: Vec<Range<u32>> = Vec::new();
    let mut current: Option<Range<u32>> = None;
    let mut position = 0u32;
    for change in delta {
        match change {
            Delta::Retain(len, _) => {
                spans.extend(current.take());
                position += len;
            }
            Delta::Inserted(value, _) => {
                let len = inserted_len(value);
                match current.as_mut() {
                    Some(span) if span.end == position => span.end = position + len,
                    _ => {
                        spans.extend(current.take());
                        current = Some(position..position + len);
                    }
                }
                position += len;
            }
            Delta::Deleted(_) => {
                if !matches!(&current, Some(span) if span.end == position) {
                    spans.extend(current.take());
                    current = Some(position..position);
                }
            }
        }
    }
    spans.extend(current);
    spans
        .into_iter()
        .filter_map(|span| {
            let start = text.sticky_index(txn, span.start, Assoc::After)?;
            let end = if span.is_empty() {
                start.clone()
            } else {
                text.sticky_index(txn, span.end, Assoc::Before)?
            };
            Some((start, end))
        })
        .collect()
}

/// 入れたものの長さ（UTF-16）。文字列でないもの（埋め込み）は 1。
fn inserted_len(value: &Out) -> u32 {
    match value {
        Out::Any(yrs::Any::String(s)) => {
            u32::try_from(s.encode_utf16().count()).expect("文書の長さは u32 に収まる")
        }
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yrs::{Doc, GetString, OffsetKind, Options, Text, Transact};

    fn doc(content: &str) -> (Doc, TextRef, VersionLog) {
        let doc = Doc::with_options(Options {
            offset_kind: OffsetKind::Utf16,
            ..Options::default()
        });
        let text = doc.get_or_insert_text("content");
        text.insert(&mut doc.transact_mut(), 0, content);
        let log = VersionLog::open(Versions::default());
        log.observe(&text);
        (doc, text, log)
    }

    fn check(doc: &Doc, log: &VersionLog, base: u64, target: Range<u32>) -> Result<(), Conflict> {
        log.check(&doc.transact(), base, Some("s"), target)
    }

    fn editor(session: &str) -> Editor {
        Editor {
            session_id: Some(session.into()),
            name: format!("{session}-agent"),
            color: "#2563eb",
        }
    }

    #[test]
    fn overlap_follows_the_spec_rules() {
        assert!(overlap(&(2..5), &(4..6)));
        assert!(!overlap(&(2..5), &(5..6)), "端が接するだけ");
        assert!(overlap(&(3..3), &(2..5)));
        assert!(overlap(&(5..5), &(2..5)), "点が端にある");
        assert!(overlap(&(2..5), &(2..2)));
        assert!(!overlap(&(6..6), &(2..5)));
        assert!(overlap(&(4..4), &(4..4)));
        assert!(!overlap(&(4..4), &(5..5)));
    }

    #[test]
    fn versions_are_shared_across_documents_and_start_at_open() {
        let versions = Versions::default();
        let a = VersionLog::open(versions.clone());
        let b = VersionLog::open(versions.clone());

        assert_eq!((a.version(), b.version()), (1, 2));
        assert_eq!(a.current_overall(), 2);
    }

    #[test]
    fn each_transaction_that_changes_the_text_advances_the_version() {
        let (doc, text, log) = doc("abc");
        let opened = log.version();

        text.insert(&mut doc.transact_mut(), 1, "x");
        assert_eq!(log.version(), opened + 1);
        // 本文を変えないトランザクションでは進めない。
        drop(doc.transact_mut());
        assert_eq!(log.version(), opened + 1);
        text.remove_range(&mut doc.transact_mut(), 0, 1);
        assert_eq!(log.version(), opened + 2);
    }

    #[test]
    fn human_change_overlapping_the_target_conflicts_only_after_base() {
        let (doc, text, log) = doc("一\n古い文\n三\n");
        let base = log.version();
        // 「古い」と「文」の間に打つ。
        text.insert(&mut doc.transact_mut(), 4, "とても");

        assert_eq!(
            check(&doc, &log, base, 2..8),
            Err(Conflict::Overlap {
                author: Author::Human
            })
        );
        assert_eq!(check(&doc, &log, log.version(), 2..8), Ok(()));
        // 離れた所（3 行目）とは重ならない。
        assert_eq!(check(&doc, &log, base, 9..10), Ok(()));
    }

    #[test]
    fn typed_then_deleted_text_leaves_a_point_that_still_conflicts() {
        let (doc, text, log) = doc("一\n古い文\n三\n");
        let base = log.version();
        text.insert(&mut doc.transact_mut(), 4, "とても");
        text.remove_range(&mut doc.transact_mut(), 4, 3);

        assert_eq!(text.get_string(&doc.transact()), "一\n古い文\n三\n");
        assert!(check(&doc, &log, base, 2..5).is_err());
    }

    #[test]
    fn own_agent_changes_are_not_conflicts_and_others_are() {
        let (doc, text, log) = doc("ab\n");
        let base = log.version();
        log.expect_agent_edit("edit-1", editor("s"), false);
        text.insert(&mut doc.transact_mut_with("edit-1"), 3, "追加\n");
        log.finish_agent_edit();

        assert_eq!(check(&doc, &log, base, 3..5), Ok(()));
        assert_eq!(
            log.check(&doc.transact(), base, Some("other"), 3..5),
            Err(Conflict::Overlap {
                author: Author::Agent(editor("s"))
            })
        );
    }

    #[test]
    fn unchanged_agent_edit_does_not_advance_the_version() {
        let (doc, text, log) = doc("ab");
        let before = log.version();
        log.expect_agent_edit("edit-1", editor("s"), true);
        {
            let mut txn = doc.transact_mut_with("edit-1");
            text.remove_range(&mut txn, 0, 1);
            text.insert(&mut txn, 0, "a");
        }
        log.finish_agent_edit();

        assert_eq!(log.version(), before);
    }

    #[test]
    fn external_origin_is_outside_the_app() {
        let (doc, text, log) = doc("ab");
        let base = log.version();
        text.insert(&mut doc.transact_mut_with(EXTERNAL_ORIGIN), 1, "x");

        assert_eq!(
            check(&doc, &log, base, 0..3),
            Err(Conflict::Overlap {
                author: Author::External
            })
        );
        assert_eq!(Author::External.describe(), "アプリの外");
    }

    #[test]
    fn base_before_open_or_dropped_records_is_unverifiable() {
        let versions = Versions::default();
        versions.next();
        let doc = Doc::new();
        let text = doc.get_or_insert_text("content");
        let log = VersionLog::open(versions);
        log.observe(&text);
        let opened = log.version();

        assert_eq!(
            log.check(&doc.transact(), opened - 1, None, 0..0),
            Err(Conflict::Unverifiable)
        );
        for _ in 0..=MAX_CHANGES {
            text.insert(&mut doc.transact_mut(), 0, "x");
        }
        let len = text.len(&doc.transact());
        assert_eq!(
            log.check(&doc.transact(), opened, None, len..len),
            Err(Conflict::Unverifiable),
            "最初の変更の記録を捨てた"
        );
        assert_eq!(
            log.check(&doc.transact(), log.version(), None, 0..len),
            Ok(())
        );
    }

    #[test]
    fn separate_places_in_one_change_are_separate_ranges() {
        let (doc, text, log) = doc("abcdef");
        let base = log.version();
        {
            let mut txn = doc.transact_mut();
            text.insert(&mut txn, 5, "Y");
            text.insert(&mut txn, 1, "X");
        }
        // 「aXbcdeYf」の X と Y の間の「cd」とは重ならない。
        assert_eq!(check(&doc, &log, base, 3..5), Ok(()));
        assert!(check(&doc, &log, base, 1..2).is_err());
        assert!(check(&doc, &log, base, 6..7).is_err());
    }

    #[test]
    fn check_any_names_the_first_overlapping_target_in_order() {
        let (doc, text, log) = doc("abcdef");
        let base = log.version();
        text.insert(&mut doc.transact_mut(), 4, "X");

        // 「abcdXef」: 0..2 は重ならず、4..5 と 3..4 は重なる。順で最初に重なったのは 2 つ目。
        assert_eq!(
            log.check_any(&doc.transact(), base, None, &[0..2, 4..5, 3..4]),
            Err((
                1,
                Conflict::Overlap {
                    author: Author::Human
                }
            ))
        );
        assert_eq!(
            log.check_any(&doc.transact(), base, None, &[0..2, 6..7]),
            Ok(())
        );
        assert_eq!(log.check_any(&doc.transact(), base, None, &[]), Ok(()));
    }

    #[test]
    fn ranges_are_counted_in_utf16() {
        let (doc, text, log) = doc("🎉ab");
        let base = log.version();
        text.insert(&mut doc.transact_mut(), 2, "🎉");

        // 「🎉🎉ab」の a は 4..5。
        assert_eq!(check(&doc, &log, base, 4..5), Ok(()));
        assert!(check(&doc, &log, base, 3..4).is_err());
    }
}
