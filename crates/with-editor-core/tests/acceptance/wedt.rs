//! 受け入れテスト: `docs/spec/app.md` の「コマンド（wedt）」（APP-149〜APP-153）と「エージェント向けのスキル」
//! （APP-173〜APP-175・APP-177〜APP-180・APP-182。端末での確かめの APP-176 は手で確かめる）。
//!
//! 読み替え:
//! - `{T}/with-editor.app` は一時のフォルダに作ったバンドルの代わり（`Contents/Info.plist` と
//!   `Contents/Resources/bin/wedt` と `Contents/Resources/skills/with-editor/SKILL.md` だけ）。`{T}` はシンボリック
//!   リンクを解いたパスにする（スクリプトは自分の実体の場所からバンドルを決める）
//! - `HOME` はどのテストでも一時のフォルダ `{H}`（空）にし、本物の `~/.claude` に触れない。git の作業ツリーを
//!   探すのは一時のフォルダの中だけにする（`GIT_CEILING_DIRECTORIES`）
//! - 標準入力は端末でない（`Command::output` は標準入力を閉じる）
//! - 「引数を記録するだけの `open`」は、PATH の先頭のフォルダに置いた、呼ばれるたびに引数の数と引数を 1 行ずつ
//!   記録のファイルに足して `WEDT_OPEN_EXIT`（既定 0）で終わるシェルスクリプト。本物のアプリは起動しない
//! - 作業フォルダ `{W}` もシンボリックリンクを解いたパスにし、`PWD` に同じパスを渡す

use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Command,
};

/// リポジトリのルート。
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// リポジトリの `scripts/cli/wedt`。
fn repo_wedt() -> PathBuf {
    repo_root().join("scripts/cli/wedt")
}

/// リポジトリの `scripts/skills/with-editor/SKILL.md`。
fn repo_skill() -> PathBuf {
    repo_root().join("scripts/skills/with-editor/SKILL.md")
}

/// 引数を記録するだけの `open`。
const FAKE_OPEN: &str =
    "#!/bin/sh\nprintf '%s\\n' \"$#\" \"$@\" >>\"$WEDT_OPEN_LOG\"\nexit \"${WEDT_OPEN_EXIT:-0}\"\n";

/// APP-149 の状態: バンドル `{T}/with-editor.app`・作業フォルダ `{W}`・PATH の先頭の `open`。
struct Setup {
    _dir: tempfile::TempDir,
    /// `{T}/with-editor.app`
    bundle: PathBuf,
    /// `{T}/with-editor.app/Contents/Resources/bin/wedt`
    wedt: PathBuf,
    /// `{W}`
    work: PathBuf,
    /// PATH に入れたフォルダ（`open` を置く）
    path_dir: PathBuf,
    /// `open` の記録
    log: PathBuf,
    /// `{H}`（`HOME`）
    home: PathBuf,
    /// 一時のフォルダの根（git の作業ツリーを探す上限）
    root: PathBuf,
}

const VERSION: &str = "0.1.0";

impl Setup {
    fn new() -> anyhow::Result<Self> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;

