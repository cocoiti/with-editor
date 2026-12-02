//! 受け入れテスト: `docs/spec/app.md` の「配布」（配る物・アプリのアイコン・版とタグ・Homebrew の cask）。コマンド `wedt` の
//! 振る舞い（APP-149〜APP-153）とエージェント向けのスキル（APP-173〜APP-182。同梱の APP-181 を除く）は `wedt.rs`。
//!
//! 読み替え:
//! - 「リリースの確かめ」は、リリースのワークフロー（`.github/workflows/release.yml`）が呼ぶ
//!   `with-editor-release check` のコマンドを、一時のフォルダに置いた 3 か所の版のファイルと `CHANGELOG.md` で
//!   起動することに読み替える。「正式の版として扱う」「公開のプレリリースとして扱う」は、コマンドが
//!   `$GITHUB_OUTPUT` に出す `prerelease=` の値と、`draft=` を出さないこと・リリースのワークフローの
//!   `gh release create` に `--draft` がないことで確かめる（ワークフローは `prerelease=` の値で `--prerelease` を決める）。
//!   「更新する cask」は `$GITHUB_OUTPUT` に出す `cask_path=` の値（ワークフローはそのファイルだけを main に書く）
//! - 「版 `{版}` と sha256 から作った cask」「タグ `{タグ}` と sha256 から作った試しの cask」は、
//!   `with-editor-release cask <タグ> <sha256>` のコマンドの標準出力に読み替える（版 `0.1.0` は正式の版のタグ `v0.1.0`）
//! - アイコンのファイル（APP-157）は、PNG の IHDR（幅と高さ）と icns の各像の種類（4 文字の型）を読んで確かめる
//!   （画像の読み手を依存に足さない）。icns の 16×16 は `is32`・`icp4`・`ic04`、512×512 は `ic09`・`ic14`（256 の 2 倍）の型
//! - DMG（APP-128・APP-154・APP-158・APP-181）は、`npx tauri build --bundles app,dmg` のあとに `WITH_EDITOR_DMG` にその
//!   パスを渡したときだけ確かめる（CI の Linux ではビルドしない。`make check-dist` とリリースのワークフローが渡す）。
//!   「開いたとき」は `hdiutil attach` で読み取りだけでつなぐことに読み替える
//! - ワークフローの runner（APP-144）は、`.github/workflows/` の YAML の `jobs:` の下のジョブ（2 字下げのキー）と、
//!   その `runs-on:`（4 字下げ）の行を読んで確かめる（YAML の読み手を依存に足さない。ワークフローはこの形で書く）

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

/// リポジトリのルート。
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// 版 `versions`（package.json・Cargo.toml・src-tauri/tauri.conf.json の順）と `changelog` を置いたリポジトリの代わり。
fn fake_repo(versions: [&str; 3], changelog: &str) -> anyhow::Result<tempfile::TempDir> {
    let dir = tempfile::tempdir()?;
    let [package, cargo, tauri] = versions;
    fs::write(
        dir.path().join("package.json"),
        format!("{{\n  \"name\": \"with-editor\",\n  \"version\": \"{package}\"\n}}\n"),
    )?;
    fs::write(
        dir.path().join("Cargo.toml"),
        format!(
            "[workspace]\nmembers = [\"src-tauri\"]\n\n[workspace.package]\nversion = \"{cargo}\"\nedition = \"2024\"\n\n[workspace.dependencies]\nserde = \"1\"\n"
        ),
    )?;
    fs::create_dir(dir.path().join("src-tauri"))?;
    fs::write(
        dir.path().join("src-tauri/tauri.conf.json"),
        format!("{{\n  \"productName\": \"with-editor\",\n  \"version\": \"{tauri}\"\n}}\n"),
    )?;
    fs::write(dir.path().join("CHANGELOG.md"), changelog)?;
    Ok(dir)
}

