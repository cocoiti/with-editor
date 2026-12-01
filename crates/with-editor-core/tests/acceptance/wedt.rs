//! 受け入れテスト: `docs/spec/app.md` の「コマンド（wedt）」（APP-149〜APP-153）。
//!
//! 読み替え:
//! - `{T}/with-editor.app` は一時のフォルダに作ったバンドルの代わり（`Contents/Info.plist` と
//!   `Contents/Resources/bin/wedt` だけ）。`{T}` はシンボリックリンクを解いたパスにする（スクリプトは自分の実体の
//!   場所からバンドルを決める）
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
            _dir: dir,
        })
    }

    /// `program` を `{W}` で `args` を付けて実行する。`open_exit` は `open` の終了コード。
    fn run(&self, program: &Path, args: &[&str], open_exit: i32) -> anyhow::Result<Run> {
        let _ = fs::remove_file(&self.log);
        let path = format!(
            "{}:{}",
            self.path_dir.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let output = Command::new(program)
            .args(args)
            .current_dir(&self.work)
            .env("PWD", &self.work)
            .env("PATH", path)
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
