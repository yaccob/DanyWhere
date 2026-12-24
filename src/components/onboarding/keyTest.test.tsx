// DanyWhere: the key test of Try it (the user's card "Die erste Taste"):
// the keys light up and say how long they were held once DanyWhere hears
// them; keys that arrive in DanyWhere's own window but not at DanyWhere
// get the one reason the backend knows (`get_key_test_reason`,
// `danywhere_core::key_test`); nothing for eight seconds asks; on Wayland
// the desktop's way with the command to copy. The eight seconds pass here
// through the test's own timers (`keyTestTimers`), not by waiting.
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  setSystemTime,
  test,
} from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import type { KeyTestReason } from "@/bindings";
import { OnboardingFlow } from "./OnboardingFlow";
import { useOnboardingStore } from "./onboardingStore";
import { callsOf, emitEvent, err, mockCommand } from "@/test/bindings-mock";
import { holdKey, settingsWith, startKey } from "@/test/fixtures";
import i18n, { switchTestLanguage } from "@/test/i18n";
import { press, raisedNotices, renderPage, settle } from "@/test/render";
import { mockIpc, setOsType } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";
import { keycapLabel } from "@/lib/utils/keyboard";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

type OSType = "macos" | "windows" | "linux";
import {
  ANSWER_MS,
  initialKeyTest,
  isWholePress,
  keyTestStep,
  keyTestTimers,
  keyTestView,
  NOTHING_MS,
  shortcutKeysIn,
  type KeyTestEvent,
} from "./keyTest";
import { DESKTOP_COMMAND } from "./screens/KeyTest";

/** Every language the app speaks. */
const LANGUAGES = readdirSync(
  join(import.meta.dir, "../../i18n/locales"),
).sort();

const CHECK_ACCESSIBILITY =
  "plugin:macos-permissions|check_accessibility_permission";
const CHECK_MICROPHONE = "plugin:macos-permissions|check_microphone_permission";

const ARRIVED = /Arrived: held for/;
const UNHEARD = "Your keys arrived here in the window, but not at DanyWhere.";
const WONT = "These keys won't reach DanyWhere.";
const NOTHING = "Nothing has arrived yet?";
const DESKTOP = "Here your desktop hands out the shortcuts, not DanyWhere.";
const OVERLAY_OFF = /The overlay is off/;
const CHOOSE = "Choose other keys";
const SKIP = "Skip";

/* ---------- the test's clock ---------- */

let now = 0;
let pending: { at: number; run: () => void; gone: boolean }[] = [];
const realAfter = keyTestTimers.after;

/** Lets `ms` pass for the key test's timers and for `Date.now`. */
const pass = async (ms: number) => {
  const until = now + ms;
  for (;;) {
    const due = pending
      .filter((timer) => !timer.gone && timer.at <= until)
      .sort((a, b) => a.at - b.at)[0];
    if (!due) break;
    due.gone = true;
    now = due.at;
    setSystemTime(new Date(now));
    await act(async () => due.run());
    await settle();
  }
  now = until;
  setSystemTime(new Date(now));
  await settle();
};

beforeEach(() => {
  localStorage.clear();
  useOnboardingStore.getState().reset(false);
  now = 1_797_400_000_000;
  setSystemTime(new Date(now));
  pending = [];
  keyTestTimers.after = (ms, run) => {
    const timer = { at: now + ms, run, gone: false };
    pending.push(timer);
    return () => {
      timer.gone = true;
    };
  };
});

afterEach(() => {
  keyTestTimers.after = realAfter;
  setSystemTime();
});

/* ---------- the step ---------- */

const KEYS: Record<OSType, string> = {
  macos: "ctrl+space",
  windows: "ctrl+space",
  linux: "ctrl+alt+space",
};

const renderTry = async ({
  os = "macos",
  reason = null,
  overlay = "live",
  keys = KEYS[os],
  library = "handy_keys",
}: {
  os?: OSType;
  reason?: KeyTestReason | null;
  overlay?: "none" | "minimal" | "live";
  keys?: string;
  library?: "tauri" | "handy_keys";
} = {}) => {
  setOsType(os);
  mockIpc(CHECK_ACCESSIBILITY, () => true);
  mockIpc(CHECK_MICROPHONE, () => true);
  mockCommand("getKeyTestReason", async () => reason);
  useOnboardingStore.getState().set({ step: "try" });
  const page = await renderPage(<OnboardingFlow onComplete={() => {}} />, {
    settings: settingsWith({
      defaults: {
        start_keys: [startKey("start", keys)],
        hold_keys: [holdKey("hold_1795300000001", keys)],
        overlay_style: overlay,
      },
      app: { onboarding_completed: false, keyboard_implementation: library },
    }),
  });
  await settle();
  return page;
};

