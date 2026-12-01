//! 受け入れテスト: `docs/spec/app.md` の「配布」（配る物・版とタグ・Homebrew の cask）。コマンド `wedt` の
//! 振る舞い（APP-149〜APP-153）は `wedt.rs`。
//!
//! 読み替え:
//! - 「リリースの確かめ」は、リリースのワークフロー（`.github/workflows/release.yml`）が呼ぶ
//!   `with-editor-release check` のコマンドを、一時のフォルダに置いた 3 か所の版のファイルと `CHANGELOG.md` で
//!   起動することに読み替える。「正式の版として扱う」「下書きのプレリリースとして扱う」は、コマンドが
//!   `$GITHUB_OUTPUT` に出す `prerelease=`・`draft=` の値で確かめる（ワークフローはその値で `gh release create` の
//!   `--draft`・`--prerelease` を決める）
//! - 「cask を作る」は `with-editor-release cask` のコマンドの標準出力に読み替える
//! - DMG（APP-128・APP-154）は、`npx tauri build --bundles app,dmg` のあとに `WITH_EDITOR_DMG` にその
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
    assert_eq!(output(&formal, "draft"), Some("false"));

    let trial = check(&repo, "v0.1.0-rc.1")?;
    assert!(trial.success, "{}", trial.stderr);
    assert_eq!(trial.notes, formal.notes);
    assert_eq!(output(&trial, "tag"), Some("v0.1.0-rc.1"));
    assert_eq!(output(&trial, "version"), Some("0.1.0"));
    assert_eq!(output(&trial, "prerelease"), Some("true"));
    assert_eq!(output(&trial, "draft"), Some("true"));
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
    assert_eq!(output(&trial, "draft"), Some("true"));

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

#[test]
fn app_132_cask_has_version_sha256_url_app_arch_and_quarantine_caveat() -> anyhow::Result<()> {
    let sha256 = "0123456789abcdef".repeat(4);
    let output = release_command(&["cask", "0.1.0", &sha256])?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let cask = String::from_utf8(output.stdout)?;

    let lines: Vec<&str> = cask.lines().map(str::trim).collect();
    for expected in [
        "cask \"with-editor\" do".to_owned(),
        "version \"0.1.0\"".to_owned(),
        format!("sha256 \"{sha256}\""),
        "url \"https://github.com/cocoiti/with-editor/releases/download/v#{version}/with-editor_#{version}_aarch64.dmg\"".to_owned(),
        "app \"with-editor.app\"".to_owned(),
        "depends_on arch: :arm64".to_owned(),
    ] {
        assert!(lines.contains(&expected.as_str()), "{expected} がない:\n{cask}");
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
    Ok(())
}

#[test]
fn app_155_cask_puts_wedt_on_path_with_binary() -> anyhow::Result<()> {
    let sha256 = "0123456789abcdef".repeat(4);
    let output = release_command(&["cask", "0.1.0", &sha256])?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let cask = String::from_utf8(output.stdout)?;
    let expected = "binary \"#{appdir}/with-editor.app/Contents/Resources/bin/wedt\"";
    assert!(
        cask.lines().map(str::trim).any(|line| line == expected),
        "{expected} がない:\n{cask}"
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
