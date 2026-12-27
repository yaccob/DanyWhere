// DanyWhere: deleting a profile, and taking it back for ten seconds
// (`src/stores/profileUndoStore.ts`, shown by `../SettingsUndoNotices.tsx`).
import i18n from "i18next";
import {
  commands,
  type DeletedProfile,
  type RestoredProfile,
  type Result,
} from "@/bindings";
import { ownRunIn } from "@/lib/bidi";
import { saving } from "@/lib/fieldSaves";
import { useModelStore } from "@/stores/modelStore";
import { notify } from "@/stores/noticeStore";
import {
  profileCameBack,
  withEarlierDeleted,
} from "@/stores/profileUndoCoupling";
import {
  useProfileUndoStore,
  type ProfileNotice,
} from "@/stores/profileUndoStore";
import { draftsOf, putDraftsBack } from "@/stores/scopedDraftStore";
import { runCoupling } from "./scope/profileWriter";
import { oneByOne } from "./scope/valueUndo";

const { show, hide, setUndoing } = useProfileUndoStore.getState();

/** Deletes the profile `id`; a Quit waits for it. */
export const deleteProfile = async (
  id: string,
): Promise<Result<DeletedProfile, string>> => {
  // The places of profiles deleted before that may come back too.
  const earlier = useProfileUndoStore.getState().notices.slice(-1)[0];
  // They go as soon as the window reads the settings without the profile.
  const drafts = draftsOf(id);
  const result = await saving(
    commands.deleteProfile(id, earlier?.deleted.order ?? []),
  );
  if (result.status === "ok") show(withEarlierDeleted(result.data), drafts);
  return result;
};

/** Puts the profile of the notice back; whether it worked. Where it didn't, it
 * is offered again until its time is over: nothing else holds it. */
export const restoreProfile = ({ id }: ProfileNotice): Promise<boolean> => {
  setUndoing(id, true);
  // A value on its way back tells the profile first, and the other way round.
  return oneByOne(async () => {
    const { notices } = useProfileUndoStore.getState();
    const notice = notices.find((one) => one.id === id);
    return notice ? putBack(notice) : false;
  });
};

const putBack = async (notice: ProfileNotice): Promise<boolean> => {
  const { id: noticeId, deleted, drafts } = notice;
  const { id, name } = deleted.profile;
  let restored: RestoredProfile | undefined;
  const back = await saving(
    runCoupling(async () => {
      const result = await commands.restoreProfile(deleted);
      if (result.status === "ok") restored = result.data;
      return result;
    }),
  );
  if (!back) {
    setUndoing(noticeId, false);
    return false;
  }
  hide(noticeId);
  if (restored) profileCameBack(notice, restored);
  putDraftsBack(id, drafts);
  // It brings its own model; the model pages read it from here.
  if (deleted.in_use) await useModelStore.getState().loadCurrentModel();
  if (restored?.waits_for_dictation) {
    const text = "settings.profiles.undo.notInUse";
    notify({
      cause: "person",
      title: i18n.t(text, { name: ownRunIn(i18n.t(text), name) }),
      level: "warning",
    });
  }
  return true;
};
