//! Claude Code の PreToolUse のフックの問い合わせ `POST /hooks/claude-code/pre-tool-use`
//! （`docs/spec/mcp.md` の「Claude Code のフック」）。
//!
//! 接続の検査（Host → Origin → Authorization）は `/mcp` と同じミドルウェア（[`super::access`]）が先に行う。
//! ここは検査を通ったリクエストを受け、開いている文書をファイルとして書き換えようとしているかを決めて、
//! Claude Code のフックの出力の形で返す。セッションは作らない（`docs/adr/2026-11-29-claude-code-pre-tool-use-hook.md`）。

use std::path::{Path, PathBuf};

use axum::{
    body::{Body, to_bytes},
    http::{
        HeaderValue, Method, StatusCode,
        header::{ALLOW, CONTENT_TYPE},
    },
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::document::Registry;

/// 問い合わせのパス。
pub const PATH: &str = "/hooks/claude-code/pre-tool-use";

/// 受け付ける本文の大きさの上限（1 MiB）。
pub const MAX_BODY_BYTES: usize = 1024 * 1024;

/// 未保存の文書のときに理由の文の後ろに足す文。
pub const UNSAVED_NOTE: &str =
    " アプリに保存していない変更があるため、ディスクのファイルはアプリの内容より古いです。";

fn text_plain(status: StatusCode, body: &'static str) -> Response {
    (
        status,
        [(CONTENT_TYPE, HeaderValue::from_static("text/plain"))],
        body,
    )
        .into_response()
}

/// 問い合わせ（検査を通ったもの）に応える。POST 以外は 405、読めない本文は 400。
pub async fn handle(registry: Registry, method: Method, body: Body) -> Response {
    if method != Method::POST {
        let mut response = text_plain(StatusCode::METHOD_NOT_ALLOWED, "Method Not Allowed");
        response
            .headers_mut()
            .insert(ALLOW, HeaderValue::from_static("POST"));
        return response;
    }
    let Ok(bytes) = to_bytes(body, MAX_BODY_BYTES).await else {
        return text_plain(StatusCode::BAD_REQUEST, "Bad Request");
    };
    let Ok(Value::Object(input)) = serde_json::from_slice::<Value>(&bytes) else {
        return text_plain(StatusCode::BAD_REQUEST, "Bad Request");
    };
    let output = match deny_reason(&registry, &Value::Object(input)) {
        Some(reason) => json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": reason,
            }
        }),
        None => json!({}),
    };
    (
        StatusCode::OK,
        [(CONTENT_TYPE, HeaderValue::from_static("application/json"))],
        output.to_string(),
    )
        .into_response()
}

/// フックの入力が書き換えようとしているファイルのパス（`cwd` に続けたもの）。止める対象でなければ `None`。
pub fn target_path(input: &Value) -> Option<PathBuf> {
    let key = match input.get("tool_name")?.as_str()? {
        "Edit" | "Write" | "MultiEdit" => "file_path",
        "NotebookEdit" => "notebook_path",
        _ => return None,
    };
    let path = input.get("tool_input")?.get(key)?.as_str()?;
    if path.is_empty() {
        return None;
    }
    let path = Path::new(path);
    if path.is_absolute() {
        return Some(path.to_path_buf());
    }
    let cwd = Path::new(input.get("cwd")?.as_str()?);
    cwd.is_absolute().then(|| cwd.join(path))
}

