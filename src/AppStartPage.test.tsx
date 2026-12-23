// DanyWhere: what the window shows after the app's start and when it comes
// back. The start of the app shows History, or the page shown last where the
// person chose so (`start_page`); a window that comes back while the app
// runs (the Dock, the tray's icon on Windows, a second start, after closing
// it) shows exactly
// the page it last showed, whatever that setting says: closing only hides
// the window, so its page runs on, and one the system loaded anew meanwhile
// finds its place again.
import { describe, expect, test } from "bun:test";
import { act, screen, within } from "@testing-library/react";
import type { AppSettings } from "@/bindings";
import App from "./App";
import { useOnboardingStore } from "./components/onboarding/onboardingStore";
import { SERVER_PAGE } from "@/lib/navigation";
import { openLocation } from "@/stores/navigationRequestStore";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage, setBackendSettings, settle } from "@/test/render";
import { mockIpc } from "@/test/tauri-mock";

const TERMINAL = "profile_1795300000001";

const permissionsGranted = () => {
  mockIpc(
    "plugin:macos-permissions|check_accessibility_permission",
    () => true,
  );
  mockIpc("plugin:macos-permissions|check_microphone_permission", () => true);
};

const stored = (app: Partial<AppSettings>) =>
  settingsWith({
    profiles: [{ id: TERMINAL, name: "Terminal" }],
    app: { onboarding_completed: true, ...app },
  });

const start = async (app: Partial<AppSettings> = {}) => {
  permissionsGranted();
  const page = await renderPage(<App />, { settings: stored(app) });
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

describe("the start of the app", () => {
  test("shows History", async () => {
    await start();
    expect(shownPage()).toBe("History");
  });

  test("shows History too for a store that names a last page without the choice", async () => {
    await start({
      start_page: "history",
      last_shown_page: "application/server",
    });
    expect(shownPage()).toBe("History");
  });

  test("shows the page shown last where the person chose so", async () => {
    await start({
      start_page: "last_shown",
      last_shown_page: "application/server",
    });
    expect(shownPage()).toBe("Server");
  });

  test("shows History where that page is gone", async () => {
    await start({
      start_page: "last_shown",
      last_shown_page: "profile/profile_1795300000009/models",
    });
    expect(shownPage()).toBe("History");
  });

  test("a page asked for meanwhile goes before the start's", async () => {
    // The tray's line about the server, clicked while the window's page
    // still starts.
    openLocation(SERVER_PAGE);
    await start();
    expect(shownPage()).toBe("Server");
  });

  test("the first setup still ends on the defaults' General", async () => {
    permissionsGranted();
    mockCommand("getFirstTermsWay", async () => null as never);
    useOnboardingStore
      .getState()
      .set({ step: "done", lessons: { hold: true, tap: true } });
    await renderPage(<App />, {
      settings: settingsWith({ app: { onboarding_completed: false } }),
    });
    await settle();
    await press(screen.getByRole("button", { name: "Done" }));
    await settle();
    expect(shownPage()).toBe("General");
    const titles = rows().map((r) => r.getAttribute("aria-current"));
    // The defaults' General, not the application's.
    expect(titles.indexOf("page")).toBe(
      rows().findIndex((r) => r.textContent === "General"),
    );
  });
});

describe("the window coming back while the app runs", () => {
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

  test("a page loaded anew whose profile is gone shows History", async () => {
    const first = await start();
    await open("Terminal");
    first.unmount();
    permissionsGranted();
    await renderPage(<App />, {
      settings: settingsWith({ app: { onboarding_completed: true } }),
    });
    await settle();
    expect(shownPage()).toBe("History");
  });

  test("a new start of the app is no page loaded anew", async () => {
    const first = await start();
    await open("Server");
    first.unmount();
    // A new process has a new window, whose session storage is empty.
    sessionStorage.clear();
    await start();
    expect(shownPage()).toBe("History");
  });
});

describe("the page shown last, kept for the next start", () => {
  test("each page shown is kept while the start shows the last one", async () => {
    await start({
      start_page: "last_shown",
      last_shown_page: "application/server",
    });
    await open("About");
    await open("Server");
    await open("Terminal");
    expect(callsOf("noteShownPage")).toEqual([
      ["application/server"],
      ["about"],
      ["application/server"],
      [`profile/${TERMINAL}/profile`],
    ]);
  });

  test("nothing is kept while the start shows History", async () => {
    await start({ start_page: "history" });
    await open("Server");
    expect(callsOf("noteShownPage")).toEqual([]);
  });

  test("the choice keeps the page it is made on at once", async () => {
    await start();
    mockCommand("changeStartPageSetting", async (start_page) => {
      setBackendSettings(stored({ start_page }));
      return ok(null);
    });
    await open("App Settings");
    await press(
      screen.getByRole("combobox", { name: "When DanyWhere Starts, Show" }),
    );
    await press(screen.getByRole("option", { name: "The page shown last" }));
    await settle();
    expect(callsOf("changeStartPageSetting")).toEqual([["last_shown"]]);
    expect(callsOf("noteShownPage")).toEqual([["application/general"]]);
  });

  test("nothing is kept during the first setup", async () => {
    permissionsGranted();
    await renderPage(<App />, {
      settings: settingsWith({
        app: { onboarding_completed: false, start_page: "last_shown" },
      }),
    });
    await settle();
    expect(callsOf("noteShownPage")).toEqual([]);
  });
});
