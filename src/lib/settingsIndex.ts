/**
 * DanyWhere: what the search in the settings finds (`settingsSearch.ts`):
 * every setting with its name, its description and the page it is on, by the
 * keys of the texts the pages themselves show. The profiles' values come from
 * `profileFields.ts` and the workflow's defaults from `defaultsTable.ts`, so
 * one added there is found without another line here; the settings of the app
 * are listed here, and `settingsIndex.test.tsx` renders every page and names
 * each row that is missing. What a person entered themselves (words, prompts,
 * keys) is never looked through. Pure: no window, no settings.
 */
import {
  DEFAULTS_ROWS,
  defaultsRowOf,
  isFieldHiddenOn,
  type DefaultsTab,
} from "@/components/settings/workflow/defaultsTable";
import { APP_BINDINGS, LISTED_WITH_KEYS_ONLY } from "./appKeys";
import {
  DEFAULTS_PAGES,
  type ApplicationPage,
  type DefaultsPage,
} from "./navigation";
import { PROFILE_FIELDS, type ProfileFieldName } from "./profileFields";
import type { OSType } from "./utils/keyboard";

/** What decides whether a setting is there at all. */
export interface IndexFacts {
  os: OSType;
  /** A Mac with a lid. */
  laptop: boolean;
  debug: boolean;
  /** The mode without Accessibility (macOS). */
  withoutAccessibility: boolean;
  /** A page of a profile is shown, so its values are searched. */
  inProfile: boolean;
  hasProfiles: boolean;
  /** The shortcuts of the whole app that have a combination. */
  boundKeys: readonly string[];
}

/** Where a setting is: a page of the defaults and of each profile, one of
 * the app's, the overview of the profiles, or About. */
export type EntryPlace =
  | { area: "layer"; page: DefaultsPage }
  | { area: "application"; page: ApplicationPage }
  | { area: "profiles" }
  | { area: "about" };

export interface SettingEntry {
  id: string;
  at: EntryPlace;
  /** The key of its name. */
  name: string;
  /** The key of what explains it. */
  description?: string;
  /** The keys of the titles its page may show it under, the best first: the
   * next one where a row isn't there now, such as an address only one
   * provider has. Its name where missing. */
  rows?: readonly string[];
  /** The tab of the workflow's defaults it is on. */
  tab?: DefaultsTab;
  /** The profile's value it sets, for what is folded over it. */
  field?: string;
  shown?: (facts: IndexFacts) => boolean;
}

const API = "settings.postProcessing.api";
const CONTEXT = "settings.postProcessing.context";
const LISTS = "settings.advanced.wordLists";
const DEFAULTS = "settings.workflow.defaults";
const SERVER = "settings.advanced.danywhereServer";
const ON_SERVER = "settings.advanced.serverPostProcessing";
const CANCEL = "settings.general.shortcut.bindings.cancel";
const WORKFLOW_PAGE = ["settings.workflow.title"];

const inDebug = ({ debug }: IndexFacts) => debug;
const onMac = ({ os }: IndexFacts) => os === "macos";
const notOnLinux = ({ os }: IndexFacts) => os !== "linux";
const withoutAccessibility = (facts: IndexFacts) => facts.withoutAccessibility;

/** "….title" and "….label" are explained by "….description". */
const describedBy = (name: string): string | undefined =>
  /\.(title|label)$/.test(name)
    ? name.replace(/\.(title|label)$/, ".description")
    : undefined;

/** What the search needs of a profile's value beyond `PROFILE_FIELDS`. */
const LAYER: Partial<Record<ProfileFieldName, Partial<SettingEntry>>> = {
  bindings: {
    name: `${CANCEL}.name`,
    description: `${CANCEL}.description`,
    shown: notOnLinux,
  },
  start_keys: { rows: WORKFLOW_PAGE },
  hold_keys: { rows: WORKFLOW_PAGE, description: undefined },
  instruction_keys: { rows: WORKFLOW_PAGE },
  end_keys: { rows: WORKFLOW_PAGE, description: undefined },
  selected_model: { rows: ["settings.models.title"] },
  post_process_mode: { rows: ["settings.postProcessing.sections.when"] },
  post_process_providers: {
    rows: [
      `${API}.baseUrl.title`,
      `${API}.apiFormat.title`,
      `${API}.provider.title`,
    ],
    description: `${API}.baseUrl.description`,
  },
  post_process_api_keys: {
    rows: [`${API}.apiKey.title`, `${API}.provider.title`],
  },
  post_process_models: {
    rows: [`${API}.model.title`, `${API}.provider.title`],
    description: `${API}.model.descriptionDefault`,
  },
  post_process_efforts: {
    rows: [`${API}.effort.title`, `${API}.provider.title`],
  },
  post_process_prompt_order: {
    name: "settings.postProcessing.prompts.library.title",
    description: "settings.postProcessing.prompts.library.description",
  },
  context_age_limit_minutes: { description: `${CONTEXT}.ageLimitDescription` },
  context_max_entries: { description: `${CONTEXT}.maxEntriesDescription` },
  context_char_budget: { description: `${CONTEXT}.charBudgetDescription` },
  context_excluded_apps: {
    description: `${CONTEXT}.excludedAppsDescription`,
  },
  post_process_timeout_secs: {
    description: "settings.advanced.llmTimeouts.postProcessDescription",
  },
  custom_words: { description: "settings.advanced.customWords.description" },
  profile_words: {
    description: `${LISTS}.profileDescription`,
    shown: ({ inProfile }) => inProfile,
  },
  active_word_list_id: { description: `${DEFAULTS}.hints.activeWordList` },
  word_lists: { description: `${LISTS}.description` },
  word_list_llm_check: {
    rows: [`${LISTS}.llmCheckTitle`, `${LISTS}.groupTitle`],
  },
  always_on_microphone: { shown: inDebug },
};

