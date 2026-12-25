// DanyWhere: the notices after a prompt was deleted or changed, or a draft
// of one discarded (`../SettingsUndoNotices.tsx`).
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useSettingsStore } from "@/stores/settingsStore";
import {
  promptOf,
  usePromptUndoStore,
  waitsFor,
  type PromptNotice,
} from "@/stores/promptUndoStore";
import { ownRunIn } from "@/lib/bidi";
import { HiddenNotice } from "../history/UndoNotice";
import type { UndoLine } from "../undoLine";
import { takeBack } from "./promptUndo";

const TEXTS = "settings.postProcessing.prompts.library.undo";

/** The keyboard goes on from the prompt that is back, where it is on the
 * page: the button that brought it back is gone. */
const focusPrompt = (id: string) => {
  if (document.activeElement !== document.body) return;
  document
    .querySelector<HTMLElement>(`[data-edits-prompt="${CSS.escape(id)}"]`)
    ?.focus();
};

/** Those that can be taken back now, and the others, whose time goes on. */
export const usePromptUndoLines = (): {
  lines: UndoLine[];
  waiting: React.ReactNode;
} => {
  const { t } = useTranslation();
  const settings = useSettingsStore((state) => state.settings);
  const notices = usePromptUndoStore((state) => state.notices);
  const hide = usePromptUndoStore((state) => state.hide);

  // Once the page shows it again.
  const [back, setBack] = useState<{ id: string | null } | null>(null);
  useEffect(() => {
    if (back?.id) focusPrompt(back.id);
  }, [back]);

  const nameNow = (id: string | null) =>
    settings?.post_process_prompts?.find((prompt) => prompt.id === id)?.name;

  /** What came back would have no place: its prompt went another way (with
   * "Reset All Settings"). */
  const homeless = ({ undo }: PromptNotice): boolean => {
    const id = promptOf(undo);
    if (undo.kind === "deleted") return false;
    return id !== null && nameNow(id) === undefined;
  };
  const waits = (notice: PromptNotice, index: number): boolean =>
    notice.undoing ||
    notices
      .slice(index + 1)
      .some((later) => waitsFor(notice.undo, later.undo)) ||
    homeless(notice);

  const named = (what: string, name: string) =>
    t(`${TEXTS}.${what}`, { name: ownRunIn(t(`${TEXTS}.${what}`), name) });
  const textOf = ({ undo }: PromptNotice): string => {
    if (undo.kind === "deleted")
      return named("deleted", undo.deleted.prompt.name);
    if (undo.kind === "updated")
      return named("updated", undo.updated.after.name);
    return undo.id === null
      ? t(`${TEXTS}.discardedNew`)
      : named("discarded", nameNow(undo.id) ?? "");
  };

  return {
    lines: notices
      .filter((notice, index) => !waits(notice, index))
      .map((notice) => ({
        key: `prompt ${notice.id}`,
        text: textOf(notice),
        expiresAt: notice.expiresAt,
        onUndo: () =>
          void takeBack(notice).then(
            (done) => done && setBack({ id: promptOf(notice.undo) }),
          ),
        onOver: () => hide(notice.id),
      })),
    // One on its way is over when its answer says so.
    waiting: notices
      .filter((notice, index) => !notice.undoing && waits(notice, index))
      .map((notice) => (
        <HiddenNotice
          key={notice.id}
          expiresAt={notice.expiresAt}
          onOver={() => hide(notice.id)}
        />
      )),
  };
};
