// DanyWhere: Application settings › Storage › Reset: "Reset All Settings"
// asks first, with what goes and what stays and the focus on Cancel; the
// backup it keeps offers "Restore Settings" and "Delete Backup", there and
// on the first setup's first screen.
import { describe, expect, test } from "bun:test";
import { act, screen } from "@testing-library/react";
import { StorageSettings } from "./StorageSettings";
import { Welcome } from "../../onboarding/screens/Welcome";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { press, renderPage, settle } from "@/test/render";
import { settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { rawTextIn, visibleText } from "@/test/visible";
import { expectSame } from "@/test/same";

const MADE_AT = Date.UTC(2026, 11, 22, 15, 30);

const button = (name: string | RegExp) =>
  screen.queryByRole("button", { name });

const renderStorage = async (backup: number | null) => {
  mockCommand("getSettingsBackup", async () =>
    backup === null ? null : { made_at_ms: backup },
  );
  return renderPage(<StorageSettings />, { settings: settingsWith({}) });
};

/** "Restore Settings" asks first, with what comes back and what stays as
 * it is now, the focus on Cancel; its own button then restores. */
const restoreAfterQuestion = async (date: string) => {
  await press(button("Restore Settings")!);
  await settle();
  const text = visibleText();
  expect(text).toContain("Restore Settings?");
  expect(text).toContain(
    `DanyWhere brings back the settings from ${date} and starts again.`,
  );
  expect(text).toContain("Comes back as it was");
  expect(text).toContain("Shortcuts, profiles, workflow");
  expect(text).toContain("Stays as it is now");
  expect(text).toContain(
    "the limits “Storage for Recordings” and “Keep entries for”, word lists and your own prompts, also those you added or changed since",
  );
  expect(document.activeElement === button("Cancel")).toBe(true);
  expect(callsOf("restoreSettings")).toEqual([]);
  expect(rawTextIn()).toEqual([]);
  const restores = screen.queryAllByRole("button", {
    name: "Restore Settings",
  });
  expect(restores).toHaveLength(2);
  await press(restores[1]);
  expect(callsOf("restoreSettings")).toEqual([[]]);
};

describe("Storage: Reset All Settings", () => {
  test("asks first, says what goes and what stays, focus on Cancel", async () => {
    await renderStorage(null);
    expect(visibleText()).toContain("Reset");
    expectSame(button("Restore Settings"), null);

    await press(button("Reset All Settings…")!);
    await settle();
    const text = visibleText();
    expect(text).toContain("Reset All Settings?");
    expect(text).toContain("A backup is made first");
    // The shortcuts by the word the app uses for them, never beside
    // "API keys" as "Keys".
    expect(text).toContain("Shortcuts, profiles, workflow");
    expect(text).not.toContain("Keys,");
    // The limits that stay, by the names the page Storage and History show.
    expect(text).toContain(
      "API keys, server and sign-ins, History and recordings with their limits “Storage for Recordings” and “Keep entries for”, models, pieces, word lists and your own prompts",
    );
    expect(document.activeElement === button("Cancel")).toBe(true);
    expect(callsOf("resetAllSettings")).toEqual([]);
    expect(rawTextIn()).toEqual([]);

    await press(button("Cancel")!);
    expect(visibleText()).not.toContain("Reset All Settings?");
    expect(callsOf("resetAllSettings")).toEqual([]);
  });

  test("Reset resets; what kept it from resetting is said", async () => {
    mockCommand("resetAllSettings", async () => err("backup-not-written"));
    await renderStorage(null);
    await press(button("Reset All Settings…")!);
    await press(screen.getByRole("button", { name: "Reset" }));
    expect(callsOf("resetAllSettings")).toEqual([[]]);
    expect(visibleText()).toContain(
      "The backup couldn't be written, so nothing was reset.",
    );

    mockCommand("resetAllSettings", async () => err("busy"));
    await press(screen.getByRole("button", { name: "Reset" }));
    expect(visibleText()).toContain(
      "A dictation or an update is still at work.",
    );
  });

  test("a backup: its date, Restore Settings, and the earlier one stays", async () => {
    mockCommand("restoreSettings", async () => ok(null));
    await renderStorage(MADE_AT);
    const date = new Intl.DateTimeFormat("en", {
      dateStyle: "medium",
      timeStyle: "short",
    }).format(new Date(MADE_AT));
    expect(visibleText()).toContain(
      `A backup of the settings from ${date} is kept.`,
    );
    await restoreAfterQuestion(date);

    await press(button("Reset All Settings…")!);
    expect(visibleText()).toContain(`The backup from ${date} stays`);
    expect(rawTextIn()).toEqual([]);
  });

  test("Delete Backup asks first, focus on Cancel", async () => {
    mockCommand("deleteSettingsBackup", async () => ok(null));
    await renderStorage(MADE_AT);
    await press(button("Delete Backup")!);
    await settle();
    expect(visibleText()).toContain("Delete the Backup?");
    expect(visibleText()).toContain("can't be restored after that");
    expect(document.activeElement === button("Cancel")).toBe(true);
    expect(callsOf("deleteSettingsBackup")).toEqual([]);

    mockCommand("getSettingsBackup", async () => null);
    const deletes = screen.queryAllByRole("button", { name: "Delete Backup" });
    expect(deletes).toHaveLength(2);
    await press(deletes[1]);
    expect(callsOf("deleteSettingsBackup")).toEqual([[]]);
    expectSame(button("Restore Settings"), null);
  });

  test("in German, every text is there", async () => {
    switchTestLanguage("de");
    await renderStorage(MADE_AT);
    expect(visibleText()).toContain("Alle Einstellungen zurücksetzen …");
    expect(visibleText()).toContain("Einstellungen wiederherstellen");
    await press(button("Alle Einstellungen zurücksetzen …")!);
    expect(visibleText()).toContain("Alle Einstellungen zurücksetzen?");
    expect(visibleText()).toContain("Tastenkürzel, Profile, Workflow");
    expect(visibleText()).toContain(
      "mit ihren Grenzen „Speicherplatz für Aufnahmen“ und „Einträge behalten für“",
    );
    expect(rawTextIn()).toEqual([]);
  });
});

describe("The first setup's first screen", () => {
  const renderWelcome = async (backup: number | null) => {
    mockCommand("getSettingsBackup", async () =>
      backup === null ? null : { made_at_ms: backup },
    );
    return renderPage(
      <Welcome progress={{ index: 0, count: 6 }} onContinue={() => {}} />,
      { settings: settingsWith({}) },
    );
  };

  test("offers Restore Settings while the backup is there", async () => {
    mockCommand("restoreSettings", async () => err("no-backup"));
    await renderWelcome(MADE_AT);
    const date = new Intl.DateTimeFormat("en", {
      dateStyle: "medium",
      timeStyle: "short",
    }).format(new Date(MADE_AT));
    await restoreAfterQuestion(date);
    expect(visibleText()).toContain("There is no backup to restore.");
  });

  /** Renders the screen with the timers it sets while it mounts held back
   * (its language field's first focus, 50 ms later), so a test decides
   * whether they run before or after what it does next. */
  const renderWelcomeHoldingTimers = async () => {
    const realSetTimeout = globalThis.setTimeout;
    const held: (() => void)[] = [];
    globalThis.setTimeout = ((run: () => void, ms?: number) => {
      if (!ms) return realSetTimeout(run, ms);
      held.push(run);
      return 0;
    }) as typeof setTimeout;
    try {
      await renderWelcome(MADE_AT);
    } finally {
      globalThis.setTimeout = realSetTimeout;
    }
    return () =>
      act(() => {
        for (const run of held.splice(0)) run();
      });
  };

  test("its language field takes the first focus while nothing else has it", async () => {
    const runHeld = await renderWelcomeHoldingTimers();
    await runHeld();
    expect(
      document.activeElement ===
        screen.queryByRole("textbox", { name: "Search languages" }),
    ).toBe(true);
  });

  // The field's first focus comes 50 ms after the screen, the question's on
  // the next frame: whichever comes first, the focus stays on Cancel.
  test("the field's first focus never takes the focus from the question", async () => {
    const runHeld = await renderWelcomeHoldingTimers();
    await press(button("Restore Settings")!);
    await settle();
    expect(document.activeElement === button("Cancel")).toBe(true);
    await runHeld();
    expect(document.activeElement === button("Cancel")).toBe(true);
  });

  test("offers nothing without a backup", async () => {
    await renderWelcome(null);
    expectSame(button("Restore Settings"), null);
  });
});
