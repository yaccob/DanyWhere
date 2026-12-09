import assert from "node:assert/strict";
import {
  DEFAULT_CONTEXT_SETTINGS,
  LIMITS,
  appFilterOf,
  filled,
  firstWords,
  inWindow,
  parseExcludedApps,
  parseLimit,
  titleAppGroups,
  windowFilterOf,
  windowLabel,
  windowParts,
} from "./dictationContext";

let failures = 0;
const check = (name: string, run: () => void) => {
  try {
    run();
  } catch (error) {
    failures += 1;
    console.error(`FAILED: ${name}\n  ${(error as Error).message}`);
  }
};

check("an older store gets the defaults", () => {
  assert.deepEqual(filled(undefined), DEFAULT_CONTEXT_SETTINGS);
  assert.deepEqual(filled({ age_limit_minutes: 30 }), {
    ...DEFAULT_CONTEXT_SETTINGS,
    age_limit_minutes: 30,
  });
});

// DanyWhere: the place earlier dictations come from; a store from before it
// reads the same window, as the backend does (`ContextScope::default`).
check("an older store takes earlier dictations from the same window", () => {
  assert.equal(DEFAULT_CONTEXT_SETTINGS.scope, "window");
  assert.equal(filled({ age_limit_minutes: 30 }).scope, "window");
  assert.equal(filled({ scope: "app" }).scope, "app");
});

check("a limit must be a whole number in range", () => {
  assert.equal(parseLimit("90", LIMITS.age_limit_minutes), 90);
  assert.equal(parseLimit(" 5 ", LIMITS.max_entries), 5);
  assert.equal(parseLimit("0", LIMITS.age_limit_minutes), null);
  assert.equal(parseLimit("21", LIMITS.max_entries), null);
  assert.equal(parseLimit("2.5", LIMITS.max_entries), null);
  assert.equal(parseLimit("", LIMITS.char_budget), null);
  assert.equal(parseLimit("abc", LIMITS.char_budget), null);
});

check("the exclusion list is one app per line", () => {
  assert.deepEqual(parseExcludedApps("1Password\n\n  Bitwarden  \n"), [
    "1Password",
    "Bitwarden",
  ]);
  assert.deepEqual(parseExcludedApps(""), []);
});

check("History shows app and window title", () => {
  const context = {
    window_app_id: "com.googlecode.iterm2",
    window_app_name: "iTerm2",
    window_title: "Release 0.1.4",
    context_requested: false,
    context_entry_ids: [],
    sent_as_context_at: null,
    word_replacements: [],
  };
  assert.equal(windowLabel(context), "iTerm2 – Release 0.1.4");
  assert.equal(
    windowLabel({ ...context, window_app_name: null }),
    "com.googlecode.iterm2 – Release 0.1.4",
  );
  // Signal and WhatsApp: the window's title is only the app's name.
  assert.equal(windowLabel({ ...context, window_title: null }), "iTerm2");
  assert.equal(
    windowLabel({ ...context, window_app_name: null, window_title: null }),
    "com.googlecode.iterm2",
  );
  assert.equal(
    windowLabel({ ...context, window_app_id: null, window_app_name: null }),
    "Release 0.1.4",
  );
  assert.equal(
    windowLabel({
      ...context,
      window_app_id: null,
      window_app_name: null,
      window_title: null,
    }),
    null,
  );
  assert.equal(windowLabel(undefined), null);
});

const iterm = {
  window_app_id: "com.googlecode.iterm2",
  window_app_name: "iTerm2",
  window_title: "Release 0.1.4",
  context_requested: false,
  context_entry_ids: [],
  sent_as_context_at: null,
  word_replacements: [],
};

check("an entry's window becomes a filter", () => {
  assert.deepEqual(windowFilterOf(iterm), {
    app_id: "com.googlecode.iterm2",
    title: "Release 0.1.4",
    label: "iTerm2 – Release 0.1.4",
  });
  assert.equal(windowFilterOf({ ...iterm, window_title: null }), null);
  assert.equal(windowFilterOf({ ...iterm, window_app_id: null }), null);
  assert.equal(windowFilterOf(undefined), null);
});

