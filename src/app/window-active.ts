/**
 * ウィンドウが前面にないとき、`root` に `data-window-inactive` を付ける（docs/spec/editor.md の「色」）。
 * src/app/style.css がこの印を見て、エディタの選択の背景を前面にないときの選択の色にする。
 * 返した関数で追うのをやめ、印を外す。
 */
export function trackWindowActive(
  root: HTMLElement = document.documentElement,
  win: Window = window,
): () => void {
  const update = () => {
    root.toggleAttribute("data-window-inactive", !win.document.hasFocus());
  };
  const onFocus = () => root.removeAttribute("data-window-inactive");
  const onBlur = () => root.setAttribute("data-window-inactive", "");
  update();
  win.addEventListener("focus", onFocus);
  win.addEventListener("blur", onBlur);
  return () => {
    win.removeEventListener("focus", onFocus);
    win.removeEventListener("blur", onBlur);
    root.removeAttribute("data-window-inactive");
  };
}