/// `with-editor-release` を起動する。
fn release_command(args: &[&str]) -> anyhow::Result<Output> {
    Ok(Command::new(env!("CARGO_BIN_EXE_with-editor-release"))
        .args(args)
        .output()?)
}

/// 確かめの結果: 成功したか・`$GITHUB_OUTPUT` の行・本文・標準エラー。
struct Checked {
    success: bool,
    outputs: String,
    notes: Option<String>,
    stderr: String,
}

fn check(repo: &tempfile::TempDir, tag: &str) -> anyhow::Result<Checked> {
    let notes = repo.path().join("notes.md");
    let _ = fs::remove_file(&notes);
    let output = release_command(&[
        "check",
        tag,
        "--root",
        &repo.path().to_string_lossy(),
        "--notes",
        &notes.to_string_lossy(),
    ])?;
    Ok(Checked {
        success: output.status.success(),
        outputs: String::from_utf8(output.stdout)?,
        notes: fs::read_to_string(&notes).ok(),
        stderr: String::from_utf8(output.stderr)?,
    })
}

/// `$GITHUB_OUTPUT` の行の `name` の値。
fn output<'a>(checked: &'a Checked, name: &str) -> Option<&'a str> {
    checked
        .outputs
        .lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
}

const SECTION_0_1_0: &str = "### Added\n\n- 最初の版\n- フックのスクリプトを同梱した";
const SECTION_UNRELEASED: &str = "### Fixed\n\n- まだ出していない直し";

fn changelog_with_0_1_0() -> String {
    format!(
        "# Changelog\n\n前置き。\n\n## [Unreleased]\n\n{SECTION_UNRELEASED}\n\n## [0.1.0] - 2026-12-01\n\n{SECTION_0_1_0}\n\n\n## [0.0.9] - 2026-11-01\n\n### Added\n\n- 前の版\n\n[Unreleased]: https://github.com/cocoiti/with-editor/compare/v0.1.0...HEAD\n[0.1.0]: https://github.com/cocoiti/with-editor/releases/tag/v0.1.0\n[0.0.9]: https://github.com/cocoiti/with-editor/releases/tag/v0.0.9\n"
    )
}

fn changelog_without_0_1_0() -> String {
    format!(
        "# Changelog\n\n## [Unreleased]\n\n{SECTION_UNRELEASED}\n\n[Unreleased]: https://github.com/cocoiti/with-editor/commits/main\n"
    )
}

/// リリースのワークフローの `gh release create` の行に `--draft` がなく、`--prerelease` は確かめの `prerelease` の値で付ける。
fn assert_release_is_never_draft() -> anyhow::Result<()> {
    let workflow = fs::read_to_string(repo_root().join(".github/workflows/release.yml"))?;
    assert!(
        !workflow.contains("--draft"),
        "release.yml に --draft がある"
    );
    assert!(
        workflow.contains(
            "steps.check.outputs.prerelease }}\" = true ]; then set -- \"$@\" --prerelease"
        ),
        "release.yml が prerelease の値で --prerelease を付けていない"
    );
    Ok(())
}

#[test]
fn app_129_formal_and_trial_tags_use_the_version_section() -> anyhow::Result<()> {
    let repo = fake_repo(["0.1.0"; 3], &changelog_with_0_1_0())?;

    let formal = check(&repo, "v0.1.0")?;
    assert!(formal.success, "{}", formal.stderr);
    assert_eq!(
        formal.notes.as_deref(),
        Some(format!("{SECTION_0_1_0}\n").as_str())
    );
    assert_eq!(output(&formal, "version"), Some("0.1.0"));
    assert_eq!(output(&formal, "prerelease"), Some("false"));
    assert_eq!(output(&formal, "draft"), None);
    assert_eq!(output(&formal, "cask_path"), Some("Casks/with-editor.rb"));

    let trial = check(&repo, "v0.1.0-rc.1")?;
    assert!(trial.success, "{}", trial.stderr);
    assert_eq!(trial.notes, formal.notes);
    assert_eq!(output(&trial, "tag"), Some("v0.1.0-rc.1"));
    assert_eq!(output(&trial, "version"), Some("0.1.0"));
    assert_eq!(output(&trial, "prerelease"), Some("true"));
    assert_eq!(output(&trial, "draft"), None);
    assert_eq!(output(&trial, "cask_path"), Some("Casks/with-editor@rc.rb"));
    assert_release_is_never_draft()?;
    Ok(())
}

