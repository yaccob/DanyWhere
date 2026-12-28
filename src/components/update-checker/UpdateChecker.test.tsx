// DanyWhere: a running DanyWhere looks for updates again, says where an
// update waits even with the window closed, and a failure names its reason
// (review finding 18; sidecar qa 2026-12-05_0450_updatesuche-regelmaessig.md).
// The updater plugin's answers are made up here; nothing reaches a release
// server.
import { afterEach, describe, expect, setSystemTime, test } from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import { useSettingsStore } from "@/stores/settingsStore";
import type { InstallFailure, UpdateLoad } from "@/bindings";
import { callsOf, emitEvent, mockCommand } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { withSizes } from "@/test/layout";
import { press, raisedNotices, renderPage, settle } from "@/test/render";
import { ipcCalls, mockIpc, setOsType } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";
import { CHECK_EVERY_MS } from "./schedule";
import UpdateChecker from "./UpdateChecker";

const HOUR = 60 * 60 * 1000;
const T0 = Date.UTC(2026, 11, 5, 4, 0);

const OFFLINE =
  "error sending request for url (https://github.com/yaccob/DanyWhere/releases/latest/download/latest.json)";
const OFFLINE_SENTENCE =
  "DanyWhere couldn't reach the update server. Is this computer online?";

const release = (version: string) => ({
  rid: 7,
  currentVersion: "0.9.0",
  version,
  date: null,
  body: "",
  rawJson: { version, platforms: {} },
});

type Answer = ReturnType<typeof release> | null | Error;

/** The plugin's looks answer these, one per look; the last one repeats. */
const looksAnswer = (...answers: Answer[]) => {
  let next = 0;
  mockIpc("plugin:updater|check", () => {
    const answer = answers[Math.min(next, answers.length - 1)];
    next += 1;
    if (answer instanceof Error) throw answer.message;
    return answer;
  });
};

const looks = () =>
  ipcCalls().filter((call) => call.cmd === "plugin:updater|check").length;

const render = async (
  enabled: boolean | "daily" | "start" | "never" = true,
  offer: { skipped?: boolean; locked?: boolean } = {},
) => {
  const locked = offer.locked ?? false;
  mockCommand("isUpdateChecksLocked", async () => locked);
  useSettingsStore.setState({ updateChecksLocked: locked });
  const checks =
    enabled === true ? "daily" : enabled === false ? "never" : enabled;
  // What the rules say of a version found (`get_update_offer`): it shows.
  // Since the rules decide, the footer's word and the tray follow them.
  mockIpc("plugin:app|version", () => "0.9.0");
  mockCommand("getUpdateOffer", async (version) => ({
    version,
    shows: !offer.skipped,
    skipped: offer.skipped ?? false,
    announce_now: false,
    reminded: false,
  }));
  mockCommand("getUpdateNotesShown", async () => ({
    status: "error" as const,
    error: "unreachable" as const,
  }));
  await renderPage(<UpdateChecker />, {
    settings: settingsWith({
      app: { update_checks: checks },
    }),
  });
};

/** What the window gets when the network comes back, e.g. after waking. */
const online = async () => {
  await act(async () => {
    window.dispatchEvent(new Event("online"));
  });
  await settle();
};

afterEach(() => {
  setSystemTime();
});

