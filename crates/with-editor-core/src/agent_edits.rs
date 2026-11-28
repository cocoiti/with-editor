//! エージェントの編集の記録（`docs/spec/agent-edits.md` の「記録」「範囲」）と `editId` の通し番号
//! （`docs/spec/mcp.md` の「編集のツールの細部」）。
//!
//! 記録は文書ごとに [`crate::document::DocumentState`] が受け取った順に持ち、文書を閉じたら一緒に消える。
//! 範囲は yrs の `StickyIndex` で持ち、後から周りに変更が入っても同じ文字の間を指し続ける。

use std::{
    ops::Range,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::SystemTime,
};

use yrs::{ReadTxn, StickyIndex};

/// 編集のツールの名前。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditTool {
    ReplaceText,
    InsertText,
    ReplaceSection,
}

impl EditTool {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReplaceText => "replace_text",
            Self::InsertText => "insert_text",
            Self::ReplaceSection => "replace_section",
        }
    }
}

/// 編集した側（呼び出したセッション）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Editor {
    /// セッションの ID（`Mcp-Session-Id`）。セッションの外からの呼び出しなら `None`。
    pub session_id: Option<String>,
    /// エージェントの名前（番号を含む）。
    pub name: String,
}

/// 1 回の成功した編集の記録。
#[derive(Debug, Clone)]
pub struct AgentEdit {
    /// `edit-{番号}`。
    pub id: String,
    /// 文書のパス（登録簿のパス）。
    pub path: PathBuf,
    /// 編集したセッションとエージェントの名前。
    pub editor: Editor,
    /// 編集を入れた時刻。
    pub at: SystemTime,
    pub tool: EditTool,
    /// 消したテキスト。
    pub deleted: String,
    /// 入れたテキスト（規則で足した改行を含む）。
    pub inserted: String,
    /// 範囲の始まり。始まりのすぐ前に後から入った文字は範囲に入らない。
    pub(crate) start: StickyIndex,
    /// 範囲の終わり。終わりのすぐ後ろに後から入った文字は範囲に入らない。入れたテキストが空なら `start` と同じ 1 点。
    pub(crate) end: StickyIndex,
}

impl AgentEdit {
    /// 今の範囲（`Y.Text` の UTF-16 の位置）。範囲を辿れないときは `None`。
    pub fn range<T: ReadTxn>(&self, txn: &T) -> Option<Range<u32>> {
        let start = self.start.get_offset(txn)?.index;
        let end = self.end.get_offset(txn)?.index;
        Some(start..end.max(start))
    }
}

/// アプリを起動してからの成功した編集の通し番号。文書をまたいで 1 から振る。複製しても同じ番号の列を指す。
#[derive(Debug, Clone, Default)]
pub struct EditIds {
    last: Arc<AtomicU64>,
}

impl EditIds {
    /// 次の `editId`。成功が決まった編集にだけ取る（エラーの呼び出しで番号を飛ばさない）。
    pub fn next(&self) -> String {
        format!("edit-{}", self.last.fetch_add(1, Ordering::Relaxed) + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_ids_count_from_one_and_are_shared_by_clones() {
        let ids = EditIds::default();
        let clone = ids.clone();

        assert_eq!(ids.next(), "edit-1");
        assert_eq!(clone.next(), "edit-2");
        assert_eq!(ids.next(), "edit-3");
    }

    #[test]
    fn tool_names() {
        assert_eq!(EditTool::ReplaceText.as_str(), "replace_text");
        assert_eq!(EditTool::InsertText.as_str(), "insert_text");
        assert_eq!(EditTool::ReplaceSection.as_str(), "replace_section");
    }
}
