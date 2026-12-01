//! アプリの配布の、リリースの前のタグの確かめと Homebrew の cask の中身（`docs/spec/app.md` の「配布」）。
//!
//! リリースのワークフロー（`.github/workflows/release.yml`）が `with-editor-release` のコマンド
//! （`src/bin/with-editor-release.rs`）から呼ぶ。ファイルを読むのは [`read_versions`] だけで、確かめと cask を作るのは
//! 渡された文字列だけで決める（テストで版・`CHANGELOG.md` の中身を差し替える）。
//! 理由は `docs/adr/2026-12-01-rc-tags-public-prerelease-with-rc-cask.md`。

use std::{fmt, fs, io, path::Path};

/// 版をそろえるファイル（リポジトリのルートからのパス）。この順に確かめ、理由にもこの順で出す。
pub const VERSION_FILES: [&str; 3] = ["package.json", "Cargo.toml", "src-tauri/tauri.conf.json"];

/// tap（このリポジトリ）の Homebrew の cask。正式の版のタグと試しのタグで別の cask を更新する
/// （`docs/spec/app.md` の「Homebrew の cask」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaskKind {
    /// 正式の版のタグ `v{版}` で更新する `with-editor`。
    Stable,
    /// 試しのタグ `v{版}-{識別子}` で更新する `with-editor@rc`。
    Rc,
}

impl CaskKind {
    /// 試しのタグか（`prerelease`）から、更新する cask を決める。
    pub fn for_prerelease(prerelease: bool) -> Self {
        if prerelease { Self::Rc } else { Self::Stable }
    }

    /// cask の名前（`brew install --cask {名前}`）。
    pub fn name(self) -> &'static str {
        match self {
            Self::Stable => "with-editor",
            Self::Rc => "with-editor@rc",
        }
    }

    /// cask の置き場所（tap であるこのリポジトリのルートからのパス）。
    pub fn path(self) -> &'static str {
        match self {
            Self::Stable => "Casks/with-editor.rb",
            Self::Rc => "Casks/with-editor@rc.rb",
        }
    }

    /// もう一方の cask。同じアプリとコマンドを入れるので、互いを `conflicts_with` に書く。
    pub fn other(self) -> Self {
        match self {
            Self::Stable => Self::Rc,
            Self::Rc => Self::Stable,
        }
    }
}

/// 1 つのファイルに書いた版。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileVersion {
    /// リポジトリのルートからのパス（[`VERSION_FILES`] のどれか）。
    pub file: String,
    pub version: String,
}

impl FileVersion {
    pub fn new(file: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            file: file.into(),
            version: version.into(),
        }
    }
}

/// 確かめが通ったリリース。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    /// タグの `{版}` の部分（`-{識別子}` を除いたもの）。
    pub version: String,
    /// 試しのタグ（`v{版}-{識別子}`）か。試しのタグは公開のプレリリース（下書きにしない）にし、
    /// 試しの cask（[`CaskKind::Rc`]）を更新する。
    pub prerelease: bool,
    /// リリースの本文（`CHANGELOG.md` の節の中身）。
    pub notes: String,
}

impl Release {
    /// このタグのリリースのあとに更新する cask。もう一方の cask は変えない。
    pub fn cask(&self) -> CaskKind {
        CaskKind::for_prerelease(self.prerelease)
    }

    /// GitHub Actions の `$GITHUB_OUTPUT` に書く `名前=値` の行。どちらのタグも下書き（draft）にはしないので、
    /// draft の値は出さない。
    pub fn github_outputs(&self) -> String {
        let cask = self.cask();
        format!(
            "tag={}\nversion={}\nprerelease={}\ncask_name={}\ncask_path={}\n",
            self.tag,
            self.version,
            self.prerelease,
            cask.name(),
            cask.path()
        )
    }
}

/// 確かめが失敗した理由。`Display` が利用者（リリースする人）に出す文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckError {
    /// タグが `v{版}` か `v{版}-{識別子}` の形でない。
    TagFormat { tag: String },
    /// 3 か所の版がそろっていない。`differing` はタグの版と違うファイル。
    VersionsDiffer {
        versions: Vec<FileVersion>,
        differing: Vec<String>,
    },
    /// 3 か所の版はそろっているが、タグの版と違う。
    VersionMismatch { tag_version: String, app: String },
    /// 正式の版のタグで、`CHANGELOG.md` にその版の節がない。
    MissingChangelogSection { version: String },
    /// 正式の版のタグで、`CHANGELOG.md` のその版の節が空。
    EmptyChangelogSection { version: String },
    /// 試しのタグで、その版の節も `[Unreleased]` の節も中身がない。
    NoReleaseNotes { version: String },
}

