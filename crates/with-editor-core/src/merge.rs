//! 外部の変更を文書に入れるための差分（`docs/spec/files.md` の「外部の変更」）。
//!
//! 最後に書いた内容（`base`）からファイルの新しい内容（`theirs`）への文字の単位の差分を取り、その位置を `base` の上で
//! 決めてから、今の文書の内容（`ours`。人間・エージェントがまだファイルに書いていない文字を含む）の上の位置に移す。
//! `ours` で入れた文字は消さず、`ours` で消した文字は戻さない。
//!
//! 未保存の変更がある文書では、`base` から `ours` への変更と `base` から `theirs` への変更が行の単位で重なるか
//! （[`overlaps`]）で決め、重ならなければ同じく [`rebase`] で入れる。重なるときに「ディスクの内容にする」を選んだら、
//! 今の内容からファイルの内容への差分（[`changes`]）をそのまま入れる
//! （`docs/adr/2026-11-29-external-change-merge-unless-overlapping.md`）。

use std::time::{Duration, Instant};

use similar::{Algorithm, DiffOp, capture_diff_slices_deadline};

/// 差分を取るのにかける時間の上限。過ぎたら最小でない（大きめの）差分で済ませる。
const DIFF_DEADLINE: Duration = Duration::from_millis(500);

/// `ours` の上の 1 つの書き換え。位置と長さは文字（`char`）の単位。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Splice {
    /// 書き換える位置（`ours` の文字の位置）。
    pub start: usize,
    /// `start` から消す文字の数。
    pub delete: usize,
    /// `start` に入れる文字列。
    pub insert: String,
}

/// `base` から `theirs` への差分を `ours` の上の書き換えにする。位置の大きいものから並べて返すので、前から順に
/// 当てれば、どれも `ours` の位置のまま当てられる。
pub fn rebase(base: &str, ours: &str, theirs: &str) -> Vec<Splice> {
    let base: Vec<char> = base.chars().collect();
    let ours: Vec<char> = ours.chars().collect();
    let theirs: Vec<char> = theirs.chars().collect();
    let (positions, survives) = map_base_to_ours(&base, &ours);

    let mut splices = Vec::new();
    // `base` の [from, to) のうち `ours` に残っている文字を消す。`ours` の中で続いている文字はまとめる。
    let delete_surviving = |from: usize, to: usize, splices: &mut Vec<Splice>| {
        let mut i = from;
        while i < to {
            if !survives[i] {
                i += 1;
                continue;
            }
            let start = positions[i];
            let mut len = 1;
            while i + len < to && survives[i + len] && positions[i + len] == start + len {
                len += 1;
            }
            splices.push(Splice {
                start,
                delete: len,
                insert: String::new(),
            });
            i += len;
        }
    };
    for op in diff(&base, &theirs) {
        match op {
            DiffOp::Equal { .. } => {}
            DiffOp::Delete {
                old_index, old_len, ..
            } => delete_surviving(old_index, old_index + old_len, &mut splices),
            DiffOp::Insert {
                old_index,
                new_index,
                new_len,
            } => splices.push(Splice {
                start: positions[old_index],
                delete: 0,
                insert: theirs[new_index..new_index + new_len].iter().collect(),
            }),
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => {
                splices.push(Splice {
                    start: positions[old_index],
                    delete: 0,
                    insert: theirs[new_index..new_index + new_len].iter().collect(),
                });
                delete_surviving(old_index, old_index + old_len, &mut splices);
            }
        }
    }
    // 位置の大きいものから。同じ位置では、消すものを入れるものより先に当てる（入れた文字を消さない）。
    splices.sort_by(|a, b| {
        b.start
            .cmp(&a.start)
            .then_with(|| (a.delete == 0).cmp(&(b.delete == 0)))
    });
    splices
}