#[test]
fn app_130_without_version_section_only_trial_tag_succeeds() -> anyhow::Result<()> {
    let repo = fake_repo(["0.1.0"; 3], &changelog_without_0_1_0())?;

    let trial = check(&repo, "v0.1.0-rc.1")?;
    assert!(trial.success, "{}", trial.stderr);
    assert_eq!(
        trial.notes.as_deref(),
        Some(format!("{SECTION_UNRELEASED}\n").as_str())
    );
    assert_eq!(output(&trial, "prerelease"), Some("true"));
    assert_eq!(output(&trial, "draft"), None);
    assert_eq!(output(&trial, "cask_path"), Some("Casks/with-editor@rc.rb"));
    assert_release_is_never_draft()?;

    let formal = check(&repo, "v0.1.0")?;
    assert!(!formal.success);
    assert_eq!(formal.outputs, "");
    assert_eq!(formal.notes, None);
    assert!(
        formal.stderr.contains("CHANGELOG.md に 0.1.0 の節"),
        "{}",
        formal.stderr
    );
    Ok(())
}

#[test]
fn app_131_wrong_tags_and_uneven_versions_fail_with_reasons() -> anyhow::Result<()> {
    let repo = fake_repo(["0.1.0"; 3], &changelog_with_0_1_0())?;

    let mismatch = check(&repo, "v0.2.0")?;
    assert!(!mismatch.success);
    assert!(
        mismatch.stderr.contains("版が合いません")
            && mismatch.stderr.contains("タグの版 0.2.0")
            && mismatch.stderr.contains("アプリの版 0.1.0"),
        "{}",
        mismatch.stderr
    );
    assert_eq!(mismatch.outputs, "");
    assert_eq!(mismatch.notes, None);
    for tag in ["v0.1", "release-0.1.0"] {
        let bad = check(&repo, tag)?;
        assert!(!bad.success, "{tag}");
        assert!(
            bad.stderr.contains("タグの形が違います"),
            "{tag}: {}",
            bad.stderr
        );
        assert_eq!(bad.outputs, "");
        assert_eq!(bad.notes, None);
    }

    let uneven = fake_repo(["0.1.0", "0.1.0", "0.1.1"], &changelog_with_0_1_0())?;
    let differ = check(&uneven, "v0.1.0")?;
    assert!(!differ.success);
    assert!(
        differ.stderr.contains("版がそろっていません")
            && differ.stderr.contains("src-tauri/tauri.conf.json"),
        "{}",
        differ.stderr
    );
    assert_eq!(differ.outputs, "");
    assert_eq!(differ.notes, None);
    Ok(())
}

const SHA256: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// `with-editor-release cask <tag> <sha256>` の標準出力。
fn make_cask(tag: &str) -> anyhow::Result<String> {
    let output = release_command(&["cask", tag, SHA256])?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?)
}

/// cask に `expected` の行（前後の空白を除いて同じ）がすべてあり、`caveats` に xattr の手順があることを確かめる。
fn assert_cask_lines(cask: &str, expected: &[String]) {
    let lines: Vec<&str> = cask.lines().map(str::trim).collect();
    for expected in expected {
        assert!(
            lines.contains(&expected.as_str()),
            "{expected} がない:\n{cask}"
        );
    }
    let caveats = cask
        .split("caveats <<~EOS")
        .nth(1)
        .and_then(|rest| rest.split("EOS").next())
        .unwrap_or_default();
    assert!(
        caveats.contains("xattr -dr com.apple.quarantine /Applications/with-editor.app"),
        "caveats に xattr の手順がない:\n{cask}"
    );
}

