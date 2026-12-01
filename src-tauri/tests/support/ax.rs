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

    /// 開く画面（NSOpenPanel）で `path` のファイルを選んで開く: 「フォルダへ移動」（Cmd+Shift+G）の欄にパスを入れて
    /// 確定し、開く画面が閉じるまで待つ。確定で開く画面ごと閉じることも、ファイルを選んだだけで開く画面が
    /// 残ることもあるので、決まった長さは待たず、開く画面が残っている間は「開く」を押し直す（押せないうちは
    /// 「フォルダへ移動」の欄が閉じる途中か、「開く」がまだ押せない。閉じる途中の画面に押しても害はない）。
    ///
    /// 落ちたときは、入れた欄と開く画面の部品の木をエラーに足す（ホストの runner の macOS でしか出ない違いを CI の
    /// ログで見るため）。
    pub async fn open_in_panel(&self, pid: u32, path: &Path) -> anyhow::Result<()> {
        let path = path.to_string_lossy();
        self.wait_dialog(pid).await?;
        // 「フォルダへ移動」の欄を開く。開く画面の中身は別のプロセスが描くことがあり（macOS 15 のホストの runner）、
        // アプリのプロセスに送ったキーが届かない。また開く画面が出た直後はキーを受けないことがある。そこで送り方
        // （アプリのプロセス・システム全体）と開き方（Cmd+Shift+G・"/"）を順に試し、欄が出るのを条件で待つ。
        const ATTEMPTS: [(&str, &str); 4] = [
            ("key", "cmd+shift+g"),
            ("key-global", "cmd+shift+g"),
            ("key", "slash"),
            ("key-global", "slash"),
        ];
        let deadline = std::time::Instant::now() + WAIT;
        let mut attempts = ATTEMPTS.iter().cycle();
        let field = loop {
            let (send, key) = attempts.next().expect("cycle");
            self.activate(pid)?;
            self.run_pid(send, pid, &[key])?;
            match eventually(
                "「フォルダへ移動」の欄に入れられない",
                Duration::from_secs(1),
                || async {
                    // 値を AX で入れただけでは欄の持ち主が変更を知らず、確定が効かないことがある。最後の 1 文字は
                    // 実際のキー入力で打つ（「フォルダへ移動」の欄が入力を受けて確定できる状態になる）。
                    let mut chars = path.chars();
                    let last = chars.next_back().map(String::from).unwrap_or_default();
                    let head = chars.as_str();
                    let field = self.run_pid("set-field", pid, &[head])?;
                    self.run_pid("type-text", pid, &[&last])?;
                    Ok(Some(field))
                },
            )
            .await
            {
                Ok(field) => break field,
                Err(e) if std::time::Instant::now() >= deadline => {
                    return Err(self.with_tree(pid, e.context(format!("{WAIT:?} のあいだ試した"))));
                }
                Err(_) => {}
            }
        };
        // 欄の確定と「開く」は、キー（Return）ではなく AX の操作で行う（キーは開く画面に届かないことがあり、
        // 届いたかも分からない。届かないまま送り直すと、開いたあとの文書に改行が入る）。
        // 欄がまだあれば確定し（AXConfirm、効かなければシートのボタン）、欄が消えて開く画面が残っていれば「開く」を
        // 押す。押せなかったら次の回にもう一度確かめる。
        let confirmed = std::cell::RefCell::new(Vec::new());
        eventually(
            &format!("開く画面で {path} を開けない（開く画面が閉じない）"),
            WAIT,
            || async {
                if self.dialog(pid)?.is_none() {
                    return Ok(Some(()));
                }
                if self.run_pid("field", pid, &[])?.is_null() {
                    // 「開く」の名前は macOS の言語で変わる（英語は Open）ので識別子で押す。
                    let _ = self.run_pid("press-button", pid, &["OKButton"]);
                } else if let Ok(how) = self.run_pid("confirm-field", pid, &[]) {
                    confirmed.borrow_mut().push(how.to_string());
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
                Ok(None)
            },
        )
        .await
        .map_err(|e| {
            self.with_tree(
                pid,
                e.context(format!(
                    "パスを入れた欄: {field}。確定: {:?}",
                    confirmed.borrow()
                )),
            )
        })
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
