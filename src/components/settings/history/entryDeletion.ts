// DanyWhere: deleting an entry with its trash can, and taking it back for
// ten seconds (`src/stores/historyEntryStore.ts`, shown by
// `HistoryEntryNotice.tsx`). The backend holds the entry itself, the window
// what the user had under way in it; the notices of its versions and its app
// wait hidden for as long as it is gone.
import { commands, type HistoryEntry } from "@/bindings";
import i18n from "@/i18n";
import { saving } from "@/lib/fieldSaves";
import {
  type EntryNotice,
  useHistoryEntryStore,
} from "@/stores/historyEntryStore";
import { useHistoryPlaceStore } from "@/stores/historyPlaceStore";
import { useHistoryVersionStore } from "@/stores/historyVersionStore";
import { notify } from "@/stores/noticeStore";
import type { EntryWorks } from "./entryWork";
import { undoClearing } from "./undoClearing";
import { entryText } from "./versions";

/** Deletes entry `id` and offers it back; throws where that failed. */
export const deleteEntry = async (
  id: number,
  entry: HistoryEntry | undefined,
  works: EntryWorks,
): Promise<void> => {
  const left = {
    // A file without a text yet is named as its row is.
    text: entry ? entryText(entry).trim() || (entry.source_name ?? "") : "",
    work: works.of(id),
  };
  const result = await commands.deleteHistoryEntry(id);
  if (result.status !== "ok") throw new Error(String(result.error));
  // Null: it was gone already. The clearing that took it, if one did, may
  // still bring it back, and only the page holds its work then.
  if (result.data) works.forget(id);
  else works.forgetLater(id);
  useHistoryPlaceStore.getState().entryGone(id);
  useHistoryVersionStore.getState().entryGone(id);
  if (result.data) {
    useHistoryEntryStore.getState().show(id, result.data.batch, left);
  }
};

/** Brings a deleted entry back; whether it came. One whose "Undo" failed is
 * offered again for the time it has left. */
export const restoreEntry = async (
  notice: EntryNotice,
  works: EntryWorks,
): Promise<boolean> => {
  const { hide, again } = useHistoryEntryStore.getState();
  hide(notice.batch);
  try {
    // A Quit waits for it.
    const result = await saving(undoClearing(notice.batch));
    if (result.status !== "ok") throw new Error(result.error);
    if (result.data === 0) {
      notify({
        cause: "person",
        title: i18n.t("settings.history.clear.tooLate"),
      });
      return false;
    }
    works.change(notice.entryId, notice.work);
    useHistoryVersionStore.getState().entryBack(notice.entryId);
    useHistoryPlaceStore.getState().entryBack(notice.entryId);
    notify({
      cause: "person",
      title: i18n.t("settings.history.clear.undone", {
        entries: i18n.t("settings.history.entriesCount", {
          count: result.data,
        }),
      }),
    });
    return true;
  } catch (error) {
    console.error("Failed to bring a deleted entry back:", error);
    notify({
      cause: { app: "HistoryNotChanged" },
      title: i18n.t("settings.history.deletedUndoError"),
    });
    again(notice);
    return false;
  }
};
