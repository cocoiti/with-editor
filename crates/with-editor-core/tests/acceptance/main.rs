//! 受け入れテスト: 本体を MCP のクライアントから操作して、SPEC の受け入れ条件を確かめる。
//!
//! - 1 つの領域を 1 つのモジュール（`app.rs`・`mcp.rs` など）にする
//! - テストの関数の名前は受け入れ条件の ID で始める（例 `mcp_045_...`）。根拠は SPEC の受け入れ条件だけ
//! - 本体は `support::TestServer` で 127.0.0.1 の空いているポートに起動する

mod agent_edits;
mod app;
mod chat;
mod comments;
mod data_dir;
mod distribution;
mod external;
mod files;
mod folders;
mod follow;
mod line_endings;
mod manual;
mod mcp;
mod opening;
mod preview;
mod recent;
mod recovery;
mod relaunch;
mod relocate;
mod revert;
mod save_all;
mod save_as;
mod scaffold;
mod support;
mod sync;
mod sync_property;
mod table;
mod tabs;
mod untitled;
mod wedt;