const CODES: Record<string, { code: string; key: string }> = {
  ctrl: { code: "ControlLeft", key: "Control" },
  alt: { code: "AltLeft", key: "Alt" },
  shift: { code: "ShiftLeft", key: "Shift" },
  space: { code: "Space", key: " " },
  h: { code: "KeyH", key: "h" },
  i: { code: "KeyI", key: "i" },
  f8: { code: "F8", key: "F8" },
};

/** Keys going down on the window, held. */
const down = async (...keys: string[]) => {
  for (const key of keys)
    await act(async () => {
      fireEvent.keyDown(window, CODES[key]);
    });
  await settle();
};
const up = async (...keys: string[]) => {
  for (const key of keys)
    await act(async () => {
      fireEvent.keyUp(window, CODES[key]);
    });
  await settle();
};
/** A press the window sees: down and up again. */
const windowPress = async (...keys: string[]) => {
  await down(...keys);
  await up(...[...keys].reverse());
};

const phase = async (
  value: "started" | "locked" | "stopped" | "cancelled" | "start_failed",
) => {
  await act(async () => {
    emitEvent("recordingStateEvent", { phase: value });
  });
  await settle();
};

/** DanyWhere hears a hold of `ms`. */
const heardHold = async (ms: number) => {
  await phase("started");
  await pass(ms);
  await phase("stopped");
};

const shows = (text: string | RegExp) =>
  typeof text === "string"
    ? visibleText().includes(text)
    : text.test(visibleText());

const button = (name: string | RegExp) =>
  screen.queryAllByRole("button", { name });

const keycaps = (keys: string, os: OSType = "macos") =>
  screen.queryAllByRole("img", {
    name: keycapLabel(keys, os, i18n.t.bind(i18n)),
  });

const NEEDS_MODIFIER: KeyTestReason = {
  unheard: { kind: "keys", problem: "needs_modifier_here" },
  before_press: false,
};
const TAKEN: KeyTestReason = {
  unheard: { kind: "keys", problem: "taken_elsewhere" },
  before_press: true,
};
const DESKTOP_REASON: KeyTestReason = {
  unheard: { kind: "desktop", command: DESKTOP_COMMAND },
  before_press: true,
};
const APPIMAGE_COMMAND =
  "'/home/sayuri/Apps/DanyWhere 0.10.AppImage' --toggle-transcription";
const SECURE: KeyTestReason = {
  unheard: { kind: "secure_input", holder: "1Password" },
  before_press: false,
};

/* ---------- the rule ---------- */

describe("the rule", () => {
  const run = (...events: KeyTestEvent[]) =>
    events.reduce(keyTestStep, keyTestStep(initialKeyTest, { type: "begin" }));

  test("a hold's time is from its start to its end", () => {
    // While the keys are down, no time yet.
    expect(keyTestView(run({ type: "started", at: 1000 })).kind).toBe("none");
    expect(
      keyTestView(
        run({ type: "started", at: 1000 }, { type: "ended", at: 2440 }),
      ),
    ).toEqual({ kind: "heard", heldMs: 1440 });
    expect(
      keyTestView(
        run({ type: "started", at: 1000 }, { type: "locked", at: 1180 }),
      ),
    ).toEqual({ kind: "heard", heldMs: 180 });
  });

  test("a late answer to an earlier press changes nothing", () => {
    let state = run({ type: "windowKeys", keys: "ctrl+space", whole: true });
    const first = state.asking!;
    state = keyTestStep(state, { type: "started", at: 1 });
    state = keyTestStep(state, { type: "noAnswer", press: first });
    expect(keyTestView(state).kind).toBe("none");
    expect(state.unheard).toBe(false);
  });

  test("a press while a recording runs is its own, not a press to answer", () => {
    let state = run({ type: "started", at: 1 });
    state = keyTestStep(state, {
      type: "windowKeys",
      keys: "ctrl+space",
      whole: true,
    });
    expect(state.asking).toBe(null);
  });

  test("nothing counts only for the round that waited", () => {
    let state = run();
    const round = state.quiet!;
    state = keyTestStep(state, { type: "pause" });
    state = keyTestStep(state, { type: "resume" });
    expect(keyTestStep(state, { type: "quietOver", round }).nothing).toBe(
      false,
    );
    expect(
      keyTestStep(state, { type: "quietOver", round: state.quiet! }).nothing,
    ).toBe(true);
  });

  test("the window keeps only the shortcut's keys", () => {
    expect(shortcutKeysIn(["h", "ctrl", "i"], "ctrl+space")).toBe("ctrl");
    expect(shortcutKeysIn(["space", "ctrl"], "ctrl+space")).toBe("ctrl+space");
    expect(shortcutKeysIn(["option", "a"], "alt+space")).toBe("option");
    expect(shortcutKeysIn(["ctrl"], "ctrl_left+space")).toBe("ctrl");
    expect(shortcutKeysIn(["h", "i"], "ctrl+space")).toBe("");
  });

  test("a whole press is the shortcut's keys and no other", () => {
    expect(isWholePress(["ctrl", "space"], "ctrl+space")).toBe(true);
    expect(isWholePress(["space", "ctrl"], "Control+Space")).toBe(true);
    expect(isWholePress(["ctrl", "shift", "space"], "ctrl+space")).toBe(false);
    expect(isWholePress(["ctrl"], "ctrl+space")).toBe(false);
    expect(isWholePress(["ctrl", "h", "space"], "ctrl+space")).toBe(false);
    // Fn reaches no window: the rest of the keys is the whole press.
    expect(isWholePress(["ctrl", "space"], "ctrl+fn+space")).toBe(true);
    expect(isWholePress(["f8"], "f8")).toBe(true);
  });
});

