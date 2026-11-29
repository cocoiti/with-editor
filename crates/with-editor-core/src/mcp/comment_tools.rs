//! コメントのツール（`list_comments`・`add_comment`・`reply_comment`・`resolve_comment`。`docs/spec/comments.md` の
//! 「MCP のツール」）の入力の検査と、入力・結果の形。スレッドの操作は [`crate::comments`] が受け持つ。
//!
//! 入力の形の `INVALID_ARGUMENT` は、文書・スレッドを探す前にここで返す（判定の順は SPEC の「エラー」）。

use std::path::Path;

use rmcp::model::JsonObject;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use super::{ToolError, invalid_argument, non_empty, text_arg};
use crate::comments::{self, CommentError, Thread, ThreadState};

/// `list_comments` の入力（`inputSchema` を示すためのもの。検査は [`ListCommentsArgs::parse`] で行う）。
#[derive(Debug, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ListCommentsInput {
    /// 文書のファイルの絶対パス。省略すると、開いているすべての文書のスレッドを返す。
    pub path: Option<String>,
    /// true なら解決済みのスレッドも含める。省略すると false（解決済みでないものだけ）。
    pub include_resolved: Option<bool>,
}

/// `list_comments` の結果。
#[derive(Debug, Serialize, JsonSchema)]
pub struct ListCommentsOutput {
    /// スレッド。文書の開いた順、文書の中は範囲の始まりの順（範囲がなくなったものは文書の最後）。
    pub threads: Vec<Thread>,
}

/// `add_comment` の入力。
#[derive(Debug, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AddCommentInput {
    /// 文書のファイルの絶対パス。
    pub path: String,
    /// コメントを付ける範囲の今の本文（ちょうど 1 か所に一致すること。replace_text の oldText と同じ規則）。
    pub anchor_text: String,
    /// 最初のコメントの文（前後の空白を除いて 1〜5000 文字）。
    pub text: String,
}

/// `add_comment` の結果。
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AddCommentOutput {
    /// 作ったスレッドの ID（`thread-{番号}`）。
    pub thread_id: String,
    /// 入れたコメントの ID（`comment-{番号}`）。
    pub comment_id: String,
    /// スレッドの範囲の最初の文字の行（1 から）。
    pub start_line: usize,
    /// スレッドの範囲の最後の文字の行。
    pub end_line: usize,
}

/// `reply_comment` の入力。
#[derive(Debug, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReplyCommentInput {
    /// list_comments が返したスレッドの ID。
    pub thread_id: String,
    /// 返信の文（前後の空白を除いて 1〜5000 文字）。
    pub text: String,
}

/// `reply_comment` の結果。
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReplyCommentOutput {
    /// 入れたコメントの ID（`comment-{番号}`）。
    pub comment_id: String,
    /// 返信したあとのスレッドの状態（いつも `open`）。
    pub state: ThreadState,
}

/// `resolve_comment` の入力。
#[derive(Debug, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ResolveCommentInput {
    /// list_comments が返したスレッドの ID。
    pub thread_id: String,
}

/// `resolve_comment` の結果。
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ResolveCommentOutput {
    /// 解決したスレッドの ID。
    pub thread_id: String,
    /// いつも `resolved`。
    pub state: ThreadState,
}

/// 検査した `list_comments` の入力。
#[derive(Debug, PartialEq, Eq)]
pub(super) struct ListCommentsArgs {
    pub path: Option<String>,
    pub include_resolved: bool,
}

impl ListCommentsArgs {
    pub fn parse(args: &JsonObject) -> Result<Self, ToolError> {
        let path = match args.get("path") {
            None | Some(Value::Null) => None,
            Some(_) => Some(absolute_path(args)?),
        };
        let include_resolved = match args.get("includeResolved") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(value)) => *value,
            Some(_) => {
                return Err(invalid_argument(
                    "includeResolved は true か false で指定してください。",
                ));
            }
        };
        Ok(Self {
            path,
            include_resolved,
        })
    }
}

/// 検査した `add_comment` の入力。`text` は整えたもの。
#[derive(Debug, PartialEq, Eq)]
pub(super) struct AddCommentArgs {
    pub path: String,
    pub anchor_text: String,
    pub text: String,
}

impl AddCommentArgs {
    pub fn parse(args: &JsonObject) -> Result<Self, ToolError> {
        let path = absolute_path(args)?;
        let anchor_text = non_empty(text_arg(args, "anchorText")?, "anchorText")?;
        let text = comment_text(args)?;
        Ok(Self {
            path,
            anchor_text,
            text,
        })
    }
}

/// 検査した `reply_comment` の入力。`text` は整えたもの。
#[derive(Debug, PartialEq, Eq)]
pub(super) struct ReplyCommentArgs {
    pub thread_id: String,
    pub text: String,
}

impl ReplyCommentArgs {
    pub fn parse(args: &JsonObject) -> Result<Self, ToolError> {
        let thread_id = thread_id_arg(args)?;
        let text = comment_text(args)?;
        Ok(Self { thread_id, text })
    }
}

