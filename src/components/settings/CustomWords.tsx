import React from "react";
import { useTranslation } from "react-i18next";
import { notify } from "@/stores/noticeStore";
import { useScopedDraft } from "../../hooks/useScopedDraft";
import type { DraftEntry } from "../../stores/scopedDraftStore";
import { useSettings } from "../../hooks/useSettings";
import { DEFAULTS_SCOPE } from "../../lib/profileScope";
import type { WordsOf } from "@/bindings";
import { isComposingKeyEvent } from "../../lib/utils/keyboard";
import {
  MAX_WORD_LENGTH,
  addWord,
  normalizeWord,
} from "../../lib/utils/wordLists";
import { Input } from "../ui/Input";
import { Button } from "../ui/Button";
import { SettingContainer } from "../ui/SettingContainer";
import { useSettingsScope } from "./profiles/scope/SettingsScope";
import { placeOfWords, removeStoredWord } from "./wordRemoval";

const CUSTOM_WORDS: WordsOf = { kind: "custom_words" };
const PROFILE_WORDS: WordsOf = { kind: "profile_words" };

interface CustomWordsProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

/** Makes a list's words of those it has when it is the change's turn. */
export type ChangeWords = (change: (words: string[]) => string[]) => void;

interface WordInputProps {
  /** Tells the page's fields for words apart: what is typed and not added
   * stays with the profile it was typed for. */
  name: string;
  /** The list the words are for, where it can be deleted. */
  entry?: DraftEntry;
  words: string[];
  onChange: ChangeWords;
  /** Told at each key typed. */
  onType?: () => void;
}

/** Field and button that add a word to `words`; shared by the global list
 * and the additional word lists. DanyWhere: it is never switched off: a word
 * typed while the one before it is being stored waits for its turn
 * (`changeValue`, `changeEntry`). */
export const WordInput: React.FC<WordInputProps> = ({
  name,
  entry,
  words,
  onChange,
  onType,
}) => {
  const { t } = useTranslation();
  const [newWord, setNewWord] = useScopedDraft(name, "", {
    unsaved: (word) => word.trim() !== "",
    entry,
  });
  const normalizedWord = normalizeWord(newWord);

  const handleAddWord = () => {
    const result = addWord(words, newWord);
    if (result.kind === "duplicate") {
      notify({
        cause: "person",
        title: t("settings.advanced.customWords.duplicate", {
          word: result.word,
        }),
      });
      return;
    }
    if (result.kind === "added") {
      onChange((stored) => {
        const now = addWord(stored, newWord);
        return now.kind === "added" ? now.words : stored;
      });
      setNewWord("");
    }
  };

  const handleKeyPress = (e: React.KeyboardEvent) => {
    if (isComposingKeyEvent(e.nativeEvent)) return;
    if (e.key === "Enter") {
      e.preventDefault();
      handleAddWord();
    }
  };

  return (
    <div className="flex items-center gap-2">
      <Input
        type="text"
        className="max-w-40"
        value={newWord}
        onChange={(e) => {
          setNewWord(e.target.value);
          onType?.();
        }}
        onKeyDown={handleKeyPress}
        placeholder={t("settings.advanced.customWords.placeholder")}
        variant="compact"
      />
      <Button
        onClick={handleAddWord}
        disabled={!normalizedWord || normalizedWord.length > MAX_WORD_LENGTH}
        variant="primary"
        size="md"
      >
        {t("settings.advanced.customWords.add")}
      </Button>
    </div>
  );
};

interface WordChipsProps {
  words: string[];
  /** The list of the page's scope they are in. */
  of: WordsOf;
  /** Runs the removing of one, for a page that counts what is under way. */
  onRemove?: (remove: () => Promise<boolean>) => void;
  disabled?: boolean;
  className?: string;
}

/** The words as removable chips. DanyWhere: a removed one can be taken back
 * for ten seconds (`useRemovedWordLines.ts`). */
export const WordChips: React.FC<WordChipsProps> = ({
  words,
  of,
  onRemove = (remove) => void remove(),
  disabled = false,
  className = "",
}) => {
  const { t } = useTranslation();
  const scope = useSettingsScope() ?? DEFAULTS_SCOPE;
  if (words.length === 0) return null;
  return (
    <div
      className={`flex flex-wrap gap-1 ${className}`}
      data-words-of={placeOfWords(scope, of)}
    >
      {words.map((word) => (
        <Button
          key={word}
          data-word={word}
          onClick={() => onRemove(() => removeStoredWord(scope, of, word))}
          disabled={disabled}
          variant="secondary"
          size="sm"
          className="inline-flex items-center gap-1 cursor-pointer"
          aria-label={t("settings.advanced.customWords.remove", { word })}
        >
          <span>{word}</span>
          <svg
            className="w-3 h-3"
            fill="none"
            stroke="currentColor"
            viewBox="0 0 24 24"
          >
            <path
              strokeLinecap="round"
              strokeLinejoin="round"
              strokeWidth={2}
              d="M6 18L18 6M6 6l12 12"
            />
          </svg>
        </Button>
      ))}
    </div>
  );
};

/** DanyWhere: the words a profile adds before the word list, always given
 * to the model there (shown in a profile only, strand E2). */
export const ProfileWords: React.FC<CustomWordsProps> = React.memo(
  ({ descriptionMode = "tooltip", grouped = false }) => {
    const { t } = useTranslation();
    const { getSetting, changeList, isUpdating } = useSettings();
    const words = getSetting("profile_words") || [];
    const updating = isUpdating("profile_words");
    const save: ChangeWords = (change) =>
      void changeList("profile_words", change);

    return (
      <>
        <SettingContainer
          title={t("settings.profileView.fields.profileWords")}
          description={t("settings.advanced.wordLists.profileDescription")}
          descriptionMode={descriptionMode}
          grouped={grouped}
        >
          <WordInput name="profile_words" words={words} onChange={save} />
        </SettingContainer>
        <WordChips
          words={words}
          of={PROFILE_WORDS}
          disabled={updating}
          className={`px-4 p-2 ${grouped ? "" : "rounded-lg border border-line"}`}
        />
      </>
    );
  },
);
ProfileWords.displayName = "ProfileWords";

/** The word list: always given to the model; a profile value like any
 * other (DanyWhere, strand E2: the defaults' and a profile's own). */
export const CustomWords: React.FC<CustomWordsProps> = React.memo(
  ({ descriptionMode = "tooltip", grouped = false }) => {
    const { t } = useTranslation();
    const { getSetting, changeList, isUpdating } = useSettings();
    const customWords = getSetting("custom_words") || [];
    const updating = isUpdating("custom_words");
    const save: ChangeWords = (change) =>
      void changeList("custom_words", change);

    return (
      <>
        <SettingContainer
          title={t("settings.profileView.fields.customWords")}
          description={t("settings.advanced.customWords.description")}
          descriptionMode={descriptionMode}
          grouped={grouped}
        >
          <WordInput name="custom_words" words={customWords} onChange={save} />
        </SettingContainer>
        <WordChips
          words={customWords}
          of={CUSTOM_WORDS}
          disabled={updating}
          className={`px-4 p-2 ${grouped ? "" : "rounded-lg border border-line"}`}
        />
      </>
    );
  },
);
