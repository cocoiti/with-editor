//! アクセシビリティの API のツール（`tests/ax/with-editor-ax.swift`）を呼ぶ補助。
//!
//! ツールは初めて使うときに `swiftc` でビルドする（`CARGO_TARGET_TMPDIR` に置く）。アクセシビリティの許可
//! （システム設定の「プライバシーとセキュリティ」の「アクセシビリティ」。テストを流すターミナル・runner に与える）が
//! ないときは、[`Ax::get`] が理由を出して `None` を返し、テストは飛ばす。環境変数 `WITH_EDITOR_REQUIRE_AX=1` の
//! ときは許可がなければ失敗にする（CI で許可がそろったら必須にする。`docs/adr/2026-11-30-macos-e2e-embedded-webdriver-and-ax.md`）。

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
    time::Duration,
};

use serde_json::Value;

use super::eventually;

/// `1` なら、アクセシビリティの許可がないときにテストを失敗にする。
pub const REQUIRE_ENV: &str = "WITH_EDITOR_REQUIRE_AX";
/// メニュー・シート・ダイアログが出るまで待つ長さ。
pub const WAIT: Duration = Duration::from_secs(10);

/// ビルドしたツール。
pub struct Ax {
    tool: PathBuf,
}

/// 許可がないときにどうするか（`WITH_EDITOR_REQUIRE_AX` の値 `require` と、許可があるか `trusted` から決める）。
#[derive(Debug, PartialEq, Eq)]
pub enum Permission {
    Granted,
    Skip(String),
    Fail(String),
}

pub fn permission(require: Option<&str>, trusted: bool) -> Permission {
    if trusted {
        return Permission::Granted;
    }
    let reason = "アクセシビリティの許可がない（システム設定の「プライバシーとセキュリティ」の「アクセシビリティ」で、テストを流すアプリに許可を与える）".to_owned();
    if require == Some("1") {
        Permission::Fail(format!("{reason}。{REQUIRE_ENV}=1 なので失敗にする"))
    } else {
        Permission::Skip(reason)
    }
}

/// 飛ばしたことを、理由と GitHub Actions の `::warning::` で出す（`--nocapture` で流すと CI のログに出る）。
pub fn skip_message(test: &str, reason: &str) -> String {
    format!("::warning title={test}::アクセシビリティの API のテストを飛ばした: {reason}")
}

impl Ax {
    /// ツールをビルドし、許可があれば返す。許可がなければ `test`（受け入れ条件の ID）の名前で飛ばすことを出して
    /// `None`、`WITH_EDITOR_REQUIRE_AX=1` なら失敗。
    pub fn get(test: &str) -> anyhow::Result<Option<Self>> {
        let ax = Self { tool: tool()? };
        let trusted = ax.run(&["trusted"])?["trusted"] == true;
        match permission(std::env::var(REQUIRE_ENV).ok().as_deref(), trusted) {
            Permission::Granted => Ok(Some(ax)),
            Permission::Skip(reason) => {
                // libtest の「test 名前 ... 」の行の途中に出ないよう、改行してから出す。
                println!("\n{}", skip_message(test, &reason));
                Ok(None)
            }
            Permission::Fail(reason) => anyhow::bail!(reason),
        }
    }