check("the filter matches app and title exactly", () => {
  const filter = windowFilterOf(iterm)!;
  assert.equal(inWindow(iterm, filter), true);
  assert.equal(inWindow({ ...iterm, window_title: "Release" }, filter), false);
  assert.equal(
    inWindow({ ...iterm, window_app_id: "com.apple.Terminal" }, filter),
    false,
  );
  assert.equal(inWindow(undefined, filter), false);
});

check("a preview shows the first words", () => {
  assert.equal(firstWords("eins zwei drei vier", 2), "eins zwei …");
  assert.equal(firstWords("  eins   zwei ", 5), "eins zwei");
  assert.equal(firstWords("", 3), "");
});

check("running apps come first, the others below them", () => {
  const edge = {
    bundle_id: "com.microsoft.edgemac",
    name: "Microsoft Edge",
    running: true,
    status: "not_asked" as const,
  };
  const terminal = {
    bundle_id: "com.apple.Terminal",
    name: "Terminal",
    running: true,
    status: "allowed" as const,
  };
  const mail = {
    bundle_id: "com.apple.mail",
    name: "Mail",
    running: false,
    status: "not_running" as const,
  };
  assert.deepEqual(titleAppGroups([edge, terminal, mail]), {
    running: [edge, terminal],
    notRunning: [mail],
  });
  assert.deepEqual(titleAppGroups([]), { running: [], notRunning: [] });
});

// DanyWhere: the line's two parts, which History links and searches each on
// its own, and the filter for every window of an app (sidecar qa
// 2026-12-08_1554, part D).
const terminal = {
  window_app_id: "com.googlecode.iterm2",
  window_app_name: "iTerm2",
  window_title: "release-0.9.6 — zsh",
  context_requested: false,
  context_entry_ids: [],
  sent_as_context_at: null,
  word_replacements: [],
};

check("the window line has an app part and a title part", () => {
  assert.deepEqual(windowParts(terminal), {
    app: "iTerm2",
    title: "release-0.9.6 — zsh",
  });
  assert.deepEqual(windowParts({ ...terminal, window_app_name: " " }), {
    app: "com.googlecode.iterm2",
    title: "release-0.9.6 — zsh",
  });
  assert.deepEqual(windowParts({ ...terminal, window_title: "  " }), {
    app: "iTerm2",
    title: null,
  });
  assert.deepEqual(
    windowParts({ ...terminal, window_app_id: null, window_app_name: null }),
    { app: null, title: "release-0.9.6 — zsh" },
  );
  assert.deepEqual(windowParts(null), { app: null, title: null });
  // The line History shows is the two parts with its dash between them.
  assert.equal(windowLabel(terminal), "iTerm2 – release-0.9.6 — zsh");
});

check("the filter for an entry's app goes by the app's id", () => {
  assert.deepEqual(appFilterOf(terminal), {
    app_id: "com.googlecode.iterm2",
    label: "iTerm2",
  });
  // Also for a window without a title: every window of the app counts.
  assert.deepEqual(appFilterOf({ ...terminal, window_title: null }), {
    app_id: "com.googlecode.iterm2",
    label: "iTerm2",
  });
  assert.deepEqual(appFilterOf({ ...terminal, window_app_name: null }), {
    app_id: "com.googlecode.iterm2",
    label: "com.googlecode.iterm2",
  });
  // Without an id there is nothing to filter by.
  assert.equal(appFilterOf({ ...terminal, window_app_id: null }), null);
  assert.equal(appFilterOf(null), null);
});

if (failures > 0) {
  console.error(`dictationContext: ${failures} check(s) failed`);
  process.exit(1);
}
console.log("dictationContext: all assertions passed");
