import { getCurrentWindow } from "@tauri-apps/api/window";
import { mountApp } from "./app";
import "./app/style.css";

const root = document.getElementById("app");
if (root) {
  void mountApp(root, { label: getCurrentWindow().label });
}
