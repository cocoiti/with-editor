//! with-editor の本体のうち、Tauri に依存しない部分。
//!
//! 文書の操作や MCP サーバなど、アプリの枠組みに依らないロジックをここに置き、
//! Tauri なしでビルドとテストができるようにする（`docs/adr/2026-12-01-ci-on-github-hosted-runners.md`）。

pub mod agent_edits;
pub mod build;
pub mod chat;
pub mod clock;
pub mod closing;
pub mod comments;
pub mod data_dir;
pub mod document;
pub mod edit;
pub mod files;
pub mod folders;
pub mod follow;
pub mod i18n;
pub mod lines;
pub mod mcp;
pub mod merge;
pub mod opening;
pub mod outline;
pub mod preview;
pub mod recent;
pub mod recovery;
pub mod relaunch;
pub mod release;
pub mod relocate;
pub mod reopen;
pub mod revert;
pub mod save;
pub mod server;
pub mod session;
pub mod settings;
pub mod sync;
pub mod table;
pub mod tabs;
pub mod text;
pub mod versions;
pub mod watch;
