//! 開発用のビルドの WebDriver の口（`tauri-plugin-webdriver`。W3C WebDriver の HTTP）の小さなクライアント。
//!
//! ウィンドウの扱い（ウィンドウのハンドルは Tauri のウィンドウのラベル）・要素の検索・クリック・キーの入力・スクリプトの
//! 実行だけを使う。WebDriver の口では操作できないメニュー・シート・NSOpenPanel は [`super::ax`] で操作する
//! （`docs/spec/app.md` の「開発用のビルドのテストの口」）。

use std::time::Duration;

use serde_json::{Value, json};

/// W3C WebDriver の要素の参照の鍵。
const ELEMENT_KEY: &str = "element-6066-11e4-a52e-4f735466cecf";

/// `127.0.0.1:port` の WebDriver の口が ready を返すか。
pub async fn ready(port: u16) -> bool {
    let Ok(http) = reqwest::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()
    else {
        return false;
    };
    let Ok(response) = http
        .get(format!("http://127.0.0.1:{port}/status"))
        .send()
        .await
    else {
        return false;
    };
    let Ok(body) = response.json::<Value>().await else {
        return false;
    };
    body["value"]["ready"] == true
}

/// WebDriver のセッション。
pub struct WebDriver {
    http: reqwest::Client,
    base: String,
    pub session: String,
}

/// 要素が見えているか（`display`・`visibility`・`opacity` と、箱があるか）を返す関数 `shown` の定義。
pub const SHOWN: &str = "const shown = (el) => {\
    if (!el) return false;\
    const style = getComputedStyle(el);\
    return style.display !== 'none' && style.visibility !== 'hidden' && style.opacity !== '0' && el.getClientRects().length > 0;\
};";

/// 文書のウィンドウの 1 つのタブ。
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct Tab {
    pub name: String,
    pub selected: bool,
    /// `×` の位置に `●` が出ている（未保存）。
    pub dirty: bool,
}

/// 要素の参照。
#[derive(Debug, Clone)]
pub struct Element(String);

