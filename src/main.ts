import { getCurrentWindow } from "@tauri-apps/api/window";
import { mountApp } from "./app";
import "./app/style.css";
import { trackWindowActive } from "./app/window-active";
import { installZoomInShortcut } from "./editor/display";
import { language } from "./i18n";

// 読み上げと文字の選び方のため、文書の言語を表示の言語に合わせる（docs/spec/app.md の「表示の言語」）。
document.documentElement.lang = language();
trackWindowActive();
// Cmd++ はメニューのキー（Cmd+=）に当たらないので、どのウィンドウでも画面が受けて「拡大」と同じにする。
installZoomInShortcut();

const root = document.getElementById("app");
if (root) {
  void mountApp(root, { label: getCurrentWindow().label });
}
