// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/lib/navigation.test.ts
//
// DanyWhere: the sidebar as a tree of three areas (qa 2026-11-19_1711 P3, P6,
// P11): which pages each area has, what a click shows, what the window shows
// once a page or a profile is gone, and the rows of the tree.
import assert from "node:assert/strict";
import {
  AFTER_SETUP_LOCATION,
  APPLICATION_PAGES,
  DEFAULTS_PAGES,
  PROFILE_PAGES,
  START_LOCATION,
  applicationPages,
  areaLabelKey,
  defaultsPages,
  edgeToEdge,
  fillsWindow,
  locationKey,
  locationOfKey,
  navContext,
  navPath,
  navTree,
  showsPath,
  pageLabelKey,
  profilePages,
  resolveLocation,
  sameLocation,
  scopePage,
  selectArea,
  selectProfile,
  startLocation,
  type NavContext,
  type NavItem,
  type NavLocation,
} from "./navigation";

// Every check runs, so a run reports how many fail, not just the first.
let total = 0;
const failures: string[] = [];
const check = (name: string, body: () => void) => {
  total += 1;
  try {
    body();
  } catch (error) {
    failures.push(`${name}: ${(error as Error).message.split("\n")[0]}`);
  }
};

// DanyWhere: whether a scope may post-process is its mode, which isn't
// "never" (qa 2026-11-26_1810, "Schnittstelle Phase 2").
const settings = {
  profiles: [
    { id: "default", values: { post_process_mode: "with_instruction_key" } },
    { id: "work", values: { post_process_mode: "always" } },
    { id: "private", values: { post_process_mode: "never" } },
  ],
  post_process_mode: "with_instruction_key",
  debug_mode: false,
} as const;
const ctx: NavContext = navContext(settings);
// The settings carry the post-processing mode as the app's do; since V4 the
// tree doesn't read it (`NavSettings` has no such field), so these are
// variables, which TypeScript lets carry more than the parameter names.
const neverSettings = { ...settings, post_process_mode: "never" } as const;
const noPostProcess = navContext(neverSettings);
const debug = navContext({ ...settings, debug_mode: true });
const noProfiles = navContext({ ...settings, profiles: [] });

// --- The context, read from the settings ---------------------------------
check("the profile settings show once there are profiles", () =>
  assert.equal(ctx.profilesEnabled, true),
);
// Without any profile the area still shows: a new one is made in its
// overview, and the defaults are no profile (P1).
check("no profile yet, the profile settings still show", () =>
  assert.equal(noProfiles.profilesEnabled, true),
);
check("missing settings: no profile settings", () =>
  assert.equal(navContext(null).profilesEnabled, false),
);
// "Default" becomes the defaults (P1): it is the area "Defaults" itself, not
// a profile under the profile settings.
check("the tree lists the profiles without the defaults' one", () =>
  assert.deepEqual(
    ctx.profiles.map((profile) => profile.id),
    ["work", "private"],
  ),
);
check("debug mode comes from the settings", () => {
  assert.equal(ctx.debugMode, false);
  assert.equal(debug.debugMode, true);
});
// DanyWhere (sidecar qa 2026-12-02_2350, V4): Post Process is always listed,
// whatever the mode, since the mode itself is set at its top; the defaults'
// value and the one in use make no difference.
const defaultsOffSettings = {
  ...settings,
  post_process_mode: "always",
  default_values: { post_process_mode: "never" },
} as const;
const defaultsOff = navContext(defaultsOffSettings);
check("defaults that never post-process still list Post Process", () =>
  assert.ok(defaultsPages(defaultsOff).includes("postprocessing")),
);