/// `path` の入力。ない・空・絶対パスでないときは `path は絶対パスで指定してください: {path}`。
fn absolute_path(args: &JsonObject) -> Result<String, ToolError> {
    match args.get("path") {
        Some(Value::String(path)) if Path::new(path).is_absolute() => Ok(path.clone()),
        Some(Value::String(path)) => Err(invalid_argument(format!(
            "path は絶対パスで指定してください: {path}"
        ))),
        None | Some(Value::Null) => Err(invalid_argument("path は絶対パスで指定してください: ")),
        Some(other) => Err(invalid_argument(format!(
            "path は絶対パスで指定してください: {other}"
        ))),
    }
}

/// コメントの文の入力。ない・文字列でない・規則に合わないときは同じエラー。
fn comment_text(args: &JsonObject) -> Result<String, ToolError> {
    match args.get("text") {
        Some(Value::String(text)) => comments::normalize_text(text).map_err(|e| e.to_string()),
        _ => Err(CommentError::Text.to_string()),
    }
}

/// `threadId` の入力。ない・文字列でない・空ならエラー。
pub(super) fn thread_id_arg(args: &JsonObject) -> Result<String, ToolError> {
    match args.get("threadId") {
        Some(Value::String(id)) if !id.is_empty() => Ok(id.clone()),
        _ => Err(invalid_argument(
            "threadId は list_comments が返した文字列で指定してください。",
        )),
    }
}

/// `list_comments` の説明。`port` は待ち受けているポート。
pub fn list_comments_description(port: u16) -> String {
    format!(
        "開いている文書の本文の範囲に付いたコメントのスレッド（コメントの並び・状態・今の範囲の行と文字）を返し、path で文書を絞れ、includeResolved が true なら解決済みのスレッドも含めます。人がアプリでコメントを付けると http://127.0.0.1:{port}/events の SSE（同じトークンの Authorization: Bearer）に comment.added が届きます。"
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn object(value: Value) -> JsonObject {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn list_args_take_an_optional_absolute_path_and_a_boolean() {
        assert_eq!(
            ListCommentsArgs::parse(&object(json!({}))),
            Ok(ListCommentsArgs {
                path: None,
                include_resolved: false
            })
        );
        assert_eq!(
            ListCommentsArgs::parse(&object(json!({"path": "/a.md", "includeResolved": true}))),
            Ok(ListCommentsArgs {
                path: Some("/a.md".into()),
                include_resolved: true
            })
        );
        assert_eq!(
            ListCommentsArgs::parse(&object(json!({"includeResolved": "yes"}))),
            Err("INVALID_ARGUMENT: includeResolved は true か false で指定してください。".into())
        );
        assert_eq!(
            ListCommentsArgs::parse(&object(json!({"path": "a.md"}))),
            Err("INVALID_ARGUMENT: path は絶対パスで指定してください: a.md".into())
        );
    }

    #[test]
    fn add_args_check_path_anchor_and_text() {
        assert_eq!(
            AddCommentArgs::parse(&object(
                json!({"path": "/a.md", "anchorText": "x\r\ny", "text": "\r\n  直して\r\n"})
            )),
            Ok(AddCommentArgs {
                path: "/a.md".into(),
                anchor_text: "x\ny".into(),
                text: "直して".into()
            })
        );
        assert_eq!(
            AddCommentArgs::parse(&object(json!({"anchorText": "x", "text": "a"}))),
            Err("INVALID_ARGUMENT: path は絶対パスで指定してください: ".into())
        );
        assert_eq!(
            AddCommentArgs::parse(&object(
                json!({"path": "/a.md", "anchorText": "", "text": "a"})
            )),
            Err("INVALID_ARGUMENT: anchorText は空にできません。".into())
        );
        let text_error =
            "INVALID_ARGUMENT: text は空でない 5000 文字までの文字列で指定してください。";
        for text in [json!("  \n "), json!(1), json!("あ".repeat(5001))] {
            assert_eq!(
                AddCommentArgs::parse(&object(
                    json!({"path": "/a.md", "anchorText": "x", "text": text})
                )),
                Err(text_error.into())
            );
        }
        assert_eq!(
            AddCommentArgs::parse(&object(json!({"path": "/a.md", "anchorText": "x"}))),
            Err(text_error.into())
        );
    }

    #[test]
    fn thread_id_must_be_a_non_empty_string() {
        let error = Err(
            "INVALID_ARGUMENT: threadId は list_comments が返した文字列で指定してください。"
                .to_owned(),
        );
        for args in [json!({}), json!({"threadId": 1}), json!({"threadId": ""})] {
            assert_eq!(thread_id_arg(&object(args)), error);
        }
        assert_eq!(
            thread_id_arg(&object(json!({"threadId": "thread-1"}))),
            Ok("thread-1".into())
        );
        assert_eq!(
            ReplyCommentArgs::parse(&object(json!({"threadId": "thread-1", "text": " a "}))),
            Ok(ReplyCommentArgs {
                thread_id: "thread-1".into(),
                text: "a".into()
            })
        );
    }
}
