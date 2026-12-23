// DanyWhere: the window's own keys on Windows and Linux: Ctrl+, opens the
// settings, Ctrl+1 History, Ctrl+F its search, Ctrl+Q ends DanyWhere as the
// tray's Quit does. On macOS the menu bar has them (⌘,, ⌘1, ⌘F, ⌘Q) and asks
// the window for its pages; the window only keeps a key from the menu bar
// where it is a field's or the first setup runs, and takes ⌘? itself, which
// macOS has for its Help menu. The keys are the window's: it
// hears them only while it is in front, and nothing is registered for them.
import { afterEach, describe, expect, test } from "bun:test";
import {
  act,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { emit } from "@tauri-apps/api/event";
import type { ClearCount, SettingsPage, UpdateNotesShown } from "@/bindings";
import App from "./App";
import {
  listenForPieceRequests,
  useCollectedPieceRequest,
} from "@/stores/collectedPieceRequest";
import { listenForPageRequests } from "@/stores/navigationRequestStore";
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

/** What clearing History would delete. */
const COUNT: ClearCount = {
  entries: 3,
  saved: 0,
  newest: 9,
  set_aside: 0,
};
/** The window listening for the pages the backend asks it for, as
 * `main.tsx` has it listen. */
let unlisten: (() => void) | undefined;
afterEach(() => {
  unlisten?.();
  unlisten = undefined;
});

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

const start = async (
  os: TestOsType,
  app: Record<string, unknown> = {},
  defaults: Record<string, unknown> = {},
  news: () => Promise<UpdateNotesShown> = async () => NO_NEWS,
): Promise<void> => {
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
  unlisten = await listenForPageRequests();
  // The backend asks the window for the page (`tray_menu::open`).
  mockCommand("openPage", async (page) => {
    emitEvent("showSettingsPage", { page, window_was_shown: true });
  });
  mockCommand("getNewsAfterUpdate", news);
  await renderPage(<App />, {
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

/** The sidebar's row of the page shown. */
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
const F: Key = { key: "f", code: "KeyF" };
const Q: Key = { key: "q", code: "KeyQ" };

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

/** The backend asks the window for `page`, as for a line of macOS's menu bar
 * or of the tray's menu; `windowWasShown` as it found the window before. */
const asks = (page: string, windowWasShown = true) =>
  act(async () => {
    emitEvent("showSettingsPage", {
      page: page as SettingsPage,
      window_was_shown: windowWasShown,
    });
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

for (const os of ["windows", "linux"] as const) {
  describe(`the window's keys on ${os}`, () => {
    test("Ctrl+, opens the settings and Ctrl+1 History, from any page", async () => {
      await start(os);
      await open("About");
      expect(await type(ctrl(COMMA))).toBe(true);
      expect(current()).toEqual(["General"]);
      expect(await type(ctrl(ONE))).toBe(true);
      expect(current()).toEqual(["History"]);
    });

    test("Ctrl+F opens History's search, again and again", async () => {
      await start(os);
      await open("Models");
      await type(ctrl(F));
      expect(current()).toEqual(["History"]);
      expectSame(document.activeElement, search());
      // Already on History, with the focus elsewhere.
      await act(async () => search().blur());
      await type(ctrl(F));
      expectSame(document.activeElement, search());
      // History opened another way leaves the focus alone.
      await open("About");
      await type(ctrl(ONE));
      expect(document.activeElement === search()).toBe(false);
    });

    test("Ctrl+F marks what is in the field, so typing begins anew", async () => {
      await start(os);
      const field = search() as HTMLInputElement;
      await act(async () => {
        fireEvent.change(field, { target: { value: "invoice" } });
      });
      await type(ctrl(F));
      expect([field.selectionStart, field.selectionEnd]).toEqual([0, 7]);
    });

    test("Ctrl+Q ends DanyWhere by its Quit, once per press", async () => {
      await start(os);
      expect(await type(ctrl(Q))).toBe(true);
      expect(await type({ ...ctrl(Q), repeat: true })).toBe(true);
      expect(callsOf("quitApp")).toEqual([[]]);
    });

    test("they work while the focus is in a text field", async () => {
      await start(os);
      await act(async () => search().focus());
      await type(ctrl(COMMA));
      expect(current()).toEqual(["General"]);
    });

    test("other combinations and plain keys stay what they are", async () => {
      await start(os);
      await open("About");
      for (const key of [COMMA, ONE, F, Q]) {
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
      expect(callsOf("quitApp")).toEqual([]);
    });

    test("they follow the keyboard's letters, or the key's place where it has none", async () => {
      await start(os);
      await open("About");
      // French: "&" on the key of 1; A where English has Q.
      await type(ctrl({ key: "&", code: "Digit1" }));
      expect(current()).toEqual(["History"]);
      await type(ctrl({ key: "a", code: "KeyQ" }));
      expect(callsOf("quitApp")).toEqual([]);
      await type(ctrl({ key: "q", code: "KeyA" }));
      expect(callsOf("quitApp").length).toBe(1);
      // Russian: Cyrillic letters on every key.
      await type(ctrl({ key: "б", code: "Comma" }));
      expect(current()).toEqual(["General"]);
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
      await start(os);
      await open("Manual");
      const inside = await waitFor(() => {
        const doc = document.querySelector("iframe")?.contentDocument;
        if (!doc?.querySelector('meta[name="generator"]')) throw new Error();
        return doc;
      });
      await settle();
      await type(ctrl(COMMA), inside.body);
      expect(current()).toEqual(["General"]);
    });

    test("an open dialog keeps its page; Ctrl+Q ends all the same", async () => {
      await start(os);
      await press(screen.getByRole("button", { name: "Clear…" }));
      expect(screen.queryAllByRole("dialog").length).toBe(1);
      for (const key of [COMMA, F]) {
        expect(await type(ctrl(key))).toBe(true);
        expect(screen.queryAllByRole("dialog").length).toBe(1);
        expect(current()).toEqual(["History"]);
      }
      await type(ctrl(Q));
      expect(callsOf("quitApp").length).toBe(1);
    });

    test("the first setup keeps its screen; Ctrl+Q ends all the same", async () => {
      await start(os, { onboarding_completed: false });
      expect(await type(ctrl(COMMA))).toBe(true);
      expect(await type(ctrl(F))).toBe(true);
      expect(screen.queryAllByRole("navigation").length).toBe(0);
      expect(callsOf("quitApp")).toEqual([]);
      await type(ctrl(Q));
      expect(callsOf("quitApp").length).toBe(1);
    });

    test("the sidebar's gear opens the settings and names its key", async () => {
      await start(os);
      const gear = screen.getByRole("button", { name: /^Settings \(/ });
      expect(gear.getAttribute("aria-label")).toBe("Settings (Ctrl+,)");
      await press(gear);
      expect(current()).toEqual(["General"]);
      await act(async () => {
        await switchTestLanguage("de");
      });
      expect(
        screen.getAllByRole("button", { name: "Einstellungen (Strg+,)" })
          .length,
      ).toBe(1);
    });
  });
}

for (const os of ["windows", "linux", "macos"] as const) {
  describe(`a field that records a combination, on ${os}`, () => {
    for (const keyboard of ["handy_keys", "tauri"] as const) {
      test(`gets the window's keys itself (${keyboard})`, async () => {
        await start(os, { keyboard_implementation: keyboard });
        await open("App Settings");
        await press(screen.getByRole("button", { name: FIELD }));
        const main = os === "macos" ? cmd : ctrl;
        for (const key of [COMMA, ONE, F, Q]) {
          // Taken, so that macOS's menu bar doesn't get it either.
          expect(await type(main(key))).toBe(true);
        }
        expect(current()).toEqual(["General"]);
        expect(callsOf("quitApp")).toEqual([]);
        // It listens still.
        expect(screen.queryAllByRole("button", { name: LISTENS }).length).toBe(
          1,
        );
      });
    }

    test("gives them back once it is over", async () => {
      await start(os);
      await open("App Settings");
      await press(screen.getByRole("button", { name: FIELD }));
      expect(screen.queryAllByRole("button", { name: LISTENS }).length).toBe(1);
      await act(async () => {
        fireEvent.mouseDown(document.body);
        fireEvent.pointerDown(document.body);
      });
      await settle();
      expect(screen.queryAllByRole("button", { name: LISTENS }).length).toBe(0);
      await open("About");
      const main = os === "macos" ? cmd : ctrl;
      expect(await type(main(COMMA))).toBe(os !== "macos");
      expect(current()).toEqual(os === "macos" ? ["About"] : ["General"]);
    });
  });
}

describe("the window beside macOS's menu bar", () => {
  test("leaves the keys to it", async () => {
    await start("macos");
    await open("About");
    for (const key of [COMMA, ONE, TWO, F, Q]) {
      expect(await type(cmd(key))).toBe(false);
      expect(await type(ctrl(key))).toBe(false);
    }
    expect(current()).toEqual(["About"]);
    expect(callsOf("quitApp")).toEqual([]);
    expect(
      screen.queryAllByRole("button", { name: /^Settings \(/ }).length,
    ).toBe(0);
  });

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
        await start("macos");
        for (let time = 0; time < 3; time += 1) {
          await open("About");
          // Taken: macOS would open its Help menu for a key left to it.
          expect(await type(cmd(key))).toBe(true);
          expect(current()).toEqual(["Manual"]);
        }
        expect(callsOf("openPage")).toEqual([
          ["manual"],
          ["manual"],
          ["manual"],
        ]);
      });

      test("does nothing over a dialog", async () => {
        await start("macos");
        await press(screen.getByRole("button", { name: "Clear…" }));
        expect(await type(cmd(key))).toBe(true);
        expect(screen.queryAllByRole("dialog").length).toBe(1);
        expect(current()).toEqual(["History"]);
      });

      test("does nothing in the first setup", async () => {
        await start("macos", { onboarding_completed: false });
        expect(await type(cmd(key))).toBe(true);
        expect(callsOf("openPage")).toEqual([]);
      });
    });
  }

  test("⌘/ and ⌥⌘? stay what they are", async () => {
    await start("macos");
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

  test("keeps the pages' keys from it in the first setup, never ⌘Q", async () => {
    await start("macos", { onboarding_completed: false });
    for (const key of [COMMA, ONE, TWO, F]) {
      expect(await type(cmd(key))).toBe(true);
    }
    expect(await type(cmd(Q))).toBe(false);
  });

  test("shows each page it asks for", async () => {
    await start("macos");
    await asks("about");
    expect(current()).toEqual(["About"]);
    await asks("manual");
    expect(current()).toEqual(["Manual"]);
    await asks("history_search");
    expect(current()).toEqual(["History"]);
    expectSame(document.activeElement, search());
  });

  test("Report a Problem opens the report on the page About", async () => {
    mockCommand(
      "getProblemReport",
      async () =>
        ({ lines: [], form_address: "https://example.org/" }) as never,
    );
    await start("macos");
    await asks("report_problem");
    expect(current()).toEqual(["About"]);
    expect(screen.queryAllByRole("dialog").length).toBe(1);
    expect(callsOf("getProblemReport")).toEqual([[null]]);
  });
});

// A dialog has text nobody saved yet, so no way to another page takes it
// away: not a key's, a menu line's nor the tray's. They all come through one
// place (`openLocation`).
for (const os of ["windows", "linux", "macos"] as const) {
  describe(`an open dialog on ${os}`, () => {
    const TYPED = "Half a na";

    /** Half a name typed for a new profile. */
    const typeName = async (): Promise<HTMLInputElement> => {
      await start(os);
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
      expect(screen.queryAllByRole("dialog").length).toBe(1);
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
        expect(callsOf("getProblemReport")).toEqual([]);
      });
    }

    test("stays where the tray asks for a collected piece, which isn't shown later either", async () => {
      const stop = await listenForPieceRequests();
      try {
        const field = await typeName();
        const shown = current();
        await act(async () => {
          emitEvent("showCollectedPiece", {
            id: "piece_1",
            window_was_shown: true,
          });
          await Promise.resolve();
        });
        await settle();
        stays(field, shown);
        expect(useCollectedPieceRequest.getState().pending).toBe(false);
        expect(useCollectedPieceRequest.getState().piece).toBeNull();
      } finally {
        stop();
      }
    });

    test("stays where files are dropped, which are transcribed all the same", async () => {
      mockCommand("transcribeFile", async () => ok(null) as never);
      const field = await typeName();
      const shown = current();
      await drop("/made/up.wav");
      stays(field, shown);
      expect(callsOf("transcribeFile")).toEqual([["/made/up.wav"]]);
    });

    test("none open, files dropped show History", async () => {
      mockCommand("transcribeFile", async () => ok(null) as never);
      await start(os);
      await open("About");
      await drop("/made/up.wav");
      expect(current()).toEqual(["History"]);
      expect(callsOf("transcribeFile")).toEqual([["/made/up.wav"]]);
    });

    test("closed, the page asked for shows, and none asked for before", async () => {
      await typeName();
      const shown = current();
      for (const page of ["history_search", "about", "manual", "history"]) {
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
  });
}

// "What's New" after an update carries no user input, so a menu, tray,
// window-key or file-drop request dismisses it like its Close button and
// shows the requested page in the same turn — unless another, protected
// dialog is open alongside it.
for (const os of ["windows", "linux", "macos"] as const) {
  describe(`What's New after an update on ${os}`, () => {
    const startWithNews = async (app: Record<string, unknown> = {}) => {
      await start(os, app, {}, async () => NEWS_AFTER_UPDATE);
      expect(screen.queryAllByRole("dialog").length).toBe(1);
    };

    for (const [page, expected] of [
      ["about", "About"],
      ["settings", "General"],
      ["manual", "Manual"],
      ["server", "Server"],
    ] as const) {
      test(`a menu or tray request for ${page} closes What's New and opens it`, async () => {
        await startWithNews();
        await asks(page);
        await settle();
        expect(screen.queryAllByRole("dialog").length).toBe(0);
        expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
        expect(current()).toEqual([expected]);
      });
    }

    test("history_search closes What's New and focuses History's search", async () => {
      await startWithNews();
      await asks("history_search");
      await settle();
      expect(screen.queryAllByRole("dialog").length).toBe(0);
      expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
      expect(current()).toEqual(["History"]);
      expectSame(document.activeElement, search());
    });

    test("report_problem closes What's New and opens the problem report on About", async () => {
      mockCommand(
        "getProblemReport",
        async () =>
          ({ lines: [], form_address: "https://example.org/" }) as never,
      );
      await startWithNews();
      await asks("report_problem");
      await settle();
      expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
      expect(current()).toEqual(["About"]);
      expect(callsOf("getProblemReport")).toEqual([[null]]);
      expect(screen.queryAllByRole("dialog").length).toBe(1);
      // The problem report dialog itself is protected.
      await asks("history");
      await settle();
      expect(current()).toEqual(["About"]);
      expect(screen.queryAllByRole("dialog").length).toBe(1);
    });

    test("a tray request for a collected piece closes What's New and opens Post Process", async () => {
      const stop = await listenForPieceRequests();
      try {
        await startWithNews();
        await act(async () => {
          emitEvent("showCollectedPiece", {
            id: "piece_1",
            window_was_shown: true,
          });
          await Promise.resolve();
        });
        await settle();
        expect(screen.queryAllByRole("dialog").length).toBe(0);
        expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
        expect(current()).toEqual(["Post Process"]);
      } finally {
        stop();
      }
    });

    test("files dropped on the window close What's New, show History, and transcribe them", async () => {
      mockCommand("transcribeFile", async () => ok(null) as never);
      let resolveNews!: (value: UpdateNotesShown) => void;
      await start(
        os,
        {},
        {},
        () =>
          new Promise<UpdateNotesShown>((resolve) => {
            resolveNews = resolve;
          }),
      );
      await open("About");
      await act(async () => resolveNews(NEWS_AFTER_UPDATE));
      await settle();
      expect(screen.queryAllByRole("dialog").length).toBe(1);
      expect(current()).toEqual(["About"]);

      await drop("/made/up.wav");
      expect(screen.queryAllByRole("dialog").length).toBe(0);
      expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
      expect(current()).toEqual(["History"]);
      expect(callsOf("transcribeFile")).toEqual([["/made/up.wav"]]);
    });

    test("stays open with New Profile beside it, keeping typed text intact", async () => {
      const TYPED = "Half a na";
      const stopPieces = await listenForPieceRequests();
      mockCommand("transcribeFile", async () => ok(null) as never);
      try {
        let resolveNews!: (value: UpdateNotesShown) => void;
        await start(
          os,
          {},
          {},
          () =>
            new Promise<UpdateNotesShown>((resolve) => {
              resolveNews = resolve;
            }),
        );
        await open("Profile Settings");
        await press(screen.getByRole("button", { name: "New Profile" }));
        const profileDialog = screen.getByRole("dialog");
        const field = within(profileDialog).getByRole(
          "textbox",
        ) as HTMLInputElement;
        await act(async () => {
          fireEvent.change(field, { target: { value: TYPED } });
        });
        await act(async () => resolveNews(NEWS_AFTER_UPDATE));
        await settle();

        expect(screen.queryAllByRole("dialog").length).toBe(2);
        const shown = current();

        await asks("about");
        await asks("history");
        if (os === "macos") {
          await type(cmd({ key: "/", code: "Minus", shiftKey: true }));
        } else {
          await type(ctrl(COMMA));
          await type(ctrl(F));
        }
        await act(async () => {
          emitEvent("showCollectedPiece", {
            id: "piece_1",
            window_was_shown: true,
          });
          await Promise.resolve();
        });
        await drop("/made/up.wav");
        await settle();

        expect(field.isConnected).toBe(true);
        expect(field.value).toBe(TYPED);
        expect(screen.queryAllByRole("dialog").length).toBe(2);
        expect(callsOf("updateNewsSeen")).toEqual([]);
        expect(current()).toEqual(shown);
        expect(useCollectedPieceRequest.getState().pending).toBe(false);
        expect(callsOf("transcribeFile")).toEqual([["/made/up.wav"]]);

        // Once New Profile closes, no refused ask replays; a new ask closes
        // What's New and opens the page.
        await press(
          within(profileDialog).getByRole("button", { name: "Cancel" }),
        );
        await settle();
        expect(screen.queryAllByRole("dialog").length).toBe(1);
        expect(current()).toEqual(shown);
        expect(callsOf("updateNewsSeen")).toEqual([]);

        await asks("about");
        await settle();
        expect(screen.queryAllByRole("dialog").length).toBe(0);
        expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
        expect(current()).toEqual(["About"]);
      } finally {
        stopPieces();
      }
    });
  });
}

// A start without a window (the restart after a package manager's update)
// opens "What's New" where nobody sees it. The click that brings the window
// there changes the page behind it and leaves it to be read.
for (const os of ["windows", "linux", "macos"] as const) {
  describe(`What's New in a window that wasn't on the screen on ${os}`, () => {
    const startUnseen = async () => {
      await start(os, {}, {}, async () => NEWS_AFTER_UPDATE);
      expect(screen.queryAllByRole("dialog").length).toBe(1);
    };

    const closeNews = async () => {
      await press(
        within(screen.getByRole("dialog")).getByRole("button", {
          name: "Close",
        }),
      );
      await settle();
    };

    for (const [page, expected] of [
      ["history", "History"],
      ["settings", "General"],
      ["server", "Server"],
      ["manual", "Manual"],
      ["about", "About"],
    ] as const) {
      test(`stays over ${page} until it is closed`, async () => {
        await startUnseen();
        await asks(page, false);
        await settle();
        expect(current()).toEqual([expected]);
        expect(screen.queryAllByRole("dialog").length).toBe(1);
        expect(callsOf("updateNewsSeen")).toEqual([]);
        await closeNews();
        expect(screen.queryAllByRole("dialog").length).toBe(0);
        expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
        expect(current()).toEqual([expected]);
      });
    }

    test("gives way to the next request, once the window is on the screen", async () => {
      await startUnseen();
      await asks("settings", false);
      await settle();
      expect(screen.queryAllByRole("dialog").length).toBe(1);
      await asks("about");
      await settle();
      expect(screen.queryAllByRole("dialog").length).toBe(0);
      expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
      expect(current()).toEqual(["About"]);
    });

    test("stays over the page of a collected piece", async () => {
      const stop = await listenForPieceRequests();
      try {
        await startUnseen();
        await act(async () => {
          emitEvent("showCollectedPiece", {
            id: "piece_1",
            window_was_shown: false,
          });
          await Promise.resolve();
        });
        await settle();
        expect(current()).toEqual(["Post Process"]);
        expect(screen.queryAllByRole("dialog").length).toBe(1);
        expect(callsOf("updateNewsSeen")).toEqual([]);
      } finally {
        stop();
      }
    });

    test("keeps the cursor from History's search until it is closed", async () => {
      await startUnseen();
      const news = screen.getByRole("dialog");
      await asks("history_search", false);
      await settle();
      expect(current()).toEqual(["History"]);
      expect(news.contains(document.activeElement)).toBe(true);
      await closeNews();
      expectSame(document.activeElement, search());
    });

    test("stays under the problem report, whose Escape closes the report alone", async () => {
      mockCommand(
        "getProblemReport",
        async () =>
          ({ lines: [], form_address: "https://example.org/" }) as never,
      );
      await startUnseen();
      const news = screen.getByRole("dialog");
      await asks("report_problem", false);
      await settle();
      expect(current()).toEqual(["About"]);
      expect(screen.queryAllByRole("dialog").length).toBe(2);
      await type({ key: "Escape", code: "Escape" });
      expect(screen.queryAllByRole("dialog").length).toBe(1);
      expect(news.isConnected).toBe(true);
      expect(callsOf("updateNewsSeen")).toEqual([]);
      await type({ key: "Escape", code: "Escape" });
      expect(screen.queryAllByRole("dialog").length).toBe(0);
      expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
    });

    test("a protected dialog refuses the request all the same", async () => {
      await start(os);
      await open("Profile Settings");
      await press(screen.getByRole("button", { name: "New Profile" }));
      const field = within(screen.getByRole("dialog")).getByRole(
        "textbox",
      ) as HTMLInputElement;
      await act(async () => {
        fireEvent.change(field, { target: { value: "Half a na" } });
      });
      const shown = current();
      await asks("about", false);
      await settle();
      expect(field.isConnected).toBe(true);
      expect(field.value).toBe("Half a na");
      expect(current()).toEqual(shown);
    });
  });
}

describe("window keys while What's New is open", () => {
  for (const os of ["windows", "linux"] as const) {
    test(`Ctrl+, closes What's New and opens General on ${os}`, async () => {
      await start(os, {}, {}, async () => NEWS_AFTER_UPDATE);
      expect(screen.queryAllByRole("dialog").length).toBe(1);
      expect(await type(ctrl(COMMA))).toBe(true);
      expect(screen.queryAllByRole("dialog").length).toBe(0);
      expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
      expect(current()).toEqual(["General"]);
    });

    test(`Ctrl+F closes What's New and focuses search on ${os}`, async () => {
      await start(os, {}, {}, async () => NEWS_AFTER_UPDATE);
      expect(screen.queryAllByRole("dialog").length).toBe(1);
      expect(await type(ctrl(F))).toBe(true);
      expect(screen.queryAllByRole("dialog").length).toBe(0);
      expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
      expect(current()).toEqual(["History"]);
      expectSame(document.activeElement, search());
    });

    test(`Ctrl+1 closes What's New and opens History from About on ${os}`, async () => {
      let resolveNews!: (value: UpdateNotesShown) => void;
      await start(
        os,
        {},
        {},
        () =>
          new Promise<UpdateNotesShown>((resolve) => {
            resolveNews = resolve;
          }),
      );
      await open("About");
      await act(async () => resolveNews(NEWS_AFTER_UPDATE));
      await settle();
      expect(screen.queryAllByRole("dialog").length).toBe(1);
      expect(await type(ctrl(ONE))).toBe(true);
      expect(screen.queryAllByRole("dialog").length).toBe(0);
      expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
      expect(current()).toEqual(["History"]);
    });
  }

  test("⌘? closes What's New and opens Manual on macOS", async () => {
    await start("macos", {}, {}, async () => NEWS_AFTER_UPDATE);
    expect(screen.queryAllByRole("dialog").length).toBe(1);
    expect(await type(cmd({ key: "/", code: "Minus", shiftKey: true }))).toBe(
      true,
    );
    expect(screen.queryAllByRole("dialog").length).toBe(0);
    expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
    expect(current()).toEqual(["Manual"]);
  });
});

// A field that saves as it is left (`onBlur`) saves too where a key, the menu
// bar or any other asking for a page takes it off the page, and before
// DanyWhere quits: a page taken away tells its fields nothing.
describe("a field that saves as it is left", () => {
  const TYPED = "wss://typed.example";

  /** Opens the page Server and types an address, the field focused still. */
  const typeAddress = async (
    os: TestOsType,
    app: Record<string, unknown> = {},
  ): Promise<HTMLInputElement> => {
    await start(os, { server_kind: "danywhere", server_address: "", ...app });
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
    for (const [name, key, page] of [
      ["Ctrl+1", ONE, "History"],
      ["Ctrl+,", COMMA, "General"],
      ["Ctrl+F", F, "History"],
    ] as const) {
      test(`saves at ${name} on ${os}`, async () => {
        await typeAddress(os);
        await type(ctrl(key));
        expect(current()).toEqual([page]);
        expect(callsOf("changeServerAddressSetting")).toEqual([[TYPED]]);
      });
    }

    test(`saves before Ctrl+Q quits on ${os}`, async () => {
      await typeAddress(os);
      let answer = () => {};
      mockCommand("changeServerAddressSetting", async () => {
        await new Promise<void>((resolve) => (answer = resolve));
        return ok(null);
      });
      await type(ctrl(Q));
      // Not before the backend has stored it.
      expect(heard("changeServerAddressSetting", "quitApp")).toEqual([
        "changeServerAddressSetting",
      ]);
      await act(async () => answer());
      await settle();
      expect(heard("changeServerAddressSetting", "quitApp")).toEqual([
        "changeServerAddressSetting",
        "quitApp",
      ]);
    });
  }

  for (const os of ["windows", "linux", "macos"] as const) {
    test(`saves where any page is asked for on ${os}`, async () => {
      await typeAddress(os);
      await emits(() =>
        emitEvent("showSettingsPage", {
          page: "about",
          window_was_shown: true,
        }),
      );
      expect(current()).toEqual(["About"]);
      expect(callsOf("changeServerAddressSetting")).toEqual([[TYPED]]);
    });

    test(`keeps the cursor where the page stays on ${os}`, async () => {
      const field = await typeAddress(os);
      await emits(() =>
        emitEvent("showSettingsPage", {
          page: "server",
          window_was_shown: true,
        }),
      );
      expectSame(document.activeElement, field);
      expect(field.value).toBe(TYPED);
      expect(callsOf("changeServerAddressSetting")).toEqual([]);
    });
  }

  test("saves at ⌘? on macOS", async () => {
    await typeAddress("macos");
    expect(await type(cmd({ key: "/", code: "Minus", shiftKey: true }))).toBe(
      true,
    );
    await settle();
    expect(current()).toEqual(["Manual"]);
    expect(callsOf("changeServerAddressSetting")).toEqual([[TYPED]]);
  });

  test("a row of the sidebar pressed by keyboard keeps the focus", async () => {
    await start("linux");
    const row = rows().find((each) => each.textContent === "About")!;
    await act(async () => row.focus());
    await press(row);
    expect(current()).toEqual(["About"]);
    expect(document.activeElement?.textContent).toBe("About");
  });

  test("Ctrl+1 on History leaves the cursor in the search", async () => {
    await start("linux");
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
    expect(heard("changeServerAddressSetting", "quitApp")).toEqual([
      "changeServerAddressSetting",
      "quitApp",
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
      expect(heard("changeServerAddressSetting", "quitApp")).toEqual([
        "changeServerAddressSetting",
        "quitApp",
      ]);
    });
  }

  test("the tray's Quit quits while a dialog is open", async () => {
    await start("linux");
    await press(screen.getByRole("button", { name: "Clear…" }));
    expect(screen.queryAllByRole("dialog").length).toBe(1);
    await emits(() => emitEvent("quitAsked", null));
    expect(callsOf("quitApp")).toEqual([[]]);
  });

  test("the menu bar's Quit quits at once where nothing is typed", async () => {
    await start("macos", { onboarding_completed: false });
    await emits(() => emitEvent("quitAsked", null));
    expect(callsOf("quitApp")).toEqual([[]]);
  });

  test("a Sharplight server's key is saved before the Quit", async () => {
    await start("linux", { server_kind: "sharplight" });
    await open("App Settings");
    await open("Server");
    await enter(screen.getByLabelText("Access Key"), "typed-key");
    await type(ctrl(Q));
    expect(heard("setSharplightAccessKey", "quitApp")).toEqual([
      "setSharplightAccessKey",
      "quitApp",
    ]);
  });

  test("a provider's address and its emptied model are saved before the Quit", async () => {
    await start(
      "linux",
      {},
      {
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
    );
    await open("Post Process");
    await press(screen.getByRole("button", { name: "All providers …" }));
    await enter(
      screen.getByDisplayValue("https://old.example/v1"),
      "https://new.example/v1",
    );
    await type(ctrl(Q));
    expect(heard("setProfileEntry", "quitApp")).toEqual([
      "setProfileEntry",
      "setProfileEntry",
      "quitApp",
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
    expect(callsOf("quitApp")).toEqual([]);
    await waitFor(() => expect(callsOf("quitApp")).toEqual([[]]), {
      timeout: 4000,
    });
    // The savings under way are the module's, which every test file shares:
    // one left without an answer would hold the next test's up.
    await act(async () => answer());
  });
});
