import { getCurrentWindow } from "@tauri-apps/api/window";
import { mountApp } from "./app";
import "./app/style.css";
import { trackWindowActive } from "./app/window-active";
import { installZoomInShortcut } from "./editor/display";

trackWindowActive();
// Cmd++ はメニューのキー（Cmd+=）に当たらないので、どのウィンドウでも画面が受けて「拡大」と同じにする。
installZoomInShortcut();

const root = document.getElementById("app");
if (root) {
  void mountApp(root, { label: getCurrentWindow().label });
}