// --- Which pages each area has --------------------------------------------
check("the defaults have their five pages, in order", () =>
  assert.deepEqual(defaultsPages(ctx), [
    "general",
    "workflow",
    "models",
    "postprocessing",
    "advanced",
  ]),
);
check("the defaults list Post Process also while it is Never", () =>
  assert.deepEqual(defaultsPages(noPostProcess), [
    "general",
    "workflow",
    "models",
    "postprocessing",
    "advanced",
  ]),
);
check("a profile has the page Profile, then the defaults' pages", () =>
  assert.deepEqual(profilePages(ctx.profiles[0]), [
    "profile",
    "general",
    "workflow",
    "models",
    "postprocessing",
    "advanced",
  ]),
);
check("a profile that never post-processes lists Post Process too", () =>
  assert.deepEqual(profilePages(ctx.profiles[1]), [
    "profile",
    "general",
    "workflow",
    "models",
    "postprocessing",
    "advanced",
  ]),
);
// DanyWhere: Server is the application's second page, right after General
// (sidecar qa 2026-12-08_1220), for everyone and without debug mode.
check("the application settings have their pages without debug mode", () =>
  assert.deepEqual(applicationPages(ctx), [
    "general",
    "server",
    "updates",
    "storage",
    "accessibility",
  ]),
);
check("debug mode adds Debug to the application settings", () =>
  assert.deepEqual(applicationPages(debug), [
    "general",
    "server",
    "updates",
    "storage",
    "accessibility",
    "debug",
  ]),
);
check("Server stays without debug mode and has a key of its own", () => {
  const server: NavLocation = { kind: "application", page: "server" };
  assert.deepEqual(resolveLocation(server, ctx), server);
  assert.equal(locationKey(server), "application/server");
});
check("the page lists name every page there is", () => {
  assert.deepEqual([...DEFAULTS_PAGES], defaultsPages(ctx));
  assert.deepEqual(
    [...PROFILE_PAGES],
    ["profile", "general", "workflow", "models", "postprocessing", "advanced"],
  );
  assert.deepEqual([...APPLICATION_PAGES], applicationPages(debug));
});

// --- Labels ---------------------------------------------------------------
check("pages of the defaults reuse today's sidebar labels", () => {
  assert.equal(pageLabelKey("general"), "sidebar.general");
  assert.equal(pageLabelKey("models"), "sidebar.models");
  assert.equal(pageLabelKey("postprocessing"), "sidebar.postProcessing");
  assert.equal(pageLabelKey("advanced"), "sidebar.advanced");
});
check("a profile's pages read like the defaults', plus Profile", () => {
  assert.equal(pageLabelKey("profile"), "sidebar.profile");
  assert.equal(pageLabelKey("models"), "sidebar.models");
});
check("the application pages have their labels", () => {
  assert.equal(pageLabelKey("general"), "sidebar.general");
  assert.equal(pageLabelKey("server"), "sidebar.server");
  assert.equal(pageLabelKey("updates"), "sidebar.updates");
  assert.equal(pageLabelKey("storage"), "sidebar.storage");
  assert.equal(
    pageLabelKey("accessibility"),
    "onboarding.permissions.accessibility.name",
  );
  assert.equal(pageLabelKey("debug"), "sidebar.debug");
});
check("the areas have their labels", () => {
  assert.equal(areaLabelKey("defaults"), "sidebar.areas.defaults");
  assert.equal(areaLabelKey("profiles"), "sidebar.areas.profiles");
  assert.equal(areaLabelKey("application"), "sidebar.areas.application");
  assert.equal(areaLabelKey("settings"), "sidebar.areas.settings");
  assert.equal(areaLabelKey("history"), "sidebar.history");
  assert.equal(areaLabelKey("manual"), "sidebar.manual");
  assert.equal(areaLabelKey("about"), "sidebar.about");
});

