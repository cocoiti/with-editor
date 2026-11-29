//! 受け入れテスト: `docs/spec/README.md` の「受け入れ条件の ID」の運用ルール（#27）。
//!
//! 公開された入口は `cargo test -p with-editor-core --test spec_ids`（README の運用ルールに書かれた確かめ方）。
//! リポジトリの追跡されたファイルを `target/spec-id-rules-acceptance/<テストの名前>` に写し、そこで SPEC・テスト・
//! 手順・ADR を書き換えて、その入口と同じテストを流し、終了の状態で結果を確かめる。本物のリポジトリのファイルは
//! 書き換えない。
//!
//! 入口のテストは `spec_ids.rs` をこのバイナリにモジュールとして取り込み、このバイナリを `spec_ids::` に
//! 絞って子のプロセスとして起動する（環境変数 `SPEC_IDS_ROOT` で写しを指す）。入れ子の `cargo test` で
//! 依存ごとビルドし直さないため。
//!
//! このファイル自体も ID を指すファイルとして読まれうるので、存在しない ID は文字列をつないで作る。

#[path = "spec_ids.rs"]
mod spec_ids;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn acceptance_dir() -> PathBuf {
    repo_root().join("target/spec-id-rules-acceptance")
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("リポジトリの根")
}

/// 接頭辞と 3 桁の番号の ID を、このファイルに ID の文字列をそのまま書かずに作る。
fn id(prefix: &str, n: u32) -> String {
    format!("{prefix}{}{n:03}", '-')
}

struct Workspace {
    root: PathBuf,
}

impl Workspace {
    /// 追跡されたファイル（と、まだコミットしていないが無視されていないファイル）を写しの場所に写す。
    /// 写しの場所はテストごとに分けるので、テストは並行して流れてよい。
    fn copy_of_repo(name: &str) -> Self {
        let src = repo_root();
        let out = Command::new("git")
            .args(["ls-files", "-co", "--exclude-standard", "-z"])
            .current_dir(&src)
            .output()
            .expect("git ls-files");
        assert!(out.status.success(), "git ls-files が失敗した");
        let root = acceptance_dir().join(name);
        if root.exists() {
            fs::remove_dir_all(&root).expect("前の写しを消す");
        }
        fs::create_dir_all(&root).unwrap();
        for rel in out.stdout.split(|b| *b == 0).filter(|s| !s.is_empty()) {
            let rel = Path::new(std::str::from_utf8(rel).expect("UTF-8 のパス"));
            let from = src.join(rel);
            if !from.is_file() {
                continue;
            }
            let to = root.join(rel);
            fs::create_dir_all(to.parent().unwrap()).unwrap();
            fs::copy(&from, &to).unwrap();
        }
        Workspace { root }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.path(rel)).unwrap()
    }

    fn write(&self, rel: &str, text: &str) {
        let p = self.path(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, text).unwrap();
    }

    /// README の運用ルールにある確かめ方 `cargo test -p with-editor-core --test spec_ids` と同じテストを写しで流す。
    fn check(&self) -> (bool, String) {
        let exe = std::env::current_exe().expect("このテストのバイナリ");
        let out = Command::new(exe)
            .arg("spec_ids::")
            .env("SPEC_IDS_ROOT", &self.root)
            .output()
            .expect("spec_ids のテストを起動できない");
        let log = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        // 絞り込みが外れて何も流れていない（0 件で通る）のを、通ったと見なさない
        assert!(
            log.contains("spec_ids::spec_ids_are_unique_within_each_domain")
                && log.contains("spec_ids::references_point_to_ids_defined_in_spec"),
            "入口のテストが流れていない\n{log}"
        );
        (out.status.success(), log)
    }

    fn assert_passes(&self, what: &str) {
        let (ok, log) = self.check();
        assert!(ok, "{what}: 通るはずが失敗した\n{log}");
    }

    fn assert_fails(&self, what: &str, expect_in_log: &str) {
        let (ok, log) = self.check();
        assert!(!ok, "{what}: 失敗するはずが通った\n{log}");
        assert!(
            log.contains(expect_in_log),
            "{what}: 失敗の出力に {expect_in_log} が出ていない\n{log}"
        );
    }
}