impl fmt::Display for CheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TagFormat { tag } => write!(
                f,
                "タグの形が違います: {tag}（v{{数}}.{{数}}.{{数}} か v{{数}}.{{数}}.{{数}}-{{識別子}} の形にしてください。例 v0.1.0・v0.1.0-rc.1）"
            ),
            Self::VersionsDiffer {
                versions,
                differing,
            } => {
                let all: Vec<String> = versions
                    .iter()
                    .map(|v| format!("{} は {}", v.file, v.version))
                    .collect();
                write!(
                    f,
                    "版がそろっていません: {}（タグの版と違うもの: {}）",
                    all.join("、"),
                    differing.join("、")
                )
            }
            Self::VersionMismatch { tag_version, app } => write!(
                f,
                "版が合いません: タグの版 {tag_version} とアプリの版 {app}"
            ),
            Self::MissingChangelogSection { version } => write!(
                f,
                "CHANGELOG.md に {version} の節（## [{version}]）がありません"
            ),
            Self::EmptyChangelogSection { version } => {
                write!(
                    f,
                    "CHANGELOG.md の {version} の節（## [{version}]）が空です"
                )
            }
            Self::NoReleaseNotes { version } => write!(
                f,
                "CHANGELOG.md に本文にする節がありません（## [{version}] も ## [Unreleased] も中身がない）"
            ),
        }
    }
}

impl std::error::Error for CheckError {}

/// リリースを始める前にタグを確かめ、リリースの本文と扱い（正式か試しか）を決める（`docs/spec/app.md` の「版とタグ」）。
///
/// 確かめる順: タグの形 → 3 か所の版とタグの版 → 正式の版なら `CHANGELOG.md` のその版の節。
pub fn check_release(
    tag: &str,
    versions: &[FileVersion],
    changelog: &str,
) -> Result<Release, CheckError> {
    let (version, prerelease) = parse_tag(tag).ok_or_else(|| CheckError::TagFormat {
        tag: tag.to_owned(),
    })?;

    let differing: Vec<String> = versions
        .iter()
        .filter(|v| v.version != version)
        .map(|v| v.file.clone())
        .collect();
    if !differing.is_empty() {
        let uniform = versions.windows(2).all(|w| w[0].version == w[1].version);
        return Err(match (uniform, versions.first()) {
            (true, Some(first)) => CheckError::VersionMismatch {
                tag_version: version.to_owned(),
                app: first.version.clone(),
            },
            _ => CheckError::VersionsDiffer {
                versions: versions.to_vec(),
                differing,
            },
        });
    }

    let section = changelog_section(changelog, version);
    let notes = if prerelease {
        match section.filter(|s| !s.is_empty()) {
            Some(notes) => notes,
            None => changelog_section(changelog, "Unreleased")
                .filter(|s| !s.is_empty())
                .ok_or_else(|| CheckError::NoReleaseNotes {
                    version: version.to_owned(),
                })?,
        }
    } else {
        match section {
            None => {
                return Err(CheckError::MissingChangelogSection {
                    version: version.to_owned(),
                });
            }
            Some(s) if s.is_empty() => {
                return Err(CheckError::EmptyChangelogSection {
                    version: version.to_owned(),
                });
            }
            Some(notes) => notes,
        }
    };

    Ok(Release {
        tag: tag.to_owned(),
        version: version.to_owned(),
        prerelease,
        notes,
    })
}

/// タグ `v{版}`・`v{版}-{識別子}` から（版、試しのタグか）を取り出す。形が違えば `None`。
fn parse_tag(tag: &str) -> Option<(&str, bool)> {
    let rest = tag.strip_prefix('v')?;
    let (version, pre) = match rest.split_once('-') {
        Some((version, pre)) => (version, Some(pre)),
        None => (rest, None),
    };
    let parts: Vec<&str> = version.split('.').collect();
    if parts.len() != 3 || !parts.iter().all(|p| is_numeric_identifier(p)) {
        return None;
    }
    if let Some(pre) = pre {
        // SemVer のプレリリース: 英数字と `-` の識別子を `.` でつなぐ。数だけの識別子は先頭に 0 を付けない。
        let valid = pre.split('.').all(|id| {
            !id.is_empty()
                && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
                && (!id.chars().all(|c| c.is_ascii_digit()) || is_numeric_identifier(id))
        });
        if !valid {
            return None;
        }
    }
    Some((version, pre.is_some()))
}

