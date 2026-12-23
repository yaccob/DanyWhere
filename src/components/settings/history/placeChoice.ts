// DanyWhere: the apps and windows chosen from the lists of History's search
// fields "App" and "Window title or file" (user, 2026-12-23). The lists hold
// what History's entries were made in (`history_places.rs`), the one used
// last first; a value chosen is exactly that app or that window.
import type { ChosenApp, ChosenWindow } from "@/bindings";
import type { AppChoice, SearchFields, WindowChoice } from "./historySearch";

/** What tells an app from every other one. */
export const appId = (app: ChosenApp): string =>
  app.kind === "id" ? `id:${app.id}` : `name:${app.name}`;

/** What tells a window or a file from every other one. */
export const windowId = (window: ChosenWindow): string =>
  window.kind === "file"
    ? `file:${window.name}`
    : JSON.stringify([window.app && appId(window.app), window.title]);

/** The title of a window or the name of a file, as the list and the marks
 * show it. */
export const windowName = (window: ChosenWindow): string =>
  window.kind === "file" ? window.name : window.title;

/** `fields` with these apps chosen. A window stays chosen only while its
 * app is: one of an app taken away goes with it, and once an app is chosen
 * only its own windows can be. */
const withApps = (fields: SearchFields, apps: AppChoice[]): SearchFields => {
  const chosen = new Set(apps.map(({ app }) => appId(app)));
  return {
    ...fields,
    apps,
    windows: fields.windows.filter(
      ({ window }) =>
        window.kind === "window" &&
        window.app !== null &&
        chosen.has(appId(window.app)),
    ),
  };
};

const toggled = <T>(list: T[], value: T, idOf: (value: T) => string): T[] => {
  const id = idOf(value);
  const rest = list.filter((old) => idOf(old) !== id);
  return rest.length < list.length ? rest : [...list, value];
};

/** Chooses the app, or takes it away where it is chosen. */
export const toggleApp = (
  fields: SearchFields,
  { app, name }: AppChoice,
): SearchFields =>
  withApps(
    fields,
    toggled(fields.apps, { app, name }, (choice) => appId(choice.app)),
  );

/** Chooses the window or file, or takes it away where it is chosen. */
export const toggleWindow = (
  fields: SearchFields,
  { window, app_name }: WindowChoice,
): SearchFields => ({
  ...fields,
  windows: toggled(fields.windows, { window, app_name }, (choice) =>
    windowId(choice.window),
  ),
});

/** Takes the app chosen last away. */
export const withoutLastApp = (fields: SearchFields): SearchFields =>
  fields.apps.length === 0
    ? fields
    : withApps(fields, fields.apps.slice(0, -1));

/** Takes the window or file chosen last away. */
export const withoutLastWindow = (fields: SearchFields): SearchFields =>
  fields.windows.length === 0
    ? fields
    : { ...fields, windows: fields.windows.slice(0, -1) };

/** The ids of the apps that share their name with another one of `apps`,
 * which the list and the marks show behind it, so the two can be told apart. */
export const idsToTell = (apps: readonly AppChoice[]): Map<string, string> => {
  const names = new Map<string, number>();
  for (const { name } of apps) names.set(name, (names.get(name) ?? 0) + 1);
  const ids = new Map<string, string>();
  for (const { app, name } of apps) {
    if (app.kind === "id" && app.id !== name && (names.get(name) ?? 0) > 1) {
      ids.set(appId(app), app.id);
    }
  }
  return ids;
};
