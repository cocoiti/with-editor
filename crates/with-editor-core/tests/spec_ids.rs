//! SPEC の受け入れ条件の ID の決まり（`docs/spec/README.md` の「受け入れ条件の ID」）を確かめる。
//!
//! - 領域の中で同じ ID の条件が 2 つない。条件の ID の接頭辞は、その領域の接頭辞（README の目次の表）と同じ
//! - 条件を指すもの（SPEC・受け入れテストの名前・`e2e/`・`docs/manual-tests/`・承認済みの ADR）が、SPEC にある ID だけを指す
//! - ただし承認済みの ADR は当時の記録なので、欠番（その領域で使われた番号以下で、SPEC から消えた ID）を指してよい
//!
//! 並行する PR で番号を振り直したときに、重なった ID や直し忘れた参照を `cargo test` で見つけるためのもの。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// リポジトリの根（このクレートは `crates/with-editor-core/`）。
///
/// 環境変数 `SPEC_IDS_ROOT` があればそこを根とする（`spec_id_rules.rs` の受け入れテストが、書き換えた
/// リポジトリの写しを、ビルドし直さずに同じ確かめ方で調べるため）。
fn repo_root() -> PathBuf {
    match std::env::var_os("SPEC_IDS_ROOT") {
        Some(root) => PathBuf::from(root),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
    }
}

/// README の目次の表から、領域のファイル名と接頭辞の組を読む（例 `("files.md", "FILE")`）。
fn domain_prefixes(readme: &str) -> Vec<(String, String)> {
    readme
        .lines()
        .filter_map(|line| {
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            // `| [app.md](app.md) | `APP` | ... |` は split で先頭が空になる。
            let file = cells.get(1)?.strip_prefix('[')?.split(']').next()?;
            let prefix = cells.get(2)?.strip_prefix('`')?.strip_suffix('`')?;
            if !file.ends_with(".md") || prefix.is_empty() {
                return None;
            }
            if !prefix.chars().all(|c| c.is_ascii_uppercase()) {
                return None;
            }
            Some((file.to_string(), prefix.to_string()))
        })
        .collect()
}

/// 文章の中の `{接頭辞}-{3桁の番号}` を順に返す。前後が英数字・`-`・`_` に続くものは ID と見なさない。
fn find_ids(text: &str, prefixes: &[String]) -> Vec<String> {
    let bytes = text.as_bytes();
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    let mut found = Vec::new();
    for prefix in prefixes {
        let needle = format!("{prefix}-");
        let mut from = 0;
        while let Some(pos) = text[from..].find(&needle) {
            let start = from + pos;
            let digits = start + needle.len();
            from = start + 1;
            if start > 0 && is_word(bytes[start - 1]) {
                continue;
            }
            let end = digits + 3;
            if end > bytes.len() || !bytes[digits..end].iter().all(u8::is_ascii_digit) {
                continue;
            }
            if end < bytes.len() && is_word(bytes[end]) {
                continue;
            }
            found.push(text[start..end].to_string());
        }
    }
    found
}

/// Rust の受け入れテストの関数の名前（`fn file_001_...`）が指す ID を返す（例 `FILE-001`）。
fn find_test_fn_ids(text: &str, prefixes: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for prefix in prefixes {
        let needle = format!("fn {}_", prefix.to_ascii_lowercase());
        let mut from = 0;
        while let Some(pos) = text[from..].find(&needle) {
            let digits = from + pos + needle.len();
            from = digits;
            let number = text.get(digits..digits + 3).unwrap_or("");
            let next = text.as_bytes().get(digits + 3).copied();
            if number.bytes().all(|b| b.is_ascii_digit())
                && number.len() == 3
                && matches!(next, Some(b'_') | Some(b'('))
            {
                found.push(format!("{prefix}-{number}"));
            }
        }
    }
    found
}

/// 1 つの領域の SPEC で、行頭の `- **ID**` で定めた条件を `(ID, 行番号)` で返す。
fn defined_ids(spec: &str, prefixes: &[String]) -> Vec<(String, usize)> {
    spec.lines()
        .enumerate()
        .filter_map(|(i, line)| {
            let rest = line.strip_prefix("- **")?;
            let id = rest.split("**").next()?;
            let ids = find_ids(id, prefixes);
            (ids.len() == 1 && ids[0] == id).then(|| (id.to_string(), i + 1))
        })
        .collect()
}

