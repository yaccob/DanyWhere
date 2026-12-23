// DanyWhere: the pages the tray's menu opens. Its "Open History" and
// "Settings…" lead to their place whatever the window shows at that moment;
// a click that only brings the window forward sends no such event
// (`danywhere_core::tray_menu`), so the page stays.
import { describe, expect, test } from "bun:test";
import { act, screen, within } from "@testing-library/react";
import type { SettingsPage } from "@/bindings";
import App from "./App";
import { listenForPageRequests } from "@/stores/navigationRequestStore";
import { emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage } from "@/test/render";
import { mockIpc, setOsType, type TestOsType } from "@/test/tauri-mock";

/** The window of someone who finished onboarding long ago, listening for
 * the pages the backend asks for as `main.tsx` does. */
const start = async (os: TestOsType) => {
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
  const unlisten = await listenForPageRequests();
  await renderPage(<App />, {
    settings: settingsWith({ app: { onboarding_completed: true } }),
  });
  return unlisten;
};

/** The sidebar's row of the page shown. */
const current = () =>
  screen
    .getAllByRole("navigation")
    .flatMap((nav) => within(nav).queryAllByRole("button"))
    .filter((row) => row.getAttribute("aria-current") === "page")
    .map((row) => row.textContent);

const row = (name: string) => {
  const found = screen
    .getAllByRole("navigation")
    .flatMap((nav) => within(nav).queryAllByRole("button", { name }));
  expect(found.length).toBeGreaterThan(0);
  return found[0];
};

const trayAsks = async (page: SettingsPage) =>
  act(async () => {
    emitEvent("showSettingsPage", { page, window_was_shown: true });
    await Promise.resolve();
  });

describe("a page the tray's menu opens", () => {
  for (const os of ["macos", "windows", "linux"] as const) {
    test(`History, then the settings, from another page, on ${os}`, async () => {
      const unlisten = await start(os);
      await press(row("About"));
      expect(current()).toEqual(["About"]);

      await trayAsks("history");
      expect(current()).toEqual(["History"]);

      await trayAsks("settings");
      expect(current()).toEqual(["General"]);

      // Asked again after the person went on: there again.
      await press(row("Models"));
      expect(current()).toEqual(["Models"]);
      await trayAsks("settings");
      expect(current()).toEqual(["General"]);
      unlisten();
    });
  }

  test("a page this window doesn't know leaves the one shown", async () => {
    const unlisten = await start("linux");
    await press(row("History"));
    await trayAsks("something_new" as SettingsPage);
    expect(current()).toEqual(["History"]);
    unlisten();
  });
});
