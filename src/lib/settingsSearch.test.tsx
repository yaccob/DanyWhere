// DanyWhere: the search in the settings: what it finds, in which order and
// where it leads (`settingsSearch.ts`), with the real texts.
import { describe, expect, test } from "bun:test";
import i18n from "i18next";
import {
  applicationPages,
  defaultsPages,
  locationKey,
  navContext,
  type SettingsLocation,
} from "./navigation";
import {
  SETTINGS_INDEX,
  entriesFor,
  rowsOf,
  type IndexFacts,
} from "./settingsIndex";
import { markedTitle, searchSettings, searchable } from "./settingsSearch";
import { PROFILE_FIELD_NAMES } from "./profileFields";

const GENERAL: SettingsLocation = { kind: "defaults", page: "general" };
const WORK: SettingsLocation = {
  kind: "profile",
  profileId: "work",
  page: "general",
};

const FACTS = {
  os: "macos",
  laptop: true,
  debug: false,
  withoutAccessibility: false,
  boundKeys: [],
} as const;

type Facts = Omit<IndexFacts, "inProfile" | "hasProfiles">;

const groupsOf = (
  typed: string,
  language: string,
  location: SettingsLocation = GENERAL,
  facts: Partial<Facts> = {},
) => {
  const all = { ...FACTS, ...facts };
  const names: Record<string, string> = { work: "Arbeit", mail: "Mikrobe" };
  return searchSettings(
    searchable(
      navContext({
        profiles: [{ id: "work" }, { id: "mail" }],
        debug_mode: all.debug,
      }),
      location,
      all,
      {
        t: i18n.getFixedT(language),
        english: i18n.getFixedT("en"),
        profileName: (id) => names[id],
      },
    ),
    typed,
  );
};

/** Each hit as it reads, with its place. */
const found = (...args: Parameters<typeof groupsOf>): string[] =>
  groupsOf(...args).flatMap(({ heading, hits }) => [
    `# ${heading}`,
    ...hits.map(({ title, place }) => (place ? `${title} | ${place}` : title)),
  ]);

describe("the settings' index", () => {
  test("every key has an English text, and no id is there twice", () => {
    const missing = SETTINGS_INDEX.flatMap((entry) =>
      [entry.name, entry.description, ...rowsOf(entry)].filter(
        (key) => key !== undefined && typeof i18n.t(key) !== "string",
      ),
    ).concat(
      SETTINGS_INDEX.flatMap((entry) =>
        [entry.name, entry.description ?? entry.name, ...rowsOf(entry)].filter(
          (key) => !i18n.exists(key, { lng: "en" }),
        ),
      ),
    );
    expect(missing).toEqual([]);
    const ids = SETTINGS_INDEX.map(({ id }) => id);
    expect(ids.filter((id, at) => ids.indexOf(id) !== at)).toEqual([]);
  });

  test("every value of a profile is found, each once", () => {
    const fields = SETTINGS_INDEX.map(({ id }) => id).filter((id) =>
      PROFILE_FIELD_NAMES.has(id),
    );
    expect([...fields].sort()).toEqual([...PROFILE_FIELD_NAMES].sort());
  });

  test("what a system, the debug mode or a mode lacks isn't there", () => {
    const ids = (facts: Partial<IndexFacts>) =>
      entriesFor({
        ...FACTS,
        inProfile: false,
        hasProfiles: false,
        ...facts,
      }).map(({ id }) => id);
    const linux = ids({ os: "linux", laptop: false });
    const mac = ids({});
    for (const only of ["airpods_mode", "bindings", "clamshell_microphone"])
      expect([mac.includes(only), linux.includes(only)]).toEqual([true, false]);
    for (const only of ["typing_tool", "external_script_path"])
      expect([mac.includes(only), linux.includes(only)]).toEqual([false, true]);
    expect(ids({ laptop: false }).includes("clamshell_microphone")).toBe(false);
    expect(mac.filter((id) => id.startsWith("debug:"))).toEqual([]);
    expect(mac.includes("always_on_microphone")).toBe(false);
    expect(ids({ debug: true }).includes("always_on_microphone")).toBe(true);
    expect(mac.includes("profile_words")).toBe(false);
    expect(ids({ inProfile: true }).includes("profile_words")).toBe(true);
    const removesAll =
      "general:settings.general.shortcut.bindings.remove_all_collected_context.name";
    expect(mac.includes(removesAll)).toBe(false);
    expect(
      ids({ boundKeys: ["remove_all_collected_context"] }).includes(removesAll),
    ).toBe(true);
  });
});