/// files.md の中で使われている FILE の番号のうち、いちばん大きいもの。
fn max_file_number(ws: &Workspace) -> u32 {
    let text = ws.read("docs/spec/files.md");
    let mut max = 0;
    let bytes = text.as_bytes();
    let head = format!("FILE{}", '-');
    let head = head.as_str();
    let mut i = 0;
    while let Some(pos) = text[i..].find(head) {
        let s = i + pos + head.len();
        if s + 3 <= bytes.len() && bytes[s..s + 3].iter().all(u8::is_ascii_digit) {
            let n: u32 = text[s..s + 3].parse().unwrap();
            max = max.max(n);
        }
        i = s;
    }
    max
}

fn append_condition(ws: &Workspace, cond_id: &str) {
    let mut text = ws.read("docs/spec/files.md");
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&format!(
        "- **{cond_id}**: 受け入れテストのための仮の条件のとき、仮の結果になる\n"
    ));
    ws.write("docs/spec/files.md", &text);
}

/// rebase のときの振り直し: PR で足した条件の番号が main の番号と重なると確かめ方が落ち、
/// main でいちばん大きい番号の次へ振り直すと通る。main にある番号は変えない。
#[test]
fn rebase_renumbering_duplicate_id_is_found_and_next_number_passes() {
    let ws = Workspace::copy_of_repo("rebase-renumbering");
    // main の状態（写したまま）では通る
    ws.assert_passes("main の状態");

    let max = max_file_number(&ws);
    assert!(max > 0);
    let taken = id("FILE", max);

    // 並行する PR が、main ですでに使われた番号で条件を足した（rebase 後に重なった）
    append_condition(&ws, &taken);
    ws.assert_fails("main と重なった番号", &taken);

    // その PR で足した条件だけを main でいちばん大きい番号の次へ振り直す
    let original = ws.read("docs/spec/files.md").replace(
        &format!("- **{taken}**: 受け入れテストのための仮の条件"),
        &format!(
            "- **{}**: 受け入れテストのための仮の条件",
            id("FILE", max + 1)
        ),
    );
    ws.write("docs/spec/files.md", &original);
    ws.assert_passes("振り直したあと");

    // main にある条件はそのまま残っている
    assert!(
        ws.read("docs/spec/files.md")
            .contains(&format!("**{taken}**"))
    );
}

