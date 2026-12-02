//! エージェントの編集の記録（`docs/spec/agent-edits.md` の「記録」「範囲」）と `editId` の通し番号
//! （`docs/spec/mcp.md` の「編集のツールの細部」）。
//!
//! 記録は文書ごとに [`crate::document::DocumentState`] が受け取った順に持ち、文書を閉じたら一緒に消える。
//! 範囲は yrs の `StickyIndex` で持ち、後から周りに変更が入っても同じ文字の間を指し続ける。
//!
//! 文書のウィンドウ（画面）には、記録を [`AgentEditPayload`]、セッションを [`AgentSessionPayload`] にして送る
//! （`docs/spec/agent-edits.md` の「強調」「カーソル」「接続中のエージェント」）。範囲の始まり・終わりは
//! `StickyIndex` を Yjs の `RelativePosition` と同じ形（`encode_v1`）で符号化して base64 にし、画面が Yjs で
//! 絶対位置に直す。

use std::{
    ops::Range,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use yrs::{ReadTxn, StickyIndex, updates::encoder::Encode};

use crate::session::Session;

/// 編集のツールの名前。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditTool {
    ReplaceText,
    InsertText,
    ReplaceSection,
    SetCells,
    InsertRows,
    DeleteRows,
    InsertColumns,
    DeleteColumns,
    /// `create_untitled_document` に空でない `text` を渡して作った名称未設定の文書の最初の本文
    /// （`docs/spec/mcp.md` の「create_untitled_document」）。
    CreateUntitledDocument,
    /// アプリの外でのファイルの変更の取り込み（`docs/spec/agent-edits.md` の「アプリの外の編集」）。ツールではないが、
    /// 記録の形をほかのエージェントの編集とそろえるためにここに置く。
    ExternalChange,
}

impl EditTool {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReplaceText => "replace_text",
            Self::InsertText => "insert_text",
            Self::ReplaceSection => "replace_section",
            Self::SetCells => "set_cells",
            Self::InsertRows => "insert_rows",
            Self::DeleteRows => "delete_rows",
            Self::InsertColumns => "insert_columns",
            Self::DeleteColumns => "delete_columns",
            Self::CreateUntitledDocument => "create_untitled_document",
            Self::ExternalChange => "ファイルの変更",
        }
    }
}

/// アプリの外の編集のエージェントの名前（`docs/spec/agent-edits.md` の「アプリの外の編集」）。
pub const EXTERNAL_AGENT_NAME: &str = "アプリの外";

/// アプリの外の編集の色（`docs/spec/agent-edits.md` の「エージェントの色」）。並びの割り当てには数えない。
pub const EXTERNAL_COLOR: &str = "#4b5563";

/// 編集した側（呼び出したセッション）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Editor {
    /// セッションの ID（`Mcp-Session-Id`）。セッションの外からの呼び出しなら `None`。
    pub session_id: Option<String>,
    /// エージェントの名前（番号を含む）。
    pub name: String,
    /// エージェントの色（名前のもとに割り当てた色。アプリの外の編集は [`EXTERNAL_COLOR`]）。
    pub color: &'static str,
}

impl Editor {
    /// アプリの外の編集の側。セッションは持たない。
    pub fn external() -> Self {
        Self {
            session_id: None,
            name: EXTERNAL_AGENT_NAME.to_owned(),
            color: EXTERNAL_COLOR,
        }
    }
}

/// 1 回の成功した編集の記録。
#[derive(Debug, Clone)]
pub struct AgentEdit {
    /// `edit-{番号}`（アプリの外の編集は `ext-{番号}`）。
    pub id: String,
    /// 文書のパス（登録簿のパス）。名称未設定の文書（`docs/spec/files.md` の「新しく作る」）では `None`。
    pub path: Option<PathBuf>,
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

impl AgentEdit {
    /// 画面に送る形。
    pub fn payload(&self) -> AgentEditPayload {
        AgentEditPayload {
            edit_id: self.id.clone(),
            session_id: self.editor.session_id.clone(),
            agent_name: self.editor.name.clone(),
            color: self.editor.color,
            at: rfc3339(self.at),
            tool: self.tool.as_str(),
            external: self.tool == EditTool::ExternalChange,
            deleted_text: self.deleted.clone(),
            inserted_text: self.inserted.clone(),
            start: base64(&self.start.encode_v1()),
            end: base64(&self.end.encode_v1()),
        }
    }
}

/// 画面に送る、エージェントの編集の記録。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentEditPayload {
    pub edit_id: String,
    /// 編集したセッション。セッションの外からの呼び出しなら `None`。
    pub session_id: Option<String>,
    pub agent_name: String,
    /// エージェントの色（`#rrggbb`）。画面はこの色で強調し、自分では割り当てない。
    pub color: &'static str,
    /// 編集を入れた時刻（RFC 3339・UTC）。画面がローカルの時刻に直す。
    pub at: String,
    pub tool: &'static str,
    /// アプリの外の編集か（灰色で強調し、色の割り当てに数えず、カーソルを出さない）。
    pub external: bool,
    pub deleted_text: String,
    pub inserted_text: String,
    /// 範囲の始まり（Yjs の `RelativePosition` の符号化を base64 にしたもの）。
    pub start: String,
    /// 範囲の終わり（同じ形）。
    pub end: String,
}

