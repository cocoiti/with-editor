//! 配るビルドと開発用のビルドの分け方（`docs/spec/app.md` の「開発用のビルドと配るビルドの分け方」）。
//!
//! 開発用のビルドは、アプリの ID（アプリのデータのフォルダの名前）・ポートの既定値・アプリの名前・Claude Code に
//! 登録する名前だけを配るビルドと変え、同じマシンで同時に動かしてもぶつからないようにする。アプリの ID と名前は
//! `src-tauri/tauri.dev.conf.json` を、デバッグのビルドのときだけ `src-tauri/build.rs` が Tauri の設定に重ねて決める
//! （`docs/adr/2026-12-01-dev-build-separate-identifier.md`）。どちらのビルドかは、起動したアプリの ID で見分ける
//! （[`BuildKind::from_identifier`]）。

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

use crate::{data_dir::APP_IDENTIFIER, settings::DEFAULT_PORT};

/// 開発用のビルドのアプリの ID（`src-tauri/tauri.dev.conf.json` の `identifier`）。アプリのデータのフォルダの名前にもなる。
pub const DEV_IDENTIFIER: &str = "local.with-editor.desktop.dev";

/// 開発用のビルドのポートの既定値。
pub const DEV_DEFAULT_PORT: u16 = 39218;

/// 配るビルドのアプリの名前（`src-tauri/tauri.conf.json` の `productName`）。
pub const APP_NAME: &str = "with-editor";

/// 開発用のビルドのアプリの名前（`src-tauri/tauri.dev.conf.json` の `productName`）。
pub const DEV_APP_NAME: &str = "with-editor Dev";

/// 配るビルドの、Claude Code に登録する名前。
pub const SERVER_NAME: &str = "with-editor";

/// 開発用のビルドの、Claude Code に登録する名前。
pub const DEV_SERVER_NAME: &str = "with-editor-dev";

/// 配るビルドか、開発用のビルドか。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BuildKind {
    /// 配るビルド（リリースのビルド）。
    #[default]
    Release,
    /// 開発用のビルド（デバッグのビルド）。
    Dev,
}

impl BuildKind {
    /// アプリの ID から見分ける。開発用のビルドの ID のときだけ開発用のビルドにする。
    pub fn from_identifier(identifier: &str) -> Self {
        if identifier == DEV_IDENTIFIER {
            Self::Dev
        } else {
            Self::Release
        }
    }

    /// アプリの ID。
    pub fn identifier(self) -> &'static str {
        match self {
            Self::Release => APP_IDENTIFIER,
            Self::Dev => DEV_IDENTIFIER,
        }
    }

    /// 設定ファイルの `port` がない・正しくないときのポート。
    pub fn default_port(self) -> u16 {
        match self {
            Self::Release => DEFAULT_PORT,
            Self::Dev => DEV_DEFAULT_PORT,
        }
    }

    /// 以前のデータのフォルダ（`local.with-editor.app`）から引き継ぐか。開発用のビルドは引き継がない。
    pub fn migrates_legacy_data(self) -> bool {
        self == Self::Release
    }

    /// アプリの名前（メニュー・「について」の枠・開始ウィンドウの題名）。
    pub fn app_name(self) -> &'static str {
        match self {
            Self::Release => APP_NAME,
            Self::Dev => DEV_APP_NAME,
        }
    }

    /// Claude Code に登録する名前。
    pub fn server_name(self) -> &'static str {
        match self {
            Self::Release => SERVER_NAME,
            Self::Dev => DEV_SERVER_NAME,
        }
    }

    /// 文言の中のアプリの名前（`with-editor`）を、このビルドのアプリの名前にしたもの（「with-editor について」→
    /// 「with-editor Dev について」）。配るビルドは `text` のまま。メニューの項目の名前に使うため `'static` で返す
    /// （同じ文言は 1 度だけ作って使い回す）。
    pub fn named(self, text: &'static str) -> &'static str {
        if self == Self::Release {
            return text;
        }
        static NAMED: LazyLock<Mutex<HashMap<&'static str, &'static str>>> =
            LazyLock::new(Mutex::default);
        let mut named = NAMED.lock().unwrap_or_else(|e| e.into_inner());
        named
            .entry(text)
            .or_insert_with(|| Box::leak(text.replace(APP_NAME, self.app_name()).into_boxed_str()))
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use super::*;

    fn config(name: &str) -> serde_json::Value {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../src-tauri")
            .join(name);
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }

    #[test]
    fn 配るビルドと開発用のビルドの値は_spec_の表のとおり() {
        let release = BuildKind::Release;
        assert_eq!(release.identifier(), "local.with-editor.desktop");
        assert_eq!(release.default_port(), 39217);
        assert!(release.migrates_legacy_data());
        assert_eq!(release.app_name(), "with-editor");
        assert_eq!(release.server_name(), "with-editor");

        let dev = BuildKind::Dev;
        assert_eq!(dev.identifier(), "local.with-editor.desktop.dev");
        assert_eq!(dev.default_port(), 39218);
        assert!(!dev.migrates_legacy_data());
        assert_eq!(dev.app_name(), "with-editor Dev");
        assert_eq!(dev.server_name(), "with-editor-dev");
    }

    #[test]
    fn アプリの_id_で見分ける() {
        assert_eq!(
            BuildKind::from_identifier("local.with-editor.desktop.dev"),
            BuildKind::Dev
        );
        assert_eq!(
            BuildKind::from_identifier("local.with-editor.desktop"),
            BuildKind::Release
        );
        assert_eq!(
            BuildKind::from_identifier("local.with-editor.app"),
            BuildKind::Release
        );
    }

    #[test]
    fn 開発用のビルドの設定は_id_と名前だけを重ねる() {
        let release = config("tauri.conf.json");
        assert_eq!(release["identifier"], BuildKind::Release.identifier());
        assert_eq!(release["productName"], BuildKind::Release.app_name());
        let dev = config("tauri.dev.conf.json");
        assert_eq!(dev["identifier"], BuildKind::Dev.identifier());
        assert_eq!(dev["productName"], BuildKind::Dev.app_name());
        let keys: Vec<_> = dev
            .as_object()
            .unwrap()
            .keys()
            .filter(|k| !k.starts_with('$'))
            .cloned()
            .collect();
        assert_eq!(keys, ["identifier", "productName"]);
    }

    #[test]
    fn 文言の中のアプリの名前をビルドの名前にする() {
        assert_eq!(
            BuildKind::Release.named("with-editor について"),
            "with-editor について"
        );
        assert_eq!(
            BuildKind::Dev.named("with-editor について"),
            "with-editor Dev について"
        );
        assert_eq!(
            BuildKind::Dev.named("Quit with-editor"),
            "Quit with-editor Dev"
        );
        // 同じ文言は同じものを返す（作り直さない）。
        assert!(std::ptr::eq(
            BuildKind::Dev.named("Hide with-editor"),
            BuildKind::Dev.named("Hide with-editor")
        ));
        assert_eq!(BuildKind::Dev.named("ほかを隠す"), "ほかを隠す");
    }
}
