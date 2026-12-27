import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { useScopedDraft, useScopePlace } from "../../hooks/useScopedDraft";
import { useSettings } from "../../hooks/useSettings";
import { inTurn } from "../../lib/inTurn";
import {
  NO_WORD_LIST,
  activeListOption,
  cleanListName,
  cleanListWords,
  newWordListId,
} from "../../lib/utils/wordLists";
// DanyWhere (strand E2): the lists of the page's scope, entry by entry
// (P10): a list changed or added in a profile is its own entry there, one of
// the defaults it deletes is switched off.
import { changeEntry, useProfileWriter } from "./profiles/scope/profileWriter";
import { useSettingsScope } from "./profiles/scope/SettingsScope";
import { DEFAULTS_SCOPE } from "../../lib/profileScope";
import type { DraftEntry } from "../../stores/scopedDraftStore";
import { useSettingsStore } from "../../stores/settingsStore";
import { Button } from "../ui/Button";
import { Dropdown } from "../ui/Dropdown";
import { Input } from "../ui/Input";
import { SettingContainer } from "../ui/SettingContainer";
import { CHOSEN_LIST, deleteWordList } from "./wordListDeletion";
import { WordChips, WordInput, type ChangeWords } from "./CustomWords";

interface WordListsProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

/** Another name begun for the list `id`. */
type Renaming = { id: string; name: string } | null;