/// `from` から `to` への文字の単位の差分（similar の Myers）を `from` の上の書き換えにする。並びは [`rebase`] と同じく
/// 位置の大きいものからで、前から順に当てると `to` になる。変わらない部分には触れない。
pub fn changes(from: &str, to: &str) -> Vec<Splice> {
    let from: Vec<char> = from.chars().collect();
    let to: Vec<char> = to.chars().collect();
    let mut splices: Vec<Splice> = diff(&from, &to)
        .into_iter()
        .filter_map(|op| match op {
            DiffOp::Equal { .. } => None,
            DiffOp::Delete {
                old_index, old_len, ..
            } => Some(Splice {
                start: old_index,
                delete: old_len,
                insert: String::new(),
            }),
            DiffOp::Insert {
                old_index,
                new_index,
                new_len,
            } => Some(Splice {
                start: old_index,
                delete: 0,
                insert: to[new_index..new_index + new_len].iter().collect(),
            }),
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => Some(Splice {
                start: old_index,
                delete: old_len,
                insert: to[new_index..new_index + new_len].iter().collect(),
            }),
        })
        .collect();
    splices.reverse();
    splices
}

/// `base` の各文字の境目（0..=len）が `ours` のどの位置に当たるかと、`base` の各文字が `ours` に残っているか。
/// `ours` で消された文字の境目は、消された場所（`ours` で代わりに入った文字があればその後ろ）に寄せる。
/// `ours` で入った文字のすぐ後ろの境目は、入った文字の後ろ（次の `base` の文字の前）に当てる。
fn map_base_to_ours(base: &[char], ours: &[char]) -> (Vec<usize>, Vec<bool>) {
    let mut positions = vec![ours.len(); base.len() + 1];
    let mut survives = vec![false; base.len()];
    for op in diff(base, ours) {
        match op {
            DiffOp::Equal {
                old_index,
                new_index,
                len,
            } => {
                for k in 0..len {
                    positions[old_index + k] = new_index + k;
                    survives[old_index + k] = true;
                }
            }
            DiffOp::Delete {
                old_index,
                old_len,
                new_index,
            } => {
                for k in 0..old_len {
                    positions[old_index + k] = new_index;
                }
            }
            DiffOp::Insert { .. } => {}
            DiffOp::Replace {
                old_index,
                old_len,
                new_index,
                new_len,
            } => {
                for k in 0..old_len {
                    positions[old_index + k] = new_index + new_len;
                }
            }
        }
    }
    (positions, survives)
}

fn diff(old: &[char], new: &[char]) -> Vec<DiffOp> {
    capture_diff_slices_deadline(
        Algorithm::Myers,
        old,
        new,
        Some(Instant::now() + DIFF_DEADLINE),
    )
}

/// `base`（最後に書いた内容）から `ours`（今の本文）への変更と、`base` から `theirs`（ファイルの内容）への変更が
/// 重なるか（`docs/spec/files.md` の「重なりの判定」）。どちらも行の単位の差分（similar の行の Myers。時間の上限は
/// 文字の差分と同じ）の塊を `base` の行の範囲で表し、同じ行にかかるか隣り合う（間に変わらない行がない）組が
/// あれば重なるとする。行の間に入れただけの塊は、前と後ろの行に隣り合う。差分を時間の上限で打ち切ったら重なるとする。
pub fn overlaps(base: &str, ours: &str, theirs: &str) -> bool {
    let deadline = Instant::now() + DIFF_DEADLINE;
    let base: Vec<&str> = base.split_inclusive('\n').collect();
    let ours: Vec<&str> = ours.split_inclusive('\n').collect();
    let theirs: Vec<&str> = theirs.split_inclusive('\n').collect();
    let mine = changed_lines(&base, &ours, deadline);
    let other = changed_lines(&base, &theirs, deadline);
    if Instant::now() >= deadline {
        // 打ち切った差分は最小でなく、塊が広くも狭くもなりうる。
        return true;
    }
    mine.iter()
        .any(|a| other.iter().any(|b| a.start <= b.end && b.start <= a.end))
}

/// `old` から `new` への行の差分の、変えた行の塊（`old` の行の範囲。入れただけの塊は空の範囲）。
fn changed_lines(old: &[&str], new: &[&str], deadline: Instant) -> Vec<std::ops::Range<usize>> {
    capture_diff_slices_deadline(Algorithm::Myers, old, new, Some(deadline))
        .into_iter()
        .filter(|op| !matches!(op, DiffOp::Equal { .. }))
        .map(|op| op.old_range())
        .collect()
}

/// 1 回の取り込みのまとまりがこの数を超えたら、取り込みの全体を 1 つのまとまりにする
/// （`docs/spec/agent-edits.md` の「アプリの外の編集」の「まとまり」）。
pub const MAX_HUNKS: usize = 20;