/* ---------- the step ---------- */

describe("heard", () => {
  test("the keys light up and then say how long they were held", async () => {
    await renderTry();
    await phase("started");
    expect(
      keycaps(KEYS.macos).some((caps) => caps.innerHTML.includes(" bg-plum")),
    ).toBe(true);
    await pass(1440);
    await phase("stopped");
    expect(shows("Arrived: held for 1.4s")).toBe(true);
  });

  test("a tap says the time to the key's release", async () => {
    await renderTry();
    await phase("started");
    await pass(180);
    await phase("locked");
    expect(shows("Arrived: held for 0.2s")).toBe(true);
  });

  test("in German, with a comma and du", async () => {
    switchTestLanguage("de");
    await renderTry();
    await heardHold(1440);
    expect(shows("Angekommen: 1,4 s gehalten")).toBe(true);
  });

  test("on Linux with the overlay off, it says so and where it is switched on", async () => {
    await renderTry({ os: "linux", overlay: "none" });
    await heardHold(900);
    expect(shows(ARRIVED)).toBe(true);
    expect(shows(OVERLAY_OFF)).toBe(true);
    expect(shows("Defaults › Advanced › Output › Overlay")).toBe(true);
    expect(shows("Settings › Advanced › Overlay")).toBe(false);
  });

  test("the way to the overlay names what each language shows", async () => {
    for (const language of LANGUAGES) {
      await switchTestLanguage(language);
      const page = await renderTry({ os: "linux", overlay: "none" });
      await heardHold(900);
      const path = [
        i18n.t("sidebar.areas.defaults"),
        i18n.t("sidebar.advanced"),
        i18n.t("settings.advanced.groups.output"),
        i18n.t("settings.advanced.overlay.style.title"),
      ].join(" › ");
      expect(`${language}: ${shows(path)}`).toBe(`${language}: true`);
      page.unmount();
    }
    await switchTestLanguage("en");
  });

  test("nothing about the overlay where it shows", async () => {
    await renderTry({ os: "linux", overlay: "live" });
    await heardHold(900);
    expect(shows(ARRIVED)).toBe(true);
    expect(shows(OVERLAY_OFF)).toBe(false);
  });

  test("nothing about an overlay off elsewhere than on Linux", async () => {
    await renderTry({ os: "macos", overlay: "none" });
    await heardHold(900);
    expect(shows(ARRIVED)).toBe(true);
    expect(shows(OVERLAY_OFF)).toBe(false);
  });

  test("heard, then nothing for eight seconds accuses nobody", async () => {
    await renderTry({ reason: NEEDS_MODIFIER });
    await heardHold(700);
    await pass(NOTHING_MS * 3);
    expect(shows(NOTHING)).toBe(false);
    expect(shows(UNHEARD)).toBe(false);
  });
});

