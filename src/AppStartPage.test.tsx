// DanyWhere: what the settings window begins with and what it shows as it
// comes back. The first time somebody opens it, it shows its first page, or
// the page it was open at when DanyWhere ended where the person wants the
// windows open last back (`start_page`); a window that comes back while the
// app runs, after closing it say, shows exactly what it last showed, whatever
// that setting says: closing only hides it, so its page runs on, and one the
// system loaded anew meanwhile finds its place again. The main window has one
// page, History.
import { describe, expect, test } from "bun:test";
import { act, screen, within } from "@testing-library/react";
import type { AppSettings } from "@/bindings";
import App from "./App";
import SettingsWindow from "./SettingsWindow";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage, setBackendSettings, settle } from "@/test/render";
import { mockIpc } from "@/test/tauri-mock";
import { asWindow } from "@/test/windows";

const TERMINAL = "profile_1795300000001";

const stored = (app: Partial<AppSettings>) =>
  settingsWith({
    profiles: [{ id: TERMINAL, name: "Terminal" }],
    app: { onboarding_completed: true, ...app },
  });

const start = async (app: Partial<AppSettings> = {}) => {
  asWindow("settings");
  const page = await renderPage(<SettingsWindow />, { settings: stored(app) });
  await settle();
  return page;
};

const rows = () =>
  within(screen.getByRole("navigation")).getAllByRole("button");

/** The sidebar row of the page shown, and for a page whose name several
 * areas have, the area above it. */
const shownPage = (): string => {
  const all = rows();
  const at = all.findIndex((r) => r.getAttribute("aria-current") === "page");
  return at < 0 ? "none" : (all[at].textContent ?? "");
};

const open = async (title: string) => {
  const row = rows().find((r) => r.getAttribute("title") === title);
  if (!row) throw new Error(`no row "${title}"`);
  await press(row);
};

/** The window goes away and comes back as the page notices it: closed into
 * the tray, minimized or behind another window. */
const awayAndBack = async () => {
  const visibility = (state: "hidden" | "visible") => {
    Object.defineProperty(document, "visibilityState", {
      configurable: true,
      get: () => state,
    });
    document.dispatchEvent(new Event("visibilitychange"));
  };
  await act(async () => {
    window.dispatchEvent(new Event("blur"));
    visibility("hidden");
  });
  await settle();
  await act(async () => {
    visibility("visible");
    window.dispatchEvent(new Event("focus"));
  });
  await settle();
  delete (document as { visibilityState?: unknown }).visibilityState;
};

/** The row of the page shown, among all rows: two areas have a "General". */
const place = (): number =>
  rows().findIndex((r) => r.getAttribute("aria-current") === "page");

describe("the first time the settings open", () => {
  test("they show the defaults' General", async () => {
    await start();
    expect(shownPage()).toBe("General");
    // Not the application's.
    expect(place()).toBe(rows().findIndex((r) => r.textContent === "General"));
  });

  test("General too for a store that names a last page without the choice", async () => {
    await start({
      start_page: "history",
      last_shown_page: "application/server",
    });
    expect(shownPage()).toBe("General");
  });

  test("the page they were open at last where the person chose so", async () => {
    await start({
      start_page: "last_shown",
      last_shown_page: "application/server",
    });
    expect(shownPage()).toBe("Server");
  });

  for (const [what, last_shown_page] of [
    ["they were closed at the end", "history"],
    ["that page is gone", "profile/profile_1795300000009/models"],
  ] as const) {
    test(`General where ${what}`, async () => {
      await start({ start_page: "last_shown", last_shown_page });
      expect(shownPage()).toBe("General");
    });
  }
});

describe("the main window", () => {
  for (const start_page of ["history", "last_shown"] as const) {
    test(`shows History and no sidebar, whatever was shown last (${start_page})`, async () => {
      for (const permission of ["accessibility", "microphone"]) {
        mockIpc(
          `plugin:macos-permissions|check_${permission}_permission`,
          () => true,
        );
      }
      await renderPage(<App />, {
        settings: stored({ start_page, last_shown_page: "application/server" }),
      });
      await settle();
      expect(
        screen.queryAllByRole("textbox", { name: "Search History" }).length,
      ).toBe(1);
      expect(screen.queryAllByRole("navigation").length).toBe(0);
      expect(callsOf("noteShownPage")).toEqual([]);
    });
  }
});

describe("the settings coming back while the app runs", () => {
  for (const start_page of ["history", "last_shown"] as const) {
    test(`shows the page it last showed (after a start: ${start_page})`, async () => {
      await start({ start_page });
      await open("Server");
      await awayAndBack();
      expect(shownPage()).toBe("Server");
      await open("About");
      await awayAndBack();
      await awayAndBack();
      expect(shownPage()).toBe("About");
    });

    test(`finds its place again when its page was loaded anew (after a start: ${start_page})`, async () => {
      const first = await start({ start_page });
      await open("Server");
      first.unmount();
      await start({ start_page });
      expect(shownPage()).toBe("Server");
    });
  }

  test("a page loaded anew whose profile is gone shows General", async () => {
    const first = await start();
    await open("Terminal");
    first.unmount();
    await renderPage(<SettingsWindow />, {
      settings: settingsWith({ app: { onboarding_completed: true } }),
    });
    await settle();
    expect(shownPage()).toBe("General");
  });

  test("a new start of the app is no page loaded anew", async () => {
    const first = await start();
    await open("Server");
    first.unmount();
    // A new process has a new window, whose session storage is empty.
    sessionStorage.clear();
    await start();
    expect(shownPage()).toBe("General");
  });
});

// The backend keeps it where the start is to show the windows open last
// (`danywhere_core::start_page`), and knows by itself that the window was
// closed.
describe("the page shown", () => {
  test("is told to the backend, each once", async () => {
    await start();
    await open("About");
    await open("About");
    await open("Server");
    await open("Terminal");
    expect(callsOf("noteShownPage")).toEqual([
      ["defaults/general"],
      ["about"],
      ["application/server"],
      [`profile/${TERMINAL}/profile`],
    ]);
  });

  test("the choice names the windows, not a page", async () => {
    await start();
    mockCommand("changeStartPageSetting", async (start_page) => {
      setBackendSettings(stored({ start_page }));
      return ok(null);
    });
    await open("App Settings");
    await press(
      screen.getByRole("combobox", { name: "When DanyWhere Starts, Show" }),
    );
    expect(
      screen.getAllByRole("option").map((option) => option.textContent),
    ).toEqual(["History", "The windows open last"]);
    await press(screen.getByRole("option", { name: "The windows open last" }));
    await settle();
    expect(callsOf("changeStartPageSetting")).toEqual([["last_shown"]]);
  });
});