/// 参照の直し: 振り直した番号を指すもの（受け入れテストの名前、docs/manual-tests/ の手順、ADR、
/// SPEC の中の参照）が、振り直す前の番号のまま残っていると確かめ方が落ち、直すと通る。
#[test]
fn reference_fix_stale_references_to_renumbered_id_are_found() {
    let ws = Workspace::copy_of_repo("stale-references");
    let max = max_file_number(&ws);
    // PR が最初に振った番号（rebase で main と重なり、振り直す前のもの）と、振り直したあとの番号
    let new_id = id("FILE", max + 1);
    let stale = id("FILE", max + 2);
    // SPEC では振り直したあとの番号だけがある
    append_condition(&ws, &new_id);
    ws.assert_passes("参照なしで振り直した SPEC");

    let stale_fn = stale.to_lowercase().replace('-', "_");
    let new_fn = new_id.to_lowercase().replace('-', "_");

    // 本体の受け入れテストの名前（関数の名前は ID で始める）
    let rs = "crates/with-editor-core/tests/acceptance/files.rs";
    let rs_orig = ws.read(rs);
    let rs_with =
        |name: &str| format!("{rs_orig}\n#[test]\n#[ignore]\nfn {name}_placeholder() {{}}\n");
    ws.write(rs, &rs_with(&stale_fn));
    ws.assert_fails("本体の受け入れテストの名前が古い番号", &stale);
    ws.write(rs, &rs_with(&new_fn));
    ws.assert_passes("本体の受け入れテストの名前を直したあと");
    ws.write(rs, &rs_orig);

    // 画面の受け入れテストの名前
    let ts = "e2e/files.spec.ts";
    let ts_orig = ws.read(ts);
    let ts_with =
        |cid: &str| format!("{ts_orig}\ntest.skip(\"{cid}: 仮の条件\", async () => {{}});\n");
    ws.write(ts, &ts_with(&stale));
    ws.assert_fails("画面の受け入れテストの名前が古い番号", &stale);
    ws.write(ts, &ts_with(&new_id));
    ws.assert_passes("画面の受け入れテストの名前を直したあと");
    ws.write(ts, &ts_orig);

    // docs/manual-tests/ の手順
    let mt = "docs/manual-tests/files.md";
    let mt_orig = ws.read(mt);
    let mt_with = |cid: &str| format!("{mt_orig}\n## {cid}: 仮の条件\n\n1. 仮の手順\n");
    ws.write(mt, &mt_with(&stale));
    ws.assert_fails("手順が古い番号", &stale);
    ws.write(mt, &mt_with(&new_id));
    ws.assert_passes("手順を直したあと");
    ws.write(mt, &mt_orig);

    // ADR
    // 承認済み（accepted）の ADR で確かめる（置き換え済みの ADR は ID を確かめない）。
    let adr = "docs/adr/2026-11-29-explicit-save-with-save-as-and-duplicate.md";
    let adr_orig = ws.read(adr);
    let adr_with = |cid: &str| format!("{adr_orig}\n- `{cid}` もこの決定に当たる\n");
    ws.write(adr, &adr_with(&stale));
    ws.assert_fails("ADR が古い番号", &stale);
    ws.write(adr, &adr_with(&new_id));
    ws.assert_passes("ADR を直したあと");
    ws.write(adr, &adr_orig);

    // SPEC の中の参照（ほかの領域から指す）
    let sp = "docs/spec/sync.md";
    let sp_orig = ws.read(sp);
    let sp_with =
        |cid: &str| format!("{sp_orig}\n（ファイルの側の振る舞いは [{cid}](files.md)）\n");
    ws.write(sp, &sp_with(&stale));
    ws.assert_fails("SPEC の中の参照が古い番号", &stale);
    ws.write(sp, &sp_with(&new_id));
    ws.assert_passes("SPEC の中の参照を直したあと");
    ws.write(sp, &sp_orig);
}

/// マージの前の確かめ: 領域の中で同じ ID が 2 つあると落ちる。
#[test]
fn reference_fix_same_id_twice_in_a_domain_fails_before_merge() {
    let ws = Workspace::copy_of_repo("same-id-twice");
    let max = max_file_number(&ws);
    let new_id = id("FILE", max + 1);
    append_condition(&ws, &new_id);
    ws.assert_passes("1 つだけ");
    append_condition(&ws, &new_id);
    ws.assert_fails("同じ領域に同じ ID が 2 つ", &new_id);
}

/// 欠番: 承認済みの ADR は当時の記録なので欠番を指したままで通り、ほかのファイルが欠番を指すと落ちる。
#[test]
fn retired_id_may_stay_in_adr_but_not_elsewhere() {
    let ws = Workspace::copy_of_repo("retired-id");
    let max = max_file_number(&ws);
    // max + 1 を欠番にし、max + 2 だけを SPEC に置く
    let retired = id("FILE", max + 1);
    append_condition(&ws, &id("FILE", max + 2));
    ws.assert_passes("欠番のある SPEC");

    // 承認済み（accepted）の ADR で確かめる（置き換え済みの ADR は ID を確かめない）。
    let adr = "docs/adr/2026-11-29-explicit-save-with-save-as-and-duplicate.md";
    let adr_orig = ws.read(adr);
    ws.write(
        adr,
        &format!("{adr_orig}\n- `{retired}` もこの決定に当たる\n"),
    );
    ws.assert_passes("ADR が欠番を指す");

    let mt = "docs/manual-tests/files.md";
    let mt_orig = ws.read(mt);
    ws.write(
        mt,
        &format!("{mt_orig}\n## {retired}: 仮の条件\n\n1. 仮の手順\n"),
    );
    ws.assert_fails("手順が欠番を指す", &retired);
}
