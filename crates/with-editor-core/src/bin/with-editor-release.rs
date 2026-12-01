//! リリースのワークフロー（`.github/workflows/release.yml`）が使うコマンド（`docs/spec/app.md` の「配布」）。
//!
//! - `with-editor-release check <タグ> [--root <リポジトリのルート>] [--notes <本文を書くファイル>]`:
//!   タグを確かめる。通ったら本文を `--notes` のファイル（ないときは標準エラー）に書き、`$GITHUB_OUTPUT` に足す
//!   `tag=`・`version=`・`prerelease=`・`cask_name=`・`cask_path=` の行を標準出力に出す。通らなければ理由を標準エラーに
//!   出して 1 で終わる
//! - `with-editor-release cask <タグ> <sha256>`: tap（このリポジトリ）の、そのタグで更新する cask（正式の版のタグなら
//!   `Casks/with-editor.rb`、試しのタグなら `Casks/with-editor@rc.rb`）の中身を標準出力に出す

use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

use with_editor_core::release::{cask, check_release, read_versions};

const USAGE: &str = "使い方:\n  with-editor-release check <タグ> [--root <リポジトリのルート>] [--notes <ファイル>]\n  with-editor-release cask <タグ> <sha256>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("check") => check(&args[1..]),
        Some("cask") => match &args[1..] {
            [tag, sha256] => {
                let (_, text) = cask(tag, sha256).map_err(|e| e.to_string())?;
                print!("{text}");
                Ok(())
            }
            _ => Err(USAGE.to_owned()),
        },
        _ => Err(USAGE.to_owned()),
    }
}

fn check(args: &[String]) -> Result<(), String> {
    let mut tag = None;
    let mut root = PathBuf::from(".");
    let mut notes = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--root" => root = rest.next().ok_or(USAGE)?.into(),
            "--notes" => notes = Some(PathBuf::from(rest.next().ok_or(USAGE)?)),
            _ if tag.is_none() => tag = Some(arg.as_str()),
            _ => return Err(USAGE.to_owned()),
        }
    }
    let tag = tag.ok_or(USAGE)?;
    let fail = |reason: String| format!("リリースの確かめに失敗しました（{tag}）: {reason}");
    let versions = read_versions(&root).map_err(|e| fail(e.to_string()))?;
    let changelog = std::fs::read_to_string(root.join("CHANGELOG.md"))
        .map_err(|e| fail(format!("CHANGELOG.md を読めません: {e}")))?;
    let release = check_release(tag, &versions, &changelog).map_err(|e| fail(e.to_string()))?;
    match notes.as_deref() {
        Some(path) => write_notes(path, &release.notes)?,
        None => eprintln!("{}", release.notes),
    }
    print!("{}", release.github_outputs());
    Ok(())
}

fn write_notes(path: &Path, notes: &str) -> Result<(), String> {
    std::fs::write(path, format!("{notes}\n"))
        .map_err(|e| format!("本文を {} に書けません: {e}", path.display()))
}
