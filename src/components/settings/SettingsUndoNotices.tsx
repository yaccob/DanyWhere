// DanyWhere: the notices after a profile, a named word list or a prompt was
// deleted, words were removed from a list, a prompt was changed or its draft
// discarded, a profile's own values were reset or a default replaced by one,
// or collected pieces were removed, History's own (`history/UndoNotice.tsx`),
// at the window's lower edge
// on every page of the settings: whoever goes to another page or profile
// meanwhile still reaches "Undo". The oldest stands on top, whatever it is
// about.
import React, { useLayoutEffect, useRef } from "react";
import { usePieceUndoLines } from "./collected-context/usePieceUndoLines";
import { UndoNotice } from "./history/UndoNotice";
import { usePromptUndoLines } from "./post-processing/usePromptUndoLines";
import { useProfileUndoLines } from "./profiles/useProfileUndoLines";
import { useValueUndoLines } from "./profiles/useValueUndoLines";
import type { UndoLine } from "./undoLine";
import { useRemovedWordLines } from "./useRemovedWordLines";
import { useWordListUndoLines } from "./useWordListUndoLines";

/** The height they take from the window's lower edge. */
const ROOM = "--undo-notices-room";

export const SettingsUndoNotices: React.FC = () => {
  const { lines: prompts, waiting } = usePromptUndoLines();
  const values = useValueUndoLines();
  const lists = useWordListUndoLines(values.offered);
  const pieces = usePieceUndoLines();
  const profiles = useProfileUndoLines();
  const words = useRemovedWordLines(values.offered);
  const shown: UndoLine[] = [
    ...lists.lines,
    ...words.lines,
    ...prompts,
    ...values.lines,
    ...pieces,
    ...profiles,
  ].sort((a, b) => a.expiresAt - b.expiresAt);

  // A profile's quiet bar (`DecoupleBar.tsx`) sticks to the same edge: it
  // goes above them.
  const all = useRef<HTMLDivElement>(null);
  const count = shown.length;
  // A notice that names one more word may take another line.
  const texts = shown.map(({ text }) => text).join("\n");
  useLayoutEffect(() => {
    if (count === 0) return;
    const root = document.documentElement.style;
    root.setProperty(ROOM, `${(all.current?.offsetHeight ?? 0) + 8}px`);
    return () => void root.removeProperty(ROOM);
  }, [count, texts]);

  return (
    <>
      {waiting}
      {values.waiting}
      {lists.waiting}
      {words.waiting}
      {count > 0 && (
        <div
          ref={all}
          className="sticky bottom-2 z-10 mx-auto flex w-full max-w-3xl flex-none flex-col gap-2 px-4"
        >
          {shown.map(({ key, ...line }) => (
            // The notice's own ground lets the page under it through.
            <div key={key} className="rounded-lg bg-background shadow-md">
              <UndoNotice {...line} />
            </div>
          ))}
        </div>
      )}
    </>
  );
};
