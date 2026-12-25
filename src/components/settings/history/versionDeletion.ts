// DanyWhere: deleting a version of an entry, and taking it back for ten
// seconds (`src/stores/historyVersionStore.ts`, shown by
// `HistoryVersionNotice.tsx`).
import {
  commands,
  type HistoryEntry,
  type Result,
  type VersionName,
} from "@/bindings";
import i18n from "@/i18n";
import { saving } from "@/lib/fieldSaves";
import {
  type VersionNotice,
  useHistoryVersionStore,
} from "@/stores/historyVersionStore";
import { notify } from "@/stores/noticeStore";
import type { EntryWork, EntryWorks } from "./entryWork";
import type { TextMatcher } from "./historySearch";

/** Deletes `version` of entry `id`, and offers it back. */
export const deleteVersion = async (
  id: number,
  version: VersionName,
): Promise<Result<HistoryEntry, string>> => {
  const { lastOf, show } = useHistoryVersionStore.getState();
  const result = await commands.deleteHistoryVersion(id, version, lastOf(id));
  if (result.status !== "ok") return result;
  show(id, result.data.deleted);
  return { status: "ok", data: result.data.entry };
};

/** What the user has under way in an entry once a version is back at
 * `place`, which is shown then as their choice, also during the search
 * `matcher`. A correction being typed goes on instead, of the version it
 * began with. */
export const workWithVersionBack = (
  work: EntryWork,
  place: number,
  matcher: TextMatcher | null,
): Partial<EntryWork> => {
  const moved = (index: number) => (index >= place ? index + 1 : index);
  return work.editing === null
    ? { chosen: place, switchedIn: matcher }
    : {
        editing: moved(work.editing),
        chosen: work.chosen === null ? null : moved(work.chosen),
      };
};

/** Puts a deleted version back, which its entry then shows. One that
 * couldn't be put back is offered again: nothing else holds its text. */
export const restoreVersion = async (
  notice: VersionNotice,
  works: EntryWorks,
  matcher: TextMatcher | null,
): Promise<void> => {
  const { key, entryId, deleted } = notice;
  const { undo, hide, again, foundNoEntry, lastOf } =
    useHistoryVersionStore.getState();
  undo(key);
  // The button is gone: the keyboard goes on from the entry.
  document
    .querySelector<HTMLElement>(`[data-history-row="${entryId}"]`)
    ?.focus();
  try {
    // A Quit waits for it.
    const result = await saving(
      commands.restoreHistoryVersion(entryId, deleted, lastOf(entryId)),
    );
    if (result.status !== "ok") throw new Error(result.error);
    if (result.data === null) {
      foundNoEntry(key);
      notify({
        cause: "person",
        title: i18n.t("settings.history.clear.tooLate"),
      });
      return;
    }
    hide(key);
    works.change(
      entryId,
      workWithVersionBack(works.of(entryId), result.data.place, matcher),
    );
  } catch (error) {
    console.error("Failed to bring a deleted version back:", error);
    notify({
      cause: { app: "HistoryNotChanged" },
      title: i18n.t("settings.history.versions.undoError"),
    });
    again(key);
  }
};