describe("arrived in the window, not at DanyWhere", () => {
  test("says it with the reason and offers other keys", async () => {
    await renderTry({ reason: NEEDS_MODIFIER });
    await down("ctrl", "space");
    expect(shows(UNHEARD)).toBe(false);
    await pass(ANSWER_MS);
    expect(shows(UNHEARD)).toBe(true);
    expect(
      shows(i18n.t("settings.startKeys.notTaken.notYetHere") as string),
    ).toBe(true);
    expect(button(CHOOSE).length).toBe(1);
    expect(button(SKIP).length).toBe(1);
  });

  test("Choose other keys starts recording new ones", async () => {
    await renderTry({ reason: NEEDS_MODIFIER });
    await windowPress("ctrl", "space");
    await pass(ANSWER_MS);
    await press(button(CHOOSE)[0]);
    expect(shows(i18n.t("onboarding.demo.pressKeys") as string)).toBe(true);
    expect(shows(UNHEARD)).toBe(false);
  });

  test("without a reason known, the sentence alone", async () => {
    await renderTry();
    await windowPress("ctrl", "space");
    await pass(ANSWER_MS);
    expect(shows(UNHEARD)).toBe(true);
    expect(button(CHOOSE).length).toBe(1);
  });

  test("macOS Secure Input, in its own words", async () => {
    await renderTry({ reason: SECURE });
    await windowPress("ctrl", "space");
    await pass(ANSWER_MS);
    expect(shows(UNHEARD)).toBe(true);
    expect(shows("1Password may be blocking 1 shortcut")).toBe(true);
    expect(button("How to fix").length).toBe(1);
  });

  test("a part of the shortcut isn't a press to answer", async () => {
    await renderTry({ reason: NEEDS_MODIFIER });
    await windowPress("ctrl");
    await pass(ANSWER_MS);
    expect(shows(UNHEARD)).toBe(false);
  });

  // On a German keyboard the key at the place of "Y" says Z, and the
  // system's shortcuts take it as "z".
  for (const [os, names] of [
    ["linux", { KeyY: ["z"], KeyZ: ["y"] }],
    ["windows", {}],
  ] as const) {
    test(`with the system's shortcuts a letter is the key that says it (${os})`, async () => {
      mockCommand("getPressedKeyNames", () => names as never);
      await renderTry({ os, keys: "ctrl+alt+z", library: "tauri" });
      const pressAt = async (key: string, code: string, keyCode: number) => {
        await down("ctrl", "alt");
        await act(async () => {
          fireEvent.keyDown(window, { key, code, keyCode });
          fireEvent.keyUp(window, { key, code, keyCode });
        });
        await up("alt", "ctrl");
        await pass(ANSWER_MS);
      };
      await pressAt("y", "KeyZ", 89);
      expect(shows(UNHEARD)).toBe(false);
      await pressAt("z", "KeyY", 90);
      expect(shows(UNHEARD)).toBe(true);
    });
  }

  test("a press DanyWhere answers in time is heard, not accused", async () => {
    await renderTry({ reason: NEEDS_MODIFIER });
    await down("ctrl", "space");
    await pass(ANSWER_MS - 100);
    await phase("started");
    await pass(ANSWER_MS);
    expect(shows(UNHEARD)).toBe(false);
  });

  test("a press that is heard takes the reason away again", async () => {
    await renderTry({ reason: NEEDS_MODIFIER });
    await windowPress("ctrl", "space");
    await pass(ANSWER_MS);
    expect(shows(UNHEARD)).toBe(true);
    await heardHold(600);
    expect(shows(UNHEARD)).toBe(false);
    expect(shows(ARRIVED)).toBe(true);
  });

  test("keys another program has are said before the first press", async () => {
    await renderTry({ os: "linux", reason: TAKEN });
    expect(shows(WONT)).toBe(true);
    expect(
      shows(i18n.t("settings.startKeys.notTaken.takenElsewhere") as string),
    ).toBe(true);
    expect(button(CHOOSE).length).toBe(1);
    await heardHold(600);
    expect(shows(WONT)).toBe(false);
  });

  test("the backend is asked for the keys practised, as their binding", async () => {
    await renderTry({ os: "linux" });
    expect(callsOf("getKeyTestReason")).toContainEqual([
      "start_key:start",
      KEYS.linux,
    ]);
  });
});