/// SemVer の数（`0` か、0 で始まらない数字の並び）。
fn is_numeric_identifier(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()) && (s == "0" || !s.starts_with('0'))
}

/// `CHANGELOG.md` の `## [{name}]` の節の中身。見出しの行の次から、次の `## [` の見出しか、リンクの定義
/// （`[名前]: URL`）の前まで。前後の空行は除く。節がなければ `None`。
pub fn changelog_section(changelog: &str, name: &str) -> Option<String> {
    let heading = format!("## [{name}]");
    let mut lines = changelog.lines();
    lines.find(|line| {
        line.strip_prefix(&heading)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    })?;
    let body: Vec<&str> = lines
        .take_while(|line| !line.starts_with("## [") && !is_link_definition(line))
        .collect();
    let start = body.iter().position(|l| !l.trim().is_empty());
    let end = body.iter().rposition(|l| !l.trim().is_empty());
    Some(match (start, end) {
        (Some(start), Some(end)) => body[start..=end].join("\n"),
        _ => String::new(),
    })
}

/// Markdown のリンクの定義の行（`[名前]: URL`）か。
fn is_link_definition(line: &str) -> bool {
    line.strip_prefix('[')
        .and_then(|rest| rest.split_once("]:"))
        .is_some_and(|(label, _)| !label.is_empty() && !label.contains(']'))
}

/// 版をそろえるファイルを読めない・版が書いていない。
#[derive(Debug)]
pub struct ReadVersionsError {
    pub file: String,
    pub reason: String,
}

impl fmt::Display for ReadVersionsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} の版を読めません: {}", self.file, self.reason)
    }
}

impl std::error::Error for ReadVersionsError {}

/// リポジトリのルート `root` の 3 か所（[`VERSION_FILES`]）の版を読む。
pub fn read_versions(root: &Path) -> Result<Vec<FileVersion>, ReadVersionsError> {
    VERSION_FILES
        .iter()
        .map(|&file| {
            let error = |reason: String| ReadVersionsError {
                file: file.to_owned(),
                reason,
            };
            let text =
                fs::read_to_string(root.join(file)).map_err(|e: io::Error| error(e.to_string()))?;
            let version = if file.ends_with(".json") {
                json_version(&text).map_err(error)?
            } else {
                cargo_workspace_version(&text)
                    .ok_or_else(|| error("[workspace.package] に version がない".to_owned()))?
            };
            Ok(FileVersion::new(file, version))
        })
        .collect()
}

/// JSON の最上位の `version`。
fn json_version(text: &str) -> Result<String, String> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    value["version"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "最上位に文字列の version がない".to_owned())
}

/// `Cargo.toml` の `[workspace.package]` の表の `version = "..."`。
fn cargo_workspace_version(text: &str) -> Option<String> {
    let mut in_table = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_table = line == "[workspace.package]";
            continue;
        }
        if !in_table {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() == "version" {
            let value = value.trim();
            return value
                .strip_prefix('"')
                .and_then(|v| v.split_once('"'))
                .map(|(v, _)| v.to_owned());
        }
    }
    None
}

/// cask を作れない理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaskError {
    /// タグが `v{版}` か `v{版}-{識別子}` の形でない。
    TagFormat(String),
    /// sha256 が 64 文字の 16 進数でない。
    InvalidSha256(String),
}

impl fmt::Display for CaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TagFormat(tag) => write!(
                f,
                "タグの形が違います: {tag}（v{{数}}.{{数}}.{{数}} か v{{数}}.{{数}}.{{数}}-{{識別子}} の形にしてください）"
            ),
            Self::InvalidSha256(sha256) => {
                write!(f, "sha256 が 64 文字の 16 進数ではありません: {sha256}")
            }
        }
    }
}

impl std::error::Error for CaskError {}

