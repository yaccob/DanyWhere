// DanyWhere: hands the editor's sheet to the backend as it is written
// (`danywhere_core::editor_sheet`), which answers once it is on the disk: one
// sheet after the other, and after each the one the window has then, so a
// crash can take only what was typed while the last one was written, and
// however fast somebody types no sheet waits behind another. A Quit waits
// for the last one (`saving`); one that couldn't be kept the backend writes
// once more as the app ends.
import { commands, type Sheet } from "@/bindings";
import { saving } from "./fieldSaves";
import { draftsChanged, holdDrafts } from "./heldDrafts";

/** How long after a sheet that couldn't be kept it is handed over again. */
export const AGAIN_AFTER_MS = 2000;

/** The sheet as the window has it, and what its "Undo" brings back. */
export interface SheetNow {
  sheet: Sheet;
  cleared: Sheet | null;
}

export interface SheetKeeper {
  /** Keeps `now` as soon as the one under way is kept. */
  keep: (now: SheetNow) => void;
  /** The window's page goes: nothing is tried again. */
  stop: () => void;
}

/** `sheet` with a replacement character for each half of a character: no
 * JSON the backend reads holds one, and the whole sheet would stay unsaved. */
const wellFormed = ({ title, text }: Sheet): Sheet => {
  const whole = (part = "") => part.replace(/\p{Surrogate}/gu, "\ufffd");
  return { title: whole(title), text: whole(text) };
};

/** `onKept` hears after each sheet whether it could be kept, and where a file
 * lies that was set aside. */
export const keepSheets = (
  onKept: (kept: boolean, setAside: string | null) => void,
): SheetKeeper => {
  let next: SheetNow | null = null;
  let running = false;
  let unkept = false;
  let again: ReturnType<typeof setTimeout> | undefined;
  // Text that isn't on the disk is lost with a restart, as a draft is.
  const release = holdDrafts({ holdsDraft: () => unkept });

  const tell = (kept: boolean, setAside: string | null) => {
    if (unkept === kept) {
      unkept = !kept;
      draftsChanged();
    }
    onKept(kept, setAside);
  };

  const run = async () => {
    while (next) {
      const now: SheetNow = next;
      next = null;
      let kept = false;
      let setAside: string | null = null;
      try {
        const answer = await commands.keepEditorSheet(
          wellFormed(now.sheet),
          now.cleared && wellFormed(now.cleared),
        );
        kept = answer.status === "ok";
        if (answer.status === "ok") setAside = answer.data;
      } catch {
        // Not kept.
      }
      tell(kept, setAside);
      if (!kept && !next) {
        again = setTimeout(() => keep(now), AGAIN_AFTER_MS);
        return;
      }
    }
  };

  const keep = (now: SheetNow) => {
    clearTimeout(again);
    next = now;
    if (running) return;
    running = true;
    void saving(
      run().finally(() => {
        running = false;
      }),
    );
  };

  return {
    keep,
    stop: () => {
      clearTimeout(again);
      release();
    },
  };
};