#[test]
fn app_132_cask_has_version_sha256_url_app_arch_and_quarantine_caveat() -> anyhow::Result<()> {
    let cask = make_cask("v0.1.0")?;
    assert!(cask.starts_with("cask \"with-editor\" do\n"), "{cask}");
    assert_cask_lines(
        &cask,
        &[
            "version \"0.1.0\"".to_owned(),
            format!("sha256 \"{SHA256}\""),
            "url \"https://github.com/cocoiti/with-editor/releases/download/v#{version}/with-editor_#{version}_aarch64.dmg\"".to_owned(),
            "app \"with-editor.app\"".to_owned(),
            "depends_on arch: :arm64".to_owned(),
            "depends_on macos: :big_sur".to_owned(),
            "conflicts_with cask: \"with-editor@rc\"".to_owned(),
        ],
    );
    Ok(())
}

#[test]
fn app_155_cask_puts_wedt_on_path_with_binary() -> anyhow::Result<()> {
    let expected = "binary \"#{appdir}/with-editor.app/Contents/Resources/bin/wedt\"";
    for tag in ["v0.1.0", "v0.1.0-rc.2"] {
        let cask = make_cask(tag)?;
        assert!(
            cask.lines().map(str::trim).any(|line| line == expected),
            "{tag}: {expected} がない:\n{cask}"
        );
    }
    Ok(())
}

#[test]
fn app_161_rc_cask_has_tag_version_app_version_dmg_and_conflicts() -> anyhow::Result<()> {
    // 3 か所の版が 0.1.0 のときの試しのタグ（確かめが通ることを先に見る）
    let repo = fake_repo(["0.1.0"; 3], &changelog_with_0_1_0())?;
    let checked = check(&repo, "v0.1.0-rc.2")?;
    assert!(checked.success, "{}", checked.stderr);
    assert_eq!(
        output(&checked, "cask_path"),
        Some("Casks/with-editor@rc.rb")
    );

    let cask = make_cask("v0.1.0-rc.2")?;
    assert!(cask.starts_with("cask \"with-editor@rc\" do\n"), "{cask}");
    assert_cask_lines(
        &cask,
        &[
            "version \"0.1.0-rc.2\"".to_owned(),
            format!("sha256 \"{SHA256}\""),
            "url \"https://github.com/cocoiti/with-editor/releases/download/v#{version}/with-editor_0.1.0_aarch64.dmg\"".to_owned(),
            "app \"with-editor.app\"".to_owned(),
            "depends_on arch: :arm64".to_owned(),
            "depends_on macos: :big_sur".to_owned(),
            "conflicts_with cask: \"with-editor\"".to_owned(),
        ],
    );
    Ok(())
}

/// 読み取りだけでつないだ DMG。落としたら外す。
struct MountedDmg {
    mount: tempfile::TempDir,
}

impl MountedDmg {
    fn attach(dmg: &Path) -> anyhow::Result<Self> {
        let mount = tempfile::tempdir()?;
        let status = Command::new("hdiutil")
            .args([
                "attach",
                "-nobrowse",
                "-readonly",
                "-noautoopen",
                "-mountpoint",
            ])
            .arg(mount.path())
            .arg(dmg)
            .stdout(std::process::Stdio::null())
            .status()?;
        anyhow::ensure!(status.success(), "hdiutil attach が失敗した（{status}）");
        Ok(Self { mount })
    }
}

impl Drop for MountedDmg {
    fn drop(&mut self) {
        let _ = Command::new("hdiutil")
            .args(["detach", "-force"])
            .arg(self.mount.path())
            .stdout(std::process::Stdio::null())
            .status();
    }
}

