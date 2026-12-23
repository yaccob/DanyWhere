// DanyWhere: the dictation into an entry's instruction field, as the page
// History keeps it. The backend knows one field that waits, not which
// (`field_dictation`); the page knows whose it is, so the text reaches the
// entry it was begun in, whichever entry shows when it comes, and no other.
import { commands } from "@/bindings";

interface Wait {
  id: number;
  /** The backend said that the dictation began. */
  begun: boolean;
  /** It ended, perhaps before the backend's word that it began. */
  ended: boolean;
}

export class FieldDictation {
  private wait: Wait | null = null;
  private readonly told = new Set<() => void>();

  /** `take`: puts what was dictated into the field of entry `id`. */
  constructor(private readonly take: (id: number, dictated: string) => void) {}

  /** The entry whose field a dictation goes into; null: none. */
  readonly entry = (): number | null =>
    this.wait?.begun ? this.wait.id : null;

  readonly subscribe = (tell: () => void): (() => void) => {
    this.told.add(tell);
    return () => {
      this.told.delete(tell);
    };
  };

  /** The microphone of entry `id`'s field was pressed: begins a dictation,
   * or ends the one that goes there. False where none could begin, also
   * while one goes into another entry's field: there is one at a time. */
  async toggle(id: number): Promise<boolean> {
    if (this.wait !== null) {
      if (this.wait.id !== id) return false;
      if (this.wait.begun) await commands.stopFieldDictation();
      return true;
    }
    const wait: Wait = { id, begun: false, ended: false };
    this.wait = wait;
    let begun = false;
    try {
      begun = (await commands.dictateIntoField()).status === "ok";
    } catch (error) {
      console.error("Failed to dictate into the instruction field:", error);
    }
    if (this.wait !== wait) {
      // Ended already, or given up while it began.
      if (begun && !wait.ended) void commands.releaseFieldDictation();
      return true;
    }
    if (begun) wait.begun = true;
    else this.wait = null;
    this.tell();
    return begun;
  }

  /** The dictation ended, with `text` or without any (null). */
  end(text: string | null): void {
    const wait = this.wait;
    if (wait === null) return;
    wait.ended = true;
    this.wait = null;
    const dictated = text?.trim();
    if (dictated) this.take(wait.id, dictated);
    this.tell();
  }

  /** The field of entry `id` closed or its entry was deleted; without an
   * id, the page was left. The dictation then goes its usual way instead of
   * into a field that is gone. */
  release(id?: number): void {
    const wait = this.wait;
    if (wait === null || (id !== undefined && wait.id !== id)) return;
    this.wait = null;
    // One that hasn't begun yet is let go of once it has (`toggle`).
    if (wait.begun) void commands.releaseFieldDictation();
    this.tell();
  }

  private tell(): void {
    for (const tell of [...this.told]) tell();
  }
}