describe("looking for updates while DanyWhere runs", () => {
  test("at start it looks once", async () => {
    setSystemTime(new Date(T0));
    looksAnswer(null);
    await render();
    expect(looks()).toBe(1);
  });

  test("a look that stops getting an answer ends within a minute, so a later look can begin", async () => {
    looksAnswer(null);
    await render();
    const call = ipcCalls().find((c) => c.cmd === "plugin:updater|check");
    expect((call?.args as { timeout?: number }).timeout).toBe(60_000);
  });

  test("a day later it looks again; earlier it doesn't", async () => {
    setSystemTime(new Date(T0));
    looksAnswer(null);
    await render();

    setSystemTime(new Date(T0 + 2 * HOUR));
    await online();
    expect(looks()).toBe(1);

    setSystemTime(new Date(T0 + CHECK_EVERY_MS + HOUR));
    await online();
    expect(looks()).toBe(2);
  });

  test("with update checks off it never looks", async () => {
    looksAnswer(null);
    await render(false);
    await online();
    expect(looks()).toBe(0);
  });

  // DanyWhere: "only at the start" looks no more once a look got its
  // answer; before, it looked daily as "daily" does.
  test("only at the start: no look a day later once the first got its answer", async () => {
    setSystemTime(new Date(T0));
    looksAnswer(null);
    await render("start");
    expect(looks()).toBe(1);
    setSystemTime(new Date(T0 + 3 * CHECK_EVERY_MS));
    await online();
    expect(looks()).toBe(1);
  });

  test("only at the start: a failed first look is tried again after an hour", async () => {
    setSystemTime(new Date(T0));
    looksAnswer(new Error(OFFLINE), null);
    await render("start");
    setSystemTime(new Date(T0 + HOUR + 1));
    await online();
    expect(looks()).toBe(2);
    setSystemTime(new Date(T0 + 3 * CHECK_EVERY_MS));
    await online();
    expect(looks()).toBe(2);
  });

  // DanyWhere: looking by hand always works, also with checks off (A232):
  // the tray's Check for Updates looks and says what it found.
  test("with update checks off, the tray's Check for Updates still looks", async () => {
    setSystemTime(new Date(T0));
    looksAnswer(release("0.9.1"));
    await render(false);
    expect(looks()).toBe(0);
    await act(async () => {
      emitEvent("checkForUpdates", null);
    });
    await settle();
    expect(looks()).toBe(1);
    expect(callsOf("reportUpdateAvailable")).toEqual([["0.9.1"]]);
    expect(visibleText()).toContain("Update available");
    // And it doesn't look again by itself.
    setSystemTime(new Date(T0 + 3 * CHECK_EVERY_MS));
    await online();
    expect(looks()).toBe(1);
  });
});

describe("with the setting Never", () => {
  const button = () =>
    screen.queryByRole("button", { name: "Check for updates" });

  test("the footer has the button the setting speaks of, and only a press looks", async () => {
    setSystemTime(new Date(T0));
    looksAnswer(null);
    await render("never");
    expect(button() !== null).toBe(true);
    setSystemTime(new Date(T0 + 3 * CHECK_EVERY_MS));
    await online();
    expect(looks()).toBe(0);
    await press(button()!);
    expect(looks()).toBe(1);
    expect(visibleText()).toContain("Up to date");
    setSystemTime(new Date(T0 + 6 * CHECK_EVERY_MS));
    await online();
    expect(looks()).toBe(1);
    expect(rawTextIn()).toEqual([]);
  });

  test("a press that finds a version leads to what is new", async () => {
    looksAnswer(release("0.9.1"));
    await render("never");
    await press(button()!);
    await press(screen.getByRole("button", { name: "Update available" }));
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
  });

  test("a press without the net says why, and can be tried again", async () => {
    looksAnswer(new Error(OFFLINE), null);
    await render("never");
    await press(button()!);
    await press(screen.getByRole("button", { name: "Update check failed" }));
    expect(looks()).toBe(2);
  });

  test("a word on a skipped version doesn't outlive the change to Never", async () => {
    looksAnswer(release("0.9.1"));
    await render(true, { skipped: true });
    await press(button()!);
    expect(visibleText()).toContain("Skipped: version 0.9.1");
    await act(async () => {
      useSettingsStore.setState((state) => ({
        settings: { ...state.settings!, update_checks: "never" },
      }));
    });
    await settle();
    expect(button() !== null).toBe(true);
  });

  test("where the system switched looking off, no button and no look", async () => {
    looksAnswer(release("0.9.1"));
    await render("never", { locked: true });
    expect(button() === null).toBe(true);
    expect(visibleText()).toContain("Update Checking Disabled");
    await act(async () => {
      emitEvent("checkForUpdates", null);
    });
    await settle();
    expect(looks()).toBe(0);
  });
});

