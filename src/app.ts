/**
 * 画面の入口。いまは空のウィンドウで、ルートの要素に印を付けるだけ。
 * 開始ウィンドウ・エディタは、それぞれの Issue で足す（docs/spec/app.md、docs/spec/editor.md）。
 */
export function mountApp(root: HTMLElement): void {
  root.replaceChildren();
  root.dataset.ready = "true";
}