/// 1 回の取り込みの書き換えのまとまり（アプリの外の編集の 1 件）。位置は `ours` の文字の単位。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    /// まとまりの始まり（最初の書き換えの始まり）。
    pub start: usize,
    /// まとまりの終わり（最後の書き換えの終わり）。`ours[start..end]` が消したテキスト。
    pub end: usize,
    /// 書き換えたあとの `start..end` のテキスト（間の変えていないテキストを含む）。入れたテキスト。
    pub insert: String,
}

/// `splices`（[`rebase`] の順）を、`ours` の上で前から順に見て、間の変えていないテキストの改行が 1 つ以下なら
/// 同じまとまりにし、2 つ以上なら分ける。まとまりが [`MAX_HUNKS`] を超えたら全体を 1 つにする。前から順に返す。
pub fn hunks(ours: &str, splices: &[Splice]) -> Vec<Hunk> {
    let ours: Vec<char> = ours.chars().collect();
    let mut ascending: Vec<&Splice> = splices.iter().collect();
    // 前から。同じ位置では入れるものを先にする（当てたあとの本文で、入れた文字が消した文字の位置に来る）。
    ascending.sort_by(|a, b| {
        a.start
            .cmp(&b.start)
            .then_with(|| (a.delete != 0).cmp(&(b.delete != 0)))
    });
    let gather = |group: &[&Splice]| {
        let start = group[0].start;
        let mut cursor = start;
        let mut insert = String::new();
        for splice in group {
            insert.extend(&ours[cursor..splice.start]);
            insert.push_str(&splice.insert);
            cursor = splice.start + splice.delete;
        }
        Hunk {
            start,
            end: cursor,
            insert,
        }
    };
    let mut groups: Vec<&[&Splice]> = Vec::new();
    let mut from = 0;
    for i in 1..ascending.len() {
        let previous = ascending[i - 1];
        let gap = &ours[previous.start + previous.delete..ascending[i].start];
        if gap.iter().filter(|&&c| c == '\n').count() >= 2 {
            groups.push(&ascending[from..i]);
            from = i;
        }
    }
    if from < ascending.len() {
        groups.push(&ascending[from..]);
    }
    if groups.len() > MAX_HUNKS {
        return vec![gather(&ascending)];
    }
    groups.into_iter().map(gather).collect()
}