        let bundle = root.join("T/with-editor.app");
        let bin = bundle.join("Contents/Resources/bin");
        fs::create_dir_all(&bin)?;
        fs::write(
            bundle.join("Contents/Info.plist"),
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\">\n<dict>\n\t<key>CFBundleName</key>\n\t<string>with-editor</string>\n\t<key>CFBundleShortVersionString</key>\n\t<string>{VERSION}</string>\n</dict>\n</plist>\n"
            ),
        )?;
        let wedt = bin.join("wedt");
        fs::copy(repo_wedt(), &wedt)?;
        fs::set_permissions(&wedt, fs::Permissions::from_mode(0o755))?;
        let skills = bundle.join("Contents/Resources/skills/with-editor");
        fs::create_dir_all(&skills)?;
        fs::copy(repo_skill(), skills.join("SKILL.md"))?;

        let home = root.join("H");
        fs::create_dir(&home)?;

        let parent = root.join("P");
        let work = parent.join("W");
        fs::create_dir_all(work.join("notes"))?;
        fs::create_dir_all(work.join("sub"))?;
        fs::write(work.join("a.md"), "a\n")?;
        fs::write(work.join("sub/b.md"), "b\n")?;
        fs::write(parent.join("c.md"), "c\n")?;

        let path_dir = root.join("path");
        fs::create_dir(&path_dir)?;
        let open = path_dir.join("open");
        fs::write(&open, FAKE_OPEN)?;
        fs::set_permissions(&open, fs::Permissions::from_mode(0o755))?;

        Ok(Self {
            bundle,
            wedt,
            work,
            path_dir,
            log: root.join("open.log"),
            home,
            root,
            _dir: dir,
        })
    }

    /// `program` を `{W}` で `args` を付けて実行する。`open_exit` は `open` の終了コード。
    fn run(&self, program: &Path, args: &[&str], open_exit: i32) -> anyhow::Result<Run> {
        self.run_in(program, &self.work, args, open_exit)
    }

    /// `program` を作業フォルダ `dir` で `args` を付けて実行する。
    fn run_in(
        &self,
        program: &Path,
        dir: &Path,
        args: &[&str],
        open_exit: i32,
    ) -> anyhow::Result<Run> {
        let _ = fs::remove_file(&self.log);
        let path = format!(
            "{}:{}",
            self.path_dir.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let output = Command::new(program)
            .args(args)
            .current_dir(dir)
            .env("PWD", dir)
            .env("PATH", path)
            .env("HOME", &self.home)
            .env("GIT_CEILING_DIRECTORIES", &self.root)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env("WEDT_OPEN_LOG", &self.log)
            .env("WEDT_OPEN_EXIT", open_exit.to_string())
            .output()?;
        Ok(Run {
            code: output.status.code(),
            stdout: String::from_utf8(output.stdout)?,
            stderr: String::from_utf8(output.stderr)?,
            calls: self.calls()?,
        })
    }

    fn wedt(&self, args: &[&str]) -> anyhow::Result<Run> {
        self.run(&self.wedt, args, 0)
    }

    /// `open` が呼ばれた回ごとの引数。
    fn calls(&self) -> anyhow::Result<Vec<Vec<String>>> {
        let Ok(text) = fs::read_to_string(&self.log) else {
            return Ok(Vec::new());
        };
        let mut lines = text.lines();
        let mut calls = Vec::new();
        while let Some(count) = lines.next() {
            let count: usize = count.parse()?;
            calls.push(
                (0..count)
                    .map(|_| lines.next().unwrap_or_default().to_string())
                    .collect(),
            );
        }
        Ok(calls)
    }

    fn bundle_str(&self) -> String {
        self.bundle.to_string_lossy().into_owned()
    }

    fn work_path(&self, rest: &str) -> String {
        if rest.is_empty() {
            self.work.to_string_lossy().into_owned()
        } else {
            self.work.join(rest).to_string_lossy().into_owned()
        }
    }
}

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
    calls: Vec<Vec<String>>,
}

#[test]
fn app_149_relative_paths_become_absolute_in_one_open_call() -> anyhow::Result<()> {
    let setup = Setup::new()?;
    let abs = repo_root().join("Cargo.toml").canonicalize()?;
    let abs = abs.to_string_lossy().into_owned();

    let run = setup.wedt(&["a.md", "notes", "sub/../sub/b.md", "../c.md", &abs])?;
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    let parent = setup.work.parent().unwrap_or(Path::new("/"));
    assert_eq!(
        run.calls,
        vec![vec![
            "-a".to_string(),
            setup.bundle_str(),
            setup.work_path("a.md"),
            setup.work_path("notes"),
            setup.work_path("sub/b.md"),
            parent.join("c.md").to_string_lossy().into_owned(),
            abs,
        ]]
    );

    // open の終了コードをそのまま返す。
    let failed = setup.run(&setup.wedt, &["a.md"], 3)?;
    assert_eq!(failed.code, Some(3));
    assert_eq!(failed.calls.len(), 1);

    let dot = setup.wedt(&["."])?;
    assert_eq!(dot.code, Some(0), "{}", dot.stderr);
    assert_eq!(
        dot.calls,
        vec![vec![
            "-a".to_string(),
            setup.bundle_str(),
            setup.work_path("")
        ]]
    );
    Ok(())
}

