//! Linux の E2E（Docker のイメージの xvfb の仮想の画面。`make e2e-app-linux`）で、WebDriver の口では押せない
//! メニューのショートカットを `xdotool` で送る補助。macOS のアクセシビリティの API のツール（[`super::ax`]）の
//! `key` の代わり。
//!
//! キーは X の XTEST で、前面のウィンドウに送る（`xdotool key --window` の XSendEvent は GTK が受け取らない）。
//! そのため先に、題名が合うアプリのウィンドウをウィンドウマネージャ（イメージの openbox）で前面にする。
//! メニューの `Cmd`（muda の META。GTK の META_MASK）は `Meta_L` で送る。`scripts/e2e-linux/in-container.sh` が
//! `Meta_L` を Alt から外して Mod3 だけに置く（既定の配置では Alt と同じ Mod1 で、META だけを押せない）。

use std::process::Command;

/// `xdotool` を `args` で動かし、標準出力を返す。
fn run(args: &[&str]) -> anyhow::Result<String> {
    let output = Command::new("xdotool").args(args).output().map_err(|e| {
        anyhow::anyhow!(
            "xdotool を起動できない（Linux の E2E は Docker のイメージの中で流す）: {e}"
        )
    })?;
    anyhow::ensure!(
        output.status.success(),
        "xdotool {args:?} が失敗した: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// `text` だけに合う、`xdotool search --name` の正規表現。
pub fn exact(text: &str) -> String {
    let escaped: String = text
        .chars()
        .flat_map(|c| {
            let special = "\\^$.|?*+()[]{}".contains(c);
            special.then_some('\\').into_iter().chain([c])
        })
        .collect();
    format!("^{escaped}$")
}

/// プロセス `pid` の見えているウィンドウのうち、題名が `title` のもの（X のウィンドウの ID）。
pub fn window(pid: u32, title: &str) -> anyhow::Result<Option<String>> {
    let output = Command::new("xdotool")
        .args([
            "search",
            "--onlyvisible",
            "--pid",
            &pid.to_string(),
            "--name",
            &exact(title),
        ])
        .output()?;
    // 見つからないときは終了コード 1 で何も出さない。
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()
        .map(str::to_owned))
}

/// プロセス `pid` の題名が `title` のウィンドウを前面にし、キー `keys`（xdotool の書き方。例 `ctrl+s`）を押して離す。
pub fn key(pid: u32, title: &str, keys: &str) -> anyhow::Result<()> {
    let window =
        window(pid, title)?.ok_or_else(|| anyhow::anyhow!("題名が {title} のウィンドウがない"))?;
    run(&["windowactivate", "--sync", &window])?;
    run(&["key", "--clearmodifiers", keys])?;
    Ok(())
}

#[test]
fn exact_escapes_regex_characters_of_title() {
    assert_eq!(exact("a.md ●"), "^a\\.md ●$");
    assert_eq!(exact("with-editor"), "^with-editor$");
    assert_eq!(exact("(1)[x]"), "^\\(1\\)\\[x\\]$");
}
