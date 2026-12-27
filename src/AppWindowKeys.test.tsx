// DanyWhere: the windows' own keys on Windows and Linux, the same in both:
// Ctrl+, opens the settings, Ctrl+1 History, each in its window, Ctrl+F
// searches in the window it is pressed in, and Ctrl+Q ends DanyWhere as the tray's Quit does. On macOS the
// menu bar has them (⌘,, ⌘1, ⌘F, ⌘Q) and asks the backend for the window; the
// window only keeps a key from the menu bar where it is a field's or the
// first setup runs, and takes ⌘? itself, which macOS has for its Help menu.
// The keys are the windows': each hears them only while it is in front, and
// nothing is registered for them. And what holds a page: a dialog its own
// window only.
import { afterEach, describe, expect, test } from "bun:test";
import {
  act,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { emit } from "@tauri-apps/api/event";
import type {
  AskedPage,
  ClearCount,
  UpdateNotesShown,
  ZoomStep,
} from "@/bindings";
import App from "./App";
import EditorWindow from "./EditorWindow";
import ManualWindow from "./ManualWindow";
import SettingsWindow from "./SettingsWindow";
import type { AppWindow } from "@/lib/thisWindow";
import { useCollectedPieceRequest } from "@/stores/collectedPieceRequest";
import {
  callsOf,
  commandCalls,
  emitEvent,
  mockCommand,
  ok,
} from "@/test/bindings-mock";
import { binding, settingsWith } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import { switchTestLanguage } from "@/test/i18n";
import { expectSame } from "@/test/same";
import { mockIpc, setOsType, type TestOsType } from "@/test/tauri-mock";
import { asWindow, playBackend, type Backend } from "@/test/windows";
import { manualPage, serveManualPages } from "@/test/manual-frame";

/** What clearing History would delete. */
const COUNT: ClearCount = {
  entries: 3,
  saved: 0,
  newest: 9,
  set_aside: 0,
};
let backend: Backend;
afterEach(() => backend.stop());

const NO_NEWS: UpdateNotesShown = {
  versions: [],
  folded: false,
  newest_has_note: false,
};

const NEWS_AFTER_UPDATE: UpdateNotesShown = {
  versions: [
    {
      version: "0.12.0",
      date: "2026-12-20",
      markdown: "## Headline\n\nSome news.",
      english_instead: false,
    },
  ],
  folded: false,
  newest_has_note: true,
};

/** The field of an application shortcut, which records on a click. */
const FIELD = /^Change Switch Profile/;
const LISTENS = /^Switch Profile: press the new keys/;

interface Start {
  app?: Record<string, unknown>;
  defaults?: Record<string, unknown>;
  news?: () => Promise<UpdateNotesShown>;
}

const PAGES = {
  main: App,
  settings: SettingsWindow,
  manual: ManualWindow,
  editor: EditorWindow,
};

/** The window `label` of a running app. */
const start = async (
  label: AppWindow,
  os: TestOsType,
  { app = {}, defaults = {}, news = async () => NO_NEWS }: Start = {},
): Promise<void> => {
  asWindow(label);
  setOsType(os);
  mockIpc("plugin:app|version", () => "0.12.0");
  for (const permission of ["accessibility", "microphone"]) {
    mockIpc(
      `plugin:macos-permissions|check_${permission}_permission`,
      () => true,
    );
  }
  mockCommand("getHistoryEntries", async () =>
    ok({ entries: [], has_more: false }),
  );
  mockCommand("countHistoryToClear", async () => ok(COUNT));
  mockCommand("updateNewsSeen", async () => ok(null));
  mockCommand("getNewsAfterUpdate", news);
  backend = await playBackend();
  const Page = PAGES[label];
  await renderPage(<Page />, {
    settings: settingsWith({
      defaults,
      app: {
        onboarding_completed: true,
        bindings: { cycle_profile: binding("cycle_profile", "ctrl+shift+p") },
        ...app,
      },
    }),
  });
  await settle();
};

const rows = () =>
  within(screen.getByRole("navigation")).getAllByRole("button");

/** The sidebar's row of the page the settings window shows. */
const current = (): string[] =>
  rows()
    .filter((row) => row.getAttribute("aria-current") === "page")
    .map((row) => row.textContent ?? "");

const open = (name: string) =>
  press(rows().find((row) => row.textContent === name) as HTMLElement);

type Key = { key: string; code: string } & Partial<
  Record<"ctrlKey" | "metaKey" | "altKey" | "shiftKey" | "repeat", boolean>
>;

const COMMA: Key = { key: ",", code: "Comma" };
const ONE: Key = { key: "1", code: "Digit1" };
const TWO: Key = { key: "2", code: "Digit2" };
const THREE: Key = { key: "3", code: "Digit3" };
const F: Key = { key: "f", code: "KeyF" };
const Q: Key = { key: "q", code: "KeyQ" };
const PLUS: Key = { key: "+", code: "BracketRight" };
const ZERO: Key = { key: "0", code: "Digit0" };
/** The size's keys on the number pad, with Num Lock. */
const PAD: Key[] = [
  { key: "+", code: "NumpadAdd" },
  { key: "-", code: "NumpadSubtract" },
  { key: "0", code: "Numpad0" },
];

/** Presses `key` where the focus is; whether the window took it, so that
 * nothing else (macOS's menu bar) gets it. */
const type = async (key: Key, at?: EventTarget): Promise<boolean> => {
  let free = true;
  await act(async () => {
    free = fireEvent.keyDown(
      (at ?? document.activeElement ?? document.body) as Element,
      key,
    );
    await Promise.resolve();
  });
  await settle();
  return !free;
};

const ctrl = (key: Key): Key => ({ ...key, ctrlKey: true });
const cmd = (key: Key): Key => ({ ...key, metaKey: true });

/** The backend opens `page`, for a line of macOS's menu bar or of the tray's
 * menu. */
const asks = (page: string) =>
  act(async () => {
    backend.ask({ kind: "page", value: page as AskedPage });
    await Promise.resolve();
  });

/** The tray's "Look at It …" of a collected piece. */
const asksForPiece = () =>
  act(async () => {
    backend.ask({ kind: "piece", value: "piece_1" });
    await Promise.resolve();
  });

/** Files dropped on the window. */
const drop = async (...paths: string[]) => {
  await act(async () => {
    await emit("tauri://drag-drop", { paths, position: { x: 1, y: 1 } });
  });
  await settle();
};

const search = () => screen.getByRole("textbox", { name: "Search History" });

/** The manual's page in its window's frame, once it is there. */
const manualInFrame = async (): Promise<Document> => {
  const inside = await waitFor(() => {
    const doc = document.querySelector("iframe")?.contentDocument;
    if (!doc?.querySelector('meta[name="generator"]')) throw new Error();
    return doc;
  });
  await settle();
  return inside;
};

const dialogs = () => screen.queryAllByRole("dialog").length;

for (const os of ["windows", "linux"] as const) {
  describe(`the windows' keys on ${os}`, () => {
    for (const label of ["main", "settings", "manual", "editor"] as const) {
      test(`Ctrl+, brings the settings forward, Ctrl+1 History, Ctrl+2 the manual and Ctrl+3 the editor, from the window ${label}`, async () => {
        await start(label, os);
        expect(await type(ctrl(COMMA))).toBe(true);
        expect(await type(ctrl(ONE))).toBe(true);
        expect(await type(ctrl(TWO))).toBe(true);
        expect(await type(ctrl(THREE))).toBe(true);
        expect(backend.forward).toEqual([
          "settings",
          "main",
          "manual",
          "editor",
        ]);
        // As the first and the last were left.
        expect(Object.keys(backend.waiting)).toEqual(
          label === "main" ? [] : ["main"],
        );
      });

      test(`Ctrl+Q ends DanyWhere by its Quit, once per press, from the window ${label}`, async () => {
        await start(label, os);
        expect(await type(ctrl(Q))).toBe(true);
        expect(await type({ ...ctrl(Q), repeat: true })).toBe(true);
        expect(callsOf("quitApp")).toEqual([[]]);
        expect(callsOf("answerQuit")).toEqual([[]]);
        expect(backend.forward).toEqual([]);
      });
    }

    // What each key types on German, US, French, Czech and Russian keyboards.
    for (const [what, step, keys] of [
      [
        "Ctrl++ and Ctrl+= larger",
        "larger",
        [
          { key: "+", code: "BracketRight" },
          { key: "=", code: "Equal" },
          { key: "+", code: "Equal", shiftKey: true },
          // German's "=" lies on Shift+0, French's "+" on Shift+"=".
          { key: "=", code: "Digit0", shiftKey: true },
          { key: "=", code: "Minus" },
          { key: "+", code: "NumpadAdd" },
          // Shift+1 on a Swiss keyboard, Shift+3 on a Hungarian one.
          { key: "+", code: "Digit1", shiftKey: true },
          { key: "+", code: "Digit3", shiftKey: true },
          // Hindi's and Thai's have a sign of their own on the key of "=".
          { key: "\u0943", code: "Equal" },
          { key: "\u0E0A", code: "Equal" },
        ],
      ],
      [
        "Ctrl+− smaller",
        "smaller",
        [
          { key: "-", code: "Slash" },
          { key: "-", code: "Minus" },
          { key: "_", code: "Minus", shiftKey: true },
          { key: "-", code: "Digit6" },
          { key: "-", code: "NumpadSubtract" },
          { key: "\u0E02", code: "Minus" },
        ],
      ],
      [
        "Ctrl+0 back to normal",
        "normal",
        [
          { key: "0", code: "Digit0" },
          { key: "0", code: "Numpad0" },
          { key: "à", code: "Digit0" },
          { key: "0", code: "Digit0", shiftKey: true },
          { key: "٠", code: "Digit0" },
        ],
      ],
    ] as [string, ZoomStep, Key[]][]) {
      for (const label of ["main", "settings", "manual", "editor"] as const) {
        test(`${what}, the window ${label} itself`, async () => {
          await start(label, os);
          for (const key of keys) {
            expect(await type(ctrl(key))).toBe(true);
          }
          expect(callsOf("zoomWindow")).toEqual(keys.map(() => [label, step]));
          expect(backend.forward).toEqual([]);
        });
      }
    }

    test("the size's keys work while held, in a field, in a dialog and in the setup", async () => {
      await start("main", os);
      await act(async () => search().focus());
      expect(await type(ctrl(PLUS))).toBe(true);
      expect(await type({ ...ctrl(PLUS), repeat: true })).toBe(true);
      await press(screen.getByRole("button", { name: "Clear…" }));
      expect(await type(ctrl(ZERO))).toBe(true);
      expect(callsOf("zoomWindow")).toEqual([
        ["main", "larger"],
        ["main", "larger"],
        ["main", "normal"],
      ]);
      expect(dialogs()).toBe(1);
    });

    test("the size's keys work in the first setup", async () => {
      await start("main", os, { app: { onboarding_completed: false } });
      expect(await type(ctrl(PLUS))).toBe(true);
      expect(callsOf("zoomWindow")).toEqual([["main", "larger"]]);
    });

    test("without Ctrl, with AltGr and on other keys nothing changes its size", async () => {
      await start("settings", os);
      for (const key of [
        PLUS,
        ZERO,
        { ...ctrl(PLUS), altKey: true },
        { ...ctrl(ZERO), metaKey: true },
        cmd(PLUS),
        // US keyboards: ")" on Shift+0.
        ctrl({ key: ")", code: "Digit0", shiftKey: true }),
        // German keyboards: "ß" and the accent beside it.
        ctrl({ key: "ß", code: "Minus" }),
        ctrl({ key: "´", code: "Equal" }),
        // The number pad without Num Lock: Ctrl+Insert copies.
        ctrl({ key: "Insert", code: "Numpad0" }),
      ]) {
        expect(await type(key)).toBe(false);
      }
      expect(callsOf("zoomWindow")).toEqual([]);
    });

    test("Ctrl+, leaves the settings at the page they show", async () => {
      await start("settings", os);
      await open("About");
      await type(ctrl(COMMA));
      expect(current()).toEqual(["About"]);
    });

    test("Ctrl+F opens History's search, again and again", async () => {
      await start("main", os);
      await type(ctrl(F));
      expectSame(document.activeElement, search());
      // With the focus elsewhere.
      await act(async () => search().blur());
      await type(ctrl(F));
      expectSame(document.activeElement, search());
      // History brought forward another way leaves the focus alone.
      await act(async () => search().blur());
      await type(ctrl(ONE));
      expect(document.activeElement === search()).toBe(false);
    });

    test("Ctrl+F marks what is in the field, so typing begins anew", async () => {
      await start("main", os);
      const field = search() as HTMLInputElement;
      await act(async () => {
        fireEvent.change(field, { target: { value: "invoice" } });
      });
      await type(ctrl(F));
      expect([field.selectionStart, field.selectionEnd]).toEqual([0, 7]);
    });

    test("they work while the focus is in a text field", async () => {
      await start("main", os);
      await act(async () => search().focus());
      await type(ctrl(COMMA));
      expect(backend.forward).toEqual(["settings"]);
    });

    test("other combinations and plain keys stay what they are", async () => {
      await start("settings", os);
      await open("About");
      for (const key of [COMMA, ONE, TWO, F, Q]) {
        for (const with_ of [
          {},
          // AltGr on Windows: "@" is AltGr+Q on a German keyboard.
          { ctrlKey: true, altKey: true },
          { ctrlKey: true, shiftKey: true },
          { ctrlKey: true, metaKey: true },
          { metaKey: true },
          { altKey: true },
        ]) {
          expect(await type({ ...key, ...with_ })).toBe(false);
        }
      }
      expect(current()).toEqual(["About"]);
      expect(backend.forward).toEqual([]);
      expect(callsOf("quitApp")).toEqual([]);
    });

    test("they follow the keyboard's letters, or the key's place where it has none", async () => {
      await start("main", os);
      // French: "&" on the key of 1; A where English has Q.
      await type(ctrl({ key: "&", code: "Digit1" }));
      expect(backend.forward).toEqual(["main"]);
      await type(ctrl({ key: "a", code: "KeyQ" }));
      expect(callsOf("quitApp")).toEqual([]);
      await type(ctrl({ key: "q", code: "KeyA" }));
      expect(callsOf("quitApp").length).toBe(1);
      // Russian: Cyrillic letters on every key.
      await type(ctrl({ key: "б", code: "Comma" }));
      expect(backend.forward).toEqual(["main", "settings"]);
      await type(ctrl({ key: "а", code: "KeyF" }));
      expectSame(document.activeElement, search());
      await type(ctrl({ key: "й", code: "KeyQ" }));
      expect(callsOf("quitApp").length).toBe(2);
      // Hebrew: "/" on the key of Q; Dvorak has "'" there.
      await type(ctrl({ key: "/", code: "KeyQ" }));
      expect(callsOf("quitApp").length).toBe(3);
      await type(ctrl({ key: "'", code: "KeyQ" }));
      await type(ctrl({ key: "/", code: "Slash" }));
      expect(callsOf("quitApp").length).toBe(3);
    });

    test("they work from inside the manual's frame", async () => {
      await start("manual", os);
      const inside = await manualInFrame();
      await type(ctrl(ONE), inside.body);
      await type(ctrl(COMMA), inside.body);
      expect(backend.forward).toEqual(["main", "settings"]);
      await type(ctrl(Q), inside.body);
      expect(callsOf("quitApp")).toEqual([[]]);
      expect(await type(ctrl(PLUS), inside.body)).toBe(true);
      expect(callsOf("zoomWindow")).toEqual([["manual", "larger"]]);
    });

    test("a dialog keeps its own window's page only; Ctrl+Q ends all the same", async () => {
      await start("main", os);
      await press(screen.getByRole("button", { name: "Clear…" }));
      expect(dialogs()).toBe(1);
      expect(await type(ctrl(F))).toBe(true);
      expect(dialogs()).toBe(1);
      expect(document.activeElement === search()).toBe(false);
      expect(await type(ctrl(COMMA))).toBe(true);
      expect(dialogs()).toBe(1);
      expect(backend.forward).toEqual(["main", "settings"]);
      await type(ctrl(Q));
      expect(callsOf("quitApp").length).toBe(1);
    });

    test("the first setup keeps its screen; Ctrl+Q ends all the same", async () => {
      await start("main", os, { app: { onboarding_completed: false } });
      expect(await type(ctrl(COMMA))).toBe(true);
      expect(await type(ctrl(F))).toBe(true);
      expect(backend.forward).toEqual([]);
      expect(callsOf("quitApp")).toEqual([]);
      await type(ctrl(Q));
      expect(callsOf("quitApp").length).toBe(1);
    });
  });
}

const settingsSearch = () =>
  screen.getByRole("combobox", { name: "Search" }) as HTMLInputElement;

for (const [os, held, hint] of [
  ["macos", cmd, "⌘F"],
  ["windows", ctrl, "Ctrl+F"],
  ["linux", ctrl, "Ctrl+F"],
] as const) {
  describe(`the search in the settings on ${os}`, () => {
    test("is the settings' own on every page, never History's", async () => {
      await start("settings", os);
      for (const page of ["General", "Workflow", "Models", "Advanced"]) {
        await open(page);
        // Taken: macOS's menu bar would run it too for a key left to it.
        expect(await type(held(F))).toBe(true);
        expectSame(document.activeElement, settingsSearch());
        expect(current()).toEqual([page]);
      }
      expect(settingsSearch().title).toBe(`Search (${hint})`);
      expect(callsOf("openPage")).toEqual([]);
      expect(backend.forward).toEqual([]);
    });

    test("marks what is typed, and Escape twice gives the focus back", async () => {
      await start("settings", os);
      const from = rows()[1];
      await act(async () => from.focus());
      await type(held(F));
      await act(async () => {
        fireEvent.change(settingsSearch(), { target: { value: "theme" } });
      });
      await type(held(F));
      const { selectionStart, selectionEnd } = settingsSearch();
      expect([selectionStart, selectionEnd]).toEqual([0, 5]);
      await type({ key: "Escape", code: "Escape" });
      expect(settingsSearch().value).toBe("");
      await type({ key: "Escape", code: "Escape" });
      expectSame(document.activeElement, from);
    });

    test("does nothing under a dialog, and brings no other window", async () => {
      await start("settings", os);
      await open("Workflow");
      await press(
        document.querySelector(
          '[data-workflow-bar] [aria-haspopup="dialog"]',
        ) as Element,
      );
      expect(dialogs()).toBe(1);
      const at = document.activeElement;
      expect(await type(held(F))).toBe(true);
      expectSame(document.activeElement, at);
      expect(dialogs()).toBe(1);
      expect(backend.forward).toEqual([]);
    });

    test("comes from the menu bar over the page they show", async () => {
      await start("settings", os);
      await open("About");
      await asks("settings_search");
      await settle();
      expectSame(document.activeElement, settingsSearch());
      expect(current()).toEqual(["About"]);
    });

    test("leaves the key to a field that records one", async () => {
      await start("settings", os);
      await open("App Settings");
      await press(screen.getByRole("button", { name: FIELD }));
      await type(held(F));
      expect(document.activeElement === settingsSearch()).toBe(false);
      expect(backend.forward).toEqual([]);
    });

    test("in a window too narrow for the sidebar opens it over the page", async () => {
      await start("settings", os);
      const opens = document.querySelector("[data-opens-sidebar]") as Element;
      const input = settingsSearch();
      const shows = () => opens.getAttribute("aria-expanded") === "true";
      input.getClientRects = () =>
        (shows() ? [new DOMRect(0, 0, 9, 9)] : []) as unknown as DOMRectList;
      const from = document.querySelector<HTMLElement>(
        "[data-scrolls-page] button",
      ) as HTMLElement;
      await act(async () => from.focus());
      await type(held(F));
      expect(shows()).toBe(true);
      expectSame(document.activeElement, input);
      await type({ key: "Escape", code: "Escape" });
      expect(shows()).toBe(false);
      expectSame(document.activeElement, from);
    });
  });
}

/** The manual's page with Starlight's search, as far as the app asks it. */
const WITH_SEARCH = manualPage(
  "<site-search><button data-open-modal>Search</button>" +
    '<dialog><input value="old"></dialog></site-search>',
);

for (const [os, held] of [
  ["macos", cmd],
  ["windows", ctrl],
  ["linux", ctrl],
] as const) {
  describe(`the search in the manual window on ${os}`, () => {
    const startSearchable = async () => {
      serveManualPages({ "/manual/": WITH_SEARCH });
      await start("manual", os);
      const inside = await manualInFrame();
      const opened: string[] = [];
      inside
        .querySelector("button[data-open-modal]")
        ?.addEventListener("click", () => {
          opened.push("search");
          inside.querySelector("dialog")?.setAttribute("open", "");
        });
      return { inside, opened };
    };

    test("is the manual's, wherever the focus is, never History's", async () => {
      const { inside, opened } = await startSearchable();
      // Taken: macOS's menu bar would search History for a key left to it.
      expect(await type(held(F))).toBe(true);
      expect(opened).toEqual(["search"]);
      inside.querySelector("dialog")?.removeAttribute("open");
      expect(await type(held(F), inside.body)).toBe(true);
      expect(opened).toEqual(["search", "search"]);
      expect(callsOf("openPage")).toEqual([]);
      expect(backend.forward).toEqual([]);
    });

    test("opens from the menu bar too", async () => {
      const { opened } = await startSearchable();
      await asks("manual_search");
      await settle();
      expect(opened).toEqual(["search"]);
    });

    test("pressed again has the cursor back in the field", async () => {
      const { inside, opened } = await startSearchable();
      await type(held(F));
      await type(held(F));
      expect(opened).toEqual(["search"]);
      expectSame(inside.activeElement, inside.querySelector("input"));
    });
  });
}

for (const [os, english, german] of [
  ["windows", "Manual (Ctrl+2)", "Handbuch (Strg+2)"],
  ["linux", "Manual (Ctrl+2)", "Handbuch (Strg+2)"],
  ["macos", "Manual (⌘2)", "Handbuch (⌘2)"],
] as const) {
  test(`the footer's button opens the manual and names its key on ${os}`, async () => {
    await start("main", os);
    const button = () =>
      screen.getByRole("button", { name: /^(Manual|Handbuch)$/ });
    expect(button().getAttribute("title")).toBe(english);
    await press(button());
    expect(backend.forward).toEqual(["manual"]);
    expect(backend.waiting).toEqual({});
    await act(async () => {
      await switchTestLanguage("de");
    });
    expect(button().getAttribute("title")).toBe(german);
  });
}

for (const [os, english, german] of [
  ["windows", "Settings (Ctrl+,)", "Einstellungen (Strg+,)"],
  ["linux", "Settings (Ctrl+,)", "Einstellungen (Strg+,)"],
  ["macos", "Settings (⌘,)", "Einstellungen (⌘,)"],
] as const) {
  test(`the gear in History's head opens the settings and names its key on ${os}`, async () => {
    await start("main", os);
    const gear = () =>
      screen.getByRole("button", { name: /^(Settings|Einstellungen)$/ });
    expect(gear().getAttribute("title")).toBe(english);
    await press(gear());
    expect(backend.forward).toEqual(["settings"]);
    await act(async () => {
      await switchTestLanguage("de");
    });
    expect(gear().getAttribute("title")).toBe(german);
  });
}

for (const os of ["windows", "linux", "macos"] as const) {
  describe(`a field that records a combination, on ${os}`, () => {
    for (const keyboard of ["handy_keys", "tauri"] as const) {
      test(`gets the window's keys itself (${keyboard})`, async () => {
        await start("settings", os, {
          app: { keyboard_implementation: keyboard },
        });
        await open("App Settings");
        await press(screen.getByRole("button", { name: FIELD }));
        const main = os === "macos" ? cmd : ctrl;
        for (const key of [COMMA, ONE, F, Q, PLUS, ZERO, ...PAD]) {
          // Taken, so that macOS's menu bar doesn't get it either.
          expect(await type(main(key))).toBe(true);
        }
        expect(current()).toEqual(["General"]);
        expect(backend.forward).toEqual([]);
        expect(callsOf("quitApp")).toEqual([]);
        expect(callsOf("zoomWindow")).toEqual([]);
        // It listens still.
        expect(screen.queryAllByRole("button", { name: LISTENS }).length).toBe(
          1,
        );
      });
    }

    test("gives them back once it is over", async () => {
      await start("settings", os);
      await open("App Settings");
      await press(screen.getByRole("button", { name: FIELD }));
      expect(screen.queryAllByRole("button", { name: LISTENS }).length).toBe(1);
      await act(async () => {
        fireEvent.mouseDown(document.body);
        fireEvent.pointerDown(document.body);
      });
      await settle();
      expect(screen.queryAllByRole("button", { name: LISTENS }).length).toBe(0);
      const main = os === "macos" ? cmd : ctrl;
      expect(await type(main(ONE))).toBe(os !== "macos");
      expect(backend.forward).toEqual(os === "macos" ? [] : ["main"]);
    });
  });
}

describe("the windows beside macOS's menu bar", () => {
  for (const label of ["main", "settings", "manual", "editor"] as const) {
    test(`leave the keys to it, the window ${label}`, async () => {
      await start(label, "macos");
      for (const key of [COMMA, ONE, TWO, THREE, F, Q, PLUS, ZERO, ...PAD]) {
        // The settings and the editor search themselves.
        const own = ["settings", "editor"].includes(label) && key === F;
        expect([key.code, await type(cmd(key))]).toEqual([key.code, own]);
        expect(await type(ctrl(key))).toBe(false);
      }
      expect(backend.forward).toEqual([]);
      expect(callsOf("quitApp")).toEqual([]);
    });
  }

  // What WebKit tells the page of ⌘?, by the keyboard: with ⌘ held, most say
  // "/" for Shift and the key of "?", and those with "?" on the key beside "0"
  // another sign.
  for (const [keyboard, key] of [
    ["US", { key: "/", code: "Slash", shiftKey: true }],
    ["German", { key: "/", code: "Minus", shiftKey: true }],
    ["French", { key: "?", code: "KeyM", shiftKey: true }],
    ["Swedish", { key: "+", code: "Minus", shiftKey: true }],
    ["Spanish", { key: "'", code: "Minus", shiftKey: true }],
    ["Turkish", { key: "*", code: "Minus", shiftKey: true }],
  ] as const) {
    describe(`⌘? on a ${keyboard} keyboard`, () => {
      test("opens the manual, again and again, and never macOS's Help menu", async () => {
        await start("settings", "macos");
        await open("Models");
        for (let time = 0; time < 3; time += 1) {
          // Taken: macOS would open its Help menu for a key left to it.
          expect(await type(cmd(key))).toBe(true);
        }
        expect(backend.forward).toEqual(["manual", "manual", "manual"]);
        // The setting one asks about stays in sight.
        expect(current()).toEqual(["Models"]);
        expect(callsOf("openPage")).toEqual([
          ["manual"],
          ["manual"],
          ["manual"],
        ]);
      });

      test("opens it from History too", async () => {
        await start("main", "macos");
        expect(await type(cmd(key))).toBe(true);
        expect(backend.forward).toEqual(["manual"]);
        // Where one read last.
        expect(backend.waiting).toEqual({});
      });

      test("does nothing in the first setup", async () => {
        await start("main", "macos", { app: { onboarding_completed: false } });
        expect(await type(cmd(key))).toBe(true);
        expect(callsOf("openPage")).toEqual([]);
      });
    });
  }

  test("⌘/ and ⌥⌘? stay what they are", async () => {
    await start("main", "macos");
    const slash = { key: "/", code: "Slash" };
    expect(await type(cmd(slash))).toBe(false);
    expect(await type({ ...cmd(slash), shiftKey: true, altKey: true })).toBe(
      false,
    );
    // ⌘+ on a Swedish and on an English keyboard, ⇧⌘- on an English one.
    for (const key of [
      { key: "+", code: "Minus" },
      { key: "+", code: "Equal", shiftKey: true },
      { key: "-", code: "Minus", shiftKey: true },
      { key: "_", code: "Minus", shiftKey: true },
    ]) {
      expect(await type(cmd(key))).toBe(false);
    }
    expect(callsOf("openPage")).toEqual([]);
  });

  test("keep the pages' keys from it in the first setup, never ⌘Q", async () => {
    await start("main", "macos", { app: { onboarding_completed: false } });
    for (const key of [COMMA, ONE, TWO, F]) {
      expect(await type(cmd(key))).toBe(true);
    }
    expect(await type(cmd(Q))).toBe(false);
  });

  test("show each page it asks for", async () => {
    await start("settings", "macos");
    await asks("about");
    expect(current()).toEqual(["About"]);
    await asks("server");
    expect(current()).toEqual(["Server"]);
    await asks("settings");
    expect(current()).toEqual(["Server"]);
    // The other windows'.
    await asks("manual");
    await asks("history_search");
    expect(current()).toEqual(["Server"]);
    expect(backend.forward).toEqual([
      "settings",
      "settings",
      "settings",
      "manual",
      "main",
    ]);
  });

  test("Report a Problem opens the report on the page About", async () => {
    mockCommand(
      "getProblemReport",
      async () =>
        ({ lines: [], form_address: "https://example.org/" }) as never,
    );
    await start("settings", "macos");
    await asks("report_problem");
    expect(current()).toEqual(["About"]);
    expect(dialogs()).toBe(1);
    expect(callsOf("getProblemReport")).toEqual([[null]]);
  });
});

// A dialog has text nobody saved yet, so no way to another page of its window
// takes it away: not a key's, a menu line's nor the tray's. They all come
// through one place (`openLocation`).
for (const os of ["windows", "linux", "macos"] as const) {
  describe(`an open dialog on ${os}`, () => {
    const TYPED = "Half a na";

    /** Half a name typed for a new profile. */
    const typeName = async (): Promise<HTMLInputElement> => {
      await start("settings", os);
      await open("Profile Settings");
      await press(screen.getByRole("button", { name: "New Profile" }));
      const field = within(screen.getByRole("dialog")).getByRole(
        "textbox",
      ) as HTMLInputElement;
      await act(async () => {
        fireEvent.change(field, { target: { value: TYPED } });
      });
      return field;
    };

    const stays = (field: HTMLInputElement, page: string[]) => {
      expect(field.isConnected).toBe(true);
      expect(field.value).toBe(TYPED);
      expect(dialogs()).toBe(1);
      expect(current()).toEqual(page);
    };

    for (const page of [
      "history",
      "history_search",
      "settings",
      "server",
      "manual",
      "about",
      "report_problem",
    ]) {
      test(`stays with its text where ${page} is asked for`, async () => {
        const field = await typeName();
        const shown = current();
        await asks(page);
        await settle();
        stays(field, shown);
        // The window comes forward all the same, History over it.
        expect(backend.forward).toEqual([
          page.startsWith("history")
            ? "main"
            : page === "manual"
              ? "manual"
              : "settings",
        ]);
        expect(callsOf("getProblemReport")).toEqual([]);
      });
    }

    test("stays where the tray asks for a collected piece, which isn't shown later either", async () => {
      const field = await typeName();
      const shown = current();
      await asksForPiece();
      await settle();
      stays(field, shown);
      expect(useCollectedPieceRequest.getState().pending).toBe(false);
      expect(useCollectedPieceRequest.getState().piece).toBeNull();
    });

    test("closed, the page asked for shows, and none asked for before", async () => {
      await typeName();
      const shown = current();
      for (const page of ["server", "about"]) {
        await asks(page);
      }
      await press(
        within(screen.getByRole("dialog")).getByRole("button", {
          name: "Cancel",
        }),
      );
      await settle();
      expect(current()).toEqual(shown);
      await asks("about");
      expect(current()).toEqual(["About"]);
    });

    test("over History, files dropped are transcribed all the same", async () => {
      mockCommand("transcribeFile", async () => ok(null) as never);
      await start("main", os);
      await press(screen.getByRole("button", { name: "Clear…" }));
      await drop("/made/up.wav");
      expect(dialogs()).toBe(1);
      expect(callsOf("transcribeFile")).toEqual([["/made/up.wav"]]);
      expect(backend.forward).toEqual([]);
    });
  });
}

// "What's New" after an update carries no user input, so an ask for History
// dismisses it like its Close button and shows the list in the same turn,
// unless another, protected dialog is open alongside it. The settings come in
// their own window, over which it doesn't lie.
for (const os of ["windows", "linux", "macos"] as const) {
  describe(`What's New after an update on ${os}`, () => {
    const startWithNews = async () => {
      await start("main", os, { news: async () => NEWS_AFTER_UPDATE });
      expect(dialogs()).toBe(1);
    };

    test("a menu or tray request for History closes it", async () => {
      await startWithNews();
      await asks("history");
      await settle();
      expect(dialogs()).toBe(0);
      expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
    });

    test("one for the search closes it and focuses the search", async () => {
      await startWithNews();
      await asks("history_search");
      await settle();
      expect(dialogs()).toBe(0);
      expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
      expectSame(document.activeElement, search());
    });

    test("one for the settings leaves it, unread still", async () => {
      await startWithNews();
      for (const page of ["about", "settings", "manual", "server"]) {
        await asks(page);
      }
      await asksForPiece();
      await settle();
      expect(backend.forward).toEqual([
        "settings",
        "settings",
        "manual",
        "settings",
        "settings",
      ]);
      expect(dialogs()).toBe(1);
      expect(callsOf("updateNewsSeen")).toEqual([]);
    });

    test("files dropped on the window close it and are transcribed", async () => {
      mockCommand("transcribeFile", async () => ok(null) as never);
      await startWithNews();
      await drop("/made/up.wav");
      expect(dialogs()).toBe(0);
      expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
      expect(callsOf("transcribeFile")).toEqual([["/made/up.wav"]]);
    });

    test("it stays with a protected dialog beside it", async () => {
      let resolveNews!: (value: UpdateNotesShown) => void;
      await start("main", os, {
        news: () =>
          new Promise<UpdateNotesShown>((resolve) => {
            resolveNews = resolve;
          }),
      });
      await press(screen.getByRole("button", { name: "Clear…" }));
      await act(async () => resolveNews(NEWS_AFTER_UPDATE));
      await settle();
      expect(dialogs()).toBe(2);
      await asks("history");
      await asks("history_search");
      expect(dialogs()).toBe(2);
      expect(callsOf("updateNewsSeen")).toEqual([]);
    });
  });
}

// A start without a window (the restart after a package manager's update)
// opens "What's New" where nobody sees it. The click that brings the window
// there leaves it to be read.
for (const os of ["windows", "linux", "macos"] as const) {
  describe(`What's New in a window that wasn't on the screen on ${os}`, () => {
    const startUnseen = async () => {
      await start("main", os, { news: async () => NEWS_AFTER_UPDATE });
      expect(dialogs()).toBe(1);
      backend.shown = false;
    };
    const closeNews = async () => {
      await press(
        within(screen.getByRole("dialog")).getByRole("button", {
          name: "Close",
        }),
      );
      await settle();
    };

    test("stays over History until it is closed", async () => {
      await startUnseen();
      await asks("history");
      await settle();
      expect(dialogs()).toBe(1);
      expect(callsOf("updateNewsSeen")).toEqual([]);
      await closeNews();
      expect(dialogs()).toBe(0);
      expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
    });

    test("gives way to the next request, once the window is on the screen", async () => {
      await startUnseen();
      await asks("history");
      backend.shown = true;
      await asks("history");
      await settle();
      expect(dialogs()).toBe(0);
      expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
    });

    test("keeps the cursor from History's search until it is closed", async () => {
      await startUnseen();
      const news = screen.getByRole("dialog");
      await asks("history_search");
      await settle();
      expect(news.contains(document.activeElement)).toBe(true);
      await closeNews();
      expectSame(document.activeElement, search());
    });
  });
}

describe("window keys while What's New is open", () => {
  for (const os of ["windows", "linux"] as const) {
    for (const [name, key, closed] of [
      ["Ctrl+F", F, true],
      ["Ctrl+1", ONE, true],
      ["Ctrl+,", COMMA, false],
    ] as const) {
      test(`${name} ${closed ? "closes it" : "opens the settings beside it"} on ${os}`, async () => {
        await start("main", os, { news: async () => NEWS_AFTER_UPDATE });
        expect(dialogs()).toBe(1);
        expect(await type(ctrl(key))).toBe(true);
        expect(dialogs()).toBe(closed ? 0 : 1);
        expect(callsOf("updateNewsSeen").length).toBe(closed ? 1 : 0);
        expect(backend.forward).toEqual([closed ? "main" : "settings"]);
      });
    }
  }
});

// A field that saves as it is left (`onBlur`) saves too where any ask for
// another page takes it off the page, and before DanyWhere quits: a page
// taken away tells its fields nothing.
describe("a field that saves as it is left", () => {
  const TYPED = "wss://typed.example";

  /** Opens the page Server and types an address, the field focused still. */
  const typeAddress = async (
    os: TestOsType,
    app: Record<string, unknown> = {},
  ): Promise<HTMLInputElement> => {
    await start("settings", os, {
      app: { server_kind: "danywhere", server_address: "", ...app },
    });
    await open("App Settings");
    await open("Server");
    const field = screen.getByLabelText("Address") as HTMLInputElement;
    await enter(field, TYPED);
    expect(callsOf("changeServerAddressSetting")).toEqual([]);
    return field;
  };

  const enter = (field: HTMLElement, value: string) =>
    act(async () => {
      field.focus();
      fireEvent.change(field, { target: { value } });
    });

  const emits = async (send: () => void): Promise<void> => {
    await act(async () => {
      send();
      await Promise.resolve();
    });
    await settle();
  };

  /** The saving and the Quit, in the order the backend hears them. */
  const heard = (...names: string[]) =>
    commandCalls()
      .map((call) => call.command)
      .filter((name) => names.includes(name));

  for (const os of ["windows", "linux"] as const) {
    // The page stays under the window that comes forward, and so does the
    // field with its text.
    for (const [name, key] of [
      ["Ctrl+1", ONE],
      ["Ctrl+2", TWO],
      ["Ctrl+,", COMMA],
    ] as const) {
      test(`keeps the cursor at ${name}, which changes no page here, on ${os}`, async () => {
        const field = await typeAddress(os);
        await type(ctrl(key));
        expectSame(document.activeElement, field);
        expect(field.value).toBe(TYPED);
        expect(callsOf("changeServerAddressSetting")).toEqual([]);
      });
    }

    test(`saves as Ctrl+F takes the cursor into the search on ${os}`, async () => {
      const field = await typeAddress(os);
      await type(ctrl(F));
      expectSame(document.activeElement, settingsSearch());
      expect(field.value).toBe(TYPED);
      expect(callsOf("changeServerAddressSetting")).toEqual([[TYPED]]);
    });

    test(`saves before Ctrl+Q quits on ${os}`, async () => {
      await typeAddress(os);
      let answer = () => {};
      mockCommand("changeServerAddressSetting", async () => {
        await new Promise<void>((resolve) => (answer = resolve));
        return ok(null);
      });
      await type(ctrl(Q));
      // Not before the backend has stored it.
      expect(heard("changeServerAddressSetting", "answerQuit")).toEqual([
        "changeServerAddressSetting",
      ]);
      await act(async () => answer());
      await settle();
      expect(heard("changeServerAddressSetting", "answerQuit")).toEqual([
        "changeServerAddressSetting",
        "answerQuit",
      ]);
    });
  }

  // A Quit asked for in the main window asks this one as well.
  test("saves before a Quit asked for in the other window", async () => {
    await typeAddress("linux");
    await emits(() => emitEvent("quitAsked", null));
    expect(callsOf("quitApp")).toEqual([]);
    expect(heard("changeServerAddressSetting", "answerQuit")).toEqual([
      "changeServerAddressSetting",
      "answerQuit",
    ]);
  });

  for (const os of ["windows", "linux", "macos"] as const) {
    test(`saves where any page is asked for on ${os}`, async () => {
      await typeAddress(os);
      await asks("about");
      await settle();
      expect(current()).toEqual(["About"]);
      expect(callsOf("changeServerAddressSetting")).toEqual([[TYPED]]);
    });

    test(`keeps the cursor where the page stays on ${os}`, async () => {
      const field = await typeAddress(os);
      await asks("server");
      await settle();
      expectSame(document.activeElement, field);
      expect(field.value).toBe(TYPED);
      expect(callsOf("changeServerAddressSetting")).toEqual([]);
    });
  }

  test("keeps the cursor at ⌘? on macOS, which shows the manual in its window", async () => {
    const field = await typeAddress("macos");
    expect(await type(cmd({ key: "/", code: "Minus", shiftKey: true }))).toBe(
      true,
    );
    await settle();
    expect(backend.forward).toEqual(["manual"]);
    expect(current()).toEqual(["Server"]);
    expectSame(document.activeElement, field);
    expect(field.value).toBe(TYPED);
    expect(callsOf("changeServerAddressSetting")).toEqual([]);
  });

  test("a row of the sidebar pressed by keyboard keeps the focus", async () => {
    await start("settings", "linux");
    const row = rows().find((each) => each.textContent === "About")!;
    await act(async () => row.focus());
    await press(row);
    expect(current()).toEqual(["About"]);
    expect(document.activeElement?.textContent).toBe("About");
  });

  test("Ctrl+1 on History leaves the cursor in the search", async () => {
    await start("main", "linux");
    await act(async () => search().focus());
    await type(ctrl(ONE));
    expectSame(document.activeElement, search());
  });

  test("saves before the menu bar's Quit quits on macOS", async () => {
    await typeAddress("macos");
    // ⌘Q goes to the menu bar, whose Quit asks the window first.
    expect(await type(cmd(Q))).toBe(false);
    expect(callsOf("quitApp")).toEqual([]);
    await emits(() => emitEvent("quitAsked", null));
    expect(heard("changeServerAddressSetting", "answerQuit")).toEqual([
      "changeServerAddressSetting",
      "answerQuit",
    ]);
  });

  // The tray's menu asks as the menu bar does, on every system, whatever the
  // window shows and whether it shows at all.
  for (const os of ["windows", "linux", "macos"] as const) {
    test(`saves before the tray's Quit quits on ${os}, the window closed`, async () => {
      await typeAddress(os);
      const hidden = Object.getOwnPropertyDescriptor(document, "hidden");
      Object.defineProperty(document, "hidden", {
        configurable: true,
        get: () => true,
      });
      try {
        // WebKit sends the field `blur` alone when its window goes, which
        // React's `onBlur` doesn't hear.
        await act(async () => {
          document.activeElement?.dispatchEvent(new FocusEvent("blur"));
          window.dispatchEvent(new Event("blur"));
        });
        expect(callsOf("changeServerAddressSetting")).toEqual([]);
        await emits(() => emitEvent("quitAsked", null));
      } finally {
        if (hidden) Object.defineProperty(document, "hidden", hidden);
        else delete (document as { hidden?: boolean }).hidden;
      }
      expect(callsOf("changeServerAddressSetting")).toEqual([[TYPED]]);
      expect(heard("changeServerAddressSetting", "answerQuit")).toEqual([
        "changeServerAddressSetting",
        "answerQuit",
      ]);
    });
  }

  test("the tray's Quit quits while a dialog is open", async () => {
    await start("main", "linux");
    await press(screen.getByRole("button", { name: "Clear…" }));
    expect(dialogs()).toBe(1);
    await emits(() => emitEvent("quitAsked", null));
    expect(callsOf("answerQuit")).toEqual([[]]);
  });

  test("the menu bar's Quit quits at once where nothing is typed", async () => {
    await start("main", "macos", { app: { onboarding_completed: false } });
    await emits(() => emitEvent("quitAsked", null));
    expect(callsOf("answerQuit")).toEqual([[]]);
  });

  test("a Sharplight server's key is saved before the Quit", async () => {
    await start("settings", "linux", { app: { server_kind: "sharplight" } });
    await open("App Settings");
    await open("Server");
    await enter(screen.getByLabelText("Access Key"), "typed-key");
    await type(ctrl(Q));
    expect(heard("setSharplightAccessKey", "answerQuit")).toEqual([
      "setSharplightAccessKey",
      "answerQuit",
    ]);
  });

  test("a provider's address and its emptied model are saved before the Quit", async () => {
    await start("settings", "linux", {
      defaults: {
        post_process_provider_id: "custom",
        post_process_providers: [
          {
            id: "custom",
            label: "Custom",
            base_url: "https://old.example/v1",
            allow_base_url_edit: true,
          },
        ],
        post_process_models: { custom: "old-model" },
      },
    });
    await open("Post Process");
    await press(screen.getByRole("button", { name: "All providers …" }));
    await enter(
      screen.getByDisplayValue("https://old.example/v1"),
      "https://new.example/v1",
    );
    await type(ctrl(Q));
    expect(heard("setProfileEntry", "answerQuit")).toEqual([
      "setProfileEntry",
      "setProfileEntry",
      "answerQuit",
    ]);
    expect(callsOf("setProfileEntry").map((call) => call[1])).toEqual([
      "post_process_providers",
      "post_process_models",
    ]);
  });

  test("a Quit doesn't wait for ever for a saving", async () => {
    await typeAddress("linux");
    let answer = () => {};
    mockCommand(
      "changeServerAddressSetting",
      () =>
        new Promise((resolve) => {
          answer = () => resolve({ status: "ok", data: null });
        }),
    );
    await type(ctrl(Q));
    expect(callsOf("answerQuit")).toEqual([]);
    await waitFor(() => expect(callsOf("answerQuit")).toEqual([[]]), {
      timeout: 4000,
    });
    // The savings under way are the module's, which every test file shares:
    // one left without an answer would hold the next test's up.
    await act(async () => answer());
  });
});
