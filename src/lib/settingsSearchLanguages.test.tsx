// DanyWhere: the search in the settings in each of the interface's languages:
// whatever a page, a profile or a setting is called, it is found by that name
// however one writes it, and no two hits read alike.
import { describe, expect, test } from "bun:test";
import i18n from "i18next";
import { SUPPORTED_LANGUAGES } from "@/i18n";
import { navContext, type SettingsLocation } from "./navigation";
import {
  markedTitle,
  searchSettings,
  searchable,
  type SearchHit,
} from "./settingsSearch";
import { rowsOf } from "./settingsIndex";
import type { OSType } from "./utils/keyboard";

const LANGUAGES = SUPPORTED_LANGUAGES.map(({ code }) => code);
const PLACES: SettingsLocation[] = [
  { kind: "defaults", page: "general" },
  { kind: "profile", profileId: "work", page: "general" },
];
const SYSTEMS: OSType[] = ["macos", "windows", "linux"];

const all = (language: string, os: OSType, location: SettingsLocation) =>
  searchable(
    navContext({ profiles: [{ id: "work" }], debug_mode: true }),
    location,
    {
      os,
      laptop: true,
      debug: true,
      withoutAccessibility: true,
      boundKeys: [],
    },
    {
      t: i18n.getFixedT(language),
      english: i18n.getFixedT("en"),
      profileName: () => "Büro İzmir",
    },
  );

const hitsOf = (from: ReturnType<typeof all>, typed: string): SearchHit[] =>
  searchSettings(from, typed).flatMap(({ hits }) => hits);

/** Every way of writing a name that has to find it. */
const WAYS: Record<string, (name: string, language: string) => string> = {
  "as it is written": (name) => name,
  "in small letters": (name, language) => name.toLocaleLowerCase(language),
  "in capitals": (name, language) => name.toLocaleUpperCase(language),
  "with its marks apart": (name) => name.normalize("NFD"),
  "without its marks": (name) =>
    name
      .normalize("NFD")
      .replace(/[\u0300-\u036f\u064b-\u0652]/g, "")
      .normalize("NFC"),
};

describe("a name is found in every language", () => {
  for (const [way, write] of Object.entries(WAYS))
    test(way, () => {
      const lost: string[] = [];
      for (const language of LANGUAGES)
        for (const location of PLACES) {
          const from = all(language, "macos", location);
          for (const { id, title } of from.candidates)
            if (!hitsOf(from, write(title, language)).some((h) => h.id === id))
              lost.push(`${language}: ${title}`);
        }
      expect([...new Set(lost)]).toEqual([]);
    });
});

test("no name shows a placeholder, and a name looked for is marked whole", () => {
  const wrong: string[] = [];
  for (const language of LANGUAGES)
    for (const { title } of all(language, "macos", PLACES[0]).candidates) {
      if (title.includes("{{")) wrong.push(`${language}: ${title}`);
      for (const typed of [title, title.toLocaleUpperCase(language)]) {
        const marked = markedTitle(title, typed);
        if (
          marked.map(({ text }) => text).join("") !== title ||
          marked.some(({ text, found }) => !found && text.trim() !== "")
        )
          wrong.push(`${language}, marked: ${title} by ${typed}`);
      }
    }
  expect(wrong).toEqual([]);
});

test("no two hits read alike, and none leads to another's row", () => {
  const alike: string[] = [];
  for (const language of LANGUAGES)
    for (const os of SYSTEMS)
      for (const location of PLACES) {
        const t = i18n.getFixedT(language);
        const { candidates } = all(language, os, location);
        const read = new Map<string, string>();
        const rows = new Map<string, string>();
        for (const { id, title, place, group, entry } of candidates) {
          const reads = [group, title, place].join(" | ");
          if (read.has(reads))
            alike.push(`${language}: ${read.get(reads)} = ${id}: ${reads}`);
          read.set(reads, id);
          if (!entry) continue;
          const [row] = rowsOf(entry);
          if (entry.rows) continue;
          const at = [group, place, t(row)].join(" | ");
          if (rows.has(at) && rows.get(at) !== row)
            alike.push(`${language}, row: ${rows.get(at)} = ${row}`);
          rows.set(at, row);
        }
      }
  expect([...new Set(alike)]).toEqual([]);
});

test("an accent typed alone finds nothing, and marks nothing", () => {
  const from = all("fr", "macos", PLACES[0]);
  expect(hitsOf(from, "\\u0301")).toEqual([]);
  expect(markedTitle("Écran", "\\u0301")).toEqual([
    { text: "Écran", found: false },
  ]);
  expect(markedTitle("Écran", "ecr")[0]).toEqual({ text: "Écr", found: true });
});
