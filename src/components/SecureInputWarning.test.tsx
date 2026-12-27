// DanyWhere: the bar shown while macOS Secure Input blocks shortcuts. Its
// "How to fix" opens DanyWhere's own manual, never another project's
// documentation: in the manual's window, or, where nothing can show that,
// the same chapter of the manual's website.
import { describe, expect, test } from "bun:test";
import { act, screen } from "@testing-library/react";
import type { KeyLock, KeyLockBar, SecureInputStatus } from "@/bindings";
import { OpenManualProvider } from "@/hooks/useOpenManual";
import { MANUAL_PAGES } from "@/lib/manual";
import { callsOf, emitEvent, mockCommand } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { ipcCalls } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import SecureInputWarning from "./SecureInputWarning";

/** Terminal holds the keys, one shortcut dead. */
const BLOCKED: KeyLockBar = {
  culprit: "Terminal",
  lock: {
    holder: "Terminal",
    remedy: "terminal_menu",
    ends: [],
    holds: [],
    instructions: [],
    others: ["t"],
    end_with: "ctrl+space",
  },
};

/** The addresses the default browser was asked to open. */
const openedInBrowser = (): string[] =>
  ipcCalls()
    .filter((call) => call.cmd === "plugin:opener|open_url")
    .map((call) => (call.args as { url: string }).url);

const renderBar = async (openManual?: (page?: string) => void) => {
  const bar = <SecureInputWarning />;
  await renderPage(
    openManual ? (
      <OpenManualProvider value={openManual}>{bar}</OpenManualProvider>
    ) : (
      bar
    ),
  );
};

describe("the Secure Input bar's How to fix", () => {
  test("shows the manual's chapter in its window", async () => {
    const shown: (string | undefined)[] = [];
    mockCommand("getKeyLockBar", async () => BLOCKED);
    await renderBar((page) => shown.push(page));
    expect(
      screen.getByText("Terminal may be blocking 1 shortcut"),
    ).toBeTruthy();

    await press(screen.getByRole("button", { name: "How to fix" }));

    expect(shown).toEqual([MANUAL_PAGES.secureInput]);
    expect(openedInBrowser()).toEqual([]);
  });

  test("where the manual can't show it opens the chapter on the manual's website", async () => {
    mockCommand("getKeyLockBar", async () => BLOCKED);
    await renderBar();

    await press(screen.getByRole("button", { name: "How to fix" }));

    expect(openedInBrowser()).toEqual([
      "https://yaccob.github.io/DanyWhere/troubleshooting/secure-input/",
    ]);
  });

  test("in German the website's German chapter", async () => {
    await switchTestLanguage("de");
    mockCommand("getKeyLockBar", async () => BLOCKED);
    await renderBar();

    await press(screen.getByRole("button", { name: "So behebst du das" }));

    expect(openedInBrowser()).toEqual([
      "https://yaccob.github.io/DanyWhere/de/troubleshooting/secure-input/",
    ]);
  });
});

// DanyWhere: which shortcuts it stops and the step that helps (user,
// 2026-12-15, sidecar qa/2026-12-15_1350_auftrag-gesperrte-tasten-deutlich-sagen.md).
describe("the Secure Input bar's second line", () => {
  const CHROME: KeyLock = {
    holder: "Google Chrome",
    remedy: "text_field",
    ends: [],
    holds: ["space", "shift+space"],
    instructions: ["j"],
    others: ["fn+v"],
    end_with: "ctrl+space",
  };
  const details = () =>
    [...document.querySelectorAll("[data-key-lock]")].map(
      (line) => line.textContent,
    );

  const say = (lock: KeyLock, culprit: string | null = lock.holder) =>
    mockCommand("getKeyLockBar", async () => ({ culprit, lock }));

  test("names the shortcuts it counts and the step that helps", async () => {
    say(CHROME);
    await renderBar();
    expect(
      screen.getByText("Google Chrome may be blocking 4 shortcuts"),
    ).toBeTruthy();
    expect(details()).toEqual([
      "Affected: hold Space, hold ⇧ Space, J, fn V",
      "Click an ordinary text field in Google Chrome.",
    ]);
    expect(rawTextIn()).toEqual([]);
  });

  test("names the step alone while no shortcut is stopped", async () => {
    say({
      ...CHROME,
      holder: "Terminal",
      remedy: "terminal_menu",
      holds: [],
      instructions: [],
      others: [],
    });
    await renderBar();
    expect(
      screen.getByText("Terminal may be blocking shortcut changes"),
    ).toBeTruthy();
    expect(details()).toEqual([
      "In the Terminal menu, turn off Secure Keyboard Entry.",
    ]);
  });

  test("says it in the app's language", async () => {
    await switchTestLanguage("de");
    say(CHROME);
    await renderBar();
    expect(details()).toEqual([
      "Betroffen: Leertaste halten, ⇧ Leertaste halten, J, fn V",
      "Klick in Google Chrome in ein normales Textfeld.",
    ]);
  });
});

describe("closing the Secure Input bar", () => {
  const STATUS: SecureInputStatus = {
    enabled: true,
    sustained: true,
    culprit_pid: 4242,
    culprit_name: "Terminal",
    fallback_active: true,
    covered_bindings: [],
    degraded_bindings: [],
    uncovered_bindings: ["transcribe"],
    recorder_blocked: false,
  };
  /** The backend says something changed, and what the bar says now. */
  const changes = async (next: KeyLockBar | null) => {
    mockCommand("getKeyLockBar", async () => next);
    await act(async () => {
      emitEvent("secureInputChanged", STATUS);
    });
    await settle();
  };
  const bar = () => screen.queryByRole("button", { name: "Dismiss" });

  test("tells the backend, which says whether it comes back", async () => {
    mockCommand("getKeyLockBar", async () => BLOCKED);
    await renderBar();
    await press(bar()!);
    expect(callsOf("closeKeyLockBar")).toHaveLength(1);
    expectSame(bar(), null);

    // A recording begins and ends: the shortcut is stopped again.
    await changes(null);
    await changes(null);
    expectSame(bar(), null);

    await changes(BLOCKED);
    expect(bar() !== null).toBe(true);
  });

  test("goes with the bar closed in the other window", async () => {
    mockCommand("getKeyLockBar", async () => BLOCKED);
    await renderBar();
    await changes(null);
    expectSame(bar(), null);
    expect(callsOf("closeKeyLockBar")).toHaveLength(0);
  });

  test("an answer that comes after the click doesn't bring it back", async () => {
    mockCommand("getKeyLockBar", async () => BLOCKED);
    await renderBar();
    let answer: (bar: KeyLockBar) => void = () => {};
    mockCommand(
      "getKeyLockBar",
      () => new Promise<KeyLockBar>((resolve) => (answer = resolve)),
    );
    await act(async () => {
      emitEvent("secureInputChanged", STATUS);
    });
    await press(bar()!);
    await act(async () => answer(BLOCKED));
    await settle();
    expectSame(bar(), null);
  });
});
