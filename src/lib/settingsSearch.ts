/**
 * DanyWhere: the search in the settings: which pages, profiles and settings
 * (`settingsIndex.ts`) what is typed finds, in which order, and where each
 * leads. A name is found by a part of a word too ("Taste" in "Haltetasten"),
 * in the interface's language or in English, as a guide may name it; a
 * description only where a word of it begins so ("Ton" isn't in
 * "Kantonesisch"). Of several words each has to occur. Names come first, then
 * the English names, then the descriptions; apart from that the order is the
 * sidebar's. Each setting is there once: in the profile whose page is shown,
 * else in the defaults. Pure: it gets the texts as functions.
 */
import { findWord, fold, rangesIn, wordsOf } from "./listFilter";
import {
  areaLabelKey,
  applicationPages,
  defaultsPages,
  locationKey,
  pageLabelKey,
  profilePages,
  selectArea,
  type NavContext,
  type SettingsLocation,
} from "./navigation";
import {
  entriesFor,
  type IndexFacts,
  type SettingEntry,
} from "./settingsIndex";

type Text = (key: string) => string;

export interface SearchTexts {
  /** A text in the interface's language, and in English. */
  t: Text;
  english: Text;
  profileName: (id: string) => string;
}

export interface SearchHit {
  id: string;
  title: string;
  /** The page it is on and what holds it there; none for a page itself. */
  place?: string;
  location: SettingsLocation;
  /** The setting; none for a page or a profile. */
  entry?: SettingEntry;
}

/** The hits of one area of the sidebar. */
export interface HitGroup {
  id: string;
  heading: string;
  hits: SearchHit[];
}

/** A hit with what is searched, folded. */
interface Candidate extends SearchHit {
  group: string;
  name: string;
  english: string;
  description: string;
}

export type Searchable = {
  groups: { id: string; heading: string }[];
  candidates: Candidate[];
};

/** How two names that stand one in the other are joined, as in the path above
 * a page. */
const IN = " › ";

/** Everything the settings window can find while it shows `location`. */
export const searchable = (
  ctx: NavContext,
  location: SettingsLocation,
  facts: Omit<IndexFacts, "inProfile" | "hasProfiles">,
  { t, english, profileName }: SearchTexts,
): Searchable => {
  const profileId = location.kind === "profile" ? location.profileId : null;
  const layer = profileId === null ? "defaults" : "profile";
  const candidates: Candidate[] = [];
  const add = (
    group: string,
    hit: SearchHit,
    englishName: string,
    description = "",
  ) =>
    candidates.push({
      ...hit,
      group,
      name: fold(hit.title),
      english: fold(englishName),
      description: fold(description),
    });
  const addPage = (group: string, at: SettingsLocation, key: string) =>
    add(
      group,
      { id: `page:${locationKey(at)}`, title: t(key), location: at },
      english(key),
    );

  if (profileId === null)
    for (const page of defaultsPages(ctx))
      addPage(layer, { kind: "defaults", page }, pageLabelKey(page));
  else
    for (const profile of ctx.profiles.filter(({ id }) => id === profileId))
      for (const page of profilePages(profile))
        addPage(
          layer,
          { kind: "profile", profileId, page },
          pageLabelKey(page),
        );
  addPage("profiles", selectArea("profiles"), areaLabelKey("profiles"));
  for (const { id } of ctx.profiles) {
    const name = profileName(id);
    add(
      "profiles",
      {
        id: `profile:${id}`,
        title: name,
        location: { kind: "profile", profileId: id, page: "profile" },
      },
      name,
    );
  }
  for (const page of applicationPages(ctx))
    addPage("application", { kind: "application", page }, pageLabelKey(page));
  addPage("about", selectArea("about"), areaLabelKey("about"));

  for (const entry of entriesFor({
    ...facts,
    inProfile: profileId !== null,
    hasProfiles: ctx.profiles.length > 0,
  })) {
    const { at } = entry;
    const [group, to, page]: [string, SettingsLocation, string] =
      at.area === "layer"
        ? [
            layer,
            profileId === null
              ? { kind: "defaults", page: at.page }
              : { kind: "profile", profileId, page: at.page },
            pageLabelKey(at.page),
          ]
        : at.area === "application"
          ? [
              "application",
              { kind: "application", page: at.page },
              pageLabelKey(at.page),
            ]
          : [at.area, selectArea(at.area), areaLabelKey(at.area)];
    add(
      group,
      {
        id: entry.id,
        title: t(entry.name),
        place: entry.tab
          ? [t(page), t(`settings.workflow.defaults.tabs.${entry.tab}`)].join(
              IN,
            )
          : t(page),
        location: to,
        entry,
      },
      english(entry.name),
      // Its placeholders are no words of it.
      entry.description && t(entry.description).replace(/\{\{.*?\}\}/g, " "),
    );
  }
  return {
    groups: [
      {
        id: layer,
        heading:
          profileId === null
            ? t(areaLabelKey("defaults"))
            : [t(areaLabelKey("profiles")), profileName(profileId)].join(IN),
      },
      { id: "profiles", heading: t(areaLabelKey("profiles")) },
      { id: "application", heading: t(areaLabelKey("application")) },
      { id: "about", heading: t(areaLabelKey("about")) },
    ],
    candidates,
  };
};

const anywhere = (text: string, word: string, from = 0): number =>
  text.indexOf(word, from);

/** 0: in the name, 1: in the English name, 2: also in the description. */
const rankOf = (
  { name, english, description }: Candidate,
  words: string[],
): number | null => {
  if (words.every((word) => name.includes(word))) return 0;
  if (words.every((word) => english.includes(word))) return 1;
  return words.every(
    (word) =>
      name.includes(word) ||
      english.includes(word) ||
      findWord(description, word) >= 0,
  )
    ? 2
    : null;
};

/** What `typed` finds, area by area; nothing where only white space is typed. */
export const searchSettings = (
  { groups, candidates }: Searchable,
  typed: string,
): HitGroup[] => {
  const words = wordsOf(typed);
  if (words.length === 0) return [];
  const found = candidates.flatMap((candidate) => {
    const rank = rankOf(candidate, words);
    return rank === null ? [] : [{ candidate, rank }];
  });
  // `sort` keeps the order of what ranks the same.
  found.sort((a, b) => a.rank - b.rank);
  return groups.flatMap(({ id, heading }) => {
    const hits = found
      .filter(({ candidate }) => candidate.group === id)
      .map(({ candidate: { id, title, place, location, entry } }) => ({
        id,
        title,
        ...(place === undefined ? {} : { place }),
        location,
        ...(entry ? { entry } : {}),
      }));
    return hits.length ? [{ id, heading, hits }] : [];
  });
};

/** `title` in pieces, those `typed` found marked. */
export const markedTitle = (
  title: string,
  typed: string,
): { text: string; found: boolean }[] => {
  const pieces: { text: string; found: boolean }[] = [];
  let at = 0;
  for (const [start, end] of rangesIn(title, typed, anywhere)) {
    if (start > at) pieces.push({ text: title.slice(at, start), found: false });
    pieces.push({ text: title.slice(start, end), found: true });
    at = end;
  }
  if (at < title.length) pieces.push({ text: title.slice(at), found: false });
  return pieces;
};
