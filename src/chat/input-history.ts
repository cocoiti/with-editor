/** 入力欄の値と選択の範囲。 */
export interface InputSnapshot {
  value: string;
  start: number;
  end: number;
}

/** 手順をまとめるときの入力の種類。続けて打った文字（typing）と続けて消した文字（delete）はまとめる。 */
type EditKind = "typing" | "delete" | "other";

/** IME の変換の入力（変換中・確定・変換のための削除）。WebKit は確定を `insertFromComposition` で送る。 */
function isComposition(inputType: string): boolean {
  return inputType.includes("Composition");
}

function kindOf(inputType: string): EditKind {
  if (inputType === "insertText" || isComposition(inputType)) return "typing";
  if (inputType.startsWith("delete")) return "delete";
  return "other";
}

/**
 * 入力欄（チャットの送る欄）の取り消し・やり直しの履歴（docs/adr/2026-12-01-menu-undo-to-document-window-focus.md）。
 * メニューの「取り消す」（Cmd+Z）はメニューが先に受け取るので、WebView の既定の取り消しの代わりに画面で持つ。
 *
 * 入力の直前（`beforeinput`）の値を手順の始まりとして覚える。続けて打った文字・続けて消した文字は 1 つの手順に
 * まとめ、貼り付け・改行・種類の違う入力・カーソルを動かしたあとの入力で手順を区切る。IME の変換中は区切らない。
 * 値を画面から入れ直したとき（{@link reset}）は履歴を空にする。
 */
export class InputHistory {
  private readonly undoStack: InputSnapshot[] = [];
  private readonly redoStack: InputSnapshot[] = [];
  private lastKind: EditKind | null = null;
  /** 最後の入力のあとのカーソルの位置。カーソルを動かしたかを見る。 */
  private lastCaret: number | null = null;

  constructor(
    private readonly field: HTMLTextAreaElement | HTMLInputElement,
    /** 取り消し・やり直しで値を変えたあとに呼ばれる。 */
    private readonly onRestore: () => void = () => {},
  ) {
    field.addEventListener("beforeinput", (event) => this.before(event as InputEvent));
    field.addEventListener("input", () => {
      this.lastCaret = this.field.selectionEnd;
    });
  }

  get canUndo(): boolean {
    return this.undoStack.length > 0;
  }

  get canRedo(): boolean {
    return this.redoStack.length > 0;
  }

  /** 最後の手順を戻す。戻せなければ何もしない。 */
  undo(): void {
    const previous = this.undoStack.pop();
    if (!previous) return;
    this.redoStack.push(this.snapshot());
    this.restore(previous);
  }

  /** 戻した手順をやり直す。やり直せなければ何もしない。 */
  redo(): void {
    const next = this.redoStack.pop();
    if (!next) return;
    this.undoStack.push(this.snapshot());
    this.restore(next);
  }

  /** 履歴を空にする（画面が値を入れ直したとき）。 */
  reset(): void {
    this.undoStack.length = 0;
    this.redoStack.length = 0;
    this.lastKind = null;
    this.lastCaret = null;
  }

  private before(event: InputEvent): void {
    // 取り消し・やり直しの入力（右クリックのメニューなど）は WebView の履歴を使わせず、この履歴で戻す。
    if (event.inputType === "historyUndo" || event.inputType === "historyRedo") {
      event.preventDefault();
      if (event.inputType === "historyUndo") this.undo();
      else this.redo();
      return;
    }
    const kind = kindOf(event.inputType);
    const composing = event.isComposing || isComposition(event.inputType);
    const moved = !composing && this.field.selectionStart !== this.lastCaret;
    const continues = kind !== "other" && kind === this.lastKind && !moved;
    if (!continues) {
      this.undoStack.push(this.snapshot());
      this.redoStack.length = 0;
    }
    this.lastKind = kind;
  }

  private snapshot(): InputSnapshot {
    return {
      value: this.field.value,
      start: this.field.selectionStart ?? this.field.value.length,
      end: this.field.selectionEnd ?? this.field.value.length,
    };
  }

  private restore(snapshot: InputSnapshot): void {
    this.field.value = snapshot.value;
    this.field.setSelectionRange(snapshot.start, snapshot.end);
    // 戻したあとの入力は、新しい手順にする。
    this.lastKind = null;
    this.lastCaret = this.field.selectionEnd;
    this.onRestore();
  }
}