// --- Keys -----------------------------------------------------------------
const everyLocation: NavLocation[] = [
  ...DEFAULTS_PAGES.map((page) => ({ kind: "defaults" as const, page })),
  { kind: "profiles" },
  ...PROFILE_PAGES.map((page) => ({
    kind: "profile" as const,
    profileId: "work",
    page,
  })),
  ...PROFILE_PAGES.map((page) => ({
    kind: "profile" as const,
    profileId: "private",
    page,
  })),
  ...APPLICATION_PAGES.map((page) => ({ kind: "application" as const, page })),
  { kind: "history" },
  { kind: "manual" },
  { kind: "about" },
];
check("every place has a key of its own", () => {
  const keys = everyLocation.map(locationKey);
  assert.equal(new Set(keys).size, keys.length, keys.join(" "));
  assert.ok(
    keys.every((key) => key.length > 0),
    "a key is empty",
  );
});
check("General of the defaults and of the application differ", () =>
  assert.equal(
    sameLocation(
      { kind: "defaults", page: "general" },
      { kind: "application", page: "general" },
    ),
    false,
  ),
);
check("the same place is the same", () =>
  assert.equal(
    sameLocation(
      { kind: "profile", profileId: "work", page: "models" },
      { kind: "profile", profileId: "work", page: "models" },
    ),
    true,
  ),
);

// --- What a click shows ---------------------------------------------------
check("the window opens on History", () =>
  assert.deepEqual(START_LOCATION, { kind: "history" }),
);
check("the first setup still ends on the defaults' General", () =>
  assert.deepEqual(AFTER_SETUP_LOCATION, { kind: "defaults", page: "general" }),
);
check("a click on Settings shows the first page of the settings", () =>
  assert.deepEqual(selectArea("settings"), selectArea("defaults")),
);
check("a click on Defaults shows its first page", () =>
  assert.deepEqual(selectArea("defaults"), {
    kind: "defaults",
    page: "general",
  }),
);
check("a click on Profile settings shows the overview of all profiles", () =>
  assert.deepEqual(selectArea("profiles"), { kind: "profiles" }),
);
check("a click on Application settings shows its first page", () =>
  assert.deepEqual(selectArea("application"), {
    kind: "application",
    page: "general",
  }),
);
check("a click on History or About shows it", () => {
  assert.deepEqual(selectArea("history"), { kind: "history" });
  assert.deepEqual(selectArea("about"), { kind: "about" });
});
check("a click on Manual shows the manual's home page", () =>
  assert.deepEqual(selectArea("manual"), { kind: "manual" }),
);
check("a chapter of the manual is the same place as its home page", () =>
  assert.equal(
    sameLocation(
      { kind: "manual" },
      { kind: "manual", page: "how-it-works/start-and-end-shortcuts/" },
    ),
    true,
  ),
);
check("the manual stays when the settings change", () => {
  const chapter: NavLocation = {
    kind: "manual",
    page: "how-it-works/start-and-end-shortcuts/",
  };
  assert.deepEqual(resolveLocation(chapter, ctx), chapter);
});
check("a click on a profile from elsewhere opens its page Profile", () =>
  assert.deepEqual(
    selectProfile("work", { kind: "defaults", page: "models" }, ctx),
    { kind: "profile", profileId: "work", page: "profile" },
  ),
);
check("from one profile to another, the page stays", () =>
  assert.deepEqual(
    selectProfile(
      "work",
      { kind: "profile", profileId: "private", page: "models" },
      ctx,
    ),
    { kind: "profile", profileId: "work", page: "models" },
  ),
);
check("Post Process stays for a profile that never post-processes", () =>
  assert.deepEqual(
    selectProfile(
      "private",
      { kind: "profile", profileId: "work", page: "postprocessing" },
      ctx,
    ),
    { kind: "profile", profileId: "private", page: "postprocessing" },
  ),
);

