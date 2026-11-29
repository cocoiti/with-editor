//! 編集のツールの位置の探し方と、入れるテキストの決め方（`docs/spec/mcp.md` の「ツール」「編集のツールの細部」）。
//!
//! ここは文書の今の内容（LF の文字列）だけを見て、どこを消して何を入れるか（[`Edit`]）を決める。
//! 正本（yrs）に入れるのと、記録を作るのは [`crate::document`] で行う。位置はバイトのオフセット。

use crate::{lines, outline};

/// 1 回の編集で、今の内容の `start..end` を `insert` に置き換える。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    /// 消し始める位置（バイト）。
    pub start: usize,
    /// 消し終える位置（バイト。含まない）。
    pub end: usize,
    /// 入れるテキスト（規則で足した改行を含む）。
    pub insert: String,
    /// `insert` の先頭のうち、文書の末尾が改行で終わらないために足した部分の長さ（バイト）。
    /// 結果の `startLine` には数えない。
    pub lead: usize,
}

impl Edit {
    fn new(start: usize, end: usize, insert: impl Into<String>) -> Self {
        Self {
            start,
            end,
            insert: insert.into(),
            lead: 0,
        }
    }

    /// `content` に当てた後の内容。
    pub fn apply(&self, content: &str) -> String {
        let mut edited =
            String::with_capacity(content.len() - (self.end - self.start) + self.insert.len());
        edited.push_str(&content[..self.start]);
        edited.push_str(&self.insert);
        edited.push_str(&content[self.end..]);
        edited
    }

    /// `content` に当てた後の内容で、入れたテキストの最初の文字と最後の文字の行（1 から）。
    /// 末尾の `\n` は最後の文字に数えない。入れたテキストが空なら、消した位置の行を両方に返す。
    pub fn lines(&self, content: &str) -> (usize, usize) {
        let edited = self.apply(content);
        let line_count = lines::count(&edited);
        let text = &self.insert[self.lead..];
        let start = self.start + self.lead;
        let start_line = (1 + edited[..start].matches('\n').count()).min(line_count);
        let body = text.strip_suffix('\n').unwrap_or(text);
        let end_line = (start_line + body.matches('\n').count()).min(line_count);
        (start_line, end_line)
    }
}

/// 位置が見つからなかった・1 つに決まらなかった理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    /// `input`（`oldText`・`before`・`after`）がどこにも一致しない。
    NotFound { input: &'static str },
    /// `input` が `count` か所に一致する。
    Ambiguous { input: &'static str, count: usize },
    /// 見出しが見つからない。
    HeadingNotFound,
    /// 見出しが 2 つ以上に当たる。当たった見出しのパスを文書の中の順に持つ。
    HeadingAmbiguous { paths: Vec<String> },
}

/// `insert_text` の位置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Position {
    /// アンカーの直前。
    Before(String),
    /// アンカーの直後。
    After(String),
    /// 文書の先頭。
    Start,
    /// 文書の末尾。
    End,
    /// 見出しの節の本文の末尾。
    SectionEnd(HeadingQuery),
}

/// 見出しの指定（`heading`・`sectionEnd`）を ` > ` で区切り、各部分の前後の空白を除いたもの。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadingQuery {
    parts: Vec<String>,
}

impl HeadingQuery {
    /// 見出しの指定を区切る。空の部分があれば `None`。
    pub fn parse(query: &str) -> Option<Self> {
        let parts: Vec<String> = query
            .split(outline::PATH_SEPARATOR)
            .map(|part| part.trim().to_owned())
            .collect();
        parts
            .iter()
            .all(|part| !part.is_empty())
            .then_some(Self { parts })
    }

    /// 見出しのパスの末尾の部分の並びが、指定の部分の並びと部分ごとに一致するか。
    fn matches(&self, path: &str) -> bool {
        let path: Vec<&str> = path.split(outline::PATH_SEPARATOR).map(str::trim).collect();
        path.len() >= self.parts.len()
            && path[path.len() - self.parts.len()..]
                .iter()
                .zip(&self.parts)
                .all(|(a, b)| *a == b)
    }
}

/// `replace_text`: `old_text` にちょうど 1 か所で一致する箇所を `new_text` に置き換える。
pub fn replace_text(content: &str, old_text: &str, new_text: &str) -> Result<Edit, EditError> {
    let start = find_once(content, old_text, "oldText")?;
    Ok(Edit::new(start, start + old_text.len(), new_text))
}