/// 画面に送る、接続中のセッション。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSessionPayload {
    pub session_id: String,
    /// エージェントの名前（番号を含む）。
    pub name: String,
    /// エージェントの色（`#rrggbb`。名前のもとに割り当てた色）。
    pub color: &'static str,
    /// 始まった時刻（RFC 3339・UTC）。
    pub started_at: String,
}

impl From<&Session> for AgentSessionPayload {
    fn from(session: &Session) -> Self {
        Self {
            session_id: session.id.clone(),
            name: session.name.clone(),
            color: session.color,
            started_at: rfc3339(session.started_at),
        }
    }
}

/// `at` を RFC 3339 の UTC の時刻（ミリ秒まで。例 `2026-11-28T00:05:00.000Z`）にする。1970 年より前は 1970 年にする。
pub fn rfc3339(at: SystemTime) -> String {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = since.as_secs();
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60,
        since.subsec_millis()
    )
}

/// 1970-01-01 からの日数を（年, 月, 日）にする（グレゴリオ暦）。
fn civil_from_days(days: u64) -> (u64, u64, u64) {
    // Howard Hinnant の days_from_civil の逆。0000-03-01 から数え直す。
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

/// 標準の base64（`+`・`/`、`=` で埋める）。
pub(crate) fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[(n >> (18 - 6 * i) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// アプリを起動してからの成功した編集の通し番号。文書をまたいで 1 から振る。複製しても同じ番号の列を指す。
/// MCP の編集（`edit-{番号}`）とアプリの外の編集（`ext-{番号}`）は別に数える。
#[derive(Debug, Clone)]
pub struct EditIds {
    prefix: &'static str,
    last: Arc<AtomicU64>,
}

impl Default for EditIds {
    /// MCP の編集の番号（`edit-{番号}`）。
    fn default() -> Self {
        Self::with_prefix("edit")
    }
}

impl EditIds {
    /// アプリの外の編集の番号（`ext-{番号}`）。
    pub fn external() -> Self {
        Self::with_prefix("ext")
    }

    /// 文書の ID の番号（`doc-{番号}`。`docs/spec/mcp.md` の「文書の指し方」）。文書を開いた（作った・復元した）順に振る。
    pub fn documents() -> Self {
        Self::with_prefix("doc")
    }

    fn with_prefix(prefix: &'static str) -> Self {
        Self {
            prefix,
            last: Arc::default(),
        }
    }

    /// 次の `editId`。成功が決まった編集にだけ取る（エラーの呼び出しで番号を飛ばさない）。
    pub fn next(&self) -> String {
        format!(
            "{}-{}",
            self.prefix,
            self.last.fetch_add(1, Ordering::Relaxed) + 1
        )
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
    fn external_edit_ids_are_counted_separately() {
        let ids = EditIds::default();
        let external = EditIds::external();

        assert_eq!(ids.next(), "edit-1");
        assert_eq!(external.next(), "ext-1");
        assert_eq!(external.clone().next(), "ext-2");
        assert_eq!(ids.next(), "edit-2");
    }

    #[test]
    fn rfc3339_formats_utc_with_millis() {
        use std::time::Duration;
        assert_eq!(rfc3339(UNIX_EPOCH), "1970-01-01T00:00:00.000Z");
        // 2026-11-28T00:05:07.250Z
        let at = UNIX_EPOCH + Duration::from_millis(1_795_824_307_250);
        assert_eq!(rfc3339(at), "2026-11-28T00:05:07.250Z");
        // うるう日。
        let leap = UNIX_EPOCH + Duration::from_secs(951_782_400);
        assert_eq!(rfc3339(leap), "2000-02-29T00:00:00.000Z");
    }

    #[test]
    fn base64_pads_like_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(&[0xfb, 0xff]), "+/8=");
    }

    #[test]
    fn session_payload_has_id_name_color_and_start_time() {
        let session = Session {
            id: "s1".into(),
            name: "claude-code #2".into(),
            color: "#dc2626",
            started_at: UNIX_EPOCH,
        };

        assert_eq!(
            AgentSessionPayload::from(&session),
            AgentSessionPayload {
                session_id: "s1".into(),
                name: "claude-code #2".into(),
                color: "#dc2626",
                started_at: "1970-01-01T00:00:00.000Z".into(),
            }
        );
    }

    #[test]
    fn tool_names() {
        assert_eq!(EditTool::ReplaceText.as_str(), "replace_text");
        assert_eq!(EditTool::InsertText.as_str(), "insert_text");
        assert_eq!(EditTool::ReplaceSection.as_str(), "replace_section");
        assert_eq!(EditTool::SetCells.as_str(), "set_cells");
        assert_eq!(EditTool::InsertRows.as_str(), "insert_rows");
        assert_eq!(EditTool::DeleteRows.as_str(), "delete_rows");
        assert_eq!(EditTool::InsertColumns.as_str(), "insert_columns");
        assert_eq!(EditTool::DeleteColumns.as_str(), "delete_columns");
        assert_eq!(
            EditTool::CreateUntitledDocument.as_str(),
            "create_untitled_document"
        );
        assert_eq!(EditTool::ExternalChange.as_str(), "ファイルの変更");
    }
}
