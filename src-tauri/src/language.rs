//! 表示の言語を起動のときに決める（`docs/spec/app.md` の「表示の言語」）。決め方は
//! `with_editor_core::i18n::choose_language`。ここでは macOS の優先する言語の一覧を読むだけにする。

use with_editor_core::i18n::{self, Language};

/// macOS の優先する言語の一覧（システム設定の「言語と地域」の並び。`ja-JP`・`en-US` など）から表示の言語を決め、
/// 終了するまでその言語にする。メニュー・ウィンドウを作る前に 1 度だけ呼ぶ。
pub fn decide() -> Language {
    i18n::set_language(i18n::choose_language(&preferred_languages()))
}

#[cfg(target_os = "macos")]
fn preferred_languages() -> Vec<String> {
    use objc2_foundation::NSLocale;
    NSLocale::preferredLanguages()
        .iter()
        .map(|tag| tag.to_string())
        .collect()
}

#[cfg(not(target_os = "macos"))]
fn preferred_languages() -> Vec<String> {
    Vec::new()
}
