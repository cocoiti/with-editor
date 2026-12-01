#!/usr/bin/env python3
"""README の画面の画像を、開発用のビルドの本物のアプリから撮る（Issue #185。手順は docs/development.md の「README の画像を撮り直す」）。

標準ライブラリだけで動く。アプリは一時の HOME・見本の文書で起動し、WebDriver の口（WITH_EDITOR_WEBDRIVER=1）で WebView を
撮り、エージェントの操作は MCP の HTTP で行う。ライトとダークは、起動の引数 `-AppleInterfaceStyle Dark` でそのプロセスだけ
外観を変える（macOS の外観の設定は変えない）。使い方: python3 scripts/screenshots/capture.py [出力のフォルダ]
"""

import base64
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
BINARY = ROOT / "target" / "debug" / "with-editor"
WEBDRIVER = "http://127.0.0.1:4445"
TOKEN = "0" * 64
WIDTH, HEIGHT = 1100, 600  # ウィンドウの中身の大きさ（ポイント）
OUT_WIDTH = 1100  # 出力の画像の幅（px）。Retina の 2 倍の撮影を縮める


def http(method, url, body=None, headers=None):
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(url, data=data, method=method, headers=headers or {})
    if data is not None:
        request.add_header("Content-Type", "application/json")
    with urllib.request.urlopen(request, timeout=60) as response:
        return response.status, dict(response.headers), response.read().decode()


class WebDriver:
    def __init__(self):
        deadline = time.time() + 60
        while True:
            try:
                _, _, text = http("POST", f"{WEBDRIVER}/session", {"capabilities": {}})
                self.base = f"{WEBDRIVER}/session/{json.loads(text)['value']['sessionId']}"
                return
            except Exception:
                if time.time() > deadline:
                    raise
                time.sleep(0.5)

    def call(self, method, path, body=None):
        _, _, text = http(method, self.base + path, body if body is not None or method == "GET" else {})
        return json.loads(text)["value"]

    def document_window(self):
        deadline = time.time() + 30
        while time.time() < deadline:
            windows = [h for h in self.call("GET", "/window/handles") if h.startswith("window-")]
            if windows:
                self.call("POST", "/window", {"handle": windows[0]})
                return windows[0]
            time.sleep(0.3)
        raise RuntimeError("文書のウィンドウが出ない")

    def run(self, script, *args):
        return self.call("POST", "/execute/sync", {"script": script, "args": list(args)})

    def wait(self, script, what, timeout=30):
        deadline = time.time() + timeout
        while time.time() < deadline:
            value = self.run(script)
            if value:
                return value
            time.sleep(0.3)
        raise RuntimeError(f"待っても {what} にならない")

    def screenshot(self, path):
        png = base64.b64decode(self.call("GET", "/screenshot"))
        path.write_bytes(png)


class Mcp:
    def __init__(self, port, name):
        self.url = f"http://127.0.0.1:{port}/mcp"
        self.headers = {"Authorization": f"Bearer {TOKEN}", "Accept": "application/json, text/event-stream"}
        deadline = time.time() + 30
        while True:
            try:
                _, headers, _ = self.rpc(
                    "initialize",
                    {"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": name, "version": "1"}},
                )
                break
            except OSError:
                if time.time() > deadline:
                    raise
                time.sleep(0.3)
        self.headers["Mcp-Session-Id"] = {k.lower(): v for k, v in headers.items()}["mcp-session-id"]
        http("POST", self.url, {"jsonrpc": "2.0", "method": "notifications/initialized"}, self.headers)
        self.n = 10

    def rpc(self, method, params):
        return http("POST", self.url, {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}, self.headers)

    def tool(self, name, **arguments):
        self.n += 1
        _, _, text = http(
            "POST",
            self.url,
            {"jsonrpc": "2.0", "id": self.n, "method": "tools/call", "params": {"name": name, "arguments": arguments}},
            self.headers,
        )
        data = [line[5:] for line in text.splitlines() if line.startswith("data:")]
        message = json.loads(data[-1] if data else text)
        result = message["result"]
        if result.get("isError"):
            raise RuntimeError(f"{name} が失敗した: {result}")
        return result.get("structuredContent")


# ライトは Aqua の外観に固定する引数、ダークはダークの外観の引数（どちらも起動したアプリだけに効き、システムの設定は変えない）。
APPEARANCE = {False: ["-NSRequiresAquaSystemAppearance", "YES"], True: ["-AppleInterfaceStyle", "Dark"]}


def free_port():
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