#[test]
fn app_150_no_arguments_only_launches_the_app() -> anyhow::Result<()> {
    let setup = Setup::new()?;
    let run = setup.wedt(&[])?;
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(run.calls, vec![vec!["-a".to_string(), setup.bundle_str()]]);

    let failed = setup.run(&setup.wedt, &[], 1)?;
    assert_eq!(failed.code, Some(1));
    assert_eq!(
        failed.calls,
        vec![vec!["-a".to_string(), setup.bundle_str()]]
    );
    Ok(())
}

#[test]
fn app_151_symlink_opens_the_bundle_and_repo_script_opens_by_name() -> anyhow::Result<()> {
    let setup = Setup::new()?;
    symlink(&setup.wedt, setup.path_dir.join("wedt"))?;

    // PATH の中のリンクの名前で実行する。
    let path = format!(
        "{}:{}",
        setup.path_dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let _ = fs::remove_file(&setup.log);
    let output = Command::new("sh")
        .args(["-c", "wedt a.md"])
        .current_dir(&setup.work)
        .env("PWD", &setup.work)
        .env("PATH", path)
        .env("WEDT_OPEN_LOG", &setup.log)
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        setup.calls()?,
        vec![vec![
            "-a".to_string(),
            setup.bundle_str(),
            setup.work_path("a.md")
        ]]
    );

    let direct = setup.run(&repo_wedt(), &["a.md"], 0)?;
    assert_eq!(direct.code, Some(0), "{}", direct.stderr);
    assert_eq!(
        direct.calls,
        vec![vec![
            "-a".to_string(),
            "with-editor".to_string(),
            setup.work_path("a.md")
        ]]
    );
    Ok(())
}

#[test]
fn app_152_missing_path_opens_nothing_and_exits_1() -> anyhow::Result<()> {
    let setup = Setup::new()?;
    let run = setup.wedt(&["a.md", "missing.md"])?;
    assert_eq!(run.code, Some(1));
    assert!(run.calls.is_empty(), "{:?}", run.calls);
    assert_eq!(run.stderr, "wedt: missing.md: No such file or directory\n");
    assert!(!setup.work.join("missing.md").exists());
    Ok(())
}

#[test]
fn app_153_help_version_unknown_option_and_double_dash() -> anyhow::Result<()> {
    let setup = Setup::new()?;
    for flag in ["--help", "-h"] {
        let run = setup.wedt(&[flag])?;
        assert_eq!(run.code, Some(0), "{flag}: {}", run.stderr);
        assert!(
            run.stdout.starts_with("Usage: wedt [file|folder ...]"),
            "{flag}: {}",
            run.stdout
        );
        assert!(run.calls.is_empty(), "{flag}");
    }
    for flag in ["--version", "-v"] {
        let run = setup.wedt(&[flag])?;
        assert_eq!(run.code, Some(0), "{flag}: {}", run.stderr);
        assert_eq!(run.stdout, format!("wedt {VERSION}\n"), "{flag}");
        assert!(run.calls.is_empty(), "{flag}");
    }

    let unknown = setup.wedt(&["--wait", "a.md"])?;
    assert_eq!(unknown.code, Some(2));
    assert!(
        unknown.stderr.starts_with("wedt: unknown option: --wait\n"),
        "{}",
        unknown.stderr
    );
    assert!(unknown.calls.is_empty());

    fs::write(setup.work.join("-x.md"), "x\n")?;
    let dashed = setup.wedt(&["--", "-x.md"])?;
    assert_eq!(dashed.code, Some(0), "{}", dashed.stderr);
    assert_eq!(
        dashed.calls,
        vec![vec![
            "-a".to_string(),
            setup.bundle_str(),
            setup.work_path("-x.md")
        ]]
    );
    Ok(())
}

impl Setup {
    fn skill(&self, args: &[&str]) -> anyhow::Result<Run> {
        let mut all = vec!["skill"];
        all.extend_from_slice(args);
        self.wedt(&all)
    }