/// 開いている文書を書き換えようとしているなら、止める理由の文。
pub fn deny_reason(registry: &Registry, input: &Value) -> Option<String> {
    // 名称未設定の文書はパスを持たないので、どの対象のパスとも合わない（`find` はパスのある文書だけを返す）。
    let document = registry.find(target_path(input)?)?;
    let target = document.path()?;
    let unsaved = document.lock().unsaved();
    let mut reason = format!(
        "{} は with-editor で開いている文書で、人間が同時に編集しています。Edit・Write などでファイルを書き換えず、MCP の with-editor のツールを使ってください（read_document で読み、replace_text・insert_text・replace_section で編集。表の文書は read_table・set_cells などを使う）。",
        target.display()
    );
    if unsaved {
        reason.push_str(UNSAVED_NOTE);
    }
    Some(reason)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(tool: &str, input: Value) -> Value {
        json!({"tool_name": tool, "tool_input": input})
    }

    #[test]
    fn target_path_reads_the_path_of_each_writing_tool() {
        for tool in ["Edit", "Write", "MultiEdit"] {
            assert_eq!(
                target_path(&edit(tool, json!({"file_path": "/u/a.md"}))),
                Some(PathBuf::from("/u/a.md")),
                "{tool}"
            );
        }
        assert_eq!(
            target_path(&edit(
                "NotebookEdit",
                json!({"notebook_path": "/u/a.ipynb"})
            )),
            Some(PathBuf::from("/u/a.ipynb"))
        );
        assert_eq!(
            target_path(&edit("NotebookEdit", json!({"file_path": "/u/a.ipynb"}))),
            None
        );
    }

    #[test]
    fn target_path_ignores_other_tools_and_bad_paths() {
        for input in [
            edit("Read", json!({"file_path": "/u/a.md"})),
            edit("Bash", json!({"command": "rm /u/a.md"})),
            edit("Edit", json!({})),
            edit("Edit", json!({"file_path": ""})),
            edit("Edit", json!({"file_path": 1})),
            json!({"tool_input": {"file_path": "/u/a.md"}}),
            json!({"tool_name": "Edit"}),
            json!({"tool_name": 1, "tool_input": {"file_path": "/u/a.md"}}),
        ] {
            assert_eq!(target_path(&input), None, "{input}");
        }
    }

    #[test]
    fn relative_path_follows_an_absolute_cwd() {
        let mut input = edit("Edit", json!({"file_path": "docs/a.md"}));
        assert_eq!(target_path(&input), None, "cwd がない");
        input["cwd"] = json!("relative");
        assert_eq!(target_path(&input), None, "cwd が相対パス");
        input["cwd"] = json!(1);
        assert_eq!(target_path(&input), None, "cwd が文字列でない");
        input["cwd"] = json!("/u");
        assert_eq!(target_path(&input), Some(PathBuf::from("/u/docs/a.md")));

        let absolute =
            json!({"tool_name": "Write", "tool_input": {"file_path": "/v/a.md"}, "cwd": "/u"});
        assert_eq!(target_path(&absolute), Some(PathBuf::from("/v/a.md")));
    }

    #[test]
    fn deny_reason_names_the_resolved_path_of_an_open_document() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.md");
        std::fs::write(&a, "a").unwrap();
        let registry = Registry::new();
        let (document, _) = registry.open(&a).unwrap();
        let dotted = dir.path().join("x/../a.md");

        let reason = deny_reason(
            &registry,
            &edit("Edit", json!({"file_path": dotted.to_str().unwrap()})),
        )
        .expect("止める");

        assert!(
            reason.starts_with(&format!(
                "{} は with-editor で開いている文書で、",
                document.path().unwrap().display()
            )),
            "{reason}"
        );
        assert!(reason.contains("replace_text"));
        assert!(!reason.contains(UNSAVED_NOTE));
        let b = dir.path().join("b.md");
        assert_eq!(
            deny_reason(
                &registry,
                &edit("Edit", json!({"file_path": b.to_str().unwrap()}))
            ),
            None
        );
    }

    #[tokio::test]
    async fn body_over_one_mebibyte_is_bad_request() {
        let mut big = br#"{"tool_name": "Edit", "pad": ""#.to_vec();
        big.resize(MAX_BODY_BYTES + 1, b'x');
        big.extend_from_slice(br#""}"#);
        let response = handle(Registry::new(), Method::POST, Body::from(big)).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);

        let response = handle(Registry::new(), Method::POST, Body::from("{}")).await;
        assert_eq!(response.status(), StatusCode::OK);
    }
}