class App:
    def __init__(self, dark, open_file, chat_open, right_pane):
        self.home = Path(tempfile.mkdtemp(prefix="we-shot-"))
        # target/debug の開発用のビルドを起動するので、開発用のビルドのデータのフォルダ（docs/spec/app.md の
        # 「開発用のビルドと配るビルドの分け方」）に設定と記録を置く。
        data = self.home / "Library" / "Application Support" / "local.with-editor.desktop.dev"
        data.mkdir(parents=True)
        self.port = free_port()
        settings = {"port": self.port, "token": TOKEN, "chatPanelOpen": chat_open, "chatPanelWidth": 360}
        (data / "settings.json").write_text(json.dumps(settings))
        (data / "settings.json").chmod(0o600)
        docs = self.home / "docs"
        docs.mkdir()
        shutil.copy(HERE / open_file, docs / open_file)
        # ウィンドウの大きさ・右の欄・チャットの欄は、前回の終了で残したウィンドウの記録（session.json）として渡して開き直す。
        tab = {"path": str(docs.resolve() / open_file), "encoding": "UTF-8", "cursorLine": 1, "cursorColumn": 1, "topLine": 1}
        tab["view"] = "table" if open_file.endswith(".tsv") else "editor"
        session = {
            "version": 1,
            "keepWindows": True,
            "windows": [
                {
                    "frame": {"x": 80, "y": 80, "width": WIDTH, "height": HEIGHT},
                    "tabs": [tab],
                    "selected": 0,
                    "rightPane": right_pane,
                    "chatPanel": {"open": chat_open, "width": 360},
                    "folder": None,
                }
            ],
        }
        (data / "session.json").write_text(json.dumps(session))
        (data / "session.json").chmod(0o600)
        env = dict(os.environ, HOME=str(self.home), WITH_EDITOR_WEBDRIVER="1")
        env.pop("WITH_EDITOR_OPEN", None)
        env.pop("TAURI_WEBDRIVER_PORT", None)
        args = [str(BINARY), "-AppleLanguages", "(en-US)", "-NSQuitAlwaysKeepsWindows", "YES", *APPEARANCE[dark]]
        self.process = subprocess.Popen(args, env=env, stdin=subprocess.DEVNULL, stdout=open(self.home / "app.log", "w"), stderr=subprocess.STDOUT)
        self.wd = WebDriver()
        self.window = self.wd.document_window()

    def close(self):
        self.process.terminate()
        self.process.wait(timeout=20)
        shutil.rmtree(self.home, ignore_errors=True)

    def agent(self, name="claude-code"):
        return Mcp(self.port, name)

    def document(self, agent):
        deadline = time.time() + 30
        while time.time() < deadline:
            documents = agent.tool("list_documents")["documents"]
            if documents:
                return documents[0]
            time.sleep(0.3)
        raise RuntimeError("文書が開かない")

    def shot(self, path, raw):
        self.wd.screenshot(raw)
        # Retina の 2 倍の PNG を縮め、色数を減らさずに容量を抑える。
        subprocess.run(["sips", "--resampleWidth", str(OUT_WIDTH), str(raw), "--out", str(path)], check=True, stdout=subprocess.DEVNULL)
        raw.unlink()
        print(f"{path} {path.stat().st_size // 1024}KB")


def settle(seconds=1.0):
    time.sleep(seconds)  # 撮影のための待ち（画面の描画と色の遷移が終わるまで）


def agent_edits(app, path, raw):
    agent = app.agent()
    document = app.document(agent)
    app.wd.wait("return !!document.querySelector('.cm-content')", "エディタが出る")
    section = agent.tool(
        "replace_section",
        documentId=document["documentId"],
        baseVersion=document["version"],
        heading="Risks",
        content="- App Store review may take longer than expected: submit the build in week 1\n- Crash reporting is not set up on Android yet: owner is Dana, due in week 2\n",
    )
    agent.tool(
        "replace_text",
        documentId=document["documentId"],
        baseVersion=section["version"],
        oldText="Ship the beta to 500 testers by the end of the month",
        newText="Ship the beta to 800 testers by the 15th of next month",
    )
    settle(2.5)
    app.shot(path, raw)


def chat(app, path, raw):
    agent = app.agent()
    document = app.document(agent)
    app.wd.wait("return !!document.querySelector('.chat-input')", "チャットの欄が出る")
    field = app.wd.call("POST", "/element", {"using": "css selector", "value": ".chat-input"})
    element = next(iter(field.values()))
    app.wd.call("POST", f"/element/{element}/value", {"text": "Please add a week 4 row to the schedule and tighten the Risks section."})
    app.wd.run("document.querySelector('.chat-send').click()")
    app.wd.wait("return document.querySelector('.chat-history') && document.querySelector('.chat-history').innerText.includes('week 4')", "送ったメッセージが出る")
    messages = agent.tool("read_chat_messages")
    assert messages["messages"], messages
    agent.tool(
        "insert_text",
        documentId=document["documentId"],
        baseVersion=document["version"],
        after="| 3    | Review feedback          |",
        text="\n| 4    | Public launch            |",
    )
    agent.tool("post_chat_message", text="Done. I added a week 4 row (Public launch) to the schedule. I'll tighten the Risks section next.")
    app.wd.wait("return document.querySelector('.chat-history').innerText.includes('Done.')", "返事が出る")
    settle(2.5)
    app.shot(path, raw)


def table(app, path, raw):
    agent = app.agent()
    document = app.document(agent)
    app.wd.wait("return !!document.querySelector('table, [role=grid]')", "表が出る")
    table_data = agent.tool("read_table", documentId=document["documentId"])
    agent.tool(
        "set_cells",
        documentId=document["documentId"],
        baseVersion=table_data["version"],
        cells=[
            {"row": 4, "column": 3, "oldValue": "15", "value": "6"},
            {"row": 4, "column": 6, "oldValue": "", "value": "Fix shipped"},
        ],
    )
    settle(2.5)
    app.shot(path, raw)


SHOTS = [
    ("agent-edits", "notes.md", False, "agentEdits", agent_edits),
    ("chat", "notes.md", True, None, chat),
    ("table", "metrics.tsv", False, "agentEdits", table),
]


def main():
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "docs" / "images"
    out.mkdir(parents=True, exist_ok=True)
    if not BINARY.exists():
        sys.exit("開発用のビルドがない: cargo build -p with-editor --features webdriver,tauri/custom-protocol")
    for scheme in ("light", "dark"):
        for name, file, chat_open, pane, action in SHOTS:
            app = App(scheme == "dark", file, chat_open, pane)
            try:
                action(app, out / f"{name}-{scheme}.png", out / f".{name}-{scheme}.raw.png")
            except Exception:
                print((app.home / "app.log").read_text()[-2000:])
                raise
            finally:
                app.close()


if __name__ == "__main__":
    main()