describe("a found update", () => {
  test("goes to the tray as a notice, once per version", async () => {
    setSystemTime(new Date(T0));
    looksAnswer(release("0.9.1"));
    await render();
    expect(visibleText()).toContain("Update available");
    expect(callsOf("reportUpdateAvailable")).toEqual([["0.9.1"]]);

    setSystemTime(new Date(T0 + CHECK_EVERY_MS + HOUR));
    await online();
    expect(looks()).toBe(2);
    expect(callsOf("reportUpdateAvailable")).toEqual([["0.9.1"]]);
  });

  test("its notice ends when no update is waiting any more", async () => {
    setSystemTime(new Date(T0));
    looksAnswer(release("0.9.1"), null);
    await render();
    setSystemTime(new Date(T0 + CHECK_EVERY_MS + HOUR));
    await online();
    expect(callsOf("reportUpdateAvailable")).toEqual([["0.9.1"], [null]]);
  });
});

describe("a failed look", () => {
  test("by itself: quiet, the footer says it with the reason", async () => {
    looksAnswer(new Error(OFFLINE));
    await render();
    const status = screen.getByText("Update check failed");
    expect(status.getAttribute("title")).toBe(OFFLINE_SENTENCE);
    expect(raisedNotices()).toEqual([]);
    expect(rawTextIn()).toEqual([]);
  });

  test("by hand: a toast with the reason", async () => {
    looksAnswer(null, new Error(OFFLINE));
    await render();
    await press(screen.getByRole("button", { name: "Check for updates" }));
    expect(raisedNotices()).toEqual([
      `Update check failed | ${OFFLINE_SENTENCE}`,
    ]);
  });

  test("from the tray's Check for Updates: a toast with the reason", async () => {
    looksAnswer(null, new Error(OFFLINE));
    await render();
    await act(async () => {
      emitEvent("checkForUpdates", null);
    });
    await settle();
    expect(raisedNotices()).toEqual([
      `Update check failed | ${OFFLINE_SENTENCE}`,
    ]);
  });

  test("a missing platform in latest.json says so", async () => {
    looksAnswer(
      new Error(
        "the platform `darwin-aarch64` was not found in the response `platforms` object",
      ),
    );
    await render();
    expect(screen.getByText("Update check failed").getAttribute("title")).toBe(
      "The new version isn't available for this system yet.",
    );
  });
});