describe("nothing for eight seconds", () => {
  test("asks after eight seconds and not before", async () => {
    await renderTry();
    await pass(NOTHING_MS - 1);
    expect(shows(NOTHING)).toBe(false);
    await pass(1);
    expect(shows(NOTHING)).toBe(true);
    expect(shows("Press the keys while this window is in front")).toBe(true);
    expect(button(CHOOSE).length).toBe(1);
    expect(button(SKIP).length).toBe(1);
  });

  test("names the keys the window saw last", async () => {
    await renderTry();
    await windowPress("ctrl");
    await pass(NOTHING_MS);
    expect(shows(NOTHING)).toBe(true);
    expect(keycaps("ctrl").length).toBeGreaterThan(0);
  });

  test("never letters typed into the note", async () => {
    const logged: string[] = [];
    const methods = ["log", "info", "warn", "error", "debug"] as const;
    const original = methods.map((m) => console[m]);
    methods.forEach((m) => {
      console[m] = (...args: unknown[]) => logged.push(args.join(" "));
    });
    try {
      await renderTry();
      await windowPress("h");
      await windowPress("i");
      await down("ctrl", "h");
      await up("h", "ctrl");
      await pass(NOTHING_MS);
      expect(shows(NOTHING)).toBe(true);
      expect(keycaps("ctrl").length).toBeGreaterThan(0);
      expect(keycaps("ctrl+h").length).toBe(0);
      expect(keycaps("h").length).toBe(0);
      expect(logged.filter((line) => /KeyH|KeyI|"h"|"i"/.test(line))).toEqual(
        [],
      );
    } finally {
      methods.forEach((m, i) => {
        console[m] = original[i];
      });
    }
  });

  test("not while new keys are recorded", async () => {
    await renderTry();
    await press(button(/Change your shortcut/)[0]);
    await pass(NOTHING_MS * 2);
    expect(shows(NOTHING)).toBe(false);
  });

  test("not once both ways are done: the names exercise comes as it was", async () => {
    useOnboardingStore.getState().set({ lessons: { hold: true, tap: true } });
    await renderTry();
    await pass(NOTHING_MS * 2);
    expect(shows(NOTHING)).toBe(false);
  });
});

describe("Linux with Wayland", () => {
  test("the desktop's way: the command to copy, where to put it, tapping only", async () => {
    await renderTry({ os: "linux", reason: DESKTOP_REASON });
    expect(shows(DESKTOP)).toBe(true);
    expect(shows(DESKTOP_COMMAND)).toBe(true);
    expect(shows("GNOME:")).toBe(true);
    expect(shows("KDE Plasma:")).toBe(true);
    expect(shows(/Sway/)).toBe(true);
    expect(shows(/Hyprland/)).toBe(true);
    expect(shows("Tapping works this way, holding doesn't.")).toBe(true);
    // The guide stays.
    expect(button("Linux setup guide").length).toBe(1);
    expect(button(SKIP).length).toBe(1);

    await press(button("Copy")[0]);
    expect(callsOf("copyToClipboard")).toEqual([[DESKTOP_COMMAND]]);
    expect(button("Copied").length).toBe(1);
  });

  test("a copy that fails says so", async () => {
    mockCommand("copyToClipboard", async () => err("the clipboard is gone"));
    await renderTry({ os: "linux", reason: DESKTOP_REASON });
    await press(button("Copy")[0]);
    expect(raisedNotices()).toEqual([
      "Nothing was copied: the clipboard couldn't be written.",
    ]);
    expect(button("Copied").length).toBe(0);
  });
});

describe("leaving the step and coming back", () => {
  test("starts afresh: no old reason, and the eight seconds anew", async () => {
    await renderTry({ reason: NEEDS_MODIFIER });
    await windowPress("ctrl", "space");
    await pass(ANSWER_MS);
    expect(shows(UNHEARD)).toBe(true);

    await press(screen.getByRole("button", { name: "Back" }));
    expect(useOnboardingStore.getState().step).toBe("demo");
    expect(shows(UNHEARD)).toBe(false);
    // Back to Try it, as "Try it yourself" goes.
    await act(async () => useOnboardingStore.getState().set({ step: "try" }));
    await settle();
    expect(shows(UNHEARD)).toBe(false);
    expect(shows(NOTHING)).toBe(false);
    await pass(NOTHING_MS - 1);
    expect(shows(NOTHING)).toBe(false);
    await pass(1);
    expect(shows(NOTHING)).toBe(true);
  });
});