/// `text` に `splices`（[`rebase`] の順）を当てる（控えからの復元で開く前の本文を作るときと単体テスト。開いている
/// 文書には `Y.Text` の操作で当てる）。
pub fn apply(text: &str, splices: &[Splice]) -> String {
    let mut chars: Vec<char> = text.chars().collect();
    for splice in splices {
        chars.splice(
            splice.start..splice.start + splice.delete,
            splice.insert.chars(),
        );
    }
    chars.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn merge(base: &str, ours: &str, theirs: &str) -> String {
        apply(ours, &rebase(base, ours, theirs))
    }

    #[test]
    fn 書いていない変更がなければファイルの内容になる() {
        let base = "一行目\n二行目\n三行目\n";
        for theirs in [
            "一行目\n変更済み\n三行目\n",
            "",
            "まったく違う内容",
            "一行目\n二行目\n三行目\n四行目\n",
            "二行目\n",
        ] {
            assert_eq!(merge(base, base, theirs), theirs);
        }
    }

    #[test]
    fn 別の場所の変更は両方残る() {
        let base = "一行目\n二行目\n三行目\n";
        let ours = "一行目に追記\n二行目\n三行目\n";
        let theirs = "一行目\n二行目\n三行目を変更\n";

        assert_eq!(
            merge(base, ours, theirs),
            "一行目に追記\n二行目\n三行目を変更\n"
        );
    }

    #[test]
    fn 外部で消した範囲に入れた文字は消えない() {
        let base = "abcdef";
        // ours は c と d の間に X を入れた。theirs は bcde を消した。
        let ours = "abcXdef";
        let theirs = "af";

        assert_eq!(merge(base, ours, theirs), "aXf");
    }

    #[test]
    fn ours_で消した文字は戻らない() {
        let base = "abcdef";
        let ours = "abef";
        let theirs = "abcdeZf";

        assert_eq!(merge(base, ours, theirs), "abeZf");
    }

    #[test]
    fn 置き換えは消してから入れる() {
        let base = "古い文\n";
        let ours = "前に入れた古い文\n";
        let theirs = "新しい文\n";

        assert_eq!(merge(base, ours, theirs), "前に入れた新しい文\n");
    }

    #[test]
    fn 同じ境目に入れた文字は_ours_の後ろに入る() {
        let base = "ab";
        let ours = "aXb";
        let theirs = "aYb";

        assert_eq!(merge(base, ours, theirs), "aXYb");
    }

    #[test]
    fn 末尾に足したものは末尾に入る() {
        assert_eq!(merge("a", "a1", "a2"), "a12");
        assert_eq!(merge("", "x", "y"), "xy");
    }

    #[test]
    fn 位置は文字の単位() {
        let base = "絵🎉文字\n";
        let ours = "絵🎉文字\n追記";
        let theirs = "絵🎉の文字\n";

        assert_eq!(merge(base, ours, theirs), "絵🎉の文字\n追記");
    }

    #[test]
    fn changes_を当てると_to_になる() {
        for (from, to) in [
            ("一\n人間二\n三\n", "一\n二\n外の変更\n"),
            ("", "abc"),
            ("abc", ""),
            ("絵🎉文字", "絵の🎉字"),
            ("同じ", "同じ"),
        ] {
            assert_eq!(apply(from, &changes(from, to)), to, "{from:?} → {to:?}");
        }
    }

    #[test]
    fn changes_は変わらない部分に触れず位置の大きいものから並ぶ() {
        let splices = changes("一\n二\n三\n", "一\n二\n変更\n");

        assert_eq!(
            splices,
            [Splice {
                start: 4,
                delete: 1,
                insert: "変更".into(),
            }]
        );
        let many = changes("abcdef", "aBcdeF");
        let starts: Vec<_> = many.iter().map(|s| s.start).collect();
        assert_eq!(starts, [5, 1]);
    }

    fn lines(n: usize) -> String {
        (1..=n).map(|i| format!("行{i}\n")).collect()
    }

    /// `n` 行の本文のうち `changed` の行（1 から）を書き換えた内容。
    fn rewritten(n: usize, changed: impl Fn(usize) -> bool) -> String {
        (1..=n)
            .map(|i| {
                if changed(i) {
                    format!("変更{i}\n")
                } else {
                    format!("行{i}\n")
                }
            })
            .collect()
    }

    fn hunks_of(base: &str, theirs: &str) -> Vec<Hunk> {
        hunks(base, &rebase(base, base, theirs))
    }

    #[test]
    fn まとまりは消したテキストと入れたテキストを持つ() {
        let base = "一\n二\n三\n";

        assert_eq!(
            hunks_of(base, "一\n変更済み\n三\n"),
            [Hunk {
                start: 2,
                end: 3,
                insert: "変更済み".into(),
            }]
        );
    }

    #[test]
    fn 間に変わらない行があれば別のまとまりになる() {
        let base = lines(10);
        let theirs = rewritten(10, |i| i == 2 || i == 8);

        let found = hunks_of(&base, &theirs);

        assert_eq!(found.len(), 2);
        let chars: Vec<char> = base.chars().collect();
        let deleted = |h: &Hunk| chars[h.start..h.end].iter().collect::<String>();
        assert_eq!(deleted(&found[0]), "行");
        assert_eq!(found[0].insert, "変更");
        assert!(found[0].start < found[1].start, "前から順");
        // 当てると新しい内容になる。
        let mut out = String::new();
        let mut cursor = 0;
        for h in &found {
            out.extend(&chars[cursor..h.start]);
            out.push_str(&h.insert);
            cursor = h.end;
        }
        out.extend(&chars[cursor..]);
        assert_eq!(out, theirs);
    }

    #[test]
    fn 同じ行と隣の行の書き換えは_1_つにまとまる() {
        let found = hunks_of("赤い犬と白い猫\n", "青い犬と黒い猫\n");
        assert_eq!(
            found,
            [Hunk {
                start: 0,
                end: 5,
                insert: "青い犬と黒".into(),
            }]
        );
        assert_eq!(hunks_of(&lines(3), &rewritten(3, |i| i >= 2)).len(), 1);
        assert_eq!(
            hunks_of(&lines(4), &rewritten(4, |i| i == 1 || i == 4)).len(),
            2
        );
    }

    #[test]
    fn まとまりが_20_を超えたら全体を_1_つにする() {
        let base = lines(50);

        let odd = hunks_of(&base, &rewritten(50, |i| i % 2 == 1));
        let twenty = hunks_of(&base, &rewritten(50, |i| i % 2 == 1 && i <= 39));

        assert_eq!(odd.len(), 1);
        assert_eq!(twenty.len(), 20);
    }

    #[test]
    fn 同じ位置の消すものと入れるものは_1_つのまとまりになる() {
        let base = "abc";
        let ours = "abXc";
        let splices = rebase(base, ours, "aZc");

        assert_eq!(
            hunks(ours, &splices),
            [Hunk {
                start: 1,
                end: 2,
                insert: "Z".into(),
            }]
        );
        assert!(hunks("a", &[]).is_empty());
    }

    /// `一\n二\n三\n四\n五\n` の `n` 行目（1 から）を `text` に書き換えた内容。
    fn five_with(changes: &[(usize, &str)]) -> String {
        (1..=5)
            .map(|i| {
                let line = ["一", "二", "三", "四", "五"][i - 1];
                let changed = changes.iter().find(|(n, _)| *n == i).map(|(_, t)| *t);
                format!("{}\n", changed.unwrap_or(line))
            })
            .collect()
    }

    const FIVE: &str = "一\n二\n三\n四\n五\n";

    #[test]
    fn 間に変わらない行があれば重ならない() {
        assert!(!overlaps(
            FIVE,
            &five_with(&[(1, "一人間")]),
            &five_with(&[(4, "外の変更")])
        ));
        assert!(!overlaps(
            FIVE,
            &five_with(&[(2, "人間")]),
            &five_with(&[(4, "外")])
        ));
        assert!(
            !overlaps(FIVE, FIVE, &five_with(&[(3, "外")])),
            "自分の変更がない"
        );
    }

    #[test]
    fn 同じ行と隣の行は重なる() {
        assert!(overlaps(
            FIVE,
            &five_with(&[(3, "三人間")]),
            &five_with(&[(3, "外の変更")])
        ));
        assert!(overlaps(
            FIVE,
            &five_with(&[(2, "人間")]),
            &five_with(&[(3, "外")])
        ));
        assert!(overlaps(
            FIVE,
            &five_with(&[(3, "人間")]),
            &five_with(&[(2, "外")])
        ));
    }

    #[test]
    fn 行の間に入れた塊は前後の行に隣り合う() {
        let insert_after_second = |line: &str| format!("一\n二\n{line}\n三\n四\n五\n");
        // 同じ位置への挿入どうし。
        assert!(overlaps(
            FIVE,
            &insert_after_second("人間"),
            &insert_after_second("外")
        ));
        // 入れた位置の前の行・後ろの行の書き換え。
        assert!(overlaps(
            FIVE,
            &insert_after_second("人間"),
            &five_with(&[(2, "外")])
        ));
        assert!(overlaps(
            FIVE,
            &insert_after_second("人間"),
            &five_with(&[(3, "外")])
        ));
        // 間に変わらない行（3 行目）がある。
        assert!(!overlaps(
            FIVE,
            &insert_after_second("人間"),
            &five_with(&[(4, "外")])
        ));
        assert!(!overlaps(
            FIVE,
            &insert_after_second("人間"),
            "一\n二\n三\n外\n四\n五\n"
        ));
    }

    #[test]
    fn 改行のない最後の行に両方が書き足すと重なる() {
        assert!(overlaps("一\n二", "一\n二人間", "一\n二外"));
        assert!(overlaps("一\n二", "一\n二\n人間", "一\n二外"));
        assert!(overlaps("一\n二\n", "一\n二\n人間", "一\n二\n外"));
        assert!(!overlaps("一\n二\n三", "一人間\n二\n三", "一\n二\n三外"));
    }

    #[test]
    fn 空の文書に両方が書くと重なる() {
        assert!(overlaps("", "人間", "外"));
    }

    #[test]
    fn 書き換えは位置の大きいものから並ぶ() {
        let splices = rebase("abcdef", "abcdef", "aBcdeF");

        let starts: Vec<_> = splices.iter().map(|s| s.start).collect();
        let mut sorted = starts.clone();
        sorted.sort_by(|a, b| b.cmp(a));
        assert_eq!(starts, sorted);
    }
}
