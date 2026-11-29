/**
 * 知らせ（docs/spec/files.md の用語、出し方は docs/spec/app.md の「ウィンドウ」の「知らせ」）。ウィンドウの右下に数秒だけ
 * 出て、自分で消える短い文。帯の欄とは別に、エディタの上に重ねて出すので、エディタの広さは変えない。
 *
 * - 出るときは不透明度を 0 から 1 に、消えるときは 1 から 0 に {@link NOTICE_FADE_MS} かけて変える（出るほうは style.css の
 *   `@starting-style`、消えるほうは `data-leaving`）。視差効果を減らす設定では、フェードをせずにすぐ消す
 * - ポインタを置いている間は消さず、離してから決めた時間がたったら消す
 * - `role="status"` にし、同じ文を続けて出しても読まれるよう、出すたびに中身の要素を作り直す
 */
export interface Toast {
  readonly element: HTMLElement;
  /** `message` を `ms` だけ出す。出ている間にまた出したら、そこから `ms` 出し直す。 */
  show(message: string, ms: number): void;
}

/** 知らせが出る・消えるときのフェードの長さ（ms）。 */
export const NOTICE_FADE_MS = 200;

/** 視差効果を減らす設定（`prefers-reduced-motion: reduce`）か。 */
export function prefersReducedMotion(): boolean {
  return typeof window.matchMedia === "function"
    ? window.matchMedia("(prefers-reduced-motion: reduce)").matches
    : false;
}

export interface ToastOptions {
  /** 時計（単体テストで差し替える）。 */
  setTimer?: (callback: () => void, ms: number) => unknown;
  /** 視差効果を減らす設定か（単体テストで差し替える）。消すときに毎回確かめる。 */
  reducedMotion?: () => boolean;
}

export function createToast({
  setTimer = (callback, ms) => window.setTimeout(callback, ms),
  reducedMotion = prefersReducedMotion,
}: ToastOptions = {}): Toast {
  const element = document.createElement("div");
  element.className = "toast";
  element.setAttribute("role", "status");
  element.hidden = true;
  // 出し直したときに、前に出したときのタイマーで消さないよう、何回目に出したか（ポインタを離した回も数える）を数える。
  let generation = 0;
  let duration = 0;
  let hovering = false;

  const hide = (current: number) => {
    if (current !== generation) return;
    if (reducedMotion()) {
      element.hidden = true;
      delete element.dataset.leaving;
      return;
    }
    element.dataset.leaving = "true";
    setTimer(() => {
      if (current !== generation) return;
      element.hidden = true;
      delete element.dataset.leaving;
    }, NOTICE_FADE_MS);
  };

  const start = () => {
    generation += 1;
    const current = generation;
    delete element.dataset.leaving;
    setTimer(() => {
      if (current !== generation) return;
      // ポインタを置いている間は消さない（離したときに出し直す）。
      if (!hovering) hide(current);
    }, duration);
  };

  element.addEventListener("pointerenter", () => {
    hovering = true;
    // 消えかけているときにポインタを置いたら、出したままにする。
    if (element.dataset.leaving !== undefined) {
      generation += 1;
      delete element.dataset.leaving;
    }
  });
  element.addEventListener("pointerleave", () => {
    hovering = false;
    if (element.hidden) return;
    // ポインタを置いている間に時間が過ぎていても、離してから決めた時間は出しておく。
    start();
  });

  return {
    element,
    show(message, ms) {
      duration = ms;
      const text = document.createElement("span");
      text.textContent = message;
      element.replaceChildren(text);
      element.hidden = false;
      start();
    },
  };
}