#[test]
fn app_128_dmg_has_app_and_applications_alias_with_version_and_hook() -> anyhow::Result<()> {
    let Some(dmg) = std::env::var_os("WITH_EDITOR_DMG").filter(|v| !v.is_empty()) else {
        return Ok(());
    };
    let dmg = PathBuf::from(dmg);
    // 版は決め打ちせず、リポジトリの 3 か所（そろっていること）から読む。SPEC の 0.1.0 は例。
    let versions = with_editor_core::release::read_versions(&repo_root())?;
    let version = versions[0].version.clone();
    assert!(
        versions.iter().all(|v| v.version == version),
        "3 か所の版がそろっていない: {:?}",
        versions
            .iter()
            .map(|v| format!("{} = {}", v.file, v.version))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        dmg.file_name().and_then(|n| n.to_str()),
        Some(format!("with-editor_{version}_aarch64.dmg").as_str())
    );
    let mounted = MountedDmg::attach(&dmg)?;
    let root = mounted.mount.path();

    let app = root.join("with-editor.app");
    assert!(app.is_dir(), "{} がない", app.display());
    let alias = root.join("Applications");
    assert_eq!(
        fs::read_link(&alias)?,
        Path::new("/Applications"),
        "Applications の別名が /Applications を指す"
    );

    let bundle_version = Command::new("plutil")
        .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .output()?;
    assert!(
        bundle_version.status.success(),
        "{}",
        String::from_utf8_lossy(&bundle_version.stderr)
    );
    assert_eq!(String::from_utf8(bundle_version.stdout)?.trim(), version);

    let script = app.join("Contents/Resources/scripts/claude-code/pre-tool-use.sh");
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&script)?.permissions().mode();
        assert_eq!(mode & 0o111, 0o111, "{}: {mode:o}", script.display());
    }
    assert_eq!(
        fs::read(&script)?,
        fs::read(repo_root().join("scripts/claude-code/pre-tool-use.sh"))?
    );
    Ok(())
}

#[test]
fn app_154_dmg_app_bundles_wedt_executable() -> anyhow::Result<()> {
    // Tauri の設定が、リポジトリの `scripts/cli/wedt` をバンドルの `Contents/Resources/bin/wedt` に写す。
    let config: serde_json::Value = serde_json::from_str(&fs::read_to_string(
        repo_root().join("src-tauri/tauri.conf.json"),
    )?)?;
    assert_eq!(
        config["bundle"]["resources"]["../scripts/cli/wedt"],
        serde_json::json!("bin/wedt"),
        "{}",
        config["bundle"]
    );
    let source = repo_root().join("scripts/cli/wedt");
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&source)?.permissions().mode();
        assert_eq!(mode & 0o111, 0o111, "{}: {mode:o}", source.display());
    }

    // ビルドした DMG を確かめる（`WITH_EDITOR_DMG` を渡したときだけ。APP-128 と同じ）。
    let Some(dmg) = std::env::var_os("WITH_EDITOR_DMG").filter(|v| !v.is_empty()) else {
        return Ok(());
    };
    let mounted = MountedDmg::attach(Path::new(&dmg))?;
    let wedt = mounted
        .mount
        .path()
        .join("with-editor.app/Contents/Resources/bin/wedt");
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&wedt)?.permissions().mode();
        assert_eq!(mode & 0o111, 0o111, "{}: {mode:o}", wedt.display());
    }
    assert_eq!(fs::read(&wedt)?, fs::read(&source)?);
    Ok(())
}

