// DanyWhere: the notices after collected pieces were removed
// (`SettingsUndoNotices.tsx`), whoever removed them: this page, the tray or
// a shortcut. The backend holds the pieces and says which can still come
// back (`context_collection/undo.rs`); this only asks it after each change.
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, events, type RemovedPieces } from "@/bindings";
import { ownRunIn } from "@/lib/bidi";
import { saving } from "@/lib/fieldSaves";
import { notify } from "@/stores/noticeStore";
import { nameOf } from "../history/undoName";
import type { UndoLine } from "../undoLine";
import { useCounts } from "./collectedContext";

const TEXT = "settings.collectedContext.removedPiece";

interface Held extends RemovedPieces {
  /** When its time is over, in the window's clock. */
  expiresAt: number;
}

export const usePieceUndoLines = (): UndoLine[] => {
  const { t } = useTranslation();
  const { pieces } = useCounts();
  const [held, setHeld] = useState<Held[]>([]);
  /** Those whose "Undo" runs now. */
  const [asked, setAsked] = useState<ReadonlySet<number>>(new Set());
  /** The newest question: an answer to an earlier one is out of date. */
  const question = useRef(0);

  const load = useCallback(async () => {
    const own = ++question.current;
    try {
      const now = await commands.getRemovedPieces();
      if (own !== question.current) return;
      setHeld((before) =>
        now.map((removed) => ({
          ...removed,
          // One that shows already keeps its end, so its countdown runs on.
          expiresAt:
            before.find(({ removal }) => removal === removed.removal)
              ?.expiresAt ?? Date.now() + removed.left_ms,
        })),
      );
    } catch (error) {
      console.error("Failed to ask for the removed pieces:", error);
    }
  }, []);

  useEffect(() => {
    const unlisten = events.collectedContextChanged.listen(() => void load());
    void unlisten.then(load);
    return () => {
      question.current++;
      void unlisten.then((stop) => stop());
    };
  }, [load]);

  const undo = async (removal: number) => {
    setAsked((before) => new Set(before).add(removal));
    // The button is gone: the keyboard goes on from the pieces, where they
    // are on the page.
    document
      .querySelector<HTMLElement>("[data-collected-context]")
      ?.focus({ preventScroll: true });
    const result = await saving(commands.bringBackPieces(removal));
    if (result.status === "error")
      notify({
        cause: { app: "PiecesNotChanged" },
        title: t("settings.collectedContext.undoFailed"),
        detail: result.error,
      });
    else if (!result.data)
      notify({ cause: "person", title: t("overlay.collected.tooLate") });
    // One that couldn't be written is offered again for the time it has.
    await load();
    setAsked((before) => {
      const after = new Set(before);
      after.delete(removal);
      return after;
    });
  };

  return held
    .filter(({ removal }) => !asked.has(removal))
    .map(({ removal, pieces: count, text, expiresAt }) => ({
      key: `pieces ${removal}`,
      text:
        count === 1
          ? t(TEXT, { text: ownRunIn(t(TEXT), nameOf(text)) })
          : t("settings.collectedContext.removedPieces", {
              pieces: pieces(count),
            }),
      expiresAt,
      onUndo: () => void undo(removal),
      onOver: () =>
        setHeld((before) => before.filter((one) => one.removal !== removal)),
    }));
};