    /// `{H}/.claude/skills/with-editor`
    fn home_skill_dir(&self) -> PathBuf {
        self.home.join(".claude/skills/with-editor")
    }
}

/// `{dir}/.claude/skills/with-editor/SKILL.md` の中身が同梱のスキルと同じこと。
fn assert_installed(dir: &Path) -> anyhow::Result<()> {
    let target = dir.join(".claude/skills/with-editor/SKILL.md");
    assert_eq!(
        fs::read(&target)?,
        fs::read(repo_skill())?,
        "{}",
        target.display()
    );
    Ok(())
}

fn path_str(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[test]
fn app_173_skill_install_puts_the_skill_in_home_and_is_idempotent() -> anyhow::Result<()> {
    let setup = Setup::new()?;
    let target = setup.home_skill_dir().join("SKILL.md");

    let run = setup.skill(&["install"])?;
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(
        run.stdout,
        format!("Installed the with-editor skill to {}\n", path_str(&target))
    );
    assert_installed(&setup.home)?;
    assert!(run.calls.is_empty(), "{:?}", run.calls);

    let modified = fs::metadata(&target)?.modified()?;
    let again = setup.skill(&["install"])?;
    assert_eq!(again.code, Some(0), "{}", again.stderr);
    assert_eq!(
        again.stdout,
        format!(
            "The with-editor skill is already installed at {}\n",
            path_str(&target)
        )
    );
    assert_installed(&setup.home)?;
    assert_eq!(fs::metadata(&target)?.modified()?, modified);
    assert!(again.calls.is_empty(), "{:?}", again.calls);
    Ok(())
}

/// `{dir}` で `git init` する。
fn git_init(dir: &Path) -> anyhow::Result<()> {
    let output = Command::new("git")
        .args(["init", "-q"])
        .current_dir(dir)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .output()?;
    anyhow::ensure!(
        output.status.success(),
        "git init: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

#[test]
fn app_174_skill_install_project_uses_git_top_or_current_folder() -> anyhow::Result<()> {
    let setup = Setup::new()?;
    git_init(&setup.work)?;
    let sub = setup.work.join("sub");

    let run = setup.run_in(&setup.wedt, &sub, &["skill", "install", "--project"], 0)?;
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(
        run.stdout,
        format!(
            "Installed the with-editor skill to {}\n",
            path_str(&setup.work.join(".claude/skills/with-editor/SKILL.md"))
        )
    );
    assert_installed(&setup.work)?;
    assert!(!setup.home_skill_dir().exists());
    assert!(!sub.join(".claude").exists());

    // git の作業ツリーでないフォルダ {P}。
    let plain = setup.root.join("plain");
    fs::create_dir(&plain)?;
    let run = setup.run_in(&setup.wedt, &plain, &["skill", "install", "--project"], 0)?;
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_installed(&plain)?;
    assert!(!setup.home_skill_dir().exists());
    Ok(())
}

#[test]
fn app_175_skill_install_refuses_different_content_without_force() -> anyhow::Result<()> {
    let setup = Setup::new()?;
    let target = setup.home_skill_dir().join("SKILL.md");
    fs::create_dir_all(setup.home_skill_dir())?;
    fs::write(&target, "old")?;

    let run = setup.skill(&["install"])?;
    assert_eq!(run.code, Some(1));
    assert_eq!(
        run.stderr,
        format!(
            "wedt: {} already exists and differs from the bundled skill; use --force to overwrite\n",
            path_str(&target)
        )
    );
    assert_eq!(fs::read_to_string(&target)?, "old");

    let forced = setup.skill(&["install", "--force"])?;
    assert_eq!(forced.code, Some(0), "{}", forced.stderr);
    assert_eq!(
        forced.stdout,
        format!("Installed the with-editor skill to {}\n", path_str(&target))
    );
    assert_installed(&setup.home)?;
    assert!(forced.calls.is_empty());
    Ok(())
}

#[test]
fn app_177_skill_uninstall_removes_only_the_with_editor_folder() -> anyhow::Result<()> {
    let setup = Setup::new()?;
    let dir = setup.home_skill_dir();
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("SKILL.md"), "old")?;
    fs::write(dir.join("notes.txt"), "notes")?;
    let other = setup.home.join(".claude/skills/other/SKILL.md");
    fs::create_dir_all(other.parent().unwrap_or(Path::new("/")))?;
    fs::write(&other, "other")?;

    let run = setup.skill(&["uninstall"])?;
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(
        run.stdout,
        format!("Removed the with-editor skill from {}\n", path_str(&dir))
    );
    assert!(!dir.exists());
    assert_eq!(fs::read_to_string(&other)?, "other");
    assert!(run.calls.is_empty());

    let again = setup.skill(&["uninstall"])?;
    assert_eq!(again.code, Some(0), "{}", again.stderr);
    assert_eq!(
        again.stdout,
        format!(
            "The with-editor skill is not installed at {}\n",
            path_str(&dir)
        )
    );
    assert!(setup.home.join(".claude/skills").is_dir());

    // --project は APP-174 と同じ置き先。
    git_init(&setup.work)?;
    let sub = setup.work.join("sub");
    let installed = setup.run_in(&setup.wedt, &sub, &["skill", "install", "--project"], 0)?;
    assert_eq!(installed.code, Some(0), "{}", installed.stderr);
    let project_dir = setup.work.join(".claude/skills/with-editor");
    assert!(project_dir.join("SKILL.md").is_file());
    let removed = setup.run_in(&setup.wedt, &sub, &["skill", "uninstall", "--project"], 0)?;
    assert_eq!(removed.code, Some(0), "{}", removed.stderr);
    assert_eq!(
        removed.stdout,
        format!(
            "Removed the with-editor skill from {}\n",
            path_str(&project_dir)
        )
    );
    assert!(!project_dir.exists());
    Ok(())
}

#[test]
fn app_178_help_lists_skill_and_misuse_exits_2() -> anyhow::Result<()> {
    let setup = Setup::new()?;
    let help = setup.wedt(&["--help"])?;
    assert_eq!(help.code, Some(0), "{}", help.stderr);
    for line in [
        "wedt skill install [--project] [--force]",
        "wedt skill uninstall [--project]",
        "wedt -- skill",
    ] {
        assert!(help.stdout.contains(line), "{line}: {}", help.stdout);
    }
    assert!(help.calls.is_empty());

    // uninstall --force が何も消さないことも確かめるため、置いておく。
    let dir = setup.home_skill_dir();
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("SKILL.md"), "old")?;
    for args in [
        &["skill"][..],
        &["skill", "list"],
        &["skill", "uninstall", "--force"],
        &["skill", "install", "extra"],
        &["skill", "install", "--wait"],
    ] {
        let run = setup.wedt(args)?;
        assert_eq!(run.code, Some(2), "{args:?}: {}", run.stderr);
        assert!(run.stderr.starts_with("wedt: "), "{args:?}: {}", run.stderr);
        assert!(
            run.stderr
                .contains("Usage: wedt skill install [--project] [--force]"),
            "{args:?}: {}",
            run.stderr
        );
        assert!(run.stdout.is_empty(), "{args:?}: {}", run.stdout);
        assert!(run.calls.is_empty(), "{args:?}");
        assert_eq!(fs::read_to_string(dir.join("SKILL.md"))?, "old", "{args:?}");
    }

    for args in [
        &["skill", "--help"][..],
        &["skill", "-h"],
        &["skill", "install", "--help"],
        &["skill", "uninstall", "-h"],
    ] {
        let run = setup.wedt(args)?;
        assert_eq!(run.code, Some(0), "{args:?}: {}", run.stderr);
        assert!(
            run.stdout
                .starts_with("Usage: wedt skill install [--project] [--force]"),
            "{args:?}: {}",
            run.stdout
        );
        assert!(run.calls.is_empty(), "{args:?}");
        assert_eq!(fs::read_to_string(dir.join("SKILL.md"))?, "old", "{args:?}");
    }
    Ok(())
}

#[test]
fn app_179_file_named_skill_opens_after_double_dash_or_later() -> anyhow::Result<()> {
    let setup = Setup::new()?;
    fs::write(setup.work.join("skill"), "s\n")?;

    let dashed = setup.wedt(&["--", "skill"])?;
    assert_eq!(dashed.code, Some(0), "{}", dashed.stderr);
    assert_eq!(
        dashed.calls,
        vec![vec![
            "-a".to_string(),
            setup.bundle_str(),
            setup.work_path("skill")
        ]]
    );

    let later = setup.wedt(&["a.md", "skill"])?;
    assert_eq!(later.code, Some(0), "{}", later.stderr);
    assert_eq!(
        later.calls,
        vec![vec![
            "-a".to_string(),
            setup.bundle_str(),
            setup.work_path("a.md"),
            setup.work_path("skill")
        ]]
    );
    assert!(!setup.home.join(".claude").exists());
    Ok(())
}

#[test]
fn app_180_missing_bundled_skill_and_repo_script() -> anyhow::Result<()> {
    let setup = Setup::new()?;
    let skills = setup.bundle.join("Contents/Resources/skills");
    fs::remove_dir_all(&skills)?;

    let run = setup.skill(&["install"])?;
    assert_eq!(run.code, Some(1));
    assert_eq!(
        run.stderr,
        format!(
            "wedt: skill not found: {}\n",
            path_str(&skills.join("with-editor/SKILL.md"))
        )
    );
    assert!(!setup.home.join(".claude").exists());
    assert!(run.calls.is_empty());

    // リポジトリの scripts/cli/wedt を直に動かすと、scripts/skills/with-editor/SKILL.md を置く。
    let direct = setup.run(&repo_wedt(), &["skill", "install"], 0)?;
    assert_eq!(direct.code, Some(0), "{}", direct.stderr);
    assert_installed(&setup.home)?;
    assert!(direct.calls.is_empty());
    Ok(())
}

/// `docs/spec/mcp.md` の「ツール」の表のツール名。
fn mcp_tool_names() -> anyhow::Result<Vec<String>> {
    let spec = fs::read_to_string(repo_root().join("docs/spec/mcp.md"))?;
    let mut names = Vec::new();
    let mut in_tools = false;
    for line in spec.lines() {
        if line.starts_with("### ") {
            in_tools = line == "### ツール";
            continue;
        }
        if !in_tools {
            continue;
        }
        if let Some(rest) = line.strip_prefix("| `")
            && let Some((name, _)) = rest.split_once("` |")
        {
            names.push(name.to_string());
        }
    }
    anyhow::ensure!(!names.is_empty(), "mcp.md のツールの表が読めない");
    Ok(names)
}

#[test]
fn app_182_skill_frontmatter_and_tool_names_match_mcp_spec() -> anyhow::Result<()> {
    let skill = fs::read_to_string(repo_skill())?;

    // 先頭の frontmatter。
    let rest = skill
        .strip_prefix("---\n")
        .ok_or_else(|| anyhow::anyhow!("frontmatter で始まらない"))?;
    let (front, body) = rest
        .split_once("\n---\n")
        .ok_or_else(|| anyhow::anyhow!("frontmatter が閉じていない"))?;
    let field = |key: &str| {
        front
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{key}:")))
            .map(|v| v.trim().to_string())
    };
    assert_eq!(field("name").as_deref(), Some("with-editor"));
    assert!(
        field("description").is_some_and(|d| !d.is_empty()),
        "{front}"
    );

    for word in [
        "read_chat_messages",
        "post_chat_message",
        "create_untitled_document",
        "list_documents",
        "wedt",
    ] {
        assert!(body.contains(word), "{word}");
    }

    // 本文の `…` で囲んだ英小文字と _ だけの名前のうち、_ を含むもの（コードのブロックの中は除く）。
    let tools = mcp_tool_names()?;
    let mut in_fence = false;
    let mut checked = 0;
    for line in body.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        for (i, part) in line.split('`').enumerate() {
            let is_name = i % 2 == 1
                && part.contains('_')
                && part.chars().all(|c| c.is_ascii_lowercase() || c == '_');
            if is_name {
                assert!(
                    tools.iter().any(|t| t == part),
                    "{part} は mcp.md のツールの表にない"
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 0);
    Ok(())
}