describe("loading and installing in the backend", () => {
  /** The backend tells a change of how far it is. */
  const told = async (load: UpdateLoad) => {
    await act(async () => {
      emitEvent("updateLoadChanged", load);
    });
    await settle();
  };

  test("the footer's word opens the view, whose button asks the backend for the version shown", async () => {
    looksAnswer(release("0.9.1"));
    await render();
    await press(screen.getByRole("button", { name: "Update available" }));
    await press(
      screen.getByRole("button", { name: "Install 0.9.1 and restart" }),
    );
    expect(callsOf("loadUpdate")).toEqual([["after_dictation", "0.9.1"]]);
    expect(
      ipcCalls().filter(
        (call) => call.cmd === "plugin:updater|download_and_install",
      ),
    ).toHaveLength(0);
  });

  test("shows the loading's progress, the wait for the dictation and the restart", async () => {
    looksAnswer(release("0.9.1"));
    await render();
    await told({
      state: "loading",
      version: "0.9.1",
      received_kb: 4096,
      percent: 42,
      when: "after_dictation",
    });
    expect(visibleText()).toContain("Downloading... 42%");
    await told({
      state: "waiting_for_dictation",
      version: "0.9.1",
      installed: false,
    });
    expect(visibleText()).toContain("Installs after the dictation");
    await told({
      state: "installing",
      version: "0.9.1",
      when: "after_dictation",
    });
    expect(visibleText()).toContain("Restarting...");
    await told({
      state: "restarting",
      version: "0.9.1",
      when: "after_dictation",
    });
    expect(visibleText()).toContain("Restarting...");
    expect(rawTextIn()).toEqual([]);
  });

  test("installing as DanyWhere quits: the footer speaks of no restart", async () => {
    looksAnswer(release("0.9.1"));
    await render();
    await told({ state: "installing", version: "0.9.1", when: "at_quit" });
    expect(visibleText()).toContain("Installing...");
    expect(visibleText()).not.toContain("Restarting");
  });

  test("a window opened again finds the loading where it is", async () => {
    looksAnswer(release("0.9.1"));
    mockCommand("getUpdateLoad", async () => ({
      state: "loading",
      version: "0.9.1",
      received_kb: 9000,
      percent: 63,
      when: "after_dictation",
    }));
    await render();
    expect(visibleText()).toContain("Downloading... 63%");
    expect(callsOf("getUpdateLoad")).toHaveLength(1);
  });

  test("a version kept for the next start says so, and a press installs it now", async () => {
    looksAnswer(release("0.9.1"));
    await render();
    await told({
      state: "loaded",
      version: "0.9.1",
      when: "at_quit",
      failed_before: null,
    });
    expect(raisedNotices()).toEqual([]);
    await press(
      screen.getByRole("button", { name: "Installs when DanyWhere quits" }),
    );
    await press(
      screen.getByRole("button", { name: "Install 0.9.1 and restart" }),
    );
    expect(callsOf("loadUpdate")).toEqual([["after_dictation", "0.9.1"]]);
  });

  test("a version ready since the last run shows with checks off too, and says why the Quit didn't install it", async () => {
    looksAnswer(null);
    mockCommand("getUpdateLoad", async () => ({
      state: "loaded",
      version: "0.9.1",
      when: "at_quit",
      failed_before: "package_installer",
    }));
    await render(false);
    expect(raisedNotices().slice(-1)[0]).toBe(
      "Update not installed | The system's package installer didn't install it: the password wasn't given, or the installer failed.",
    );
    await press(
      screen.getByRole("button", { name: "Installs when DanyWhere quits" }),
    );
    await press(
      screen.getByRole("button", { name: "Install 0.9.1 and restart" }),
    );
    expect(callsOf("loadUpdate")).toEqual([["after_dictation", "0.9.1"]]);
    expect(rawTextIn()).toEqual([]);
  });

  test("a failure stays in the footer with its reason, in today's words", async () => {
    looksAnswer(release("0.9.1"));
    await render();
    const failures: [InstallFailure, string][] = [
      [
        "signature",
        "The download's signature didn't match, so nothing was installed.",
      ],
      ["offline", OFFLINE_SENTENCE],
      [
        "stalled",
        "The download stopped: nothing more came from the update server, so nothing was installed.",
      ],
      [
        "password_refused",
        "The password wasn't given, so nothing was installed.",
      ],
      ["disk_full", "The disk is full, so the update couldn't be saved."],
      [
        "package_installer",
        "The system's package installer didn't install it: the password wasn't given, or the installer failed.",
      ],
    ];
    for (const [reason, sentence] of failures) {
      await told({ state: "failed", version: "0.9.1", reason, detail: "x" });
      expect(raisedNotices().slice(-1)[0]).toBe(
        `Update not installed | ${sentence}`,
      );
    }
    // The installed version goes on; the view tries again from the start.
    await press(screen.getByRole("button", { name: "Update available" }));
    await press(
      screen.getByRole("button", { name: "Install 0.9.1 and restart" }),
    );
    expect(callsOf("loadUpdate")).toEqual([["after_dictation", "0.9.1"]]);
    expect(rawTextIn()).toEqual([]);
  });
});

describe("a skipped version", () => {
  test("a look by hand says in a word that it was skipped, and how to see it again", async () => {
    looksAnswer(release("0.9.1"));
    await render(true, { skipped: true });
    // A look of its own says nothing of it.
    expect(visibleText()).toContain("Check for updates");
    await press(screen.getByRole("button", { name: "Check for updates" }));
    const word = screen.getByRole("button", {
      name: "Skipped: version 0.9.1",
    });
    expect(word.getAttribute("title")).toBe(
      "You skipped this version. Click to read what's new in it; under Updates, “Show it again” offers it again.",
    );
    await press(word);
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
    expect(rawTextIn()).toEqual([]);
  });
});

