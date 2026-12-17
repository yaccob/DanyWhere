// DanyWhere: History's choice "Profile" (way A of the design "Den Verlauf
// nach Profil filtern"; user, 2026-12-17): an entry stands under the
// profile its dictation ended in, by the profile's id, never under one a
// later post-processing ran in (`history_search::ProfileFilter`). The
// choice lists the defaults, today's profiles by their present names, then
// "‹name› (deleted)" for each profile History's entries name and the
// settings no longer have, and "No profile" for entries from before
// profiles were kept and a transcribed file's. A profile read in again from
// a file has a new id: its predecessor's entries stay under "(deleted)".
import type { KnownProfile, ProfileFilter } from "@/bindings";
import { DEFAULT_PROFILE_ID, type ProfileLike } from "@/lib/utils/profiles";

/** The words of the choice, in the window's language. */
export type ProfileWords = {
  defaults: string;
  without: string;
  unnamed: string;
  deleted: (name: string) => string;
  /** A deleted profile whose name another deleted one shares, told apart
   * by the day of its last dictation. */
  deletedOn: (name: string, date: string) => string;
  /** Today's name, with the one an entry kept where that was another. */
  renamed: (now: string, then: string) => string;
};

/** One entry of the choice: its value for the dropdown, its label, and
 * what it filters by. */
export type ProfileOption = {
  value: string;
  label: string;
  choice: ProfileFilter;
};

const WITHOUT = "without";
const PROFILE = "profile:";

/** The dropdown's value of `choice`; "" for every profile. */
export const valueOfChoice = (choice: ProfileFilter | null): string =>
  choice === null
    ? ""
    : choice.kind === "without"
      ? WITHOUT
      : `${PROFILE}${choice.id}`;

/** The choice a dropdown's value stands for; `null` for every profile. */
export const choiceOfValue = (value: string): ProfileFilter | null => {
  if (value === WITHOUT) return { kind: "without" };
  if (value.startsWith(PROFILE) && value.length > PROFILE.length) {
    return { kind: "profile", id: value.slice(PROFILE.length) };
  }
  return null;
};

const byId = (id: string): ProfileFilter => ({ kind: "profile", id });

const option = (choice: ProfileFilter, label: string): ProfileOption => ({
  value: valueOfChoice(choice),
  label,
  choice,
});

/** The choice's entries. `today`: the settings' profiles in their order,
 * `null` while they aren't loaded (then nothing is called deleted);
 * `known`: the profiles History's entries name (`getHistoryProfiles`,
 * newest first); `remembered`: profiles the window chose that no entry
 * names yet, so one deleted while it is chosen stays in the list. */
export const profileOptions = (
  today: ProfileLike[] | null,
  known: KnownProfile[],
  remembered: KnownProfile[],
  words: ProfileWords,
  date: (at: number) => string,
): ProfileOption[] => {
  const todays = (today ?? []).filter(
    (profile) => profile.id !== DEFAULT_PROFILE_ID,
  );
  const isToday = (id: string) => todays.some((profile) => profile.id === id);
  const others: KnownProfile[] = [];
  for (const profile of [...known, ...remembered]) {
    if (
      profile.id === DEFAULT_PROFILE_ID ||
      isToday(profile.id) ||
      others.some((other) => other.id === profile.id)
    ) {
      continue;
    }
    others.push(profile);
  }
  const nameOf = (profile: ProfileLike) => profile.name.trim() || words.unnamed;
  const othersLabel = (profile: KnownProfile) => {
    const name = nameOf(profile);
    if (today === null) return name;
    const shared = others.some(
      (other) => other.id !== profile.id && nameOf(other) === name,
    );
    return shared
      ? words.deletedOn(name, date(profile.last_at))
      : words.deleted(name);
  };
  return [
    option(byId(DEFAULT_PROFILE_ID), words.defaults),
    ...todays.map((profile) => option(byId(profile.id), nameOf(profile))),
    ...others.map((profile) => option(byId(profile.id), othersLabel(profile))),
    option({ kind: "without" }, words.without),
  ];
};

/** The name a version's line gives the profile an entry kept (`profile`,
 * with its name of then): the defaults by their name; a profile of today by
 * its present name, with the one of then in brackets where that was
 * another; one the settings no longer have as deleted, by its name of then.
 * `today`: `null` while the settings aren't loaded. */
export const profileNameNow = (
  profile: ProfileLike,
  today: ProfileLike[] | null,
  words: ProfileWords,
): string => {
  if (profile.id === DEFAULT_PROFILE_ID) return words.defaults;
  const then = profile.name.trim();
  if (today === null) return then || words.unnamed;
  const now = today.find((candidate) => candidate.id === profile.id);
  if (!now) return words.deleted(then || words.unnamed);
  const nowName = now.name.trim() || words.unnamed;
  return then && then !== nowName ? words.renamed(nowName, then) : nowName;
};
