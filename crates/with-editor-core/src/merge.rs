//! 外部の変更を文書に入れるための差分（`docs/spec/files.md` の「外部の変更」）。
//!
//! 最後に書いた内容（`base`）からファイルの新しい内容（`theirs`）への文字の単位の差分を取り、その位置を `base` の上で
//! 決めてから、今の文書の内容（`ours`。人間・エージェントがまだファイルに書いていない文字を含む）の上の位置に移す。
//! `ours` で入れた文字は消さず、`ours` で消した文字は戻さない（未保存の変更がない文書の取り込み）。
//!
//! 未保存の変更がある文書で「ディスクの内容にする」を選んだときは、今の内容からファイルの内容への差分（[`changes`]）を
//! そのまま入れる（`docs/adr/2026-11-29-external-change-ask-when-unsaved.md`）。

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

/// `text` に `splices`（[`rebase`] の順）を当てる（単体テスト用。文書には `Y.Text` の操作で当てる）。
#[cfg(test)]
fn apply(text: &str, splices: &[Splice]) -> String {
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

    #[test]
    fn 書き換えは位置の大きいものから並ぶ() {
        let splices = rebase("abcdef", "abcdef", "aBcdeF");

        let starts: Vec<_> = splices.iter().map(|s| s.start).collect();
        let mut sorted = starts.clone();
        sorted.sort_by(|a, b| b.cmp(a));
        assert_eq!(starts, sorted);
    }
}