#[test]
fn app_181_dmg_app_bundles_the_agent_skill() -> anyhow::Result<()> {
    // Tauri の設定が、リポジトリの `scripts/skills/with-editor/SKILL.md` をバンドルの
    // `Contents/Resources/skills/with-editor/SKILL.md` に写す。
    let config: serde_json::Value = serde_json::from_str(&fs::read_to_string(
        repo_root().join("src-tauri/tauri.conf.json"),
    )?)?;
    assert_eq!(
        config["bundle"]["resources"]["../scripts/skills/with-editor/SKILL.md"],
        serde_json::json!("skills/with-editor/SKILL.md"),
        "{}",
        config["bundle"]
    );
    let source = repo_root().join("scripts/skills/with-editor/SKILL.md");
    assert!(source.is_file(), "{}", source.display());

    // ビルドした DMG を確かめる（`WITH_EDITOR_DMG` を渡したときだけ。APP-128 と同じ）。
    let Some(dmg) = std::env::var_os("WITH_EDITOR_DMG").filter(|v| !v.is_empty()) else {
        return Ok(());
    };
    let mounted = MountedDmg::attach(Path::new(&dmg))?;
    let skill = mounted
        .mount
        .path()
        .join("with-editor.app/Contents/Resources/skills/with-editor/SKILL.md");
    assert_eq!(fs::read(&skill)?, fs::read(&source)?, "{}", skill.display());
    Ok(())
}

/// PNG の幅と高さ（IHDR）。PNG でなければ `None`。
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    if !bytes.starts_with(SIGNATURE) || bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
    let height = u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?);
    Some((width, height))
}

/// icns の各像の型（4 文字）と中身。形が壊れていればエラー。
fn icns_entries(bytes: &[u8]) -> anyhow::Result<Vec<(String, &[u8])>> {
    anyhow::ensure!(bytes.starts_with(b"icns"), "icns の見出しがない");
    let mut entries = Vec::new();
    let mut at = 8;
    while at < bytes.len() {
        let header = bytes
            .get(at..at + 8)
            .ok_or_else(|| anyhow::anyhow!("{at} の像の見出しが切れている"))?;
        let kind = String::from_utf8_lossy(&header[..4]).into_owned();
        let len = u32::from_be_bytes(header[4..8].try_into()?) as usize;
        anyhow::ensure!(len >= 8, "{kind} の長さ {len} が短い");
        let body = bytes
            .get(at + 8..at + len)
            .ok_or_else(|| anyhow::anyhow!("{kind} の中身が切れている"))?;
        entries.push((kind, body));
        at += len;
    }
    Ok(entries)
}

/// ファイルの名前（`32x32.png`・`128x128@2x.png`）が表す幅と高さ。
fn size_from_name(name: &str) -> Option<(u32, u32)> {
    let stem = name.strip_suffix(".png")?;
    let (stem, scale) = match stem.strip_suffix("@2x") {
        Some(stem) => (stem, 2),
        None => (stem, 1),
    };
    let (width, height) = stem.split_once('x')?;
    Some((
        width.parse::<u32>().ok()? * scale,
        height.parse::<u32>().ok()? * scale,
    ))
}

#[test]
fn app_157_icon_source_and_bundle_icons_have_named_sizes() -> anyhow::Result<()> {
    let src_tauri = repo_root().join("src-tauri");
    assert!(
        src_tauri.join("icons/icon.svg").is_file(),
        "src-tauri/icons/icon.svg がない"
    );
    let config: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(src_tauri.join("tauri.conf.json"))?)?;
    let icons: Vec<&str> = config["bundle"]["icon"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("bundle.icon がない: {}", config["bundle"]))?
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    for name in ["32x32.png", "128x128.png", "128x128@2x.png", "icon.icns"] {
        assert!(
            icons.contains(&format!("icons/{name}").as_str()),
            "bundle.icon に icons/{name} がない: {icons:?}"
        );
    }

    for icon in &icons {
        assert!(
            icon.starts_with("icons/") && !icon[6..].contains('/'),
            "{icon} が src-tauri/icons/ の直下でない"
        );
        let path = src_tauri.join(icon);
        let bytes = fs::read(&path).map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))?;
        let name = &icon[6..];
        if name.ends_with(".png") {
            let expected = size_from_name(name)
                .ok_or_else(|| anyhow::anyhow!("{name} の名前から大きさが読めない"))?;
            assert_eq!(png_size(&bytes), Some(expected), "{name} の幅と高さ");
        } else if name.ends_with(".icns") {
            let kinds: Vec<String> = icns_entries(&bytes)?
                .into_iter()
                .map(|(kind, _)| kind)
                .collect();
            assert!(
                kinds
                    .iter()
                    .any(|k| matches!(k.as_str(), "is32" | "icp4" | "ic04")),
                "{name} に 16×16 の像がない: {kinds:?}"
            );
            assert!(
                kinds.iter().any(|k| matches!(k.as_str(), "ic09" | "ic14")),
                "{name} に 512×512 の像がない: {kinds:?}"
            );
        }
    }

    // 512×512 の像が PNG で入っているときは、その幅と高さも確かめる。
    let icns = fs::read(src_tauri.join("icons/icon.icns"))?;
    for (kind, body) in icns_entries(&icns)? {
        if matches!(kind.as_str(), "ic09" | "ic14")
            && let Some(size) = png_size(body)
        {
            assert_eq!(size, (512, 512), "icon.icns の {kind}");
        }
    }
    Ok(())
}