/// 領域の接頭辞と違う ID、領域の中で 2 回以上定めた ID を、読める形の文で返す。
fn definition_problems(file: &str, prefix: &str, spec: &str, prefixes: &[String]) -> Vec<String> {
    let mut problems = Vec::new();
    let mut lines: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (id, line) in defined_ids(spec, prefixes) {
        if !id.starts_with(&format!("{prefix}-")) {
            problems.push(format!(
                "{file}:{line}: {id} の接頭辞が領域の接頭辞 {prefix} と違う"
            ));
        }
        lines.entry(id).or_default().push(line);
    }
    for (id, at) in lines {
        if at.len() > 1 {
            problems.push(format!("{file}: {id} が {} 回ある（行 {at:?}）", at.len()));
        }
    }
    problems
}

/// ADR の frontmatter の `status` が `accepted` か。
fn is_accepted_adr(text: &str) -> bool {
    text.strip_prefix("---")
        .and_then(|rest| rest.split("\n---").next())
        .is_some_and(|front| front.lines().any(|line| line.trim() == "status: accepted"))
}

/// 領域の接頭辞ごとに、SPEC で定めた ID のいちばん大きい番号を返す（例 `{"MCP": 44}`）。
fn max_numbers(defined: &std::collections::BTreeSet<String>) -> BTreeMap<String, u32> {
    let mut max = BTreeMap::new();
    for id in defined {
        let Some((prefix, number)) = id.rsplit_once('-') else {
            continue;
        };
        let Ok(number) = number.parse::<u32>() else {
            continue;
        };
        let entry = max.entry(prefix.to_string()).or_insert(0);
        *entry = (*entry).max(number);
    }
    max
}

/// SPEC にない `id` が欠番か（その領域で使われた番号以下か）。ADR は欠番を指してよい。
fn is_retired(id: &str, max: &BTreeMap<String, u32>) -> bool {
    let Some((prefix, number)) = id.rsplit_once('-') else {
        return false;
    };
    match (number.parse::<u32>(), max.get(prefix)) {
        (Ok(number), Some(&max)) => number <= max,
        _ => false,
    }
}

fn collect_files(dir: &Path, extensions: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if !matches!(name.as_ref(), "node_modules" | "target" | "dist" | "gen") {
                collect_files(&path, extensions, out);
            }
        } else if path
            .extension()
            .is_some_and(|ext| extensions.iter().any(|e| ext == *e))
        {
            out.push(path);
        }
    }
}

#[test]
fn finds_ids_only_with_word_boundaries() {
    let prefixes = vec!["FILE".to_string(), "MCP".to_string()];
    assert_eq!(
        find_ids(
            "FILE-001・MCP-012、XFILE-002 FILE-0034 FILE-01 (FILE-999)",
            &prefixes
        ),
        vec!["FILE-001", "FILE-999", "MCP-012"]
    );
}

#[test]
fn finds_ids_in_test_function_names() {
    let prefixes = vec!["FILE".to_string(), "AGENT".to_string()];
    let text =
        "async fn file_001_opens() {}\nfn agent_012() {}\nfn file_helper() {}\nfn file_0123_x() {}";
    assert_eq!(
        find_test_fn_ids(text, &prefixes),
        vec!["FILE-001", "AGENT-012"]
    );
}

#[test]
fn reads_domain_prefixes_from_the_readme_table() {
    let readme = "| 領域 | 接頭辞 | 扱う内容 |\n|---|---|---|\n| [app.md](app.md) | `APP` | 起動 |\n| [agent-edits.md](agent-edits.md) | `AGENT` | 編集 |\n";
    assert_eq!(
        domain_prefixes(readme),
        vec![
            ("app.md".to_string(), "APP".to_string()),
            ("agent-edits.md".to_string(), "AGENT".to_string()),
        ]
    );
}

#[test]
fn reports_duplicated_ids_and_wrong_prefixes() {
    let prefixes = vec!["FILE".to_string(), "MCP".to_string()];
    let spec = "- **FILE-001**: a\n- **FILE-002**: b\n本文の FILE-001 は参照\n- **FILE-001**: c\n- **MCP-003**: d\n";
    assert_eq!(
        definition_problems("files.md", "FILE", spec, &prefixes),
        vec![
            "files.md:5: MCP-003 の接頭辞が領域の接頭辞 FILE と違う".to_string(),
            "files.md: FILE-001 が 2 回ある（行 [1, 4]）".to_string(),
        ]
    );
}

