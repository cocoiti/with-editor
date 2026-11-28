/**
 * 知らせ（docs/spec/files.md の用語）。ウィンドウの右下（仮定）に数秒だけ出て、自分で消える短い文。
 * 帯の欄とは別に、エディタの上に重ねて出すので、エディタの広さは変えない。
 */
export interface Toast {
  readonly element: HTMLElement;
  /** `message` を `ms` だけ出す。出ている間にまた出したら、そこから `ms` 出し直す。 */
  show(message: string, ms: number): void;
}

export function createToast(
  setTimer: (callback: () => void, ms: number) => unknown = setTimeout,
): Toast {
  const element = document.createElement("div");
  element.className = "toast";
  element.setAttribute("role", "status");
  element.hidden = true;
  // 出し直したときに、前に出したときのタイマーで消さないよう、何回目に出したかを数える。
  let shown = 0;
  return {
    element,
    show(message, ms) {
      shown += 1;
      const current = shown;
      element.textContent = message;
      element.hidden = false;
      setTimer(() => {
        if (current === shown) element.hidden = true;
      }, ms);
    },
  };
}
