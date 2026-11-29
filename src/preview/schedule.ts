/** 最後の変更から描き直すまでの間（ms。docs/spec/preview.md の「反映」）。 */
export const RENDER_DEBOUNCE_MS = 100;
/** 変更が続いても、前の描き直しからこれだけたったら描き直す（ms）。 */
export const RENDER_MAX_WAIT_MS = 300;

export interface RenderScheduler {
  /** 文書の内容が変わった。 */
  change(): void;
  /** 待っている描き直しがあるか。 */
  readonly pending: boolean;
  /** 待っている描き直しをやめる（今すぐ描いた・描かなくなったとき）。 */
  cancel(): void;
}

/**
 * 描き直しの間隔を決める。最後の変更から {@link RENDER_DEBOUNCE_MS} たったときか、待ち始めてから
 * {@link RENDER_MAX_WAIT_MS} たったときに `render` を呼ぶ。タイマーは止めず、古いものは呼ばれても何もしない。
 */
export function createRenderScheduler(
  render: () => void,
  setTimer: (callback: () => void, ms: number) => unknown = setTimeout,
): RenderScheduler {
  /** 変更の番号。最後の変更のタイマーだけが描く。 */
  let changes = 0;
  /** 待ち始めた回の番号。描いたら次の回にする。 */
  let round = 0;
  let pending = false;
  const flush = () => {
    pending = false;
    round += 1;
    render();
  };
  return {
    change() {
      changes += 1;
      const change = changes;
      if (!pending) {
        pending = true;
        const started = round;
        setTimer(() => {
          if (pending && round === started) flush();
        }, RENDER_MAX_WAIT_MS);
      }
      setTimer(() => {
        if (pending && change === changes) flush();
      }, RENDER_DEBOUNCE_MS);
    },
    get pending() {
      return pending;
    },
    cancel() {
      pending = false;
      round += 1;
    },
  };
}