#[test]
fn reads_adr_status_from_frontmatter() {
    assert!(is_accepted_adr(
        "---\nstatus: accepted\ndomain: app\n---\n\n# x\n"
    ));
    assert!(!is_accepted_adr(
        "---\nstatus: superseded\n---\n\nstatus: accepted\n"
    ));
    assert!(!is_accepted_adr("# frontmatter なし\nstatus: accepted\n"));
}

#[test]
fn retired_ids_are_numbers_up_to_the_largest_in_the_domain() {
    let defined: std::collections::BTreeSet<String> = ["MCP-002", "MCP-044", "FILE-010"]
        .into_iter()
        .map(String::from)
        .collect();
    let max = max_numbers(&defined);
    assert!(is_retired("MCP-001", &max));
    assert!(is_retired("FILE-009", &max));
    assert!(!is_retired("MCP-045", &max));
    assert!(!is_retired("FILE-011", &max));
    assert!(!is_retired("APP-001", &max));
}

#[test]
fn spec_ids_are_unique_within_each_domain() {
    let root = repo_root();
    let readme = fs::read_to_string(root.join("docs/spec/README.md")).expect("SPEC の README");
    let domains = domain_prefixes(&readme);
    assert!(!domains.is_empty(), "README の目次の表から領域を読める");
    let prefixes: Vec<String> = domains.iter().map(|(_, p)| p.clone()).collect();

    let mut problems = Vec::new();
    for (file, prefix) in &domains {
        let spec = fs::read_to_string(root.join("docs/spec").join(file))
            .unwrap_or_else(|e| panic!("docs/spec/{file} を読める: {e}"));
        problems.extend(definition_problems(file, prefix, &spec, &prefixes));
    }
    assert!(
        problems.is_empty(),
        "受け入れ条件の ID:\n{}",
        problems.join("\n")
    );
}

#[test]
fn references_point_to_ids_defined_in_spec() {
    let root = repo_root();
    let readme = fs::read_to_string(root.join("docs/spec/README.md")).expect("SPEC の README");
    let domains = domain_prefixes(&readme);
    let prefixes: Vec<String> = domains.iter().map(|(_, p)| p.clone()).collect();
    let mut defined = std::collections::BTreeSet::new();
    for (file, _) in &domains {
        let spec = fs::read_to_string(root.join("docs/spec").join(file)).expect("SPEC を読める");
        defined.extend(defined_ids(&spec, &prefixes).into_iter().map(|(id, _)| id));
    }

    let max = max_numbers(&defined);

    let mut files = Vec::new();
    collect_files(&root.join("docs/spec"), &["md"], &mut files);
    collect_files(&root.join("docs/manual-tests"), &["md"], &mut files);
    collect_files(&root.join("docs/adr"), &["md"], &mut files);
    collect_files(&root.join("e2e"), &["ts"], &mut files);
    collect_files(&root.join("src"), &["ts"], &mut files);
    collect_files(&root.join("crates"), &["rs"], &mut files);
    collect_files(&root.join("src-tauri/src"), &["rs"], &mut files);

    let mut problems = Vec::new();
    for path in files {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let relative = path
            .strip_prefix(&root)
            .unwrap_or(&path)
            .display()
            .to_string();
        // 置き換え済み・廃止・取り下げの ADR は当時の ID を指したままでよい。目次は作られたもの。
        if relative.starts_with("docs/adr/")
            && (relative.contains("/index/") || !is_accepted_adr(&text))
        {
            continue;
        }
        // このファイルの単体テストの例は SPEC にない ID を使う。
        if relative.ends_with("tests/spec_ids.rs") {
            continue;
        }
        let mut ids = find_ids(&text, &prefixes);
        ids.extend(find_test_fn_ids(&text, &prefixes));
        ids.sort();
        ids.dedup();
        // 承認済みの ADR は当時の記録なので、欠番になった ID を指したままでよい。
        let is_adr = relative.starts_with("docs/adr/");
        for id in ids {
            if !defined.contains(&id) && !(is_adr && is_retired(&id, &max)) {
                problems.push(format!("{relative}: {id} が SPEC にない"));
            }
        }
    }
    assert!(
        problems.is_empty(),
        "SPEC にない ID を指している:\n{}",
        problems.join("\n")
    );
}