export const WordLists: React.FC<WordListsProps> = React.memo(
  ({ descriptionMode = "tooltip", grouped = false }) => {
    const { t } = useTranslation();
    const inDefaults = useSettingsScope()?.kind === "defaults";
    const { getSetting, refreshSettings } = useSettings();
    const writer = useProfileWriter();
    const lists = getSetting("word_lists") || [];
    const activeId = getSetting("active_word_list_id") ?? null;

    // What is begun here stays with the profile it was begun in: the list
    // chosen (what is typed is for it), the open form for a new one with its
    // name (`null`: closed) and another name for the chosen one (`null`: the
    // field shows the stored one).
    const [editingId, setEditingId] = useScopedDraft<string | null>(
      CHOSEN_LIST,
      null,
    );
    const [newName, setNewName] = useScopedDraft<string | null>(
      "word_lists/new",
      null,
      { unsaved: (name) => !!name?.trim() },
    );
    const isCreating = newName !== null;

    // Edit the active list by default, else the first; follow deletions.
    const editing =
      lists.find((list) => list.id === editingId) ??
      lists.find((list) => list.id === activeId) ??
      lists[0] ??
      null;

    // The list shown, whose drafts go once it is deleted, wherever.
    const entry: DraftEntry | undefined = editing
      ? { field: "word_lists", id: editing.id }
      : undefined;
    const [renaming, setRenaming] = useScopedDraft<Renaming>(
      "word_lists/name",
      null,
      {
        unsaved: (now) => now !== null && now.name.trim() !== editing?.name,
        entry,
      },
    );
    // How many changes are under way, per profile: one may be asked for
    // during another, and one of the profile shown before holds up nothing.
    const place = useScopePlace();
    const [running, setRunning] = useState<Record<string, number>>({});
    const busy = (running[place] ?? 0) > 0;
    const count = (by: number) =>
      setRunning((now) => ({ ...now, [place]: (now[place] ?? 0) + by }));

    // The field shows the list's name, and follows one given elsewhere
    // unless another is being typed; a name is stored without white space
    // at its ends. A name begun for a list that isn't shown any more, or
    // that the list has by now, is over.
    const shownName =
      renaming && renaming.id === editing?.id
        ? renaming.name
        : (editing?.name ?? "");
    useEffect(() => {
      setRenaming((now) =>
        now && (now.id !== editing?.id || now.name.trim() === editing.name)
          ? null
          : now,
      );
    }, [editing?.id, editing?.name]);

    const run = async (action: () => Promise<unknown>) => {
      count(1);
      try {
        await action();
        await refreshSettings();
      } catch (error) {
        console.error("Word list change failed:", error);
      } finally {
        count(-1);
      }
    };

    /** Every list id of the defaults and the profiles, for a new one. */
    const takenIds = () => {
      const stored = useSettingsStore.getState().settings;
      return [
        ...(stored?.default_values?.word_lists ?? []),
        ...(stored?.profiles ?? []).flatMap((p) => p.values.word_lists),
        ...(stored?.word_lists ?? []),
      ].map((list) => list.id);
    };

    const handleCreate = () => {
      // An Enter while the list is being made makes no second one.
      if (busy || newName === null) return;
      const asked = newName;
      /** The form closes, unless somebody typed on meanwhile. */
      const made = (id: string) => {
        setEditingId(id);
        setNewName((now) => (now === asked ? null : now));
      };
      void run(async () => {
        if (writer.scope) {
          const name = cleanListName(asked);
          if (!name) return;
          const id = newWordListId(takenIds(), Date.now());
          const saved = await writer.setEntry("word_lists", id, {
            id,
            name,
            words: [],
          });
          if (saved) made(id);
          return;
        }
        const result = await commands.addWordList(asked.trim());
        if (result.status === "ok") made(result.data.id);
      });
    };

    const handleRename = () =>
      editing &&
      run(async () => {
        if (writer.scope) {
          const name = cleanListName(shownName);
          const renamed =
            name !== null &&
            (await changeEntry(
              writer.scope,
              "word_lists",
              editing.id,
              (stored) => ({ ...stored, name }),
            ));
          // Also where the page shows another profile by now.
          if (renamed)
            setRenaming((now) => (now?.name === shownName ? null : now));
          return;
        }
        await commands.renameWordList(editing.id, shownName.trim());
      });

    const handleDelete = () =>
      editing &&
      run(async () => {
        // The page shows another one; "Undo" shows this one again.
        if (await deleteWordList(writer.scope ?? DEFAULTS_SCOPE, editing.id))
          setEditingId(null);
      });

    const editingWords = editing?.words ?? [];

    const handleWords: ChangeWords = (change) => {
      if (!editing) return;
      const { id } = editing;
      void run(async () => {
        if (writer.scope) {
          await changeEntry(writer.scope, "word_lists", id, (stored) => ({
            ...stored,
            words: cleanListWords(change((stored.words ?? []) as string[])),
          }));
          return;
        }
        await inTurn(`word_lists/${id}`, async () => {
          const stored = useSettingsStore
            .getState()
            .settings?.word_lists?.find((list) => list.id === id);
          if (!stored) return;
          await commands.setWordListWords(id, change(stored.words ?? []));
          await refreshSettings();
        });
      });
    };

    return (
      <SettingContainer
        title={t("settings.profileView.fields.wordLists")}
        description={
          inDefaults
            ? t("settings.advanced.wordLists.descriptionInDefaults")
            : t("settings.advanced.wordLists.description")
        }
        descriptionMode={descriptionMode}
        layout="stacked"
        grouped={grouped}
      >
        <div className="space-y-3" data-word-lists="">
          <div className="flex gap-2 min-w-0">
            <Dropdown
              ariaLabel={t("settings.profileView.fields.wordLists")}
              selectedValue={editing?.id ?? null}
              options={lists.map((list) => ({
                value: list.id,
                label: list.name,
              }))}
              onSelect={(value) => {
                setEditingId(value);
              }}
              placeholder={
                lists.length === 0
                  ? t("settings.advanced.wordLists.empty")
                  : t("settings.advanced.wordLists.selectList")
              }
              disabled={isCreating || lists.length === 0}
              className="flex-1 min-w-0"
            />
            <Button
              onClick={() => {
                setRenaming(null);
                setNewName("");
              }}
              variant="primary"
              size="md"
              disabled={isCreating || busy}
              className="shrink-0"
            >
              {t("settings.advanced.wordLists.createNew")}
            </Button>
          </div>

          {isCreating && (
            <div className="flex gap-2 items-center">
              <Input
                type="text"
                value={newName}
                onChange={(e) => setNewName(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && newName.trim()) handleCreate();
                }}
                placeholder={t("settings.advanced.wordLists.namePlaceholder")}
                variant="compact"
                className="flex-1"
              />
              <Button
                onClick={handleCreate}
                variant="primary"
                size="md"
                disabled={!newName.trim() || busy}
              >
                {t("settings.advanced.wordLists.create")}
              </Button>
              <Button
                onClick={() => setNewName(null)}
                variant="secondary"
                size="md"
              >
                {t("settings.postProcessing.prompts.cancel")}
              </Button>
            </div>
          )}

          {!isCreating && editing && (
            <div className="space-y-3">
              <div className="flex gap-2 items-center">
                <Input
                  type="text"
                  value={shownName}
                  data-saved-text={editing.name}
                  onChange={(e) => {
                    setEditingId(editing.id);
                    setRenaming({ id: editing.id, name: e.target.value });
                  }}
                  placeholder={t("settings.advanced.wordLists.namePlaceholder")}
                  variant="compact"
                  className="flex-1"
                />
                <Button
                  onClick={handleRename}
                  variant="primary"
                  size="md"
                  disabled={
                    !shownName.trim() ||
                    shownName.trim() === editing.name ||
                    busy
                  }
                >
                  {t("settings.advanced.wordLists.rename")}
                </Button>
                <Button
                  onClick={handleDelete}
                  variant="secondary"
                  size="md"
                  disabled={busy}
                >
                  {t("settings.advanced.wordLists.delete")}
                </Button>
              </div>
              <WordInput
                // The word is for the list it was typed for: another one
                // chosen or made meanwhile has a word of its own.
                name={`word_lists/word/${editing.id}`}
                entry={entry}
                words={editingWords}
                onChange={handleWords}
                // The page stays at that list, whichever is the active one
                // by the time the word is added.
                onType={() => setEditingId(editing.id)}
              />
              <WordChips
                words={editingWords}
                of={{ kind: "list", id: editing.id }}
                onRemove={(remove) => void run(remove)}
                disabled={busy}
              />
            </div>
          )}
        </div>
      </SettingContainer>
    );
  },
);
WordLists.displayName = "WordLists";
