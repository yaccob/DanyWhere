// DanyWhere: the drafts of the prompt editor, which are the library's, so
// that every profile's page shows the same ones (`NO_PLACE`), and taking back
// for ten seconds that a prompt was deleted or changed or a draft discarded
// (`src/stores/promptUndoStore.ts`, shown by `../SettingsUndoNotices.tsx`).
import { commands, type LLMPrompt, type Result } from "@/bindings";
import { saving } from "@/lib/fieldSaves";
import {
  keepDraft,
  NO_PLACE,
  useScopedDrafts,
  type DraftEntry,
} from "@/stores/scopedDraftStore";
import { useSettingsStore } from "@/stores/settingsStore";
import {
  usePromptUndoStore,
  type PromptDraft,
  type PromptNotice,
} from "@/stores/promptUndoStore";
import { runCoupling } from "../profiles/scope/profileWriter";

/** The draft that says which prompt's editor is open. */
export const OPEN_PROMPT = "prompts/open";
/** What it says of the editor for a new prompt. */
export const NEW_PROMPT = "";

/** The draft of the prompt `id`, `null`: of a new one. */
export const draftName = (id: string | null): string =>
  id === null ? "prompts/new" : `prompts/of/${id}`;

/** The entry a draft goes with. */
export const draftEntry = (id: string | null): DraftEntry | undefined =>
  id === null ? undefined : { field: "post_process_prompts", id };

/** What the editor shows before anything is typed. */
export const storedDraft = (prompt: LLMPrompt | null): PromptDraft => ({
  name: prompt?.name ?? "",
  text: prompt?.prompt ?? "",
});

/** Whether saving `draft` would change what is stored: the blanks at its ends
 * aren't stored. */
const isUnsaved = (stored: PromptDraft, draft: PromptDraft): boolean =>
  draft.name.trim() !== stored.name.trim() ||
  draft.text.trim() !== stored.text.trim();

/** Keeps `draft` for `prompt`, held against what is stored: one that says the
 * same, or differs in blanks only, doesn't count as unsaved. */
const holdDraft = (prompt: LLMPrompt | null, draft: PromptDraft): void => {
  const id = prompt?.id ?? null;
  keepDraft(NO_PLACE, draftName(id), {
    value: draft,
    unsaved: isUnsaved(storedDraft(prompt), draft),
    entry: draftEntry(id),
  });
};

/** Keeps `draft` as what is begun; one written back to what is stored is
 * none. */
export const setPromptDraft = (
  prompt: LLMPrompt | null,
  draft: PromptDraft | null,
): void => {
  const stored = storedDraft(prompt);
  if (draft && (draft.name !== stored.name || draft.text !== stored.text))
    holdDraft(prompt, draft);
  else keepDraft(NO_PLACE, draftName(prompt?.id ?? null), null);
};

const draftOf = (id: string | null): PromptDraft | null => {
  const kept = useScopedDrafts.getState().drafts[NO_PLACE]?.[draftName(id)];
  return kept ? (kept.value as PromptDraft) : null;
};

const promptNow = (id: string | null): LLMPrompt | null =>
  useSettingsStore
    .getState()
    .settings?.post_process_prompts?.find((prompt) => prompt.id === id) ?? null;

/** Whether the editor of `prompt` still shows `draft`, begun or stored. */
export const promptDraftIs = (
  prompt: LLMPrompt | null,
  draft: PromptDraft,
): boolean => {
  const id = prompt?.id ?? null;
  const now = draftOf(id) ?? storedDraft(promptNow(id) ?? prompt);
  return now.name === draft.name && now.text === draft.text;
};

/** Tells of a prompt's id (`null`: a new one) whether something is begun for
 * it and not saved, for the sign in the list. */
export const usePromptUnsaved = (): ((id: string | null) => boolean) => {
  const drafts = useScopedDrafts((state) => state.drafts[NO_PLACE]);
  return (id) => drafts?.[draftName(id)]?.unsaved ?? false;
};

// Another text is stored now (saved, or an earlier one is back with "Undo"):
// what is begun is held against that one. Where it says the same it stays: the
// next "Undo" may store another text again.
useSettingsStore.subscribe(
  (state) => state.settings?.post_process_prompts,
  (prompts) => {
    for (const prompt of prompts ?? []) {
      const draft = draftOf(prompt.id);
      if (draft) holdDraft(prompt, draft);
    }
  },
);

const open = (id: string | null) =>
  keepDraft(NO_PLACE, OPEN_PROMPT, { value: id ?? NEW_PROMPT, unsaved: false });

const { show, hide, setUndoing } = usePromptUndoStore.getState();

/** Discards what was begun for `prompt` (`null`: a new one). */
export const discardPromptDraft = (prompt: LLMPrompt | null): void => {
  const id = prompt?.id ?? null;
  const draft = draftOf(id);
  if (!draft) return;
  setPromptDraft(prompt, null);
  show({ kind: "discarded", id, draft });
};

/** Puts a discarded draft back into its editor. One begun there since gives
 * way and can be had back the same way. */
const restoreDraft = (id: string | null, draft: PromptDraft): void => {
  const prompt = promptNow(id);
  discardPromptDraft(prompt);
  setPromptDraft(prompt, draft);
  open(id);
};

/** Stores a prompt's new name and text; a Quit waits for it. */
export const savePrompt = async (
  id: string,
  name: string,
  text: string,
): Promise<Result<null, string>> => {
  const result = await saving(commands.updatePostProcessPrompt(id, name, text));
  if (result.status === "error") return result;
  show({ kind: "updated", updated: result.data });
  return { status: "ok", data: null };
};

/** Deletes the prompt `id`; a Quit waits for it. */
export const deletePrompt = async (
  id: string,
): Promise<Result<null, string>> => {
  // The places of prompts deleted before that may come back too.
  const earlier = usePromptUndoStore
    .getState()
    .notices.flatMap(({ undo }) =>
      undo.kind === "deleted" ? [undo.deleted.before] : [],
    )
    .pop();
  // It goes as soon as the window reads the settings without the prompt;
  // until then it can be typed on.
  let draft = draftOf(id);
  const stop = useScopedDrafts.subscribe(() => {
    draft = draftOf(id) ?? draft;
  });
  const result = await saving(
    commands.deletePostProcessPrompt(id, earlier ?? null),
  ).finally(stop);
  if (result.status === "error") return result;
  show({ kind: "deleted", deleted: result.data, draft });
  return { status: "ok", data: null };
};

/** Takes back what `notice` is about; whether it worked. Where it didn't, it
 * is offered again until its time is over: nothing else holds the text. */
export const takeBack = async (notice: PromptNotice): Promise<boolean> => {
  const { id: noticeId, undo } = notice;
  if (undo.kind === "discarded") {
    hide(noticeId);
    restoreDraft(undo.id, undo.draft);
    return true;
  }
  setUndoing(noticeId, true);
  const back = await saving(
    runCoupling(() =>
      undo.kind === "deleted"
        ? commands.restorePostProcessPrompt(undo.deleted)
        : commands.takeBackPromptUpdate(undo.updated),
    ),
  );
  if (!back) {
    setUndoing(noticeId, false);
    return false;
  }
  hide(noticeId);
  if (undo.kind === "deleted" && undo.draft) {
    // Its own also where the window couldn't read the settings anew: without
    // a prompt it would take the place of a new one's.
    const { prompt } = undo.deleted;
    setPromptDraft(promptNow(prompt.id) ?? prompt, undo.draft);
  }
  return true;
};
