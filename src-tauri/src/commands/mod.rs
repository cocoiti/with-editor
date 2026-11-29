//! 画面から呼ぶ Tauri のコマンド。領域（`docs/spec/<領域>.md`）ごとにモジュールを分け、
//! `lib.rs` の [`crate::run`] で登録する。

pub mod agent_edits;
pub mod app;
pub mod chat;
pub mod comments;
pub mod document;
pub mod files;
pub mod folders;
pub mod preview;
pub mod relaunch;
pub mod table;
pub mod tabs;