#[test]
fn app_157_readers_reject_wrong_sizes_and_broken_icns() {
    // 読み手が素通りしないこと（上のテストの確かめが効いている）
    assert_eq!(size_from_name("128x128@2x.png"), Some((256, 256)));
    assert_eq!(size_from_name("32x32.png"), Some((32, 32)));
    assert_eq!(size_from_name("icon.png"), None);

    let mut png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
    png.extend_from_slice(&16u32.to_be_bytes());
    png.extend_from_slice(&32u32.to_be_bytes());
    assert_eq!(png_size(&png), Some((16, 32)));
    assert_eq!(png_size(b"GIF89a"), None);

    let mut icns = b"icns\x00\x00\x00\x18".to_vec();
    icns.extend_from_slice(b"is32\x00\x00\x00\x0aab");
    icns.extend_from_slice(b"ic09\x00\x00\x00\x08");
    let entries = icns_entries(&icns).expect("icns");
    assert_eq!(
        entries
            .iter()
            .map(|(kind, body)| (kind.as_str(), body.len()))
            .collect::<Vec<_>>(),
        vec![("is32", 2), ("ic09", 0)]
    );
    assert!(icns_entries(b"icns\x00\x00\x00\x10is32\x00\x00\x00\x20").is_err());
    assert!(icns_entries(b"PNG").is_err());
}

