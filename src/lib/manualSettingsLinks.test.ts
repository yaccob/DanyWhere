// DanyWhere: which paths of the manual lead to a page of the settings
// (`bun src/lib/manualSettingsLinks.test.ts`): each one in its four languages
// that begins with a part of the settings, by the settings' own names, so a
// page renamed on one side only shows here.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { DEFAULTS_TABS } from "@/components/settings/workflow/defaultsTable";
import { settingsPageOf } from "./manualSettingsLinks";
import { locationKey } from "./navigation";
import { PROFILE_FIELDS, type ProfileFieldName } from "./profileFields";
import { settingPath, settingPathInDefaults } from "./settingPath";

let failed = 0;
const check = (name: string, body: () => void) => {
  try {
    body();
  } catch (error) {
    failed += 1;
    console.error(`FAIL ${name}\n  ${String(error)}`);
  }
};

const read = (path: string) =>
  readFileSync(fileURLToPath(new URL(path, import.meta.url)), "utf8");

/** The settings' text for a key in `language`. */
const textIn = (language: string) => {
  const locale = JSON.parse(
    read(`../i18n/locales/${language}/translation.json`),
  );
  return (key: string): string =>
    key.split(".").reduce((at, part) => at[part], locale);
};

const english = textIn("en");
const keyOf = (path: string, t = english) => {
  const place = settingsPageOf(path, t);
  return place && locationKey(place);
};

check("a path leads to its page, whatever stands behind it", () => {
  for (const [path, key] of [
    ["Defaults › Workflow", "defaults/workflow"],
    ["Defaults › Post Process › Prompts", "defaults/postprocessing"],
    ["App Settings › General › Show in Dock", "application/general"],
    ["App Settings › Accessibility", "application/accessibility"],
    ["About › Report a Problem…", "about"],
    // The manual's profiles are examples.
    ["Profile Settings › Terminal › Workflow", "profiles"],
    ["Defaults ›\n  Models", "defaults/models"],
  ]) {
    assert.equal(keyOf(path), key, path);
  }
});

check("anything else leads nowhere", () => {
  for (const path of [
    "",
    "›",
    "Defaults",
    "Workflow",
    "Defaults › Server",
    "App Settings › Models",
    "Settings › Keyboard › Shortcuts",
    "System Settings › Keyboard › Shortcuts",
    "Advanced › Word Lists",
    "Grundeinstellungen › Workflow",
  ]) {
    assert.equal(keyOf(path), null, path);
  }
});

const DOCS = "../../docs/manual/src/content/docs/";
const PATH = /\*\*([^*\n]*›[^*\n]*)\*\*/gu;

/** The chapters of the manual in `language`. */
const chaptersOf = (language: string): { chapter: string; text: string }[] => {
  const root = fileURLToPath(
    new URL(language === "en" ? DOCS : `${DOCS}${language}/`, import.meta.url),
  );
  return ["", "how-it-works/", "troubleshooting/"].flatMap((folder) =>
    readdirSync(root + folder)
      .filter((file) => file.endsWith(".mdx"))
      .sort()
      .map((file) => ({
        chapter: folder + file,
        text: readFileSync(root + folder + file, "utf8"),
      })),
  );
};

/** The paths of the manual in `language`, chapter by chapter. */
const pathsOf = (language: string): { chapter: string; path: string }[] =>
  chaptersOf(language).flatMap(({ chapter, text }) =>
    [...text.matchAll(PATH)].map(([, path]) => ({ chapter, path })),
  );

/** Those of other programs, and one that begins below the settings' parts. */
const ELSEWHERE = 4;

/** Where each path of the manual leads, chapter by chapter. */
const leads = (language: string) =>
  pathsOf(language).map(
    ({ chapter, path }) =>
      `${chapter}: ${keyOf(path, textIn(language)) ?? "elsewhere"}`,
  );

check("the English manual's paths lead to the settings", () => {
  const found = leads("en");
  assert.ok(found.length > 60, `${found.length} paths`);
  const elsewhere = pathsOf("en")
    .filter(({ path }) => keyOf(path) === null)
    .map(({ path }) => path);
  assert.equal(elsewhere.length, ELSEWHERE, elsewhere.join("\n"));
});

for (const language of ["de", "es", "fr"]) {
  check(`the ${language} manual's paths lead to the same pages`, () => {
    // Two sentences may name their paths in another order.
    assert.deepEqual(leads(language).sort(), leads("en").sort());
  });
}

/** The text of the manual's chapters in `language`, sentence by sentence. */
const sentencesOf = (language: string) =>
  chaptersOf(language).flatMap(({ chapter, text }) =>
    text.split(/\n|(?<=[.!?:])\s+/u).map((sentence) => ({ chapter, sentence })),
  );

for (const language of ["en", "de", "es", "fr"]) {
  check(
    `the ${language} manual names the tab a workflow's default is on`,
    () => {
      const t = textIn(language);
      const button = t("settings.workflow.bar.defaults");
      const tabs = DEFAULTS_TABS.map((tab) =>
        t(`settings.workflow.defaults.tabs.${tab}`),
      );
      // The name of each default with its tab, as the app names the way to it.
      const tabOf = new Map(
        (Object.keys(PROFILE_FIELDS) as ProfileFieldName[])
          .map((field) => settingPath(field, t).split(" › "))
          .filter((way) => way[1] === button)
          .map((way) => [way[3], way[2]]),
      );
      let named = 0;
      for (const { chapter, sentence } of sentencesOf(language)) {
        const bold = [...sentence.matchAll(/\*\*([^*\n]+)\*\*/gu)].map(
          ([, name]) => name,
        );
        if (!bold.includes(button)) continue;
        const here = bold.filter((name) => tabs.includes(name));
        for (const name of bold) {
          const tab = tabOf.get(name);
          // A tab may share its name with a value.
          if (tab === undefined || tabs.includes(name)) continue;
          named += 1;
          assert.ok(here.includes(tab), `${chapter}: ${name} is on ${tab}`);
        }
      }
      assert.ok(named >= 8, `${named} defaults named with their tab`);
    },
  );

  check(
    `the ${language} manual's paths to a workflow's default are the app's`,
    () => {
      const t = textIn(language);
      const ways = new Map(
        (Object.keys(PROFILE_FIELDS) as ProfileFieldName[])
          // The mode stands behind a button of its own, not in the defaults.
          .filter(
            (field) =>
              PROFILE_FIELDS[field].page === "workflow" &&
              field !== "post_process_mode",
          )
          .map((field) => [
            t(PROFILE_FIELDS[field].label),
            settingPathInDefaults(field, t),
          ]),
      );
      for (const { chapter, path } of pathsOf(language)) {
        const names = path.split(" › ");
        const way = ways.get(names[names.length - 1]);
        // A path of an area and a page names the page.
        if (names.length > 2 && way) assert.equal(path, way, chapter);
      }
    },
  );
}

if (failed > 0) {
  console.error(`${failed} failed`);
  process.exit(1);
}
console.log("ok");