describe("the portable version's update button", () => {
  const OURS =
    "https://github.com/yaccob/DanyWhere/releases/download/v0.9.1/DanyWhere_0.9.1_arm64-setup.exe";
  const RELEASES = "https://github.com/yaccob/DanyWhere/releases/latest";

  /** What the button opens when latest.json names `url` for this system. */
  const buttonOpens = async (url: string) => {
    setOsType("windows");
    mockCommand("isPortable", async () => true);
    mockCommand("getUpdateWay", async () => "downloads_installer" as const);
    looksAnswer({
      ...release("0.9.1"),
      rawJson: {
        version: "0.9.1",
        platforms: { "windows-aarch64-nsis": { url, signature: "…" } },
      },
    });
    await render();
    await press(screen.getByRole("button", { name: "Update available" }));
    // The view of what is new has the portable copy's last step now; its
    // button says what it does.
    const button =
      screen.queryByRole("button", { name: "Download installer" }) ??
      screen.getByRole("button", { name: "Open GitHub Releases" });
    const label = button.textContent;
    await press(button);
    const opened = ipcCalls()
      .filter((call) => call.cmd === "plugin:opener|open_url")
      .map((call) => (call.args as { url: string }).url);
    return { opened, label };
  };

  test("opens DanyWhere's installer that latest.json names", async () => {
    expect(await buttonOpens(OURS)).toEqual({
      opened: [OURS],
      label: "Download installer",
    });
    expect(callsOf("reportUpdateAddressNotOurs")).toHaveLength(0);
  });

  test("opens the releases page for an address that isn't ours, and says so to the log", async () => {
    expect(
      await buttonOpens(
        "https://github.com@evil.example/yaccob/DanyWhere/releases/x.exe",
      ),
    ).toEqual({ opened: [RELEASES], label: "Open GitHub Releases" });
    // Without the address: the command takes nothing.
    expect(callsOf("reportUpdateAddressNotOurs")).toEqual([[]]);
  });

  test("an installed version never checks the address: its update runs as always", async () => {
    setOsType("windows");
    mockCommand("isPortable", async () => false);
    looksAnswer({
      ...release("0.9.1"),
      rawJson: {
        version: "0.9.1",
        platforms: {
          "windows-aarch64-nsis": {
            url: "https://evil.example/x.exe",
            signature: "…",
          },
        },
      },
    });
    await render();
    expect(
      screen.queryByRole("button", { name: "Update available" }) !== null,
    ).toBe(true);
    expect(callsOf("reportUpdateAddressNotOurs")).toHaveLength(0);
  });
});

// DanyWhere: the footer's row cuts this text first where it has no room.
describe("the text cut off in the footer", () => {
  const point = (text: string) => {
    const shown = screen.getByText(text);
    fireEvent.mouseEnter(shown);
    return shown;
  };
  const cut = () =>
    withSizes({ "[data-may-cut]": { scrollWidth: 140, clientWidth: 60 } });
  const fits = () =>
    withSizes({ "[data-may-cut]": { scrollWidth: 60, clientWidth: 60 } });

  test("shows whole when the mouse points at it, and only then", async () => {
    looksAnswer(null);
    await render();
    cut();
    expect(point("Check for updates").title).toBe("Check for updates");
    fits();
    expect(point("Check for updates").hasAttribute("title")).toBe(false);
  });

  test("a text that can't be clicked shows whole too", async () => {
    looksAnswer(null);
    await render(false, { locked: true });
    cut();
    expect(point("Update Checking Disabled").title).toBe(
      "Update Checking Disabled",
    );
  });

  test("a failed look keeps its reason, below the text that is cut", async () => {
    looksAnswer(new Error(OFFLINE));
    await render();
    fits();
    const text = "Update check failed";
    expect(point(text).title).toBe(OFFLINE_SENTENCE);
    cut();
    expect(point(text).title).toBe(`${text}\n${OFFLINE_SENTENCE}`);
  });
});