#[test]
fn app_158_dmg_app_icon_is_repo_icns() -> anyhow::Result<()> {
    // ビルドした DMG を確かめる（`WITH_EDITOR_DMG` を渡したときだけ。APP-128 と同じ）。
    let Some(dmg) = std::env::var_os("WITH_EDITOR_DMG").filter(|v| !v.is_empty()) else {
        return Ok(());
    };
    let mounted = MountedDmg::attach(Path::new(&dmg))?;
    let app = mounted.mount.path().join("with-editor.app");
    assert_eq!(
        fs::read(app.join("Contents/Resources/icon.icns"))?,
        fs::read(repo_root().join("src-tauri/icons/icon.icns"))?,
        "Contents/Resources/icon.icns がリポジトリの src-tauri/icons/icon.icns と違う"
    );
    let icon_file = Command::new("plutil")
        .args(["-extract", "CFBundleIconFile", "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .output()?;
    assert!(
        icon_file.status.success(),
        "{}",
        String::from_utf8_lossy(&icon_file.stderr)
    );
    let icon_file = String::from_utf8(icon_file.stdout)?;
    assert!(
        matches!(icon_file.trim(), "icon.icns" | "icon"),
        "CFBundleIconFile が icon.icns を指さない: {icon_file}"
    );
    Ok(())
}

/// ワークフローのファイル `text` の、ジョブの名前とその `runs-on` の値（ないときは `None`）。
fn jobs_and_runners(text: &str) -> Vec<(String, Option<String>)> {
    let mut jobs: Vec<(String, Option<String>)> = Vec::new();
    let mut in_jobs = false;
    for line in text.lines() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        if !line.starts_with(' ') {
            in_jobs = line.trim_end() == "jobs:";
            continue;
        }
        if !in_jobs {
            continue;
        }
        if let Some(name) = line
            .strip_prefix("  ")
            .filter(|rest| !rest.starts_with(' '))
            .and_then(|rest| rest.trim_end().strip_suffix(':'))
        {
            jobs.push((name.to_string(), None));
        } else if let Some(value) = line.strip_prefix("    runs-on:")
            && let Some(job) = jobs.last_mut()
        {
            job.1 = Some(value.trim().to_string());
        }
    }
    jobs
}

#[test]
fn app_144_workflows_run_only_on_github_hosted_runners() -> anyhow::Result<()> {
    let workflows = repo_root().join(".github/workflows");
    let mut files: Vec<PathBuf> = fs::read_dir(&workflows)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()?;
    files.retain(|path| {
        path.extension()
            .is_some_and(|ext| ext == "yml" || ext == "yaml")
    });
    files.sort();
    let names: Vec<_> = files
        .iter()
        .filter_map(|path| path.file_name()?.to_str())
        .collect();
    assert!(
        names.contains(&"ci.yml") && names.contains(&"release.yml"),
        "{names:?}"
    );

    for path in &files {
        let text = fs::read_to_string(path)?;
        let jobs = jobs_and_runners(&text);
        assert!(!jobs.is_empty(), "{}: ジョブがない", path.display());
        for (job, runner) in &jobs {
            let runner = runner.as_deref();
            assert!(
                matches!(runner, Some("ubuntu-latest" | "macos-15")),
                "{} の {job} の runs-on が ubuntu-latest か macos-15 でない: {runner:?}",
                path.display()
            );
        }
        for label in ["self-hosted", "mac-mini", "with-editor-macos"] {
            assert!(
                !text.contains(label),
                "{} に {label} のラベルがある",
                path.display()
            );
        }
    }

    let release = fs::read_to_string(workflows.join("release.yml"))?;
    assert_eq!(
        jobs_and_runners(&release),
        vec![("release".to_string(), Some("macos-15".to_string()))],
        "release.yml のビルドとリリースのジョブは macos-15"
    );
    Ok(())
}

#[test]
fn app_144_reader_finds_self_hosted_runner() {
    // 読み手が self-hosted の指定を取りこぼさないこと（上のテストが素通りしない）
    let text = "name: CI\njobs:\n  check:\n    # 説明\n    runs-on: [self-hosted, mac-mini]\n    steps:\n      - run: x\n  launch:\n    runs-on: macos-15\n";
    assert_eq!(
        jobs_and_runners(text),
        vec![
            (
                "check".to_string(),
                Some("[self-hosted, mac-mini]".to_string())
            ),
            ("launch".to_string(), Some("macos-15".to_string())),
        ]
    );
}

#[test]
fn app_160_minimum_macos_version_matches_readmes_and_manuals() -> anyhow::Result<()> {
    let root = repo_root();
    let config: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join("src-tauri/tauri.conf.json"))?)?;
    let minimum = config["bundle"]["macOS"]["minimumSystemVersion"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("bundle.macOS.minimumSystemVersion がない"))?;
    let major = minimum.split('.').next().unwrap_or_default();
    assert!(!major.is_empty(), "最低の版が読めない: {minimum}");
    let needle = format!("macOS {major}");
    for file in [
        "README.md",
        "README.ja.md",
        "docs/manual/en/install.md",
        "docs/manual/ja/install.md",
    ] {
        let text = fs::read_to_string(root.join(file))?;
        assert!(text.contains(&needle), "{file} に「{needle}」がない");
    }
    Ok(())
}
