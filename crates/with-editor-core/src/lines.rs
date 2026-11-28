//! 文書の行の数え方（`docs/spec/mcp.md` の「行」）。エディタの行番号とそろえる。

/// 文書を LF で区切った行を返す。末尾の改行の後の空の部分は行に数えず、空の文書は空の 1 行にする。
pub fn split(content: &str) -> Vec<&str> {
    content
        .strip_suffix('\n')
        .unwrap_or(content)
        .split('\n')
        .collect()
}

/// 行の数。
pub fn count(content: &str) -> usize {
    split(content).len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trailing_newline_is_not_a_line() {
        assert_eq!(split("一\n二\n三\n"), ["一", "二", "三"]);
        assert_eq!(count("a"), 1);
        assert_eq!(split("a\n\n"), ["a", ""]);
    }

    #[test]
    fn empty_document_has_one_empty_line() {
        assert_eq!(split(""), [""]);
        assert_eq!(count("\n"), 1);
    }
}