// --- What the window shows once something is gone --------------------------
check("an existing place stays", () => {
  for (const location of everyLocation.filter(
    (l) => !(l.kind === "application" && l.page === "debug"),
  )) {
    assert.deepEqual(resolveLocation(location, ctx), location);
  }
});
check("a removed profile shows the overview of all profiles", () =>
  assert.deepEqual(
    resolveLocation(
      { kind: "profile", profileId: "gone", page: "models" },
      ctx,
    ),
    { kind: "profiles" },
  ),
);
check("the defaults' profile has no pages of its own: overview", () =>
  assert.deepEqual(
    resolveLocation(
      { kind: "profile", profileId: "default", page: "general" },
      ctx,
    ),
    { kind: "profiles" },
  ),
);
check("a profile's Post Process stays while it never post-processes", () =>
  assert.deepEqual(
    resolveLocation(
      { kind: "profile", profileId: "private", page: "postprocessing" },
      ctx,
    ),
    { kind: "profile", profileId: "private", page: "postprocessing" },
  ),
);
check("the defaults' Post Process stays while they never post-process", () =>
  assert.deepEqual(
    resolveLocation(
      { kind: "defaults", page: "postprocessing" },
      noPostProcess,
    ),
    { kind: "defaults", page: "postprocessing" },
  ),
);
check("the tree lists Post Process while post-processing is Never", () =>
  assert.ok(
    navTree(noPostProcess, START_LOCATION).some(
      (item) => item.id === "defaults/postprocessing",
    ),
  ),
);
check("Debug without debug mode shows the application's General", () =>
  assert.deepEqual(
    resolveLocation({ kind: "application", page: "debug" }, ctx),
    { kind: "application", page: "general" },
  ),
);
check("Debug in debug mode stays", () =>
  assert.deepEqual(
    resolveLocation({ kind: "application", page: "debug" }, debug),
    { kind: "application", page: "debug" },
  ),
);
check(
  "before the settings are loaded, the profile settings show the start",
  () => {
    const notLoaded = navContext(null);
    assert.deepEqual(
      resolveLocation({ kind: "profiles" }, notLoaded),
      START_LOCATION,
    );
    assert.deepEqual(
      resolveLocation(
        { kind: "profile", profileId: "work", page: "models" },
        notLoaded,
      ),
      START_LOCATION,
    );
  },
);
check(
  "without a profile, the overview stays and a gone one leads there",
  () => {
    assert.deepEqual(resolveLocation({ kind: "profiles" }, noProfiles), {
      kind: "profiles",
    });
    assert.deepEqual(
      resolveLocation(
        { kind: "profile", profileId: "work", page: "models" },
        noProfiles,
      ),
      { kind: "profiles" },
    );
  },
);

// --- What the window shows after the app's start ----------------------------
// DanyWhere: History, or the page shown last where the person chose so
// (`start_page`, `last_shown_page`); the page is kept as its key.
check("a place is read back from its key", () => {
  for (const location of everyLocation) {
    assert.deepEqual(locationOfKey(locationKey(location)), location);
  }
});
check("a key that names no place reads as none", () => {
  for (const key of [
    "",
    "defaults",
    "defaults/",
    "defaults/nowhere",
    "application/models",
    "profile",
    "profile/work",
    "profile/work/nowhere",
    "profile//general",
    "history/today",
    "nowhere",
    "toString",
  ]) {
    assert.equal(locationOfKey(key), null, key);
  }
});
check("a profile's id may hold a slash", () =>
  assert.deepEqual(locationOfKey("profile/a/b/models"), {
    kind: "profile",
    profileId: "a/b",
    page: "models",
  }),
);
const lastShown = (page: string | null, debug_mode = false) =>
  startLocation({
    ...settings,
    debug_mode,
    start_page: "last_shown",
    last_shown_page: page,
  });