impl WebDriver {
    /// `127.0.0.1:port` にセッションを作る（最初のウィンドウが出るまで口が待つ）。
    pub async fn connect(port: u16) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()?;
        let base = format!("http://127.0.0.1:{port}");
        let response: Value = http
            .post(format!("{base}/session"))
            .json(&json!({"capabilities": {}}))
            .send()
            .await?
            .json()
            .await?;
        let session = response["value"]["sessionId"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("セッションを作れない: {response}"))?
            .to_owned();
        Ok(Self {
            http,
            base,
            session,
        })
    }

    fn url(&self, path: &str) -> String {
        format!("{}/session/{}{path}", self.base, self.session)
    }

    async fn value(response: reqwest::Response) -> anyhow::Result<Value> {
        let status = response.status();
        let body: Value = response.json().await?;
        anyhow::ensure!(
            status.is_success(),
            "WebDriver の口がエラーを返した（{status}）: {body}"
        );
        Ok(body["value"].clone())
    }

    async fn get(&self, path: &str) -> anyhow::Result<Value> {
        Self::value(self.http.get(self.url(path)).send().await?).await
    }

    async fn post(&self, path: &str, body: Value) -> anyhow::Result<Value> {
        Self::value(self.http.post(self.url(path)).json(&body).send().await?).await
    }

    /// ウィンドウのハンドル（Tauri のウィンドウのラベル）の一覧。
    pub async fn handles(&self) -> anyhow::Result<Vec<String>> {
        Ok(serde_json::from_value(self.get("/window/handles").await?)?)
    }

    /// 文書のウィンドウ（ラベルが `window-` で始まるもの）のハンドル。番号の順。
    pub async fn document_windows(&self) -> anyhow::Result<Vec<String>> {
        let mut windows: Vec<String> = self
            .handles()
            .await?
            .into_iter()
            .filter(|h| h.starts_with("window-"))
            .collect();
        windows.sort_by_key(|h| h["window-".len()..].parse::<u64>().unwrap_or(u64::MAX));
        Ok(windows)
    }

    /// 操作の対象のウィンドウを `handle` にする。
    pub async fn switch_to(&self, handle: &str) -> anyhow::Result<()> {
        self.post("/window", json!({"handle": handle})).await?;
        Ok(())
    }

    /// CSS のセレクタ `css` に合う最初の要素。
    pub async fn find(&self, css: &str) -> anyhow::Result<Element> {
        self.find_by("css selector", css).await
    }

    /// XPath `xpath` に合う最初の要素。
    pub async fn find_xpath(&self, xpath: &str) -> anyhow::Result<Element> {
        self.find_by("xpath", xpath).await
    }

    async fn find_by(&self, using: &str, value: &str) -> anyhow::Result<Element> {
        let found = self
            .post("/element", json!({"using": using, "value": value}))
            .await?;
        found[ELEMENT_KEY]
            .as_str()
            .map(|id| Element(id.to_owned()))
            .ok_or_else(|| anyhow::anyhow!("要素がない（{using} {value}）: {found}"))
    }

    pub async fn click(&self, element: &Element) -> anyhow::Result<()> {
        self.post(&format!("/element/{}/click", element.0), json!({}))
            .await?;
        Ok(())
    }

    /// 要素にフォーカスを置き、`text` を打つ（入力の欄・contenteditable）。
    pub async fn send_keys(&self, element: &Element, text: &str) -> anyhow::Result<()> {
        self.post(
            &format!("/element/{}/value", element.0),
            json!({"text": text}),
        )
        .await?;
        Ok(())
    }

    /// 前面の要素にキー `key`（W3C WebDriver のキーの値。例 Enter は "\u{E007}"）を押して離す。
    pub async fn press_key(&self, key: &str) -> anyhow::Result<()> {
        self.post(
            "/actions",
            json!({"actions": [{
                "type": "key",
                "id": "keyboard",
                "actions": [{"type": "keyDown", "value": key}, {"type": "keyUp", "value": key}],
            }]}),
        )
        .await?;
        self.http.delete(self.url("/actions")).send().await?;
        Ok(())
    }

    /// 対象のウィンドウでスクリプトを実行し、その値を返す（`arguments` で `args` を受け取る）。
    pub async fn execute(&self, script: &str, args: Value) -> anyhow::Result<Value> {
        self.post("/execute/sync", json!({"script": script, "args": args}))
            .await
    }

    /// Tauri の IPC のコマンド `command` を `args` で呼び、その値を返す（ウィンドウの題名・位置・大きさを読む。
    /// `core:default` の権限で読めるものだけ）。
    pub async fn invoke(&self, command: &str, args: Value) -> anyhow::Result<Value> {
        let result = self
            .post(
                "/execute/async",
                json!({
                    "script": "const done = arguments[arguments.length - 1];\
                        window.__TAURI_INTERNALS__.invoke(arguments[0], arguments[1])\
                        .then((value) => done({ok: value}), (e) => done({error: String(e)}));",
                    "args": [command, args],
                }),
            )
            .await?;
        match result.get("ok") {
            Some(value) => Ok(value.clone()),
            None => anyhow::bail!("{command} が失敗した: {result}"),
        }
    }

    /// 対象のウィンドウのネイティブの題名（Tauri の `title`）。
    pub async fn native_title(&self, label: &str) -> anyhow::Result<String> {
        let title = self
            .invoke("plugin:window|title", json!({"label": label}))
            .await?;
        Ok(title.as_str().unwrap_or_default().to_owned())
    }

    /// ウィンドウ `label` の位置（左上。ポイント）と中身の大きさ（ポイント）。ウィンドウの記録の `frame` と同じ測り方
    /// （`src-tauri/src/relaunch.rs` の `frame_of`）。
    pub async fn frame(&self, label: &str) -> anyhow::Result<(f64, f64, f64, f64)> {
        let label = json!({"label": label});
        let scale = self
            .invoke("plugin:window|scale_factor", label.clone())
            .await?
            .as_f64()
            .unwrap_or(1.0);
        let position = self
            .invoke("plugin:window|outer_position", label.clone())
            .await?;
        let size = self.invoke("plugin:window|inner_size", label).await?;
        let number = |v: &Value| v.as_f64().unwrap_or(f64::NAN) / scale;
        Ok((
            number(&position["x"]),
            number(&position["y"]),
            number(&size["width"]),
            number(&size["height"]),
        ))
    }

    /// 対象のウィンドウ `label` を、位置 (x, y)・中身の大きさ width×height（ポイント）にする。
    pub async fn set_frame(
        &self,
        label: &str,
        (x, y, width, height): (f64, f64, f64, f64),
    ) -> anyhow::Result<()> {
        let scale = self
            .invoke("plugin:window|scale_factor", json!({"label": label}))
            .await?
            .as_f64()
            .unwrap_or(1.0);
        let inner = self
            .invoke("plugin:window|inner_size", json!({"label": label}))
            .await?;
        let outer = self.get("/window/rect").await?;
        // WebDriver の口の大きさは外枠（物理の画素）なので、題名の帯の分を足す。
        let chrome = |key: &str, inner_key: &str| {
            outer[key].as_f64().unwrap_or(0.0) - inner[inner_key].as_f64().unwrap_or(0.0)
        };
        let px = |points: f64| (points * scale).round();
        self.post(
            "/window/rect",
            json!({
                "x": px(x),
                "y": px(y),
                "width": px(width) + chrome("width", "width"),
                "height": px(height) + chrome("height", "height"),
            }),
        )
        .await?;
        Ok(())
    }

    /// 文書のウィンドウのタブ（左から順に、名前・選ばれているか・未保存の `●` が `×` の位置に出ているか）。
    pub async fn tabs(&self) -> anyhow::Result<Vec<Tab>> {
        let tabs = self
            .execute(
                &format!(
                    "{SHOWN}\
                    return [...document.querySelectorAll('[role=tablist] [role=tab]')].map((tab) => ({{\
                        name: tab.querySelector('.tab-name').textContent,\
                        selected: tab.getAttribute('aria-selected') === 'true',\
                        dirty: shown(tab.querySelector('.tab-dirty-mark')) && !shown(tab.querySelector('.tab-close-mark')),\
                    }}));"
                ),
                json!([]),
            )
            .await?;
        Ok(serde_json::from_value(tabs)?)
    }

    /// 文書のウィンドウのタブの名前（左から順）と、選ばれているタブの名前。
    pub async fn tab_names(&self) -> anyhow::Result<(Vec<String>, Option<String>)> {
        let tabs = self.tabs().await?;
        let selected = tabs.iter().find(|t| t.selected).map(|t| t.name.clone());
        Ok((tabs.into_iter().map(|t| t.name).collect(), selected))
    }

    /// エディタの行のテキスト（エージェントのカーソルの札の文字を除く）。見えている範囲の行だけ。
    pub async fn editor_lines(&self) -> anyhow::Result<Vec<String>> {
        let lines = self
            .execute(
                "return [...document.querySelectorAll('.cm-content .cm-line')].map((line) => {\
                    const copy = line.cloneNode(true);\
                    copy.querySelectorAll('.cm-widgetBuffer, [class*=cursor]').forEach((e) => e.remove());\
                    return copy.textContent;\
                });",
                json!([]),
            )
            .await?;
        Ok(serde_json::from_value(lines)?)
    }

    /// 文書のウィンドウの下端の欄のテキスト。
    pub async fn status_text(&self) -> anyhow::Result<String> {
        let text = self
            .execute(
                "return document.querySelector('.document-status')?.innerText ?? '';",
                json!([]),
            )
            .await?;
        Ok(text.as_str().unwrap_or_default().to_owned())
    }

    /// エディタにフォーカスを置き、テキストが `line` の行の `column` 文字目の前（0 から）にカーソルを置く。
    /// `line` が `None` なら文書の末尾に置く。
    pub async fn place_caret(&self, line: Option<&str>, column: usize) -> anyhow::Result<()> {
        let placed = self
            .execute(
                "const [text, column] = arguments;\
                const content = document.querySelector('.cm-content');\
                content.focus();\
                const lines = [...content.querySelectorAll('.cm-line')];\
                const line = text === null ? lines[lines.length - 1] : lines.find((l) => l.textContent === text);\
                if (!line) return false;\
                const walker = document.createTreeWalker(line, NodeFilter.SHOW_TEXT);\
                let node = walker.nextNode();\
                const range = document.createRange();\
                if (!node) { range.setStart(line, 0); }\
                else if (text === null) {\
                    let last = node; while ((node = walker.nextNode())) last = node;\
                    range.setStart(last, last.length);\
                } else { range.setStart(node, Math.min(column, node.length)); }\
                range.collapse(true);\
                const selection = getSelection();\
                selection.removeAllRanges();\
                selection.addRange(range);\
                return true;",
                json!([line, column]),
            )
            .await?;
        anyhow::ensure!(placed == true, "カーソルを置く行がない: {line:?}");
        Ok(())
    }

    /// セッションを閉じる。
    pub async fn close(self) -> anyhow::Result<()> {
        self.http.delete(self.url("")).send().await?;
        Ok(())
    }
}