describe("every language", () => {
  for (const language of ["en", "de", "ar"]) {
    test(`no key or placeholder shows on Wayland in ${language}`, async () => {
      switchTestLanguage(language);
      await renderTry({ os: "linux", reason: DESKTOP_REASON });
      expect(rawTextIn()).toEqual([]);
    });

    test(`no key or placeholder shows after a press not heard in ${language}`, async () => {
      switchTestLanguage(language);
      await renderTry({ reason: NEEDS_MODIFIER });
      await windowPress("ctrl", "space");
      await pass(ANSWER_MS);
      expect(rawTextIn()).toEqual([]);
    });

    test(`no key or placeholder shows after nothing in ${language}`, async () => {
      switchTestLanguage(language);
      await renderTry();
      await windowPress("ctrl");
      await pass(NOTHING_MS);
      await heardHold(500);
      expect(rawTextIn()).toEqual([]);
    });
  }
});

describe("a start that fails", () => {
  test("counts as heard keys: the step blames neither them nor silence", async () => {
    await renderTry({ reason: NEEDS_MODIFIER });
    await down("ctrl", "space");
    await phase("start_failed");
    await up("space", "ctrl");
    await pass(NOTHING_MS * 2);
    expect(shows(UNHEARD)).toBe(false);
    expect(shows(NOTHING)).toBe(false);
    expect(shows(ARRIVED)).toBe(false);
  });

  test("in the rule, too", () => {
    const run = (events: KeyTestEvent[]) =>
      keyTestView(events.reduce(keyTestStep, initialKeyTest));
    expect(
      run([
        { type: "begin" },
        { type: "windowKeys", keys: "ctrl+space", whole: true },
        { type: "startFailed" },
        { type: "noAnswer", press: 1 },
        { type: "quietOver", round: 1 },
      ]),
    ).toEqual({ kind: "none" });
  });
});

/** A tap through the desktop's shortcut that types `text` into the note. */
const desktopTap = async (text: string) => {
  const note = screen.getByRole("textbox", {
    name: "Note",
  }) as HTMLTextAreaElement;
  note.focus();
  await phase("started");
  await phase("locked");
  await phase("stopped");
  note.value = `${note.value}${text}`;
  await act(async () => {
    emitEvent("transcriptionCompleteEvent", {
      outcome: "typed",
      audio_seconds: 2,
      wait_seconds: 0.3,
    });
  });
  await settle();
};

describe("Linux with Wayland, after the first tap", () => {
  test("it asks to tap again, not to hold, and the name follows", async () => {
    mockCommand("getFirstTermsWay", async () => ({
      help: "check",
      second_try: false,
    }));
    await renderTry({ os: "linux", reason: DESKTOP_REASON });
    await desktopTap("Hello there. ");
    expect(shows(/holding/i)).toBe(false);
    expect(shows("Tapping is the way here. Once more")).toBe(true);
    // The praise stays two seconds (the engine's own timer), then the
    // instruction.
    await act(async () => {
      await new Promise((done) => setTimeout(done, 2100));
    });
    await settle();
    expect(shows(/Hold/)).toBe(false);
    expect(shows("Once more: tap your desktop's shortcut")).toBe(true);

    await desktopTap("And again.");
    await pass(3000);
    expect(shows(/Now say your name/)).toBe(true);
  });
});

describe("Linux with Wayland from an AppImage", () => {
  test("the command to copy is the AppImage's path, quoted", async () => {
    await renderTry({
      os: "linux",
      reason: {
        unheard: { kind: "desktop", command: APPIMAGE_COMMAND },
        before_press: true,
      },
    });
    expect(shows(APPIMAGE_COMMAND)).toBe(true);
    await press(button("Copy")[0]);
    expect(callsOf("copyToClipboard")).toEqual([[APPIMAGE_COMMAND]]);
  });

  // happy-dom lays nothing out, so the rule is read: the command, about
  // 78 characters, is wider than the bubble (at most 418 px, which cuts
  // off what lies outside it). It has to wrap in itself, beside "Copy".
  test("the command wraps in itself, so Copy stays in the bubble", () => {
    const css = readFileSync(
      join(import.meta.dir, "screens", "tryit.css"),
      "utf8",
    );
    const rule = (selector: string) => {
      const at = css.indexOf(`${selector} {`);
      expect(at).toBeGreaterThan(-1);
      return css.slice(at, css.indexOf("}", at));
    };
    const code = rule(".try-desktop-command code");
    expect(code).not.toContain("white-space: nowrap");
    expect(code).toContain("min-width: 0");
    expect(code).toContain("overflow-wrap: anywhere");
  });
});