check("the start shows History unless the last page was chosen", () => {
  assert.deepEqual(startLocation(settings), { kind: "history" });
  assert.deepEqual(startLocation(null), { kind: "history" });
  assert.deepEqual(
    startLocation({
      ...settings,
      start_page: "history",
      last_shown_page: "application/server",
    }),
    { kind: "history" },
  );
});
check("the start shows the page shown last where that was chosen", () => {
  for (const location of everyLocation) {
    assert.deepEqual(lastShown(locationKey(location), true), location);
  }
});
check("nothing shown yet: the start shows History", () =>
  assert.deepEqual(lastShown(null), { kind: "history" }),
);
check("a page that is gone gives way to History at the start", () => {
  // A deleted profile, the defaults' profile, which has no pages, Debug
  // without debug mode, and what no version of the window knows.
  for (const page of [
    "profile/gone/models",
    "profile/default/general",
    "application/debug",
    "nowhere",
  ]) {
    assert.deepEqual(lastShown(page), { kind: "history" }, page);
  }
});

// --- The rows of the tree -------------------------------------------------
const ids = (items: NavItem[]) => items.map((item) => item.id);
const current = (items: NavItem[]) =>
  items.filter((item) => item.current).map((item) => item.id);
const atStart = navTree(ctx, START_LOCATION);
const inWork = navTree(ctx, {
  kind: "profile",
  profileId: "work",
  page: "models",
});

check(
  "the tree: History, the settings' three areas, then Manual and About",
  () =>
    assert.deepEqual(ids(atStart), [
      "history",
      "settings",
      "defaults",
      "defaults/general",
      "defaults/workflow",
      "defaults/models",
      "defaults/postprocessing",
      "defaults/advanced",
      "profiles",
      "profile/work",
      "profile/private",
      "application",
      "application/general",
      "application/server",
      "application/updates",
      "application/storage",
      "application/accessibility",
      "manual",
      "about",
    ]),
);
check("the chosen profile is open, with its pages under it", () =>
  assert.deepEqual(ids(inWork).slice(8, 17), [
    "profiles",
    "profile/work",
    "profile/work/profile",
    "profile/work/general",
    "profile/work/workflow",
    "profile/work/models",
    "profile/work/postprocessing",
    "profile/work/advanced",
    "profile/private",
  ]),
);
check("only the chosen profile is open", () =>
  assert.deepEqual(
    inWork.filter((item) => item.open).map((item) => item.id),
    ["profile/work"],
  ),
);
check("one row is current: the page shown", () => {
  assert.deepEqual(current(atStart), ["history"]);
  assert.deepEqual(current(inWork), ["profile/work/models"]);
});
check("the overview makes the area row current", () =>
  assert.deepEqual(current(navTree(ctx, { kind: "profiles" })), ["profiles"]),
);
check("History, Manual and About are current when shown", () => {
  assert.deepEqual(current(navTree(ctx, { kind: "history" })), ["history"]);
  assert.deepEqual(current(navTree(ctx, { kind: "manual" })), ["manual"]);
  assert.deepEqual(current(navTree(ctx, { kind: "about" })), ["about"]);
});
check("Manual is current at any of its chapters", () =>
  assert.deepEqual(
    current(
      navTree(ctx, {
        kind: "manual",
        page: "how-it-works/start-and-end-shortcuts/",
      }),
    ),
    ["manual"],
  ),
);
check("levels: the settings' areas below their group, pages below them", () => {
  const level = (id: string) => inWork.find((item) => item.id === id)?.level;
  assert.equal(level("history"), 0);
  assert.equal(level("settings"), 0);
  assert.equal(level("defaults"), 1);
  assert.equal(level("profiles"), 1);
  assert.equal(level("application"), 1);
  assert.equal(level("defaults/models"), 2);
  assert.equal(level("profile/work"), 2);
  assert.equal(level("profile/work/models"), 3);
  assert.equal(level("application/storage"), 2);
  assert.equal(level("manual"), 0);
  assert.equal(level("about"), 0);
});
check("the group Settings is never the page shown", () => {
  for (const location of everyLocation) {
    const group = navTree(debug, location).find((i) => i.id === "settings");
    assert.equal(group?.current, false, locationKey(location));
  }
});
check("areas, History and About carry their icon, other rows none", () => {
  const icons = inWork
    .filter((item) => item.icon)
    .map((item) => `${item.id}:${item.icon}`);
  assert.deepEqual(icons, [
    "history:history",
    "settings:settings",
    "defaults:defaults",
    "profiles:profiles",
    "application:application",
    "manual:manual",
    "about:about",
  ]);
});
check("each row's click target is what selecting it shows", () => {
  const target = (id: string) => inWork.find((item) => item.id === id)?.target;
  assert.deepEqual(target("defaults"), selectArea("defaults"));
  assert.deepEqual(target("profiles"), { kind: "profiles" });
  assert.deepEqual(target("defaults/advanced"), {
    kind: "defaults",
    page: "advanced",
  });
  assert.deepEqual(target("profile/private"), {
    kind: "profile",
    profileId: "private",
    page: "models",
  });
  assert.deepEqual(target("application/updates"), {
    kind: "application",
    page: "updates",
  });
});
check("rows are labelled by key, profiles by their id", () => {
  const label = (id: string) => inWork.find((item) => item.id === id)?.label;
  assert.deepEqual(label("defaults"), { key: "sidebar.areas.defaults" });
  assert.deepEqual(label("profile/work"), { profileId: "work" });
  assert.deepEqual(label("profile/work/profile"), { key: "sidebar.profile" });
  assert.deepEqual(label("application/storage"), { key: "sidebar.storage" });
});
check("row ids are unique", () => {
  const all = ids(
    navTree(debug, { kind: "profile", profileId: "work", page: "profile" }),
  );
  assert.equal(new Set(all).size, all.length);
});
check("before the settings are loaded the tree has no profile settings", () =>
  assert.equal(
    ids(navTree(navContext(null), START_LOCATION)).some((id) =>
      id.startsWith("profile"),
    ),
    false,
  ),
);
check("without a profile the tree has the area but no profile in it", () => {
  const without = ids(navTree(noProfiles, START_LOCATION));
  assert.ok(without.some((id) => id.startsWith("profile")));
  assert.equal(
    without.some((id) => id.startsWith("profile/")),
    false,
  );
});
check("debug mode adds the row Debug", () =>
  assert.ok(ids(navTree(debug, START_LOCATION)).includes("application/debug")),
);