const layerEntries = (): SettingEntry[] => {
  const values = Object.entries(PROFILE_FIELDS).map(
    ([field, { page, label }]): SettingEntry => {
      const own = LAYER[field as ProfileFieldName] ?? {};
      return {
        id: field,
        field,
        at: { area: "layer", page },
        name: label,
        description: describedBy(label),
        ...(page === "workflow" ? { tab: defaultsRowOf(field)?.tab } : {}),
        ...own,
        shown: (facts) =>
          !isFieldHiddenOn(field, facts.os, facts.laptop) &&
          (own.shown?.(facts) ?? true),
      };
    },
  );
  const ofWorkflow = DEFAULTS_ROWS.filter((row) => row.workflow).map(
    (row): SettingEntry => ({
      id: `workflow_${row.field}`,
      field: row.field,
      at: { area: "layer", page: "workflow" },
      name: `${DEFAULTS}.labels.${row.ownLabel}`,
      description: `${DEFAULTS}.hints.${row.hint}`,
      tab: row.tab,
    }),
  );
  const others: SettingEntry[] = [
    {
      id: "context_window_titles",
      field: "context_excluded_apps",
      at: { area: "layer", page: "postprocessing" },
      name: `${CONTEXT}.windowTitles`,
      rows: [`${CONTEXT}.windowTitles`, `${CONTEXT}.title`],
      description: `${CONTEXT}.windowTitlesAvailable`,
    },
    {
      id: "context",
      at: { area: "layer", page: "postprocessing" },
      name: `${CONTEXT}.title`,
      description: `${CONTEXT}.privacy`,
    },
    {
      id: "pieces",
      at: { area: "layer", page: "postprocessing" },
      name: "settings.collectedContext.title",
      description: "settings.collectedContext.description",
    },
  ];
  const all = [...values, ...ofWorkflow, ...others];
  return DEFAULTS_PAGES.flatMap((page) =>
    all.filter(({ at }) => at.area === "layer" && at.page === page),
  );
};

/** A setting of the app whose name and description are `….title` (or
 * `….label`) and `….description`. */
const app = (
  page: ApplicationPage,
  name: string,
  more: Partial<SettingEntry> = {},
): SettingEntry => ({
  id: `${page}:${name}`,
  at: { area: "application", page },
  name,
  description: describedBy(name),
  ...more,
});

const DEBUG_ROWS = [
  "settings.debug.logLevel.title",
  "settings.debug.whatsNewPreview.title",
  "settings.debug.themeFile.title",
  "settings.debug.soundFile.title",
  "settings.debug.onboardingPreview.title",
  "settings.debug.onboardingRun.title",
  "settings.debug.modelMigration.title",
  "settings.debug.pasteDelay.title",
  "settings.debug.pasteDelayAfter.title",
  "settings.debug.recordingBuffer.title",
  "settings.debug.liveLogs.title",
  "settings.advanced.lazyStreamClose.label",
];

