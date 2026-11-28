//! Markdown の見出しの判定（`docs/spec/mcp.md` の「見出しの判定」）。
//!
//! `get_outline` と、見出しを指定する編集（`replace_section`・`sectionEnd`）が同じ判定を使う。

use crate::lines;

/// 見出しのパスの区切り。
pub const PATH_SEPARATOR: &str = " > ";

/// 文書の中の 1 つの見出し。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// `#` の数（1〜6）。
    pub level: usize,
    /// 見出しの文。
    pub text: String,
    /// 見出しの行の番号（1 から）。
    pub line: usize,
    /// 上位の見出しから ` > ` でつないだパス。
    pub path: String,
}

/// フェンスで囲んだコードの開始の印。
#[derive(Debug, Clone, Copy)]
struct Fence {
    marker: char,
    len: usize,
}

/// 文書の見出しを、文書の中の順に返す。
pub fn headings(content: &str) -> Vec<Heading> {
    let mut headings = Vec::new();
    // 見出しのパスを作るための、いまの見出しの親の並び（レベルと文）。
    let mut ancestors: Vec<(usize, String)> = Vec::new();
    let mut fence: Option<Fence> = None;

    for (index, line) in lines::split(content).into_iter().enumerate() {
        if let Some(open) = fence {
            if closes_fence(line, open) {
                fence = None;
            }
            continue;
        }
        if let Some(open) = opens_fence(line) {
            fence = Some(open);
            continue;
        }
        let Some((level, text)) = atx_heading(line) else {
            continue;
        };
        if text.is_empty() {
            continue;
        }
        while ancestors.last().is_some_and(|(l, _)| *l >= level) {
            ancestors.pop();
        }
        let path = ancestors
            .iter()
            .map(|(_, t)| t.as_str())
            .chain([text])
            .collect::<Vec<_>>()
            .join(PATH_SEPARATOR);
        ancestors.push((level, text.to_owned()));
        headings.push(Heading {
            level,
            text: text.to_owned(),
            line: index + 1,
            path,
        });
    }
    headings
}

/// 行頭の 0〜3 個のスペースを除いた残り。4 個以上なら `None`。
fn strip_indent(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches(' ');
    (line.len() - rest.len() <= 3).then_some(rest)
}

fn is_blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// ATX 見出しなら、レベルと文（空のこともある）を返す。
fn atx_heading(line: &str) -> Option<(usize, &str)> {
    let rest = strip_indent(line)?;
    let after_hashes = rest.trim_start_matches('#');
    let level = rest.len() - after_hashes.len();
    if !(1..=6).contains(&level) {
        return None;
    }
    if after_hashes.chars().next().is_some_and(|c| !is_blank(c)) {
        return None;
    }
    let text = after_hashes.trim_matches(is_blank);
    // 末尾の閉じの `#` の並びは、前に空白があるもの（または文が `#` だけのもの）だけを除く。
    let without_closing = text.trim_end_matches('#');
    let text = if without_closing.is_empty() || without_closing.ends_with(is_blank) {
        without_closing.trim_end_matches(is_blank)
    } else {
        text
    };
    Some((level, text))
}

/// フェンスの開始の行なら、その印を返す。
fn opens_fence(line: &str) -> Option<Fence> {
    let rest = strip_indent(line)?;
    let marker = rest.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let len = rest.len() - rest.trim_start_matches(marker).len();
    (len >= 3).then_some(Fence { marker, len })
}

/// `open` のフェンスを閉じる行か。同じ文字で同じ長さ以上の並びの後に空白しかない行。
fn closes_fence(line: &str, open: Fence) -> bool {
    let Some(rest) = strip_indent(line) else {
        return false;
    };
    let after = rest.trim_start_matches(open.marker);
    rest.len() - after.len() >= open.len && after.chars().all(is_blank)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(content: &str) -> Vec<(usize, String, usize, String)> {
        headings(content)
            .into_iter()
            .map(|h| (h.level, h.text, h.line, h.path))
            .collect()
    }

    fn h(level: usize, text: &str, line: usize, path: &str) -> (usize, String, usize, String) {
        (level, text.to_owned(), line, path.to_owned())
    }

    #[test]
    fn builds_paths_and_skips_fenced_code() {
        let content = "# 企画\n## 目的\n本文\n## リスク\n```\n# コード\n```\n";

        assert_eq!(
            summary(content),
            [
                h(1, "企画", 1, "企画"),
                h(2, "目的", 2, "企画 > 目的"),
                h(2, "リスク", 4, "企画 > リスク"),
            ]
        );
    }

    #[test]
    fn closing_hashes_indent_tags_empty_and_unclosed_fence() {
        let content = "# A ##\n### C\n    # 字下げ\n#タグ\n#\n```\n# 閉じない\n";

        assert_eq!(summary(content), [h(1, "A", 1, "A"), h(3, "C", 2, "A > C")]);
    }

    #[test]
    fn atx_heading_rules() {
        assert_eq!(atx_heading("   ## 三つの空白"), Some((2, "三つの空白")));
        assert_eq!(atx_heading("####### 七つ"), None);
        assert_eq!(atx_heading("##\tタブ  "), Some((2, "タブ")));
        assert_eq!(atx_heading("# C#"), Some((1, "C#")));
        assert_eq!(atx_heading("# 目的 #\t"), Some((1, "目的")));
        assert_eq!(atx_heading("# # #"), Some((1, "#")));
        assert_eq!(atx_heading("## ##"), Some((2, "")));
        assert_eq!(atx_heading("##"), Some((2, "")));
        assert_eq!(atx_heading("本文"), None);
    }

    #[test]
    fn fence_closes_only_with_same_marker_and_enough_length() {
        let content = "~~~~\n# 中1\n```\n# 中2\n~~~\n# 中3\n  ~~~~~ \n# 外\n";

        assert_eq!(summary(content), [h(1, "外", 8, "外")]);
    }

    #[test]
    fn sibling_and_upper_levels_pop_ancestors() {
        let content = "## 二\n# 一\n## 二の一\n### 三\n## 二の二\n";

        assert_eq!(
            summary(content),
            [
                h(2, "二", 1, "二"),
                h(1, "一", 2, "一"),
                h(2, "二の一", 3, "一 > 二の一"),
                h(3, "三", 4, "一 > 二の一 > 三"),
                h(2, "二の二", 5, "一 > 二の二"),
            ]
        );
    }
}