// --- The path above a page --------------------------------------------------
check("the path names the area and the page", () => {
  assert.deepEqual(navPath({ kind: "defaults", page: "advanced" }), [
    { key: "sidebar.areas.defaults" },
    { key: "sidebar.advanced" },
  ]);
  assert.deepEqual(navPath({ kind: "application", page: "general" }), [
    { key: "sidebar.areas.application" },
    { key: "sidebar.general" },
  ]);
});
check("a profile's path names the profile between area and page", () =>
  assert.deepEqual(
    navPath({ kind: "profile", profileId: "work", page: "advanced" }),
    [
      { key: "sidebar.areas.profiles" },
      { profileId: "work" },
      { key: "sidebar.advanced" },
    ],
  ),
);
check("the overview, History and About have a path of one", () => {
  assert.deepEqual(navPath({ kind: "profiles" }), [
    { key: "sidebar.areas.profiles" },
  ]);
  assert.deepEqual(navPath({ kind: "history" }), [{ key: "sidebar.history" }]);
  assert.deepEqual(navPath({ kind: "about" }), [{ key: "sidebar.about" }]);
  assert.deepEqual(navPath({ kind: "manual" }), [{ key: "sidebar.manual" }]);
});

// --- Layout -----------------------------------------------------------------
check("Models and History fill the window, other pages don't", () => {
  assert.equal(fillsWindow({ kind: "defaults", page: "models" }), true);
  assert.equal(fillsWindow({ kind: "history" }), true);
  assert.equal(fillsWindow({ kind: "defaults", page: "general" }), false);
  assert.equal(fillsWindow({ kind: "about" }), false);
});
check("the manual fills the window, edge to edge", () => {
  assert.equal(fillsWindow({ kind: "manual" }), true);
  assert.equal(edgeToEdge({ kind: "manual" }), true);
  assert.equal(
    edgeToEdge({
      kind: "manual",
      page: "how-it-works/start-and-end-shortcuts/",
    }),
    true,
  );
});
check("every other page keeps its margin", () => {
  for (const location of everyLocation) {
    if (location.kind === "manual") continue;
    assert.equal(edgeToEdge(location), false, locationKey(location));
  }
});

