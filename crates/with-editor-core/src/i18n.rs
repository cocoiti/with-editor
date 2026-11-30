//! 表示の言語（`docs/spec/app.md` の「表示の言語」）。
//!
//! 人に見せる文言は、リポジトリの根の `locales/ja.json`・`locales/en.json`（同じキーを持つ日本語と英語の表）から
//! キーで引く。画面（TypeScript）も同じ表を読む（`src/i18n.ts`）。言語は起動のときに [`set_language`] で 1 度だけ
//! 決め、決める前と決めなかったときは日本語にする（テストとエディタの開発のため）。
//!
//! MCP のツールがエージェントに返す文、ツールの説明、フックの応答の本文、ログは表に入れず、日本語のまま書く。

use std::{
    collections::HashMap,
    fmt::{self, Display},
    sync::{LazyLock, OnceLock},
};

/// 表示の言語。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    Ja,
    En,
}

impl Language {
    /// 言語のタグ（`ja`・`en`）。画面と HTML の `lang` に渡す。
    pub fn tag(self) -> &'static str {
        match self {
            Self::Ja => "ja",
            Self::En => "en",
        }
    }
}

/// macOS の優先する言語の一覧（`ja-JP`・`en-US`・`zh-Hans-CN` など、上が優先）から、表示の言語を選ぶ。
///
/// 上から見て最初に出てくる日本語（`ja`・`ja-*`）か英語（`en`・`en-*`）の方にする。どちらも出てこない
/// （空の一覧を含む）ときは英語にする。
pub fn choose_language<S: AsRef<str>>(preferred: &[S]) -> Language {
    for tag in preferred {
        let primary = tag.as_ref().split(['-', '_']).next().unwrap_or_default();
        if primary.eq_ignore_ascii_case("ja") {
            return Language::Ja;
        }
        if primary.eq_ignore_ascii_case("en") {
            return Language::En;
        }
    }
    Language::En
}

/// POSIX のロケールの環境変数から、優先する言語の一覧（上が優先）を作る。macOS の優先する言語の一覧の代わりに、
/// Linux の開発用のビルドが [`choose_language`] に渡す（`docs/spec/app.md` の「対象 OS」）。
///
/// gettext と同じ順で、`LANGUAGE`（`ja:en` のように `:` で区切った一覧）を先に並べ、そのあとに `LC_ALL`・
/// `LC_MESSAGES`・`LANG` のうち最初に値のあるもの（`ja_JP.UTF-8` など）を 1 つ足す。`var` は環境変数を読む関数。
pub fn posix_preferred_languages<F: Fn(&str) -> Option<String>>(var: F) -> Vec<String> {
    let mut list: Vec<String> = var("LANGUAGE")
        .unwrap_or_default()
        .split(':')
        .filter(|tag| !tag.is_empty())
        .map(str::to_owned)
        .collect();
    if let Some(locale) = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(&var)
        .find(|value| !value.is_empty())
    {
        list.push(locale);
    }
    list
}

static LANGUAGE: OnceLock<Language> = OnceLock::new();

/// 表示の言語を決める。起動のときに 1 度だけ呼ぶ。2 度目以降は変えずに、決めてあった言語を返す。
pub fn set_language(language: Language) -> Language {
    *LANGUAGE.get_or_init(|| language)
}

/// 今の表示の言語。[`set_language`] の前は日本語。
pub fn language() -> Language {
    LANGUAGE.get().copied().unwrap_or(Language::Ja)
}

/// 日本語の表の JSON。
pub const JA_JSON: &str = include_str!("../../../locales/ja.json");
/// 英語の表の JSON。
pub const EN_JSON: &str = include_str!("../../../locales/en.json");

type Table = HashMap<String, &'static str>;

fn parse(json: &'static str, name: &str) -> Table {
    let map: HashMap<String, String> = serde_json::from_str(json)
        .unwrap_or_else(|e| panic!("locales/{name}.json を読めない: {e}"));
    map.into_iter()
        .map(|(key, value)| (key, &*Box::leak(value.into_boxed_str())))
        .collect()
}

