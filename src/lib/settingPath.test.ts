/**
 * DanyWhere: standalone tests for the ways to a setting that the app's texts
 * write out themselves. Run with `bun src/lib/settingPath.test.ts`.
 */
import { strict as assert } from "node:assert";
import { readFileSync, readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { pageLabelKey } from "./navigation";

const LOCALES = fileURLToPath(new URL("../i18n/locales/", import.meta.url));

/** The texts that name a page of the settings, with its label's key. */
const NAMES_PAGE: [string, string][] = [
  ["onboarding.postProcessSetup.laterHint", pageLabelKey("postprocessing")],
  [
    "settings.postProcessing.setup.local.ownServerLater",
    pageLabelKey("postprocessing"),
  ],
  ["onboarding.insertDirectly.laterHint", pageLabelKey("accessibility")],
  ["settings.startKeys.notTaken.remedyLinux", pageLabelKey("accessibility")],
  ["settings.collectedContext.emptyWithoutKeys", pageLabelKey("general")],
];

const wrong: string[] = [];
for (const language of readdirSync(LOCALES).sort()) {
  const locale = JSON.parse(
    readFileSync(`${LOCALES}${language}/translation.json`, "utf8"),
  );
  const t = (key: string): string =>
    key.split(".").reduce((at, part) => at[part], locale);
  for (const [text, page] of NAMES_PAGE) {
    // The area before the page may be declined, the page stands as it is.
    if (!t(text).includes(t(page)))
      wrong.push(`${language} ${text}: “${t(page)}” isn't in “${t(text)}”`);
  }
}

assert.deepEqual(wrong, [], "a text names a page otherwise than the sidebar");
console.log("ok: the texts name the pages as the sidebar does");
