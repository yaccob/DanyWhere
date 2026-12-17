// DanyWhere: what History's page needs for its choice "Profile"
// (`profileChoice.ts`): the profiles History's entries name, read when the
// page opens and whenever the choice's list opens; the entries of the
// choice, with today's profiles from the settings; and how many entries
// History has of the profile chosen, for its chip, counted again after
// every change to History, or the search's own count where the profile is
// all the search asks.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type KnownProfile,
  type ProfileFilter,
  type StepProfile,
} from "@/bindings";
import { formatDate } from "@/utils/dateFormat";
import type { ProfileLike } from "@/lib/utils/profiles";
import { EMPTY_SEARCH, searchQuery } from "./historySearch";
import {
  choiceOfValue,
  profileOptions,
  valueOfChoice,
  type ProfileOption,
  type ProfileWords,
} from "./profileChoice";

/** The words of the choice and of a version's line, in the window's
 * language. */
export const useProfileWords = (): ProfileWords => {
  const { t } = useTranslation();
  return useMemo(
    () => ({
      defaults: t("tray.defaultSettings"),
      without: t("settings.history.profileChoice.without"),
      unnamed: t("settings.history.profileChoice.unnamed"),
      deleted: (name) => t("settings.history.profileChoice.deleted", { name }),
      deletedOn: (name, date) =>
        t("settings.history.profileChoice.deletedOn", { name, date }),
      renamed: (now, then) =>
        t("settings.history.profileChoice.renamed", { now, then }),
    }),
    [t],
  );
};

export type ProfileChoiceState = {
  /** The choice's entries after "All profiles". */
  options: ProfileOption[];
  /** The label of the profile chosen, `null` without a choice. */
  label: string | null;
  /** How many entries History has of it; `null` while unknown. */
  count: number | null;
  /** Reads the profiles History knows again (the list opens). */
  refresh: () => void;
  /** Counts the chosen profile's entries again (History changed). */
  recount: () => void;
  /** Keeps a profile chosen from an entry, so the choice names it even
   * where its list was read before its first entry, or it was deleted
   * since. */
  remember: (profile: StepProfile, at: number) => void;
};

/** `shared`: the search's count where it asks the profile chosen alone, so
 * the chip shows it rather than count the same again; `undefined` where
 * the search asks more. */
export const useProfileChoice = (
  today: ProfileLike[] | null,
  chosen: ProfileFilter | null,
  shared: number | null | undefined,
): ProfileChoiceState => {
  const { i18n } = useTranslation();
  const words = useProfileWords();
  const [known, setKnown] = useState<KnownProfile[]>([]);
  // Every profile the settings named while the page was open, and every
  // one chosen from an entry: a profile deleted while it is chosen keeps
  // its name in the choice.
  const [seen, setSeen] = useState<KnownProfile[]>([]);
  const [count, setCount] = useState<number | null>(null);
  const chosenRef = useRef<ProfileFilter | null>(chosen);
  const sharing = shared !== undefined;
  const sharingRef = useRef(sharing);
  // Numbers the counts asked, so only the newest answer counts.
  const countAsked = useRef(0);

  const keep = useCallback((profiles: KnownProfile[]) => {
    setSeen((previous) => {
      const next = previous.filter(
        (old) => !profiles.some((profile) => profile.id === old.id),
      );
      return [...next, ...profiles];
    });
  }, []);
  useEffect(() => {
    if (today) {
      keep(today.map(({ id, name }) => ({ id, name, last_at: 0 })));
    }
  }, [today, keep]);

  // Every profile History named is kept too: one chosen stays in the
  // choice once its last entry is deleted.
  const refresh = useCallback(async () => {
    try {
      const result = await commands.getHistoryProfiles();
      if (result.status === "ok") {
        setKnown(result.data);
        keep(result.data);
      }
    } catch (error) {
      console.error("Failed to read History's profiles:", error);
    }
  }, [keep]);
  useEffect(() => {
    void refresh();
  }, [refresh]);

  const remember = useCallback(
    (profile: StepProfile, at: number) =>
      keep([{ id: profile.id, name: profile.name, last_at: at }]),
    [keep],
  );

  const options = useMemo(() => {
    const remembered = seen.filter(
      (profile) => chosen?.kind === "profile" && profile.id === chosen.id,
    );
    return profileOptions(today, known, remembered, words, (at) =>
      formatDate(String(at), i18n.language),
    );
  }, [today, known, seen, chosen, words, i18n.language]);

  const label = useMemo(() => {
    if (chosen === null) return null;
    const value = valueOfChoice(chosen);
    return options.find((option) => option.value === value)?.label ?? null;
  }, [chosen, options]);

  const countChosen = useCallback(async (choice: ProfileFilter) => {
    countAsked.current += 1;
    const ask = countAsked.current;
    let counted: number | null = null;
    try {
      const result = await commands.countHistorySearchMatches(
        searchQuery({ ...EMPTY_SEARCH, profile: choice }, null, null),
      );
      if (result.status === "ok") counted = result.data;
    } catch (error) {
      console.error("Failed to count the profile's entries:", error);
    }
    // A late answer, of a profile no longer chosen or overtaken by a
    // newer count, is dropped.
    if (ask === countAsked.current && !sharingRef.current) {
      setCount(counted);
    }
  }, []);
  // The value stands for the choice: a new object of the same choice
  // counts nothing again.
  const chosenValue = valueOfChoice(chosen);
  useEffect(() => {
    const choice = choiceOfValue(chosenValue);
    chosenRef.current = choice;
    sharingRef.current = sharing;
    countAsked.current += 1;
    setCount(null);
    if (choice && !sharing) void countChosen(choice);
  }, [chosenValue, sharing, countChosen]);
  const recount = useCallback(() => {
    if (chosenRef.current && !sharingRef.current) {
      void countChosen(chosenRef.current);
    }
  }, [countChosen]);

  return {
    options,
    label,
    count: sharing ? shared : count,
    refresh: () => void refresh(),
    recount,
    remember,
  };
};