const APP_ENTRIES: readonly SettingEntry[] = [
  app("general", "settings.advanced.autostart.label"),
  app("general", "settings.advanced.startHidden.label"),
  app("general", "settings.advanced.startPage.label"),
  app("general", "settings.advanced.showTrayIcon.label", {
    shown: ({ os }) => os !== "macos",
  }),
  app("general", "settings.advanced.showTrayIcon.labelMac", {
    description: "settings.advanced.showTrayIcon.descriptionMac",
    shown: onMac,
  }),
  app("general", "settings.advanced.showInDock.label", { shown: onMac }),
  app("general", "appLanguage.title"),
  app("general", "theme.title"),
  app("general", "settings.advanced.windowSize.label"),
  ...APP_BINDINGS.map((id) =>
    app("general", `settings.general.shortcut.bindings.${id}.name`, {
      description: `settings.general.shortcut.bindings.${id}.description`,
      shown: ({ boundKeys }) =>
        !LISTED_WITH_KEYS_ONLY.includes(id) || boundKeys.includes(id),
    }),
  ),

  app("server", `${SERVER}.use.label`),
  app("server", `${SERVER}.kind.label`, { description: undefined }),
  app("server", `${SERVER}.address`),
  // One kind of server has a sign-in in its place.
  app("server", `${SERVER}.accessKey`, {
    rows: [`${SERVER}.accessKey`, `${SERVER}.address`],
  }),
  app("server", `${ON_SERVER}.title`),
  app("server", `${ON_SERVER}.who.label`, { description: undefined }),
  app("server", `${ON_SERVER}.fallback.label`, { description: undefined }),

  app("updates", "updates.settings.checks.label"),
  app("updates", "settings.about.whatsNewUpdates.label"),

  app("storage", "settings.debug.recordingStorage.title"),
  // How long entries stay is set in History's own window; the group leads there.
  app("storage", "settings.advanced.groups.history", {
    description: "settings.storage.historyLink",
  }),
  app("storage", "settings.advanced.modelUnload.title"),
  app("storage", "settings.storage.speechModels", {
    rows: ["settings.storage.speechModels", "sidebar.models"],
  }),
  app("storage", "settings.about.appDataDirectory.title"),
  app("storage", "settings.debug.logDirectory.title"),
  app("storage", "settings.storage.reset.button", {
    description: "settings.storage.reset.description",
    rows: ["settings.storage.reset.title"],
  }),

  app("accessibility", "settings.debug.keyboardImplementation.title"),
  app("accessibility", "settings.debug.forwardTypedKeys.title"),
  app("accessibility", "settings.general.dictationKeyInserts.label", {
    shown: withoutAccessibility,
  }),
  app("accessibility", "settings.general.dictationServiceWhenIdle.title", {
    rows: [
      "settings.general.dictationServiceWhenIdle.title",
      "settings.general.dictationKeyInserts.label",
    ],
    shown: withoutAccessibility,
  }),
  // A build may lack it.
  app("accessibility", "settings.inputMethod.title", {
    rows: [
      "settings.inputMethod.title",
      "onboarding.permissions.accessibility.name",
    ],
    shown: onMac,
  }),

  ...DEBUG_ROWS.map((name) => app("debug", name, { shown: inDebug })),
  app("debug", "settings.debug.keyboardDiagnostic.title", {
    shown: (facts) => facts.debug && onMac(facts),
  }),
  app("debug", "settings.debug.reliablePaste.title", {
    shown: (facts) => facts.debug && facts.os !== "linux",
  }),
  app("debug", "settings.advanced.llmTimeouts.modelListTitle", {
    description: "settings.advanced.llmTimeouts.modelListDescription",
    shown: inDebug,
  }),
  app("debug", "settings.advanced.acceleration.transcribe.title", {
    shown: inDebug,
  }),
];

const ABOUT_ENTRIES: readonly SettingEntry[] = [
  "settings.about.version.title",
  "settings.about.supportDevelopment.title",
  "settings.about.sourceCode.title",
  "settings.about.problemReport.title",
  "settings.about.licenses.title",
  "settings.about.basedOn.title",
  "settings.about.acknowledgments.ggml.title",
].map((name) => ({
  id: `about:${name}`,
  at: { area: "about" },
  name,
  description: describedBy(name),
}));

/** Every setting, in the order of the sidebar's tree and of its pages. */
export const SETTINGS_INDEX: readonly SettingEntry[] = [
  ...layerEntries(),
  {
    id: "profiles:autoByApp",
    at: { area: "profiles" },
    name: "settings.profiles.autoByApp.label",
    description: "settings.profiles.autoByApp.description",
    shown: ({ hasProfiles }) => hasProfiles,
  },
  ...APP_ENTRIES,
  ...ABOUT_ENTRIES,
];

/** The setting of a profile's value. */
export const entryOfValue = (field: string): SettingEntry | undefined =>
  SETTINGS_INDEX.find(({ id }) => id === field);

/** The setting of a profile's value as the page "Workflow" has it: its
 * defaults show values too whose own page is another one, such as how many
 * dictations go along as context, and some under another name. */
export const entryInWorkflow = (field: string): SettingEntry | undefined => {
  const entry = entryOfValue(field);
  const row = defaultsRowOf(field);
  if (!entry || !row) return entry;
  return {
    ...entry,
    at: { area: "layer", page: "workflow" },
    tab: row.tab,
    rows: [row.ownLabel ? `${DEFAULTS}.labels.${row.ownLabel}` : entry.name],
  };
};

/** The keys of the titles a row of `entry` may have. */
export const rowsOf = (entry: SettingEntry): readonly string[] =>
  entry.rows ?? [entry.name];

/** The settings that are there with `facts`. */
export const entriesFor = (facts: IndexFacts): SettingEntry[] =>
  SETTINGS_INDEX.filter((entry) => entry.shown?.(facts) ?? true);
