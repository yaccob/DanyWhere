// DanyWhere: the window's own keys on Windows and Linux: Ctrl+, opens the
// settings, Ctrl+1 History, Ctrl+F its search, Ctrl+Q ends DanyWhere as the
// tray's Quit does. On macOS the menu bar has them (⌘,, ⌘1, ⌘F, ⌘Q) and asks
// the window for its pages; the window only keeps a key from the menu bar
// where it is a field's or a dialog is open. The keys are the window's: it
// hears them only while it is in front, and nothing is registered for them.
import { afterEach, describe, expect, test } from "bun:test";
import {
  act,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { ClearCount, SettingsPage } from "@/bindings";
import App from "./App";
import { listenForPageRequests } from "@/stores/navigationRequestStore";
import { callsOf, emitEvent, mockCommand, ok } from "@/test/bindings-mock";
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

const NO_NEWS = { versions: [] } as never;

/** The field of an application shortcut, which records on a click. */
const FIELD = /^Change Switch Profile/;
const LISTENS = /^Switch Profile: press the new keys/;

const start = async (
  os: TestOsType,
  app: Record<string, unknown> = {},
): Promise<void> => {
  setOsType(os);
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
  unlisten = await listenForPageRequests();
  // The backend asks the window for the page (`tray_menu::open`).
  mockCommand("openPage", async (page) => {
    emitEvent("showSettingsPage", { page });
  });
  mockCommand("getNewsAfterUpdate", async () => NO_NEWS);
  await renderPage(<App />, {
    settings: settingsWith({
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
    for (const key of [COMMA, ONE, F, Q]) {
      expect(await type(cmd(key))).toBe(false);
      expect(await type(ctrl(key))).toBe(false);
    }
    expect(current()).toEqual(["About"]);
    expect(callsOf("quitApp")).toEqual([]);
    expect(
      screen.queryAllByRole("button", { name: /^Settings \(/ }).length,
    ).toBe(0);
  });

  test("keeps the pages' keys from it while a dialog is open, never ⌘Q", async () => {
    await start("macos");
    await press(screen.getByRole("button", { name: "Clear…" }));
    for (const key of [
      COMMA,
      ONE,
      F,
      { key: "?", code: "Slash", shiftKey: true },
    ]) {
      expect(await type(cmd(key))).toBe(true);
    }
    expect(await type(cmd(Q))).toBe(false);
  });

  const asks = (page: string) =>
    act(async () => {
      emitEvent("showSettingsPage", { page: page as SettingsPage });
      await Promise.resolve();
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
