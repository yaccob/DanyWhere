// DanyWhere: the notices after a named word list was deleted, History's own
// (`history/UndoNotice.tsx`), at the window's lower edge on every page of the
// settings: whoever goes to another page or profile meanwhile still reaches
// "Undo".
import React, { useLayoutEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { useProfiles } from "@/hooks/useProfiles";
import { ownRunIn } from "@/lib/bidi";
import { useWordListUndoStore } from "@/stores/wordListUndoStore";
import { UndoNotice } from "./history/UndoNotice";
import { restoreWordList } from "./wordListDeletion";

const TEXT = "settings.advanced.wordLists.deleted";

/** The height they take from the window's lower edge. */
const ROOM = "--undo-notices-room";

export const WordListUndoNotices: React.FC = () => {
  const { t } = useTranslation();
  const { profiles } = useProfiles();
  const notices = useWordListUndoStore((state) => state.notices);
  const hide = useWordListUndoStore((state) => state.hide);

  // A list of a profile that is gone has nowhere to come back to.
  const shown = notices.filter(({ deleted: { scope } }) =>
    scope.kind === "profile"
      ? profiles.some((profile) => profile.id === scope.id)
      : true,
  );
  // A profile's quiet bar (`DecoupleBar.tsx`) sticks to the same edge: it
  // goes above them.
  const all = useRef<HTMLDivElement>(null);
  const count = shown.length;
  useLayoutEffect(() => {
    if (count === 0) return;
    const root = document.documentElement.style;
    root.setProperty(ROOM, `${(all.current?.offsetHeight ?? 0) + 8}px`);
    return () => void root.removeProperty(ROOM);
  }, [count]);

  if (count === 0) return null;

  return (
    <div
      ref={all}
      className="sticky bottom-2 z-10 mx-auto flex w-full max-w-3xl flex-none flex-col gap-2 px-4"
    >
      {shown.map(({ id, deleted, expiresAt }) => (
        // The notice's own ground lets the page under it through.
        <div key={id} className="rounded-lg bg-background shadow-md">
          <UndoNotice
            className=""
            text={t(TEXT, { name: ownRunIn(t(TEXT), deleted.list.name) })}
            expiresAt={expiresAt}
            onUndo={() => {
              hide(id);
              // The button is gone: the keyboard goes on from the lists,
              // where they are on the page.
              document
                .querySelector<HTMLElement>("[data-word-lists] [role=combobox]")
                ?.focus();
              void restoreWordList(deleted);
            }}
            onOver={() => hide(id)}
          />
        </div>
      ))}
    </div>
  );
};