/// タグ `tag` のリリースの DMG の sha256 `sha256` から作った cask（[`CaskKind`]。正式の版のタグなら
/// `Casks/with-editor.rb`、試しのタグなら `Casks/with-editor@rc.rb`）の種類と中身
/// （`docs/spec/app.md` の「Homebrew の cask」）。
///
/// 試しの cask の `version` はタグの `v` の後ろ全体（例 `0.1.0-rc.2`）。DMG の名前はアプリの版で決まるので、
/// URL のファイル名には `#{version}` を使わずアプリの版を書き入れる。
pub fn cask(tag: &str, sha256: &str) -> Result<(CaskKind, String), CaskError> {
    let (version, prerelease) =
        parse_tag(tag).ok_or_else(|| CaskError::TagFormat(tag.to_owned()))?;
    let sha256 = sha256.to_ascii_lowercase();
    if sha256.len() != 64 || !sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(CaskError::InvalidSha256(sha256));
    }
    let kind = CaskKind::for_prerelease(prerelease);
    let (cask_version, dmg_version) = match kind {
        CaskKind::Stable => (version, "#{version}"),
        CaskKind::Rc => (&tag[1..], version),
    };
    let name = kind.name();
    let conflicts = kind.other().name();
    Ok((
        kind,
        format!(
            r##"cask "{name}" do
  version "{cask_version}"
  sha256 "{sha256}"

  url "https://github.com/cocoiti/with-editor/releases/download/v#{{version}}/with-editor_{dmg_version}_aarch64.dmg"
  name "with-editor"
  desc "Markdown and text editor that AI agents can edit at the same time over MCP"
  homepage "https://github.com/cocoiti/with-editor"

  conflicts_with cask: "{conflicts}"
  depends_on arch: :arm64
  depends_on macos: ">= :big_sur"

  app "with-editor.app"
  binary "#{{appdir}}/with-editor.app/Contents/Resources/bin/wedt"

  zap trash: [
    "~/Library/Application Support/local.with-editor.app",
    "~/Library/Application Support/local.with-editor.desktop",
  ]

  caveats <<~EOS
    with-editor is not signed or notarized by Apple. Before you open it for the first time, remove the quarantine attribute:
      xattr -dr com.apple.quarantine /Applications/with-editor.app
  EOS
end
"##
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn versions(v: &str) -> Vec<FileVersion> {
        VERSION_FILES
            .iter()
            .map(|f| FileVersion::new(*f, v))
            .collect()
    }

    const CHANGELOG: &str = "# Changelog\n\n## [Unreleased]\n\n### Added\n\n- 次\n\n## [0.1.0] - 2026-12-01\n\n### Added\n\n- 最初\n\n[Unreleased]: https://example.com\n";

    #[test]
    fn parses_tags() {
        assert_eq!(parse_tag("v0.1.0"), Some(("0.1.0", false)));
        assert_eq!(parse_tag("v10.20.30"), Some(("10.20.30", false)));
        assert_eq!(parse_tag("v0.1.0-rc.1"), Some(("0.1.0", true)));
        assert_eq!(parse_tag("v0.1.0-alpha-2.x"), Some(("0.1.0", true)));
        for bad in [
            "0.1.0",
            "v0.1",
            "v0.1.0.0",
            "v01.1.0",
            "v0.1.0-",
            "v0.1.0-rc..1",
            "v0.1.0-01",
            "v0.1.0-rc_1",
            "v0.1.a",
            "release-0.1.0",
            "",
        ] {
            assert_eq!(parse_tag(bad), None, "{bad}");
        }
    }

    #[test]
    fn section_stops_at_link_definitions_and_trims_blank_lines() {
        assert_eq!(
            changelog_section(CHANGELOG, "0.1.0").as_deref(),
            Some("### Added\n\n- 最初")
        );
        assert_eq!(
            changelog_section(CHANGELOG, "Unreleased").as_deref(),
            Some("### Added\n\n- 次")
        );
        assert_eq!(changelog_section(CHANGELOG, "0.0.1"), None);
        // `## [0.1.0]` は `## [0.1.00]` などに当たらない
        assert_eq!(changelog_section("## [0.1.00]\n\nx\n", "0.1.0"), None);
        assert_eq!(
            changelog_section("## [0.1.0]\n\n## [0.0.9]\n", "0.1.0").as_deref(),
            Some("")
        );
    }

    #[test]
    fn empty_section_fails_only_for_the_formal_tag() {
        let changelog = "## [Unreleased]\n\n- 次\n\n## [0.1.0] - 2026-12-01\n\n## [0.0.9]\n- 前\n";
        assert_eq!(
            check_release("v0.1.0", &versions("0.1.0"), changelog),
            Err(CheckError::EmptyChangelogSection {
                version: "0.1.0".to_owned()
            })
        );
        let rc = check_release("v0.1.0-rc.1", &versions("0.1.0"), changelog).unwrap();
        assert_eq!(rc.notes, "- 次");
    }

    #[test]
    fn prerelease_without_any_notes_fails() {
        let error =
            check_release("v0.1.0-rc.1", &versions("0.1.0"), "## [Unreleased]\n\n").unwrap_err();
        assert!(
            matches!(error, CheckError::NoReleaseNotes { .. }),
            "{error}"
        );
    }

    #[test]
    fn outputs_for_github_actions() {
        let release = check_release("v0.1.0-rc.1", &versions("0.1.0"), CHANGELOG).unwrap();
        assert_eq!(
            release.github_outputs(),
            "tag=v0.1.0-rc.1\nversion=0.1.0\nprerelease=true\ncask_name=with-editor@rc\ncask_path=Casks/with-editor@rc.rb\n"
        );
        let formal = check_release("v0.1.0", &versions("0.1.0"), CHANGELOG).unwrap();
        assert_eq!(
            formal.github_outputs(),
            "tag=v0.1.0\nversion=0.1.0\nprerelease=false\ncask_name=with-editor\ncask_path=Casks/with-editor.rb\n"
        );
    }

    #[test]
    fn reads_cargo_workspace_version() {
        let text = "[workspace]\nmembers = []\n\n[workspace.package]\nedition = \"2024\"\nversion = \"1.2.3\" # 版\n\n[workspace.dependencies]\nversion = \"9\"\n";
        assert_eq!(cargo_workspace_version(text).as_deref(), Some("1.2.3"));
        assert_eq!(
            cargo_workspace_version("[package]\nversion = \"1\"\n"),
            None
        );
    }

    #[test]
    fn reads_the_repository_versions() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let found = read_versions(&root).unwrap();
        let files: Vec<&str> = found.iter().map(|v| v.file.as_str()).collect();
        assert_eq!(files, VERSION_FILES);
        assert!(
            found.windows(2).all(|w| w[0].version == w[1].version),
            "{found:?}"
        );
    }

    #[test]
    fn cask_rejects_a_bad_sha256() {
        assert!(matches!(
            cask("v0.1.0", "abc"),
            Err(CaskError::InvalidSha256(_))
        ));
        assert!(cask("v0.1.0", &"g".repeat(64)).is_err());
        let upper = "AB".repeat(32);
        let (_, text) = cask("v0.1.0", &upper).unwrap();
        assert!(text.contains(&format!("sha256 \"{}\"", "ab".repeat(32))));
    }

    #[test]
    fn cask_rejects_a_bad_tag() {
        let sha256 = "ab".repeat(32);
        for bad in ["0.1.0", "v0.1", "release-0.1.0"] {
            assert_eq!(
                cask(bad, &sha256),
                Err(CaskError::TagFormat(bad.to_owned())),
                "{bad}"
            );
        }
    }

    #[test]
    fn stable_and_rc_casks_differ_only_in_name_version_url_and_conflicts() {
        let sha256 = "ab".repeat(32);
        let (stable_kind, stable) = cask("v0.1.0", &sha256).unwrap();
        let (rc_kind, rc) = cask("v0.1.0-rc.2", &sha256).unwrap();
        assert_eq!(stable_kind, CaskKind::Stable);
        assert_eq!(rc_kind, CaskKind::Rc);
        assert_eq!(stable_kind.other(), rc_kind);
        let differing: Vec<(&str, &str)> = stable
            .lines()
            .zip(rc.lines())
            .filter(|(a, b)| a != b)
            .collect();
        assert_eq!(
            differing,
            [
                ("cask \"with-editor\" do", "cask \"with-editor@rc\" do"),
                ("  version \"0.1.0\"", "  version \"0.1.0-rc.2\""),
                (
                    "  url \"https://github.com/cocoiti/with-editor/releases/download/v#{version}/with-editor_#{version}_aarch64.dmg\"",
                    "  url \"https://github.com/cocoiti/with-editor/releases/download/v#{version}/with-editor_0.1.0_aarch64.dmg\""
                ),
                (
                    "  conflicts_with cask: \"with-editor@rc\"",
                    "  conflicts_with cask: \"with-editor\""
                ),
            ]
        );
        assert_eq!(stable.lines().count(), rc.lines().count());
    }
}