/// `needle` にちょうど 1 か所で一致する範囲（バイト）。一致の規則とエラーは `replace_text` の `oldText` と同じで、
/// エラーの入力の名前は `input`（`add_comment` の `anchorText`。`docs/spec/comments.md`）。
pub fn find_unique(
    content: &str,
    needle: &str,
    input: &'static str,
) -> Result<std::ops::Range<usize>, EditError> {
    let start = find_once(content, needle, input)?;
    Ok(start..start + needle.len())
}

/// `insert_text`: `position` に `text` を入れる。
pub fn insert_text(content: &str, position: &Position, text: &str) -> Result<Edit, EditError> {
    let at = match position {
        Position::Before(anchor) => find_once(content, anchor, "before")?,
        Position::After(anchor) => find_once(content, anchor, "after")? + anchor.len(),
        Position::Start => 0,
        Position::End => content.len(),
        Position::SectionEnd(query) => section(content, query)?.0.end,
    };
    let mut edit = Edit::new(at, at, text);
    if matches!(position, Position::SectionEnd(_)) {
        lead_newline_at_end(content, &mut edit);
    }
    Ok(edit)
}

/// `replace_section`: `heading` に当たる見出しの節の本文を `body` に置き換える。見出しの行は残す。
pub fn replace_section(
    content: &str,
    heading: &HeadingQuery,
    body: &str,
) -> Result<Edit, EditError> {
    let (range, _) = section(content, heading)?;
    let mut insert = body.to_owned();
    if !body.is_empty() && !body.ends_with('\n') && range.end < content.len() {
        insert.push('\n');
    }
    let mut edit = Edit::new(range.start, range.end, insert);
    lead_newline_at_end(content, &mut edit);
    Ok(edit)
}

/// 入れる位置が文書の末尾で、その手前が空でなく改行で終わらないときは、入れるテキストの前に `\n` を足す。
fn lead_newline_at_end(content: &str, edit: &mut Edit) {
    let before = &content[..edit.start];
    if !edit.insert.is_empty()
        && edit.end == content.len()
        && !before.is_empty()
        && !before.ends_with('\n')
    {
        edit.insert.insert(0, '\n');
        edit.lead = 1;
    }
}

/// `needle` がちょうど 1 か所に一致する位置。重なり合う一致も別々に数える。
fn find_once(content: &str, needle: &str, input: &'static str) -> Result<usize, EditError> {
    let mut found = None;
    let mut count = 0;
    let mut from = 0;
    while let Some(offset) = content[from..].find(needle) {
        let at = from + offset;
        found.get_or_insert(at);
        count += 1;
        // 次は一致の先頭の 1 文字の後ろから探す（重なり合う一致を数える）。
        from = at + content[at..].chars().next().map_or(1, char::len_utf8);
        if from > content.len() {
            break;
        }
    }
    match (found, count) {
        (Some(at), 1) => Ok(at),
        (None, _) => Err(EditError::NotFound { input }),
        (Some(_), count) => Err(EditError::Ambiguous { input, count }),
    }
}

/// `query` にちょうど 1 つ当たる見出しの、見出しのパス（`企画 > リスク` など）。
pub fn section_path(content: &str, query: &HeadingQuery) -> Result<String, EditError> {
    section(content, query).map(|(_, path)| path)
}

/// `query` にちょうど 1 つ当たる見出しの、節の本文の範囲（バイト）と見出しのパス。
fn section(
    content: &str,
    query: &HeadingQuery,
) -> Result<(std::ops::Range<usize>, String), EditError> {
    let headings = outline::headings(content);
    let found: Vec<usize> = headings
        .iter()
        .enumerate()
        .filter(|(_, heading)| query.matches(&heading.path))
        .map(|(index, _)| index)
        .collect();
    let index = match found.as_slice() {
        [index] => *index,
        [] => return Err(EditError::HeadingNotFound),
        many => {
            return Err(EditError::HeadingAmbiguous {
                paths: many.iter().map(|i| headings[*i].path.clone()).collect(),
            });
        }
    };
    let heading = &headings[index];
    let start = line_start(content, heading.line + 1);
    let end = headings[index + 1..]
        .iter()
        .find(|next| next.level <= heading.level)
        .map_or(content.len(), |next| line_start(content, next.line));
    Ok((start..end, heading.path.clone()))
}