static JA: LazyLock<Table> = LazyLock::new(|| parse(JA_JSON, "ja"));
static EN: LazyLock<Table> = LazyLock::new(|| parse(EN_JSON, "en"));

/// 言語の表（キーから文言）。
pub fn table(language: Language) -> &'static HashMap<String, &'static str> {
    match language {
        Language::Ja => &JA,
        Language::En => &EN,
    }
}

/// 今の言語で `key` の文言を引く。表にないキーはそのまま返す（キーの書き間違いはテストで見つける）。
pub fn t(key: &str) -> &'static str {
    lookup(language(), key)
}

/// `language` で `key` の文言を引く。
pub fn lookup(language: Language, key: &str) -> &'static str {
    match table(language).get(key) {
        Some(text) => text,
        None => Box::leak(key.to_owned().into_boxed_str()),
    }
}

/// 今の言語で `key` の文言を引き、`{名前}` を `args` の値に置き換える。
pub fn tf(key: &str, args: &[(&str, &dyn Display)]) -> String {
    fill(t(key), args)
}

/// `template` の `{名前}` を `args` の値に置き換える。`args` にない名前はそのまま残す。差し込んだ値の中は置き換えない。
pub fn fill(template: &str, args: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        match after.find('}') {
            Some(close) => {
                let name = &after[..close];
                match args.iter().find(|(n, _)| *n == name) {
                    Some((_, value)) => {
                        let _ = fmt::write(&mut out, format_args!("{value}"));
                    }
                    None => {
                        out.push('{');
                        out.push_str(name);
                        out.push('}');
                    }
                }
                rest = &after[close + 1..];
            }
            None => {
                out.push_str(&rest[open..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// 表示の言語を画面（WebView）に渡すスクリプト。ウィンドウを作るときに、ページの読み込みの前に入れる
/// （`src/i18n.ts` が読む）。
pub fn init_script() -> String {
    format!(
        "window.__WITH_EDITOR_LANGUAGE__ = \"{}\";",
        language().tag()
    )
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, fs, path::Path};

    use super::*;

    #[test]
    fn primary_subtag_decides_language() {
        assert_eq!(choose_language(&["ja_JP"]), Language::Ja);
        assert_eq!(choose_language(&["EN-us"]), Language::En);
        assert_eq!(choose_language(&["jam", "ja"]), Language::Ja);
        assert_eq!(choose_language(&["", "en"]), Language::En);
    }

    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            vars.iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| (*v).to_owned())
        }
    }

    #[test]
    fn posix_language_list_comes_before_the_locale() {
        let vars = [("LANGUAGE", "ja:en"), ("LANG", "en_US.UTF-8")];
        assert_eq!(
            posix_preferred_languages(env(&vars)),
            ["ja", "en", "en_US.UTF-8"]
        );
        assert_eq!(
            choose_language(&posix_preferred_languages(env(&vars))),
            Language::Ja
        );
    }

    #[test]
    fn posix_locale_takes_the_first_set_of_lc_all_lc_messages_lang() {
        let vars = [
            ("LC_ALL", ""),
            ("LC_MESSAGES", "ja_JP.UTF-8"),
            ("LANG", "en_US.UTF-8"),
        ];
        assert_eq!(posix_preferred_languages(env(&vars)), ["ja_JP.UTF-8"]);
        assert_eq!(
            choose_language(&posix_preferred_languages(env(&[("LANG", "ja_JP.UTF-8")]))),
            Language::Ja
        );
    }

    #[test]
    fn posix_c_locale_or_nothing_falls_back_to_english() {
        assert!(posix_preferred_languages(env(&[])).is_empty());
        assert_eq!(
            choose_language(&posix_preferred_languages(env(&[("LANG", "C.UTF-8")]))),
            Language::En
        );
        assert_eq!(
            choose_language(&posix_preferred_languages(env(&[("LANGUAGE", "::")]))),
            Language::En
        );
    }

    #[test]
    fn fill_replaces_named_values_once() {
        assert_eq!(
            fill("{a} と {b}（{c}）", &[("a", &"{b}"), ("b", &2)]),
            "{b} と 2（{c}）"
        );
        assert_eq!(fill("閉じない {", &[]), "閉じない {");
    }

    #[test]
    fn missing_key_falls_back_to_key() {
        assert_eq!(lookup(Language::En, "no.such.key"), "no.such.key");
    }

    #[test]
    fn default_language_is_japanese() {
        assert_eq!(language(), Language::Ja);
        assert_eq!(init_script(), "window.__WITH_EDITOR_LANGUAGE__ = \"ja\";");
    }

    /// 英語のメニュー・ボタン・名称未設定の名前は macOS の HIG の言葉（`docs/spec/app.md` の「表示の言語」の例）。
    #[test]
    fn english_labels_follow_hig_examples() {
        let en = |key| lookup(Language::En, key);
        let top: Vec<_> = [
            "menu.file",
            "menu.edit",
            "menu.view",
            "menu.window",
            "menu.help",
        ]
        .into_iter()
        .map(en)
        .collect();
        assert_eq!(top, ["File", "Edit", "View", "Window", "Help"]);
        for (key, text) in [
            ("menu.app.about", "About with-editor"),
            ("menu.app.settings", "Settings…"),
            ("menu.app.services", "Services"),
            ("menu.app.hide", "Hide with-editor"),
            ("menu.app.hideOthers", "Hide Others"),
            ("menu.app.showAll", "Show All"),
            ("menu.app.quit", "Quit with-editor"),
            ("files.close.save", "Save"),
            ("files.close.dontSave", "Don’t Save"),
            ("common.cancel", "Cancel"),
            ("files.untitled", "Untitled"),
        ] {
            assert_eq!(en(key), text, "{key}");
        }
    }

    /// 本体のコードの `t("…")`・`tf("…"`・`lookup(…, "…")` が指すキーは、どれも表にある。
    #[test]
    fn keys_used_in_rust_sources_exist() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files = Vec::new();
        for dir in ["crates/with-editor-core/src", "src-tauri/src"] {
            collect_rs(&root.join(dir), &mut files);
        }
        let ja = table(Language::Ja);
        let mut missing = BTreeSet::new();
        let mut used = 0;
        // この表の部品そのもの（ないキーを引くテスト）は見ない。
        files.retain(|file| !file.ends_with("i18n.rs"));
        for file in files {
            let text = fs::read_to_string(&file).expect("読める");
            for key in used_keys(&text) {
                used += 1;
                if !ja.contains_key(&key) {
                    missing.insert(format!("{}: {key}", file.display()));
                }
            }
        }
        assert!(used > 0);
        assert!(missing.is_empty(), "表にないキー: {missing:?}");
    }

    fn collect_rs(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in fs::read_dir(dir).expect("読める").flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_rs(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    fn used_keys(text: &str) -> Vec<String> {
        let mut keys = Vec::new();
        for needle in ["t(\"", "tf(\"", "Language::Ja, \"", "Language::En, \""] {
            let mut from = 0;
            while let Some(pos) = text[from..].find(needle) {
                let start = from + pos;
                from = start + needle.len();
                // `ident_t("` のような別の関数は見ない。
                let before = start.checked_sub(1).map(|i| text.as_bytes()[i]);
                if needle.starts_with('t')
                    && before.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    continue;
                }
                if let Some(end) = text[from..].find('"') {
                    let key = &text[from..from + end];
                    if !key.is_empty()
                        && key
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
                        && key.contains('.')
                    {
                        keys.push(key.to_owned());
                    }
                }
            }
        }
        keys
    }
}
