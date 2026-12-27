// DanyWhere: what is new before an update (the sketch's pictures 4, 5, 7 to
// 13 and 16 to 18): the bar that announces a version once, the view with
// every version since the installed one, the states of its button and the
// last step where DanyWhere doesn't install itself. The backend's installer
// is a stand-in told how far it is; nothing reaches a release server.
import { describe, expect, test } from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import type {
  InstallWhen,
  ShownVersion,
  UpdateLoad,
  UpdateNotesShown,
  UpdateWay,
} from "@/bindings";
import { callsOf, emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, raisedNotices, renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { ipcCalls, mockIpc, setOsType } from "@/test/tauri-mock";
import { isVisible, rawTextIn, visibleText } from "@/test/visible";
import { useUpdateStore } from "@/stores/updateStore";
import type { UpdateInstaller } from "./install";
import { UpdateBar } from "./UpdateBar";
import { WhatsNewBeforeUpdate } from "./WhatsNewBeforeUpdate";

const note = (
  version: string,
  date: string,
  english_instead = false,
): ShownVersion => ({
  version,
  date,
  markdown: `## Headline A of ${version}\n\nThe text of ${version}.\n\n## Headline B of ${version}\n\n- a point`,
  english_instead,
});

const ONE: UpdateNotesShown = {
  versions: [note("0.10.1", "2026-12-16")],
  folded: false,
  newest_has_note: true,
};

const FIVE: UpdateNotesShown = {
  versions: [
    note("0.10.1", "2026-12-16"),
    note("0.10.0", "2026-12-12"),
    note("0.9.10", "2026-12-08", true),
    note("0.9.9", "2026-12-04"),
    note("0.9.8", "2026-12-02"),
  ],
  folded: true,
  newest_has_note: true,
};

const offerOf = (version: string, over: Record<string, boolean> = {}) => ({
  version,
  shows: true,
  skipped: false,
  announce_now: true,
  reminded: false,
  ...over,
});

/** The app with `newest` found, installed `installed`, the notes answered
 * with `notes`, the way `way`; with the bar and the view on the page. */
const found = async ({
  newest = "0.10.1",
  installed = "0.10.0",
  notes = ONE as UpdateNotesShown | "unreachable" | "missing",
  way = "installs_itself" as UpdateWay,
  announce = true,
  reminded = false,
  installer,
}: {
  newest?: string;
  installed?: string;
  notes?: UpdateNotesShown | "unreachable" | "missing";
  way?: UpdateWay;
  announce?: boolean;
  reminded?: boolean;
  installer?: UpdateInstaller;
} = {}) => {
  mockIpc("plugin:app|version", () => installed);
  mockCommand("getUpdateWay", async () => way);
  // The rules as the backend keeps them: announced once, then not again.
  let told = !announce;
  mockCommand("getUpdateOffer", async (version) =>
    offerOf(version, { announce_now: !told, reminded }),
  );
  mockCommand("chooseForUpdate", async () => {
    told = true;
    return ok(null);
  });
  mockCommand("getUpdateNotesShown", async () =>
    typeof notes === "string"
      ? { status: "error" as const, error: notes }
      : ok(notes),
  );
  if (installer) useUpdateStore.setState({ installer });
  const result = await renderPage(
    <>
      <UpdateBar />
      <WhatsNewBeforeUpdate />
    </>,
    { settings: settingsWith() },
  );
  await act(async () => {
    await useUpdateStore
      .getState()
      .setFound({ version: newest, rawJson: { platforms: {} } });
  });
  // The backend's announcer announces it where the rules let it
  // (`UpdateAnnounced`); the window doesn't decide that itself.
  if (!told) {
    told = true;
    await act(async () => {
      await useUpdateStore.getState().announced(newest);
    });
  }
  await settle();
  return result;
};

/** The view opened as the footer's word opens it. */
const openViewOf = async () => {
  await act(async () => useUpdateStore.getState().openView());
  await settle();
};

const openView = async () => {
  await press(screen.getByRole("button", { name: "What's new?" }));
};

/** The backend's installer as a stand-in: what was asked, and a state
 * the test tells as the backend would (`UpdateLoadChanged`). */
const heldInstaller = () => {
  const asked: [InstallWhen, string | null][] = [];
  const installer: UpdateInstaller = {
    begin: async (when, shown) => {
      asked.push([when, shown]);
    },
    now: async () => ({ state: "idle" }),
    follow: async () => () => {},
  };
  return {
    installer,
    asked,
    report: async (load: UpdateLoad) => {
      await act(async () => {
        await useUpdateStore.getState().loadChanged(load);
      });
      await settle();
    },
  };
};

const dialog = () => screen.getByRole("dialog");

describe("the bar at the top of the page (pictures 4 and 5)", () => {
  test("announces the version once, with what the person has", async () => {
    await found();
    const bar = screen.getByRole("status", { name: "New version" });
    expect(visibleText(bar)).toBe(
      "DanyWhere 0.10.1 is here You have 0.10.0. See what's new and install when it suits you. What's new? Remind me in a week",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("five versions back says how many lie between", async () => {
    await found({ notes: FIVE, installed: "0.9.7" });
    const bar = screen.getByRole("status", { name: "New version" });
    expect(visibleText(bar).includes("New versions since then: 5.")).toBe(true);
  });

  test("is no dialog and takes no focus", async () => {
    const before = document.activeElement;
    await found();
    expectSame(screen.queryByRole("dialog"), null);
    expectSame(document.activeElement, before);
  });

  test("the cross is Later, for this version", async () => {
    await found();
    await press(screen.getByRole("button", { name: "Close the notice" }));
    expect(callsOf("chooseForUpdate")).toEqual([["0.10.1", "later"]]);
    expectSame(screen.queryByRole("status", { name: "New version" }), null);
  });

  test("Remind me in a week is the reminder", async () => {
    await found();
    await press(screen.getByRole("button", { name: "Remind me in a week" }));
    expect(callsOf("chooseForUpdate")).toEqual([
      ["0.10.1", "remind_in_a_week"],
    ]);
  });

  test("after the reminder came, no reminder is offered again", async () => {
    await found({ reminded: true });
    expectSame(
      screen.queryByRole("button", { name: "Remind me in a week" }),
      null,
    );
  });

  test("doesn't show while the rules hold the announcement back", async () => {
    await found({ announce: false });
    expectSame(screen.queryByRole("status", { name: "New version" }), null);
  });
});

describe("the view of what is new (pictures 7 and 8)", () => {
  test("one version alone is open, its install button visible, the focus not on it", async () => {
    await found();
    await openView();
    expect(screen.getByRole("heading", { level: 2 }).textContent).toBe(
      "New in DanyWhere 0.10.1",
    );
    expect(visibleText(dialog()).includes("Installed: 0.10.0.")).toBe(true);
    expect(visibleText(dialog()).includes("The text of 0.10.1.")).toBe(true);
    const install = screen.getByRole("button", {
      name: "Install 0.10.1 and restart",
    });
    expect(isVisible(install)).toBe(true);
    expect(document.activeElement === install).toBe(false);
    for (const name of ["Later", "Skip this version", "Remind me in a week"]) {
      expect([
        name,
        screen.queryAllByRole("button", { name }).length > 0,
      ]).toEqual([name, true]);
    }
    expect(rawTextIn()).toEqual([]);
  });

  test("several versions are folded, newest first, each with its headings", async () => {
    await found({ notes: FIVE, installed: "0.9.7" });
    await openView();
    expect(screen.getByRole("heading", { level: 2 }).textContent).toBe(
      "New since your version 0.9.7",
    );
    expect(
      visibleText(dialog()).includes(
        "Versions: 5, the newest first. Installed: 0.9.7.",
      ),
    ).toBe(true);
    // Each version's heading, in its summary; a screen reader jumps from
    // one to the next.
    const headings = [...dialog().querySelectorAll("summary h3")].map((h) =>
      h.textContent?.replace("›", ""),
    );
    expect(headings).toEqual([
      "Version 0.10.1",
      "Version 0.10.0",
      "Version 0.9.10",
      "Version 0.9.9",
      "Version 0.9.8",
    ]);
    const details = [...dialog().querySelectorAll("details")];
    expect(details.map((d) => d.open)).toEqual([
      false,
      false,
      false,
      false,
      false,
    ]);
    expect(visibleText(details[1]).includes("Headline A of 0.10.0")).toBe(true);
    expect(visibleText(details[1]).includes("Headline B of 0.10.0")).toBe(true);
  });

  test("a version opens with its summary, by Enter or Space as well", async () => {
    await found({ notes: FIVE, installed: "0.9.7" });
    await openView();
    const details = dialog().querySelectorAll("details")[2];
    const summary = details.querySelector("summary");
    expect(summary !== null).toBe(true);
    // A native disclosure: keyboard and screen reader get it from the browser.
    await press(summary!);
    expect(details.open).toBe(true);
  });

  test("a note only in English says so above it", async () => {
    await found({ notes: FIVE, installed: "0.9.7" });
    await openView();
    const englishOnly = dialog().querySelectorAll("details")[2];
    expect(
      englishOnly.textContent?.includes(
        "This text is only available in English.",
      ),
    ).toBe(true);
    expect(
      dialog()
        .querySelectorAll("details")[1]
        .textContent?.includes("This text is only available in English."),
    ).toBe(false);
  });

  test("the news count as seen once the view showed them", async () => {
    await found();
    expect(callsOf("updateNewsSeen")).toEqual([]);
    await openView();
    expect(callsOf("updateNewsSeen")).toEqual([["0.10.1"]]);
  });

  test("the offered version without a note of its own: its news still come after the update", async () => {
    // Only the versions shown count as seen: the offered one's news were
    // never in the view, so they come once it is installed.
    await found({
      newest: "0.10.2",
      notes: { ...ONE, newest_has_note: false },
    });
    await openView();
    expect(callsOf("updateNewsSeen")).toEqual([["0.10.1"]]);
  });

  test("Escape is Later", async () => {
    await found();
    await openView();
    await act(async () => {
      fireEvent.keyDown(document, { key: "Escape", code: "Escape" });
    });
    await settle();
    expectSame(screen.queryByRole("dialog"), null);
    expect(callsOf("chooseForUpdate")).toEqual([["0.10.1", "later"]]);
  });

  test("Skip this version is stored", async () => {
    await found();
    await openView();
    await press(screen.getByRole("button", { name: "Skip this version" }));
    expect(callsOf("chooseForUpdate")).toEqual([["0.10.1", "skip"]]);
  });

  test("the tray's line or the notification opens it for its version", async () => {
    await found({ announce: false });
    await act(async () => {
      await useUpdateStore.getState().openFor("0.10.1");
    });
    await settle();
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
    expect(screen.getByRole("heading", { level: 2 }).textContent).toBe(
      "New in DanyWhere 0.10.1",
    );
  });
});

describe("where the notes are missing (picture 9)", () => {
  test("not reachable: says so, installs all the same, links the version's page", async () => {
    await found({ notes: "unreachable" });
    await openView();
    const text = visibleText(dialog());
    expect(text.includes("What's new can't be loaded right now.")).toBe(true);
    expect(text.includes("You can install all the same.")).toBe(true);
    await press(
      screen.getByRole("link", { name: "Open the page of version 0.10.1" }),
    );
    const opened = ipcCalls()
      .filter((call) => call.cmd === "plugin:opener|open_url")
      .map((call) => (call.args as { url: string }).url);
    expect(opened).toEqual([
      "https://github.com/yaccob/DanyWhere/releases/tag/v0.10.1",
    ]);
    expect(
      screen.queryAllByRole("button", { name: "Install 0.10.1 and restart" }),
    ).toHaveLength(1);
  });

  test("no file at this release: says the text isn't there yet, not a word of the connection", async () => {
    await found({ notes: "missing" });
    await openView();
    const text = visibleText(dialog());
    expect(text.includes("The text for version 0.10.1 isn't there yet.")).toBe(
      true,
    );
    expect(text.includes("can't be loaded")).toBe(false);
  });

  test("the offered version without a note of its own: said, with its page, the older ones below", async () => {
    await found({
      newest: "0.10.2",
      notes: { ...ONE, newest_has_note: false },
    });
    await openView();
    const text = visibleText(dialog());
    expect(
      text.includes(
        "The text for version 0.10.2 isn't there yet. Below is what came before it.",
      ),
    ).toBe(true);
    expect(text.includes("The text of 0.10.1.")).toBe(true);
    expect(
      screen.queryAllByRole("link", {
        name: "Open the page of version 0.10.2",
      }),
    ).toHaveLength(1);
  });
});

describe("right to left (picture 10)", () => {
  test("Hebrew: the window's direction, the texts in Hebrew, no key showing", async () => {
    await switchTestLanguage("he");
    await found({ notes: FIVE, installed: "0.9.7" });
    await act(async () => useUpdateStore.getState().openView());
    await settle();
    expect(
      screen.getByRole("heading", { level: 2 }).textContent?.includes("0.9.7"),
    ).toBe(true);
    expect(visibleText(dialog()).includes("New since your version")).toBe(
      false,
    );
    expect(rawTextIn()).toEqual([]);
    // The fold's arrow turns with the direction.
    const arrow = dialog().querySelector("summary [aria-hidden='true']");
    expect(arrow?.className.includes("rtl:-scale-x-100")).toBe(true);
  });
});

describe("the button's states (pictures 11, 12, 13)", () => {
  const pressInstall = async () =>
    press(screen.getByRole("button", { name: "Install 0.10.1 and restart" }));

  test("asks the backend for the version shown, after the dictation", async () => {
    const held = heldInstaller();
    await found({ installer: held.installer });
    await openView();
    await pressInstall();
    expect(held.asked).toEqual([["after_dictation", "0.10.1"]]);
  });

  test("while it loads: the progress, the view can be closed without a choice", async () => {
    const held = heldInstaller();
    await found({ installer: held.installer });
    await openView();
    await pressInstall();
    await held.report({
      state: "loading",
      version: "0.10.1",
      received_kb: 4000,
      percent: 40,
      when: "after_dictation",
    });
    const text = dialog().textContent ?? "";
    expect(text.includes("Downloading … 40 %")).toBe(true);
    expect(text.includes("You can close this and keep dictating.")).toBe(true);
    // A screen reader hears it every 25 percent.
    const live = dialog().querySelector("[aria-live='polite']");
    expect(live?.textContent).toBe("Downloading … 25 %");
    await press(screen.getByRole("button", { name: "Close" }));
    expectSame(screen.queryByRole("dialog"), null);
    expect(callsOf("chooseForUpdate")).toEqual([]);
  });

  test("a window opened again finds the loading where the backend is", async () => {
    const held = heldInstaller();
    held.installer.now = async () => ({
      state: "loading",
      version: "0.10.1",
      received_kb: 9000,
      percent: 90,
      when: "after_dictation",
    });
    await found({ installer: held.installer });
    await act(async () => {
      useUpdateStore.getState().follow();
    });
    await settle();
    await openView();
    expect((dialog().textContent ?? "").includes("Downloading … 90 %")).toBe(
      true,
    );
    expect(held.asked).toEqual([]);
  });

  test("a dictation is running: it waits, and the next start keeps it for the Quit", async () => {
    const held = heldInstaller();
    await found({ installer: held.installer });
    await openView();
    await pressInstall();
    await held.report({
      state: "waiting_for_dictation",
      version: "0.10.1",
      installed: false,
    });
    expect(
      visibleText(dialog()).includes(
        "Downloaded. A dictation is running: DanyWhere restarts as soon as its text is in.",
      ),
    ).toBe(true);
    await press(screen.getByRole("button", { name: /at the next start$/ }));
    expect(held.asked).toEqual([
      ["after_dictation", "0.10.1"],
      ["at_quit", "0.10.1"],
    ]);
    await held.report({
      state: "loaded",
      version: "0.10.1",
      when: "at_quit",
      failed_before: null,
    });
    expect(useUpdateStore.getState().install.kind).toBe("at_quit");
  });

  test("installed, before the restart: says it restarts, nothing to press", async () => {
    const held = heldInstaller();
    await found({ installer: held.installer });
    await openView();
    await pressInstall();
    await held.report({
      state: "installing",
      version: "0.10.1",
      when: "after_dictation",
    });
    expect(
      visibleText(dialog()).includes(
        "Installing 0.10.1 … DanyWhere starts again in a moment.",
      ),
    ).toBe(true);
    expect(
      screen.queryAllByRole("button", { name: /and restart/ }),
    ).toHaveLength(0);
  });

  test("a version ready since the last time: installed now on a press, with why the Quit didn't", async () => {
    const held = heldInstaller();
    await found({ installer: held.installer });
    await held.report({
      state: "loaded",
      version: "0.10.1",
      when: "at_quit",
      failed_before: "disk_full",
    });
    await openView();
    expect(
      visibleText(dialog()).includes(
        "Version 0.10.1 is downloaded and is installed when you quit DanyWhere. The disk is full, so the update couldn't be saved.",
      ),
    ).toBe(true);
    await pressInstall();
    expect(held.asked).toEqual([["after_dictation", "0.10.1"]]);
  });

  test("it failed: the reason in today's words, the old version keeps running, installing begins anew", async () => {
    const held = heldInstaller();
    await found({ installer: held.installer });
    await openView();
    await pressInstall();
    await held.report({
      state: "failed",
      version: "0.10.1",
      reason: "offline",
      detail: "error sending request",
    });
    const alert = screen.getByRole("alert");
    expect(visibleText(alert)).toBe(
      "Not installed. DanyWhere couldn't reach the update server. Is this computer online? Your version 0.10.0 keeps running as before.",
    );
    await pressInstall();
    expect(held.asked).toEqual([
      ["after_dictation", "0.10.1"],
      ["after_dictation", "0.10.1"],
    ]);
  });

  test("refused by the backend: says why, as a failure", async () => {
    const installer: UpdateInstaller = {
      ...heldInstaller().installer,
      begin: async () => {
        throw new Error("This copy doesn't install its updates itself");
      },
    };
    await found({ installer });
    await openView();
    await pressInstall();
    expect(
      visibleText(screen.getByRole("alert")).startsWith("Not installed."),
    ).toBe(true);
  });

  test("a newer version than the one read came out: nothing installed, its notes come first", async () => {
    const held = heldInstaller();
    await found({ installer: held.installer });
    await openView();
    await pressInstall();
    await held.report({
      state: "newer_than_shown",
      shown: "0.10.1",
      found: "0.10.2",
    });
    expect(
      visibleText(dialog()).includes(
        "Meanwhile DanyWhere 0.10.2 came out. Read what's new in it, then install.",
      ),
    ).toBe(true);
    await press(
      screen.getByRole("button", { name: "Install 0.10.2 and restart" }),
    );
    expect(held.asked[held.asked.length - 1]).toEqual([
      "after_dictation",
      "0.10.2",
    ]);
  });

  test("withdrawn meanwhile: the look finds nothing, the view goes", async () => {
    const held = heldInstaller();
    await found({ installer: held.installer });
    await openView();
    await pressInstall();
    await held.report({ state: "looking", when: "after_dictation" });
    await held.report({ state: "idle" });
    expectSame(screen.queryByRole("dialog"), null);
    expect(useUpdateStore.getState().found).toBeNull();
  });

  test("closed while it fails: the footer keeps the failure", async () => {
    const held = heldInstaller();
    await found({ installer: held.installer });
    await openView();
    await pressInstall();
    await press(screen.getByRole("button", { name: "Close" }));
    await held.report({
      state: "failed",
      version: "0.10.1",
      reason: "signature",
      detail: "",
    });
    expect(raisedNotices()).toEqual([
      "Update not installed | The download's signature didn't match, so nothing was installed.",
    ]);
  });
});

// The person always decides: at once, or only at the next start; the same
// two ways wherever the view installs, with or without a dictation.
describe("at once or at the next start", () => {
  const nextStart = () =>
    screen.queryByRole("button", { name: /at the next start$/ });
  const atOnce = (version = "0.10.1") =>
    screen.queryByRole("button", { name: `Install ${version} and restart` });
  const choices = () => [atOnce() !== null, nextStart() !== null];
  const loading = (when: InstallWhen): UpdateLoad => ({
    state: "loading",
    version: "0.10.1",
    received_kb: 4000,
    percent: 40,
    when,
  });
  const waits = (version: string): UpdateLoad => ({
    state: "loaded",
    version,
    when: "at_quit",
    failed_before: null,
  });

  for (const way of [
    "installs_itself",
    "installs_with_password",
    "homebrew",
  ] as UpdateWay[]) {
    test(`${way}: both stand there without a dictation, and what sets them apart from Later`, async () => {
      const held = heldInstaller();
      await found({ installer: held.installer, way });
      await openView();
      expect(choices()).toEqual([true, true]);
      expect(
        visibleText(dialog()).includes(
          "“Install at the next start” downloads 0.10.1 now and installs it when you quit DanyWhere. With “Later”, nothing is downloaded.",
        ),
      ).toBe(true);
      await press(nextStart()!);
      expect(held.asked).toEqual([["at_quit", "0.10.1"]]);
      expect(rawTextIn()).toEqual([]);
    });
  }

  for (const way of [
    "downloads_installer",
    "by_package_manager",
  ] as UpdateWay[]) {
    test(`${way}: neither, since this copy doesn't install itself`, async () => {
      await found({ way });
      await openView();
      expect(choices()).toEqual([false, false]);
    });
  }

  test("Later loads nothing", async () => {
    const held = heldInstaller();
    await found({ installer: held.installer });
    await openView();
    await press(screen.getByRole("button", { name: "Later" }));
    expect(held.asked).toEqual([]);
    expect(callsOf("chooseForUpdate")).toEqual([["0.10.1", "later"]]);
  });

  test("the next start: the bar goes, and the version isn't announced by itself any more", async () => {
    const held = heldInstaller();
    await found({ installer: held.installer });
    await openView();
    await press(nextStart()!);
    expectSame(screen.queryByRole("status", { name: "New version" }), null);
    expect(callsOf("chooseForUpdate")).toEqual([["0.10.1", "later"]]);
  });

  test("while it loads for the next start: no word of a restart, and at once is still there", async () => {
    const held = heldInstaller();
    await found({ installer: held.installer });
    await openView();
    await press(nextStart()!);
    await held.report(loading("at_quit"));
    const text = visibleText(dialog());
    expect(
      text.includes(
        "You can close this and keep dictating. Once everything is downloaded, 0.10.1 is installed when you quit DanyWhere.",
      ),
    ).toBe(true);
    expect(text.includes("restarts only once")).toBe(false);
    expect(choices()).toEqual([true, false]);
    await press(atOnce()!);
    expect(held.asked).toEqual([
      ["at_quit", "0.10.1"],
      ["after_dictation", "0.10.1"],
    ]);
  });

  test("while it loads to be installed at once: the next start is still there", async () => {
    const held = heldInstaller();
    await found({ installer: held.installer });
    await openView();
    await press(atOnce()!);
    await held.report(loading("after_dictation"));
    expect(choices()).toEqual([false, true]);
    await press(nextStart()!);
    expect(held.asked).toEqual([
      ["after_dictation", "0.10.1"],
      ["at_quit", "0.10.1"],
    ]);
  });

  test("the loading for the next start failed: trying again doesn't mean a restart", async () => {
    const held = heldInstaller();
    await found({ installer: held.installer });
    await openView();
    await press(nextStart()!);
    await held.report({
      state: "failed",
      version: "0.10.1",
      reason: "offline",
      detail: "",
    });
    expect(choices()).toEqual([true, true]);
    await press(nextStart()!);
    expect(held.asked).toEqual([
      ["at_quit", "0.10.1"],
      ["at_quit", "0.10.1"],
    ]);
  });

  test("refused by the backend: the next start says why too", async () => {
    await found({
      installer: {
        ...heldInstaller().installer,
        begin: async () => {
          throw new Error("This copy doesn't install its updates itself");
        },
      },
    });
    await openView();
    await press(nextStart()!);
    expect(
      visibleText(screen.getByRole("alert")).startsWith("Not installed."),
    ).toBe(true);
  });

  test("a newer version came out while one waits: each is called by its own number", async () => {
    const held = heldInstaller();
    await found({ installer: held.installer });
    await held.report(waits("0.10.1"));
    await act(async () => {
      await useUpdateStore
        .getState()
        .setFound({ version: "0.10.2", rawJson: undefined });
    });
    await openViewOf();
    const text = visibleText(dialog());
    expect(
      text.includes(
        "Version 0.10.1 is downloaded and is installed when you quit DanyWhere.",
      ),
    ).toBe(true);
    expect(text.includes("Meanwhile DanyWhere 0.10.2 came out.")).toBe(true);
    await press(nextStart()!);
    await press(atOnce("0.10.2")!);
    expect(held.asked).toEqual([
      ["at_quit", "0.10.2"],
      ["after_dictation", "0.10.2"],
    ]);
  });

  // A look finds 0.10.2 while 0.10.1 loads or installs.
  const newerFoundDuring = async (load: UpdateLoad) => {
    const held = heldInstaller();
    await found({ installer: held.installer });
    await held.report(load);
    await act(async () => {
      await useUpdateStore
        .getState()
        .setFound({ version: "0.10.2", rawJson: undefined });
    });
    await openViewOf();
    return held;
  };

  test("a newer version came out while one loads for the next start: the one that loads is named", async () => {
    const held = await newerFoundDuring(loading("at_quit"));
    expect(
      visibleText(dialog()).includes(
        "Once everything is downloaded, 0.10.1 is installed when you quit DanyWhere.",
      ),
    ).toBe(true);
    expect([atOnce("0.10.1") !== null, atOnce("0.10.2") !== null]).toEqual([
      true,
      false,
    ]);
    await press(atOnce("0.10.1")!);
    expect(held.asked).toEqual([["after_dictation", "0.10.1"]]);
  });

  test("a newer version came out while one loads: the next start is chosen for the one that loads, the newer one stays offered", async () => {
    const held = await newerFoundDuring(loading("after_dictation"));
    await press(nextStart()!);
    expect(held.asked).toEqual([["at_quit", "0.10.1"]]);
    expect(callsOf("chooseForUpdate")).toEqual([]);
  });

  for (const when of ["after_dictation", "at_quit"] as InstallWhen[]) {
    test(`a newer version came out while one installs (${when}): the one that installs is named`, async () => {
      await newerFoundDuring({ state: "installing", version: "0.10.1", when });
      const text = visibleText(dialog());
      expect(text.includes("Installing 0.10.1 …")).toBe(true);
      expect(text.includes("Installing 0.10.2")).toBe(false);
    });
  }

  test("installing as DanyWhere quits: no word of a new start", async () => {
    const held = heldInstaller();
    await found({ installer: held.installer });
    await held.report(waits("0.10.1"));
    await openView();
    await held.report({
      state: "installing",
      version: "0.10.1",
      when: "at_quit",
    });
    const text = visibleText(dialog());
    expect(text.includes("Installing 0.10.1 … Then DanyWhere quits.")).toBe(
      true,
    );
    expect(text.includes("starts again")).toBe(false);
  });
});

describe("a copy the package manager keeps up to date", () => {
  test("neither the bar nor the view speaks of installing", async () => {
    await found({ way: "by_package_manager", notes: "unreachable" });
    const bar = screen.getByRole("status", { name: "New version" });
    expect(visibleText(bar).includes("install")).toBe(false);
    await openView();
    expect(visibleText(dialog()).includes("You can install")).toBe(false);
  });
});

describe("where DanyWhere doesn't install itself (pictures 16, 17, 18)", () => {
  test("deb and rpm: a sentence on the password above the button", async () => {
    await found({ way: "installs_with_password" });
    await openView();
    expect(
      visibleText(dialog()).includes(
        "Your system asks for your password while installing",
      ),
    ).toBe(true);
    expect(
      screen.queryAllByRole("button", { name: "Install 0.10.1 and restart" }),
    ).toHaveLength(1);
  });

  test("the portable copy: the button downloads DanyWhere's installer", async () => {
    setOsType("windows");
    const url =
      "https://github.com/yaccob/DanyWhere/releases/download/v0.10.1/DanyWhere_0.10.1_arm64-setup.exe";
    await found({ way: "downloads_installer" });
    await act(async () => {
      useUpdateStore.setState({
        found: {
          version: "0.10.1",
          rawJson: {
            platforms: { "windows-aarch64-nsis": { url, signature: "…" } },
          },
        },
      });
    });
    await openView();
    expect(
      screen.queryAllByRole("button", { name: /and restart/ }),
    ).toHaveLength(0);
    await press(screen.getByRole("button", { name: "Download installer" }));
    const opened = ipcCalls()
      .filter((call) => call.cmd === "plugin:opener|open_url")
      .map((call) => (call.args as { url: string }).url);
    expect(opened).toEqual([url]);
  });

  test("Homebrew's copy: the button installs, and the tap's command is there to copy", async () => {
    await found({ way: "homebrew" });
    await openView();
    expect(
      screen.queryAllByRole("button", { name: "Install 0.10.1 and restart" }),
    ).toHaveLength(1);
    expect(
      visibleText(dialog()).includes(
        "Installed with Homebrew? You can also update in the Terminal:",
      ),
    ).toBe(true);
    expect(
      visibleText(dialog()).includes(
        "brew upgrade --cask yaccob/tap/danywhere",
      ),
    ).toBe(true);
    await press(screen.getByRole("button", { name: "Copy command" }));
    expect(callsOf("copyToClipboard")).toEqual([
      ["brew upgrade --cask yaccob/tap/danywhere"],
    ]);
    expect(
      screen.queryAllByRole("button", { name: "Command copied" }),
    ).toHaveLength(1);
    expect(rawTextIn(dialog())).toEqual([]);
  });

  test("Homebrew's command that can't be copied says so", async () => {
    mockCommand("copyToClipboard", async () => err("the clipboard is gone"));
    await found({ way: "homebrew" });
    await openView();
    await press(screen.getByRole("button", { name: "Copy command" }));
    expect(raisedNotices()).toEqual([
      "Nothing was copied: the clipboard couldn't be written.",
    ]);
    expect(
      screen.queryAllByRole("button", { name: "Command copied" }),
    ).toHaveLength(0);
  });

  test("a package manager's copy: what comes and Got it, which is Later", async () => {
    await found({ way: "by_package_manager" });
    await openView();
    expect(
      visibleText(dialog()).includes(
        "As soon as your package manager offers 0.10.1, it comes with your system's next update.",
      ),
    ).toBe(true);
    expect(
      screen.queryAllByRole("button", { name: /and restart/ }),
    ).toHaveLength(0);
    await press(screen.getByRole("button", { name: "Got it" }));
    expect(callsOf("chooseForUpdate")).toEqual([["0.10.1", "later"]]);
  });
});

describe("the backend says when (the announcer of the notification and the tray)", () => {
  test("the bar shows only once the backend announced, also in a window loaded again", async () => {
    await found({ announce: false });
    expectSame(screen.queryByRole("status", { name: "New version" }), null);
    // A window loaded again knows of no look yet.
    await act(async () => {
      await useUpdateStore.getState().setFound(null);
    });
    await act(async () => {
      useUpdateStore.getState().follow();
    });
    await act(async () => {
      emitEvent("updateAnnounced", { version: "0.10.1" });
    });
    await settle();
    expect(
      screen.queryAllByRole("status", { name: "New version" }),
    ).toHaveLength(1);
  });

  test("the notification's click or the tray's line opens the view for its version", async () => {
    await found({ announce: false });
    await act(async () => {
      useUpdateStore.getState().follow();
    });
    await act(async () => {
      emitEvent("updateNewsAsked", { version: "0.10.1" });
    });
    await settle();
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
  });
});

describe("a version the backend keeps", () => {
  test("stays the view's version when the footer's reset comes after it", async () => {
    const held = heldInstaller();
    await found({ installer: held.installer, announce: false });
    await held.report({
      state: "loaded",
      version: "0.10.1",
      when: "at_quit",
      failed_before: null,
    });
    // Checks switched off: the footer forgets what its look found.
    await act(async () => {
      await useUpdateStore.getState().setFound(null);
    });
    await openViewOf();
    await press(
      screen.getByRole("button", { name: "Install 0.10.1 and restart" }),
    );
    expect(held.asked).toEqual([["after_dictation", "0.10.1"]]);
  });
});

describe("a version whose loading failed", () => {
  test("goes once a look finds it withdrawn", async () => {
    const held = heldInstaller();
    await found({ installer: held.installer, announce: false });
    await held.report({
      state: "failed",
      version: "0.10.1",
      reason: "signature",
      detail: "",
    });
    // The footer's next look finds nothing newer: the release went.
    await act(async () => {
      await useUpdateStore.getState().setFound(null);
    });
    expect(useUpdateStore.getState().found).toBeNull();
  });
});