/// `line` 行目（1 から）の先頭の位置（バイト）。文書の行より後なら文書の末尾。
fn line_start(content: &str, line: usize) -> usize {
    if line <= 1 {
        return 0;
    }
    content
        .match_indices('\n')
        .nth(line - 2)
        .map_or(content.len(), |(i, _)| i + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAN: &str = "# 企画\n## 目的\n本文\n## リスク\n```\n# コード\n```\n";

    fn query(q: &str) -> HeadingQuery {
        HeadingQuery::parse(q).unwrap()
    }

    fn applied(content: &str, edit: Result<Edit, EditError>) -> String {
        edit.unwrap().apply(content)
    }

    #[test]
    fn replace_text_replaces_the_single_match() {
        let content = "一\n古い文\n三\n";
        let edit = replace_text(content, "古い文", "新しい文").unwrap();

        assert_eq!(edit.apply(content), "一\n新しい文\n三\n");
        assert_eq!(edit.lines(content), (2, 2));
    }

    #[test]
    fn replace_text_counts_overlapping_matches() {
        assert_eq!(
            replace_text("aaa", "aa", "b"),
            Err(EditError::Ambiguous {
                input: "oldText",
                count: 2
            })
        );
        assert_eq!(
            replace_text("目標 目標 目標", "目標", "x"),
            Err(EditError::Ambiguous {
                input: "oldText",
                count: 3
            })
        );
        assert_eq!(
            replace_text("abc", "x", "y"),
            Err(EditError::NotFound { input: "oldText" })
        );
        assert_eq!(
            replace_text("Abc", "abc", "y"),
            Err(EditError::NotFound { input: "oldText" })
        );
    }

    #[test]
    fn replace_text_with_same_text_is_an_edit_that_changes_nothing() {
        let content = "古い文";
        let edit = replace_text(content, "古い文", "古い文").unwrap();

        assert_eq!(edit.apply(content), content);
    }

    #[test]
    fn deleting_reports_the_line_of_the_position() {
        let content = "一\n消す文\n三\n";
        let edit = replace_text(content, "消す文\n", "").unwrap();

        assert_eq!(edit.apply(content), "一\n三\n");
        assert_eq!(edit.lines(content), (2, 2));

        let last = replace_text("a\nb\n", "b\n", "").unwrap();
        assert_eq!(last.lines("a\nb\n"), (1, 1));
    }

    #[test]
    fn insert_text_at_anchors_and_ends() {
        let content = "## 目的\n本文\n";

        assert_eq!(
            applied(
                content,
                insert_text(content, &Position::After("## 目的\n".into()), "追加\n")
            ),
            "## 目的\n追加\n本文\n"
        );
        assert_eq!(
            applied(
                content,
                insert_text(content, &Position::Before("本文".into()), "前")
            ),
            "## 目的\n前本文\n"
        );
        assert_eq!(
            applied(content, insert_text(content, &Position::Start, "先頭\n")),
            "先頭\n## 目的\n本文\n"
        );
        assert_eq!(
            insert_text(content, &Position::After("x".into()), "y"),
            Err(EditError::NotFound { input: "after" })
        );
        assert_eq!(
            insert_text("aa", &Position::Before("a".into()), "y"),
            Err(EditError::Ambiguous {
                input: "before",
                count: 2
            })
        );
    }

    #[test]
    fn insert_text_at_end_reports_lines_without_trailing_newline() {
        let content = "一\n二\n";
        let edit = insert_text(content, &Position::End, "追加\n").unwrap();

        assert_eq!(edit.apply(content), "一\n二\n追加\n");
        assert_eq!(edit.lines(content), (3, 3));

        let many = insert_text(content, &Position::Start, "a\nb\nc").unwrap();
        assert_eq!(many.lines(content), (1, 3));
    }

    #[test]
    fn at_end_does_not_add_a_newline() {
        let edit = insert_text("a", &Position::End, "b").unwrap();

        assert_eq!(edit.apply("a"), "ab");
        assert_eq!(edit.lines("a"), (1, 1));
    }

    #[test]
    fn section_end_inserts_before_next_heading_of_same_or_upper_level() {
        let edit =
            insert_text(PLAN, &Position::SectionEnd(query("企画 > 目的")), "追加\n").unwrap();

        assert_eq!(
            edit.apply(PLAN),
            "# 企画\n## 目的\n本文\n追加\n## リスク\n```\n# コード\n```\n"
        );
        assert_eq!(edit.lines(PLAN), (4, 4));

        let whole = insert_text(PLAN, &Position::SectionEnd(query("企画")), "末尾\n").unwrap();
        assert_eq!(whole.apply(PLAN), format!("{PLAN}末尾\n"));
    }

    #[test]
    fn section_end_adds_a_newline_when_document_does_not_end_with_one() {
        let content = "## 目的\n本文";
        let edit = insert_text(content, &Position::SectionEnd(query("目的")), "追加\n").unwrap();

        assert_eq!(edit.apply(content), "## 目的\n本文\n追加\n");
        assert_eq!(edit.lines(content), (3, 3));
        assert_eq!(edit.insert, "\n追加\n");
    }

    #[test]
    fn section_path_is_the_full_path_of_the_matched_heading() {
        assert_eq!(
            section_path(PLAN, &query("リスク")),
            Ok("企画 > リスク".into())
        );
        assert_eq!(
            section_path(PLAN, &query("スク")),
            Err(EditError::HeadingNotFound)
        );
    }

    #[test]
    fn replace_section_keeps_heading_and_following_sections() {
        let edit = replace_section(PLAN, &query("目的"), "新しい目的\n").unwrap();

        assert_eq!(
            edit.apply(PLAN),
            "# 企画\n## 目的\n新しい目的\n## リスク\n```\n# コード\n```\n"
        );
        assert_eq!(edit.lines(PLAN), (3, 3));
    }

    #[test]
    fn replace_section_adds_newline_before_following_heading() {
        let edit = replace_section(PLAN, &query("目的"), "新しい目的").unwrap();

        assert_eq!(edit.insert, "新しい目的\n");
        assert_eq!(
            edit.apply(PLAN),
            "# 企画\n## 目的\n新しい目的\n## リスク\n```\n# コード\n```\n"
        );

        let last = replace_section("# A\nx\n", &query("A"), "y").unwrap();
        assert_eq!(last.apply("# A\nx\n"), "# A\ny");
    }

    #[test]
    fn replace_section_with_empty_content_deletes_the_body() {
        let edit = replace_section(PLAN, &query("目的"), "").unwrap();

        assert_eq!(
            edit.apply(PLAN),
            "# 企画\n## 目的\n## リスク\n```\n# コード\n```\n"
        );
        assert_eq!(edit.lines(PLAN), (3, 3));
    }

    #[test]
    fn replace_section_of_last_heading_without_newline() {
        let edit = replace_section("## 目的", &query("目的"), "本文\n").unwrap();

        assert_eq!(edit.apply("## 目的"), "## 目的\n本文\n");
        assert_eq!(edit.lines("## 目的"), (2, 2));
    }

    #[test]
    fn heading_query_trims_parts_and_rejects_empty_parts() {
        assert_eq!(query(" 企画 >  リスク "), query("企画 > リスク"));
        assert_eq!(HeadingQuery::parse("企画 > "), None);
        assert_eq!(HeadingQuery::parse(""), None);
        assert_eq!(HeadingQuery::parse(" "), None);
        assert_eq!(HeadingQuery::parse(" > リスク"), None);
    }

    #[test]
    fn heading_query_matches_whole_trailing_parts_only() {
        assert!(query("リスク").matches("企画 > リスク"));
        assert!(query("企画 > リスク").matches("企画 > リスク"));
        assert!(!query("スク").matches("企画 > リスク"));
        assert!(!query("x > 企画 > リスク").matches("企画 > リスク"));
        assert!(!query("企画").matches("企画 > リスク"));
    }

    #[test]
    fn heading_errors() {
        let content = "# A\n## まとめ\nx\n# B\n## まとめ\ny\n";

        assert_eq!(
            replace_section(content, &query("まとめ"), "z\n"),
            Err(EditError::HeadingAmbiguous {
                paths: vec!["A > まとめ".into(), "B > まとめ".into()]
            })
        );
        assert_eq!(
            applied(
                content,
                replace_section(content, &query("B > まとめ"), "z\n")
            ),
            "# A\n## まとめ\nx\n# B\n## まとめ\nz\n"
        );
        assert_eq!(
            replace_section(PLAN, &query("スク"), "z"),
            Err(EditError::HeadingNotFound)
        );
        // フェンスの中の行は見出しにしない。
        assert_eq!(
            replace_section(PLAN, &query("コード"), "z"),
            Err(EditError::HeadingNotFound)
        );
    }

    #[test]
    fn line_start_finds_line_offsets() {
        assert_eq!(line_start("a\nbc\nd", 1), 0);
        assert_eq!(line_start("a\nbc\nd", 2), 2);
        assert_eq!(line_start("a\nbc\nd", 3), 5);
        assert_eq!(line_start("a\nbc\nd", 4), 6);
    }
}
