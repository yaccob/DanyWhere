/** DanyWhere: the question before a speech model is deleted, the same on the
 * Models page and in Storage: who dictates with the model
 * (`model_removal::speech_model_users`), whether DanyWhere then can't
 * transcribe or, where the model stays chosen for the server in use
 * (`server_keeps`), that the server goes on, else what it frees; and the
 * delete itself, with the failure shown the same way on both pages. */
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { commands, type ModelUsers } from "@/bindings";
import { useModelStore } from "@/stores/modelStore";
import { notify } from "@/stores/noticeStore";
import { modelOf, staysHere } from "@/lib/modelChoice";

/** What the question needs to know of a model. */
export interface Asked {
  name: string;
  /** Its size as the page shows it. */
  size: string;
  /** Who dictates with it. */
  users: ModelUsers;
  /** It is the model in use now: deleting it empties the selection,
   * unless `users.server_keeps`. */
  inUse: boolean;
  /** It is in use through the server, and somebody else chose it for this
   * computer: the one in use goes on dictating. */
  goesOn?: boolean;
}

/** The users in a sentence: the defaults first, by the name the settings
 * give them, then each profile in the language's quotation marks, joined as
 * the language joins a list. */
export const usersText = (
  t: TFunction,
  language: string,
  users: ModelUsers,
): string => {
  const names = [
    ...(users.defaults ? [t("sidebar.areas.defaults")] : []),
    ...users.profiles.map((name) =>
      t("settings.models.usedByProfile", { name }),
    ),
  ];
  try {
    return new Intl.ListFormat(language, {
      style: "long",
      type: "conjunction",
    }).format(names);
  } catch {
    return names.join(", ");
  }
};

/** The question's sentence. */
export const deleteQuestion = (
  t: TFunction,
  language: string,
  { name, size, users, inUse: current, goesOn = false }: Asked,
): string => {
  const used = users.defaults || users.profiles.length > 0;
  const inUse = current && !goesOn;
  // The choice stays for the server in use: only the files here go.
  if (inUse && users.server_keeps && !users.here)
    return used
      ? t("settings.models.deleteAskUsedByServerKeeps", {
          name,
          users: usersText(t, language, users),
        })
      : t("settings.models.deleteAskServerKeeps", { name });
  if (!used)
    return inUse
      ? t("settings.models.deleteAskActive", { name })
      : t("settings.models.deleteAsk", { name, size });
  const named = usersText(t, language, users);
  return inUse
    ? t("settings.models.deleteAskUsedByActive", { name, users: named })
    : t("settings.models.deleteAskUsedBy", { name, users: named, size });
};

const NOBODY: ModelUsers = {
  defaults: false,
  profiles: [],
  server_keeps: false,
  here: false,
};

/** The question for model `id` while `asking`, once the app said who uses
 * it; `null` before, and while not asking. */
export const useDeleteQuestion = (
  id: string,
  name: string,
  size: string,
  asking: boolean,
): string | null => {
  const { t, i18n } = useTranslation();
  const inUse = useModelStore((s) => modelOf(s.currentModel) === id);
  const stays = useModelStore((s) => staysHere(s.currentModel));
  const [users, setUsers] = useState<ModelUsers | null>(null);

  useEffect(() => {
    if (!asking) {
      setUsers(null);
      return;
    }
    let current = true;
    commands
      .speechModelUsers(id)
      .then((answer) => current && setUsers(answer ?? NOBODY))
      .catch((error) => {
        console.error("Failed to ask who uses a speech model:", error);
        if (current) setUsers(NOBODY);
      });
    return () => {
      current = false;
    };
  }, [asking, id]);

  if (!asking || !users) return null;
  const goesOn = users.server_keeps && users.here && !stays;
  return deleteQuestion(t, i18n.language, {
    name,
    size,
    users,
    inUse,
    goesOn,
  });
};

/** Deletes model `id` through the store (which unloads it, empties the
 * selection and gives it back after a failure); a failure is shown as a
 * notice with the app's reason. Resolves to whether it went. */
export const deleteSpeechModel = async (
  t: TFunction,
  id: string,
  name: string,
): Promise<boolean> => {
  const store = useModelStore.getState();
  const deleted = await store.deleteModel(id);
  if (!deleted) {
    notify({
      cause: "person",
      title: t("settings.models.deleteFailed", { name }),
      detail: useModelStore.getState().error ?? undefined,
      level: "warning",
    });
  }
  return deleted;
};
