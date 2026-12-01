//! 受け入れテスト: `docs/spec/app.md` の「マニュアル」（日本語と英語のマニュアルのページの構成・README からのリンク）。
//!
//! 読み替え:
//! - 「リンク」は Markdown のインラインのリンク `[文](先)` に読み替える（囲みのコードの中は除く）。
//!   先の `#` からあとは見出しへの飛び先なので、ファイルがあるかだけを見る
//! - 「目次」は `README.md` の番号付きの並び（`1. [文](先)`）のリンクに読み替える

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

/// リポジトリのルート。
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn manual_dir(lang: &str) -> PathBuf {
    repo_root().join("docs/manual").join(lang)
}

/// フォルダの Markdown のファイルの名前の集まり。
fn markdown_names(dir: &Path) -> anyhow::Result<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name.ends_with(".md") {
            names.insert(name);
        }
    }
    Ok(names)
}

/// 1 行のインラインのリンクの先。
fn line_links(line: &str) -> Vec<String> {
    let mut links = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find("](") {
        let after = &rest[start + 2..];
        let Some(end) = after.find(')') else { break };
        links.push(after[..end].to_string());
        rest = &after[end + 1..];
    }
    links
}

/// Markdown の本文のリンクの先（囲みのコードの中は除く）。
fn links(markdown: &str) -> Vec<String> {
    let mut in_fence = false;
    let mut links = Vec::new();
    for line in markdown.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if !in_fence {
            links.extend(line_links(line));
        }
    }
    links
}

/// リポジトリの中を指すリンクか（URL・ページの中の飛び先でないもの）。
fn is_local(target: &str) -> bool {
    !(target.contains("://") || target.starts_with("mailto:") || target.starts_with('#'))
}

/// `from` のファイルからのリンクの先のパス（`#` からあとを除く）。
fn resolve(from: &Path, target: &str) -> PathBuf {
    let path = target.split('#').next().unwrap_or_default();
    from.parent().unwrap_or(Path::new(".")).join(path)
}

/// `README.md` の目次（番号付きの並び）のリンクの先。
fn table_of_contents(readme: &str) -> Vec<String> {
    readme
        .lines()
        .filter(|line| {
            let digits = line.chars().take_while(char::is_ascii_digit).count();
            digits > 0 && line[digits..].starts_with(". [")
        })
        .flat_map(line_links)
        .collect()
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

#[test]
fn app_139_ja_and_en_manuals_have_same_pages_toc_cross_links_and_no_broken_links()
-> anyhow::Result<()> {
    let ja = manual_dir("ja");
    let en = manual_dir("en");
    let ja_names = markdown_names(&ja)?;
    let en_names = markdown_names(&en)?;
    assert_eq!(ja_names, en_names);
    assert!(ja_names.contains("README.md"), "{ja_names:?}");

    let ja_readme = ja.join("README.md");
    let en_readme = en.join("README.md");
    let ja_toc = table_of_contents(&fs::read_to_string(&ja_readme)?);
    let en_toc = table_of_contents(&fs::read_to_string(&en_readme)?);
    assert!(!ja_toc.is_empty());
    assert_eq!(ja_toc, en_toc);

    for (readme, other) in [(&ja_readme, &en_readme), (&en_readme, &ja_readme)] {
        let text = fs::read_to_string(readme)?;
        assert!(
            links(&text)
                .iter()
                .filter(|target| is_local(target))
                .any(|target| same_file(&resolve(readme, target), other)),
            "{} に {} へのリンクがない",
            readme.display(),
            other.display()
        );
    }

    for name in &ja_names {
        let page = ja.join(name);
        let en_page = en.join(name);
        assert!(
            links(&fs::read_to_string(&page)?)
                .iter()
                .filter(|target| is_local(target))
                .any(|target| same_file(&resolve(&page, target), &en_page)),
            "{} に {} へのリンクがない",
            page.display(),
            en_page.display()
        );
    }

    for dir in [&ja, &en] {
        for name in markdown_names(dir)? {
            let page = dir.join(&name);
            for target in links(&fs::read_to_string(&page)?) {
                if is_local(&target) {
                    assert!(
                        resolve(&page, &target).exists(),
                        "{} のリンク {target} の先がない",
                        page.display()
                    );
                }
            }
        }
    }
    Ok(())
}

#[test]
fn app_140_readmes_link_to_both_manuals_and_each_other_before_first_section() -> anyhow::Result<()>
{
    let root = repo_root();
    for (name, other) in [("README.md", "README.ja.md"), ("README.ja.md", "README.md")] {
        let readme = root.join(name);
        let text = fs::read_to_string(&readme)?;
        let head: String = text
            .lines()
            .take_while(|line| !line.starts_with("## "))
            .collect::<Vec<_>>()
            .join("\n");
        let targets: Vec<PathBuf> = links(&head)
            .iter()
            .filter(|target| is_local(target))
            .map(|target| resolve(&readme, target))
            .collect();
        let expected = [
            manual_dir("en").join("README.md"),
            manual_dir("ja").join("README.md"),
            root.join(other),
        ];
        for file in expected {
            assert!(
                targets.iter().any(|target| same_file(target, &file)),
                "{name} の最初の節より前に {} へのリンクがない",
                file.display()
            );
        }
    }
    Ok(())
}

#[test]
fn app_162_install_pages_have_rc_cask_and_readmes_do_not() -> anyhow::Result<()> {
    for lang in ["en", "ja"] {
        let install = fs::read_to_string(manual_dir(lang).join("install.md"))?;
        for command in [
            "brew install --cask with-editor@rc",
            "brew uninstall --cask with-editor@rc",
        ] {
            assert!(
                install.contains(command),
                "{lang}/install.md に {command} がない"
            );
        }
    }
    for readme in ["README.md", "README.ja.md"] {
        let text = fs::read_to_string(repo_root().join(readme))?;
        assert!(
            !text.contains("with-editor@rc"),
            "{readme} に with-editor@rc がある"
        );
    }
    Ok(())
}