describe("what is typed finds", () => {
  test("names also inside a word, with their place", () => {
    const hits = found("taste", "de");
    expect(hits).toContain("Haltetasten | Workflow");
    expect(hits).toContain("Starttasten | Workflow");
  });

  test("the example of the design", () => {
    expect(found("mikrofon", "de").slice(0, 4)).toEqual([
      "# Grundeinstellungen",
      "Mikrofon | Workflow › Aufnahme",
      "Mikrofonpegel anheben | Workflow › Aufnahme",
      "Clamshell-Mikrofon | Workflow › Aufnahme",
    ]);
  });

  test("a description only where a word of it begins so", () => {
    const hits = found("ton", "de");
    expect(hits).toContain("Ton, wenn alles fertig ist | Workflow › Einfügen");
    expect(hits.some((hit) => hit.startsWith("Chinesische Schrift"))).toBe(
      false,
    );
    expect(found("kanton", "de")).toContain(
      "Chinesische Schrift | Workflow › Erkennen",
    );
  });

  test("the English names in another language too", () => {
    expect(found("clipboard handling", "de")).toEqual([
      "# Grundeinstellungen",
      "Zwischenablage-Verhalten | Workflow › Einfügen",
    ]);
    expect(found("dock", "ja").length).toBeGreaterThan(1);
  });

  test("the name goes before the English name, that before a description", () => {
    const layer = groupsOf("overlay", "de")[0].hits.map(({ id }) => id);
    expect(layer.slice(0, 2)).toEqual(["overlay_style", "overlay_position"]);
    expect(layer.length).toBeGreaterThan(2);
  });

  test("every one of several words, in any order, whatever their case", () => {
    expect(found("VERHALTEN zwischen", "de")).toEqual([
      "# Grundeinstellungen",
      "Zwischenablage-Verhalten | Workflow › Einfügen",
      // Both words are in its description.
      "Einfügemethode | Workflow › Einfügen",
    ]);
    expect(found("zwischenablage drucker", "de")).toEqual([]);
  });

  test("a word where a script sets no space between words", () => {
    expect(found("麦克风", "zh").length).toBeGreaterThan(1);
  });

  test("nothing for white space, and no placeholder's name", () => {
    expect(found("  ", "de")).toEqual([]);
    expect(found("{{", "de")).toEqual([]);
    expect(found("{{min}}", "en")).toEqual([]);
  });

  test("what a button does where its group says less", () => {
    expect(found("reset all settings", "en")[1]).toBe(
      "Reset All Settings… | Storage",
    );
  });

  test("pages and profiles by their names", () => {
    expect(found("speicher", "de")).toContain("Speicher");
    expect(found("arbeit", "de")).toContain("Arbeit");
    expect(
      groupsOf("arbeit", "de")
        .flatMap(({ hits }) => hits)
        .find(({ title }) => title === "Arbeit")?.location,
    ).toEqual({ kind: "profile", profileId: "work", page: "profile" });
  });

  test("the debug page in debug mode alone", () => {
    expect(found("debug", "en", GENERAL)).not.toContain("Debug");
    expect(found("debug", "en", GENERAL, { debug: true })).toContain("Debug");
  });
});

describe("where a hit leads", () => {
  test("to the profile whose page shows, else to the defaults, the app's below", () => {
    const inDefaults = groupsOf("mikrofon", "de");
    const inWork = groupsOf("mikrofon", "de", WORK);
    expect(inDefaults[0].heading).toBe("Grundeinstellungen");
    expect(inWork[0].heading).toBe("Profileinstellungen › Arbeit");
    expect(locationKey(inDefaults[0].hits[0].location)).toBe(
      "defaults/workflow",
    );
    expect(locationKey(inWork[0].hits[0].location)).toBe(
      "profile/work/workflow",
    );
    // Each setting once.
    const ids = inWork.flatMap(({ hits }) => hits.map(({ id }) => id));
    expect(new Set(ids).size).toBe(ids.length);
  });

  test("the app's settings stand below in both", () => {
    for (const at of [GENERAL, WORK]) {
      const headings = groupsOf("a", "de", at).map(({ id }) => id);
      expect(headings.slice(1)).toEqual(["profiles", "application", "about"]);
    }
  });

  test("every hit leads to a page the tree has", () => {
    const ctx = navContext({ debug_mode: true });
    const pages = [
      ...defaultsPages(ctx).map((page) => `defaults/${page}`),
      ...applicationPages(ctx).map((page) => `application/${page}`),
      "profiles",
      "about",
    ];
    const led = groupsOf("e", "en", GENERAL, { debug: true })
      .flatMap(({ hits }) => hits)
      .filter(({ id }) => !id.startsWith("profile:"))
      .map(({ location }) => locationKey(location));
    expect(led.filter((key) => !pages.includes(key))).toEqual([]);
  });
});

test("a title marks what was found, also inside a word and in another case", () => {
  expect(markedTitle("Haltetasten", "TASTE")).toEqual([
    { text: "Halte", found: false },
    { text: "taste", found: true },
    { text: "n", found: false },
  ]);
  expect(markedTitle("Mikrofon", "clipboard")).toEqual([
    { text: "Mikrofon", found: false },
  ]);
});