    /// ツールを `args` で呼び、標準出力の JSON を返す。
    pub fn run(&self, args: &[&str]) -> anyhow::Result<Value> {
        let output = Command::new(&self.tool).args(args).output()?;
        anyhow::ensure!(
            output.status.success(),
            "with-editor-ax {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
        Ok(serde_json::from_slice(&output.stdout)?)
    }

    fn run_pid(&self, command: &str, pid: u32, rest: &[&str]) -> anyhow::Result<Value> {
        let pid = pid.to_string();
        let mut args = vec![command, pid.as_str()];
        args.extend_from_slice(rest);
        self.run(&args)
    }

    /// アプリを前面に出す（キーとメニューのショートカットは前面のアプリに届く）。
    pub fn activate(&self, pid: u32) -> anyhow::Result<()> {
        self.run_pid("activate", pid, &[]).map(drop)
    }

    /// メニュー `menu` の項目（`title`・`key`・`modifiers`・`enabled`）。区切りは `title` が空。
    pub fn menu(&self, pid: u32, menu: &str) -> anyhow::Result<Vec<Value>> {
        Ok(serde_json::from_value(self.run_pid(
            "menu",
            pid,
            &[menu],
        )?)?)
    }

    pub fn press_menu(&self, pid: u32, menu: &str, item: &str) -> anyhow::Result<()> {
        self.run_pid("press-menu", pid, &[menu, item]).map(drop)
    }

    /// キー（例 `cmd+s`）を押す。前に出してから送る。
    pub fn key(&self, pid: u32, key: &str) -> anyhow::Result<()> {
        self.activate(pid)?;
        self.run_pid("key", pid, &[key]).map(drop)
    }

    /// シート・ダイアログの文（`texts`）とボタン（`buttons`）。出ていなければ `None`。
    pub fn dialog(&self, pid: u32) -> anyhow::Result<Option<Value>> {
        let dialog = self.run_pid("dialog", pid, &[])?;
        Ok((!dialog.is_null()).then_some(dialog))
    }

    /// シート・ダイアログが出るまで待ち、その文とボタンを返す。
    pub async fn wait_dialog(&self, pid: u32) -> anyhow::Result<Value> {
        eventually("シート・ダイアログが出ない", WAIT, || async {
            self.dialog(pid)
        })
        .await
    }

    /// 名前が `title` のボタン（シート・ダイアログ、なければ前面のウィンドウ）が押せるまで待って押す。
    pub async fn press_button(&self, pid: u32, title: &str) -> anyhow::Result<()> {
        eventually(
            &format!("ボタン「{title}」を押せない"),
            WAIT,
            || async {
                self.run_pid("press-button", pid, &[title])
                    .map(|_| Some(()))
            },
        )
        .await
    }

    pub fn close_window(&self, pid: u32) -> anyhow::Result<()> {
        self.run_pid("close-window", pid, &[]).map(drop)
    }

    /// Cmd+O などで出た開く画面で `path` を開く。開く画面の最初のフォルダは、テストの補助が環境変数
    /// （`OPEN_PANEL_DIR_ENV`）で [`super::Home::docs`] にしている。そこにある `path` の行を一覧から選び、「開く」を押す。
    /// 「フォルダへ移動」の欄にパスを打つ経路は、macOS 15 のホストの runner で欄の確定が効かず開く画面が閉じないため
    /// 使わない（`docs/adr/2026-12-01-test-open-panel-directory-env.md`）。各段は条件で待つ。
    pub async fn open_in_panel(&self, pid: u32, path: &Path) -> anyhow::Result<()> {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .ok_or_else(|| anyhow::anyhow!("ファイルの名前がない: {}", path.display()))?;
        self.wait_dialog(pid).await?;
        // 一覧は開く画面が出たあとに読み込まれるので、行が出て選べるまで待つ。
        let selected = eventually(
            &format!("開く画面の一覧で {name} を選べない"),
            WAIT,
            || async { self.run_pid("select-file", pid, &[&name]).map(Some) },
        )
        .await
        .map_err(|e| self.with_tree(pid, e))?;
        // 「開く」の名前は macOS の言語で変わる（英語は Open）ので識別子で押す。選んだことが開く画面に届く前は
        // 「開く」が押せないことがあるので、閉じるまで選び直して押す。
        eventually(
            &format!("開く画面で {name} を開けない（開く画面が閉じない）"),
            WAIT,
            || async {
                if self.dialog(pid)?.is_none() {
                    return Ok(Some(()));
                }
                let _ = self.run_pid("select-file", pid, &[&name]);
                let _ = self.run_pid("press-button", pid, &["OKButton"]);
                Ok(None)
            },
        )
        .await
        .map_err(|e| self.with_tree(pid, e.context(format!("選んだ行: {selected}"))))
    }

    /// 診断: `error` に、シート・ダイアログ（なければ前面のウィンドウ）の部品の木を足す。
    fn with_tree(&self, pid: u32, error: anyhow::Error) -> anyhow::Error {
        let tree = match self.run_pid("tree", pid, &[]) {
            Ok(Value::Array(lines)) => lines
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n"),
            Ok(other) => other.to_string(),
            Err(e) => format!("（木を取れない: {e}）"),
        };
        error.context(format!("開く画面の部品の木:\n{tree}"))
    }
}

/// ツールをビルドしたパス。1 つのテストのプロセスで 1 回だけビルドする。
fn tool() -> anyhow::Result<PathBuf> {
    static TOOL: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    TOOL.get_or_init(|| {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/ax/with-editor-ax.swift");
        let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("with-editor-ax");
        let output = Command::new("swiftc")
            .arg("-O")
            .arg("-o")
            .arg(&out)
            .arg(&source)
            .output()
            .map_err(|e| {
                format!("swiftc を起動できない（Xcode の Command Line Tools を入れる）: {e}")
            })?;
        if output.status.success() {
            Ok(out)
        } else {
            Err(format!(
                "with-editor-ax.swift をビルドできない: {}",
                String::from_utf8_lossy(&output.stderr)
            ))
        }
    })
    .clone()
    .map_err(anyhow::Error::msg)
}

#[test]
fn missing_permission_skips_unless_required() {
    assert_eq!(permission(None, true), Permission::Granted);
    assert_eq!(permission(Some("1"), true), Permission::Granted);
    assert!(
        matches!(permission(None, false), Permission::Skip(r) if r.contains("アクセシビリティの許可がない"))
    );
    assert!(matches!(permission(Some("0"), false), Permission::Skip(_)));
    assert!(matches!(permission(Some("1"), false), Permission::Fail(r) if r.contains(REQUIRE_ENV)));
}

#[test]
fn skip_message_is_a_github_actions_warning_with_reason() {
    let message = skip_message("FILE-085", "理由");
    assert!(
        message.starts_with("::warning title=FILE-085::"),
        "{message}"
    );
    assert!(message.contains("理由"), "{message}");
}