// --- Counts of own values (P5) --------------------------------------------
const counted = navContext({
  ...settings,
  profiles: [
    {
      id: "work",
      own: ["paste_method", "selected_model"],
      own_entries: {
        bindings: { own: ["copy_last_transcript"], off: [] },
        word_lists: { own: [], off: ["names"] },
      },
    },
    { id: "private", own: [] },
  ],
});
check("a profile counts its own values, entries included", () => {
  assert.equal(counted.profiles[0].ownCount, 4);
  assert.equal(counted.profiles[1].ownCount, 0);
});
check("a profile counts its own values per page", () =>
  // The paste method is a default of the workflow, set on its page.
  assert.deepEqual(counted.profiles[0].pageCounts, {
    general: 1,
    workflow: 1,
    models: 1,
    advanced: 1,
  }),
);
check("settings from before the defaults count nothing", () =>
  assert.equal(ctx.profiles[0].ownCount, 0),
);
check("the tree shows a profile's count and its pages' counts", () => {
  const tree = navTree(counted, {
    kind: "profile",
    profileId: "work",
    page: "general",
  });
  const count = (id: string) => tree.find((item) => item.id === id)?.count;
  assert.equal(count("profile/work"), 4);
  assert.equal(count("profile/work/models"), 1);
  assert.equal(count("profile/work/general"), 1);
  assert.equal(count("profile/work/workflow"), 1);
  assert.equal(count("profile/work/advanced"), 1);
  assert.equal(count("profile/work/postprocessing"), undefined);
  assert.equal(count("profile/work/profile"), undefined);
  assert.equal(count("profile/private"), undefined);
  assert.equal(count("defaults/general"), undefined);
});
check("a profile's Models fills the window like the defaults'", () =>
  assert.equal(
    fillsWindow({ kind: "profile", profileId: "work", page: "models" }),
    true,
  ),
);

// --- Which pages show the path (qa 2026-11-22_0107, A3) ---------------------
check("every page of the three areas shows its path, the overview too", () => {
  assert.equal(showsPath({ kind: "defaults", page: "general" }), true);
  assert.equal(showsPath({ kind: "profiles" }), true);
  assert.equal(
    showsPath({ kind: "profile", profileId: "work", page: "profile" }),
    true,
  );
  assert.equal(showsPath({ kind: "application", page: "storage" }), true);
});
check("History, Manual and About, outside the areas, show none", () => {
  assert.equal(showsPath({ kind: "history" }), false);
  assert.equal(showsPath({ kind: "manual" }), false);
  assert.equal(showsPath({ kind: "about" }), false);
});

// --- A page of the same scope (word lists: "Set Up Post-Processing") ------
check("a page of the defaults' scope is the defaults' page", () =>
  assert.deepEqual(scopePage({ kind: "defaults" }, "postprocessing"), {
    kind: "defaults",
    page: "postprocessing",
  }),
);
check("a page of a profile's scope is that profile's page", () =>
  assert.deepEqual(
    scopePage({ kind: "profile", id: "profile_1795300000001" }, "models"),
    { kind: "profile", profileId: "profile_1795300000001", page: "models" },
  ),
);

if (failures.length > 0) {
  console.error(
    `navigation.test.ts: ${failures.length} of ${total} checks failed`,
  );
  for (const failure of failures) console.error(`  - ${failure}`);
  process.exit(1);
}
console.log(`navigation.test.ts: all ${total} checks passed`);
