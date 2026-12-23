// DanyWhere: context from earlier dictations in the same window
// (`dictation_context.rs`). Helpers for the settings and History.
import type {
  AutomationApp,
  DictationContextSettings,
  EntryWindowContext,
} from "@/bindings";

/** The settings with every field filled in, as the backend defaults them. */
export type ContextSettings = Required<DictationContextSettings>;

export const DEFAULT_CONTEXT_SETTINGS: ContextSettings = {
  age_limit_minutes: 60,
  max_entries: 5,
  char_budget: 4000,
  excluded_apps: [],
  scope: "window",
};

/** Limits the backend accepts (`dictation_context.rs`). */
export const LIMITS = {
  age_limit_minutes: { min: 1, max: 24 * 60 },
  max_entries: { min: 1, max: 20 },
  char_budget: { min: 200, max: 20000 },
} as const;

/** The stored settings, with defaults for what an older store lacks. */
export const filled = (
  settings: DictationContextSettings | null | undefined,
): ContextSettings => ({
  ...DEFAULT_CONTEXT_SETTINGS,
  ...Object.fromEntries(
    Object.entries(settings ?? {}).filter(([, value]) => value !== undefined),
  ),
});

/** A whole number typed into a limit field, or null when it isn't one or
 * lies outside `range`. */
export const parseLimit = (
  draft: string,
  range: { min: number; max: number },
): number | null => {
  const trimmed = draft.trim();
  if (!/^\d+$/.test(trimmed)) return null;
  const value = Number(trimmed);
  return value >= range.min && value <= range.max ? value : null;
};

/** The exclusion list as typed: one app per line, blank lines dropped. */
export const parseExcludedApps = (text: string): string[] =>
  text
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line.length > 0);

/** Where an entry was dictated, of all it keeps about its window. */
type Place = Pick<
  EntryWindowContext,
  "window_app_id" | "window_app_name" | "window_title"
>;

/** The two parts of the window an entry was dictated in, as History shows
 * and searches them, each null when the entry has none: the app by its name,
 * or else its id, and the window's title (the backend's `window_parts`). */
export const windowParts = (
  context: Place | null | undefined,
): { app: string | null; title: string | null } => ({
  app: context?.window_app_name?.trim() || context?.window_app_id || null,
  title: context?.window_title?.trim() || null,
});

/** The window an entry was dictated in, as History shows it, or null:
 * "App – Title", or only the app when its window had no title of its own
 * (Signal and WhatsApp call every window just "Signal" and "WhatsApp"). The
 * dash is History's alone: no search and no filter looks at it. */
export const windowLabel = (
  context: Place | null | undefined,
): string | null => {
  const { app, title } = windowParts(context);
  if (app && title) return `${app} – ${title}`;
  return app || title || null;
};

/** One app with all its windows, as History filters by it: what a profile
 * that takes "the same app" chooses its context by. */
export type AppFilter = { app_id: string; label: string };

/** The filter for the app an entry was dictated in, or null: the app goes
 * by its id, so an entry without one can't be filtered by. A window without
 * a title counts like any other. */
export const appFilterOf = (
  context: EntryWindowContext | null | undefined,
): AppFilter | null => {
  const appId = context?.window_app_id;
  const label = windowParts(context).app;
  if (!appId || !label) return null;
  return { app_id: appId, label };
};

/** One window, as History filters by it: the criterion context is chosen by. */
export type WindowFilter = { app_id: string; title: string; label: string };

/** The filter for the window an entry was dictated in, or null: only for
 * a window with a title, since that is what context goes by. */
export const windowFilterOf = (
  context: EntryWindowContext | null | undefined,
): WindowFilter | null => {
  const label = windowLabel(context);
  const appId = context?.window_app_id;
  const title = context?.window_title;
  if (!label || !appId || !title) return null;
  return { app_id: appId, title, label };
};

/** Whether an entry was dictated in the filtered window. */
export const inWindow = (
  context: EntryWindowContext | null | undefined,
  filter: WindowFilter,
): boolean =>
  !!context &&
  context.window_app_id === filter.app_id &&
  context.window_title === filter.title;

/** The first `count` words of `text`, with "…" when there is more. */
export const firstWords = (text: string, count: number): string => {
  const words = text
    .trim()
    .split(/\s+/)
    .filter((word) => word.length > 0);
  const shown = words.slice(0, count).join(" ");
  return words.length > count ? `${shown} …` : shown;
};

/** The apps that can tell their window title, as the settings list them:
 * the running ones, which can be allowed, and below them the installed ones
 * that aren't running. Keeps the backend's order within each group. */
export const titleAppGroups = (
  apps: AutomationApp[],
): { running: AutomationApp[]; notRunning: AutomationApp[] } => ({
  running: apps.filter((app) => app.running),
  notRunning: apps.filter((app) => !app.running),
});
