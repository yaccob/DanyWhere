/**
 * DanyWhere: the ways from the manual to a setting. The manual names a page
 * of the settings by its path in bold, "**Defaults › Post Process › Prompts**";
 * in the app, which has the settings beside it, such a path is a link to that
 * page, while on the manual's website it stays the text it is. The names are
 * the settings' own in the language of the page shown, so nothing in the
 * manual has to say where a path leads, and one the settings don't know (a
 * system's own settings) stays text (`manualSettingsLinks.test.ts` finds
 * every path of the manual).
 */
import { SETTINGS_LINK } from "./manual";
import {
  APPLICATION_PAGES,
  DEFAULTS_PAGES,
  areaLabelKey,
  locationKey,
  pageLabelKey,
  selectArea,
  type NavLocation,
} from "./navigation";

/** The settings' text for a key, in the language of the manual's page. */
type Text = (key: string) => string;

/** A name as it is compared: the manual writes "l’application" and may break
 * a line anywhere. */
const plain = (name: string): string =>
  name.replace(/’/g, "'").replace(/\s+/g, " ").trim();

/** The page of the settings that `path` names, whatever stands behind it
 * (a group, a setting); `null` for none. A profile's page leads to the
 * overview of the profiles, since the manual's profiles are examples. */
export const settingsPageOf = (path: string, t: Text): NavLocation | null => {
  const [area, page] = path.split("›").map(plain);
  if (page === undefined) return null;
  const is = (name: string, key: string) => plain(t(key)) === name;
  if (is(area, areaLabelKey("profiles"))) return selectArea("profiles");
  if (is(area, areaLabelKey("about"))) return selectArea("about");
  if (is(area, areaLabelKey("defaults"))) {
    const found = DEFAULTS_PAGES.find((p) => is(page, pageLabelKey(p)));
    return found ? { kind: "defaults", page: found } : null;
  }
  if (is(area, areaLabelKey("application"))) {
    const found = APPLICATION_PAGES.find((p) => is(page, pageLabelKey(p)));
    return found ? { kind: "application", page: found } : null;
  }
  return null;
};

/** Makes each path to a page of the settings in `doc`, a page of the manual,
 * a link to it. */
export const linkSettings = (doc: Document, t: Text): void => {
  for (const path of doc.querySelectorAll("strong")) {
    if (path.closest("a")) continue;
    const place = settingsPageOf(path.textContent ?? "", t);
    if (!place) continue;
    const link = doc.createElement("a");
    link.href = `${SETTINGS_LINK}${locationKey(place)}`;
    link.append(...path.childNodes);
    path.append(link);
  }
};
