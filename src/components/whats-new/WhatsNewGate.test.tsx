// DanyWhere: the news once after an update (A230): whoever didn't read
// them before it (an update by a package manager or Homebrew, the portable
// copy, an update from 0.11.0, which knows no view before it) sees every
// version since the old one, from the notes inside the program, without
// the network. Which versions is the backend's rule
// (`danywhere_core::updates::after_update`); the window shows them.
import { describe, expect, test } from "bun:test";
import { act, screen } from "@testing-library/react";
import type { ShownVersion, UpdateNotesShown } from "@/bindings";
import { HISTORY_LOCATION } from "@/lib/navigation";
import {
  openLocation,
  useNavigationRequest,
} from "@/stores/navigationRequestStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import { switchTestLanguage } from "@/test/i18n";
import { mockIpc } from "@/test/tauri-mock";
import { isVisible, rawTextIn, visibleText } from "@/test/visible";
import { WhatsNewGate } from "./WhatsNewGate";

const shown = (version: string): ShownVersion => ({
  version,
  date: "2026-12-20",
  markdown: `## Headline of ${version}\n\nThe text of ${version}.`,
  english_instead: false,
});

const THREE: UpdateNotesShown = {
  versions: [shown("0.12.0"), shown("0.11.1"), shown("0.11.0")],
  folded: true,
  newest_has_note: true,
};

const NONE: UpdateNotesShown = {
  versions: [],
  folded: false,
  newest_has_note: false,
};

const started = async (installed: string, news: UpdateNotesShown) => {
  mockIpc("plugin:app|version", () => installed);
  mockCommand("getNewsAfterUpdate", async () => news);
  mockCommand("updateNewsSeen", async () => ok(null));
  await renderPage(<WhatsNewGate />, { settings: settingsWith() });
  await settle();
};

/** Each version's heading, in the order shown. */
const versionHeadings = () =>
  Array.from(
    document.querySelectorAll("details[data-version] > summary h3"),
  ).map((heading) => heading.textContent?.replace("›", "").trim());

describe("the news after an update", () => {
  test("every version since the old one, folded, from the notes inside the program", async () => {
    await started("0.12.0", THREE);
    const dialog = screen.getByRole("dialog");
    expect(isVisible(dialog)).toBe(true);
    expect(
      visibleText(dialog).includes(
        "New in DanyWhere 0.12.0 and the versions before it",
      ),
    ).toBe(true);
    expect(versionHeadings()).toEqual([
      "Version 0.12.0",
      "Version 0.11.1",
      "Version 0.11.0",
    ]);
    // Folded: each with its headings, none open.
    expect(dialog.querySelectorAll("details[open]").length).toBe(0);
    // The notes inside the program went to the rule, in the app's
    // language; nothing asked the network for them.
    expect(callsOf("getNewsAfterUpdate")).toEqual([
      [
        [
          { version: "0.12.0", date: "2026-12-20", notes: { en: "## New" } },
          { version: "0.11.0", date: "2026-12-17", notes: { en: "## Older" } },
        ],
        "en",
      ],
    ]);
    expect(callsOf("getUpdateNotesShown")).toEqual([]);
    expect(rawTextIn(dialog)).toEqual([]);
  });

  test("one version alone is open, with its title", async () => {
    await started("0.12.0", {
      versions: [shown("0.12.0")],
      folded: false,
      newest_has_note: true,
    });
    const dialog = screen.getByRole("dialog");
    expect(visibleText(dialog).includes("New in DanyWhere v0.12.0")).toBe(true);
    expect(dialog.querySelectorAll("details[open]").length).toBe(1);
    expect(visibleText(dialog).includes("The text of 0.12.0.")).toBe(true);
  });

  test("closed, they count as seen up to the installed version and don't come again", async () => {
    await started("0.12.0", THREE);
    await press(screen.getByRole("button", { name: "Close" }));
    expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
    expect(screen.queryAllByRole("dialog")).toHaveLength(0);
  });

  test("closed by an ask for History, they count as seen and it shows", async () => {
    await started("0.12.0", THREE);
    const history = HISTORY_LOCATION;
    let accepted = false;
    await act(async () => {
      accepted = openLocation(history);
    });
    await settle();
    expect(accepted).toBe(true);
    expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
    expect(screen.queryAllByRole("dialog")).toHaveLength(0);
    expect(useNavigationRequest.getState().requested).toEqual(history);
    // A subsequent settings update does not re-open it for the same version.
    await act(async () => {
      const current = useSettingsStore.getState().settings;
      if (current) {
        useSettingsStore.setState({
          settings: { ...current, whats_new_last_seen_version: "0.12.0" },
        });
      }
    });
    await settle();
    expect(screen.queryAllByRole("dialog")).toHaveLength(0);
    expect(callsOf("getNewsAfterUpdate")).toHaveLength(1);
  });

  test("asked for a page while the window wasn't on the screen, they stay and don't count as seen", async () => {
    await started("0.12.0", THREE);
    const history = HISTORY_LOCATION;
    let accepted = false;
    await act(async () => {
      accepted = openLocation(history, null, false);
    });
    await settle();
    expect(accepted).toBe(true);
    expect(useNavigationRequest.getState().requested).toEqual(history);
    expect(screen.queryAllByRole("dialog")).toHaveLength(1);
    expect(callsOf("updateNewsSeen")).toEqual([]);
    await press(screen.getByRole("button", { name: "Close" }));
    expect(screen.queryAllByRole("dialog")).toHaveLength(0);
    expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
  });

  test("closed while the notes are asked for again, the late answer doesn't bring them back", async () => {
    await started("0.12.0", THREE);
    let answer!: (news: UpdateNotesShown) => void;
    mockCommand(
      "getNewsAfterUpdate",
      () =>
        new Promise<UpdateNotesShown>((resolve) => {
          answer = resolve;
        }),
    );
    // Another language: the notes are asked for in it.
    await act(async () => switchTestLanguage("de"));
    await settle();
    expect(callsOf("getNewsAfterUpdate")).toHaveLength(2);
    await press(screen.getByRole("button", { name: "Schließen" }));
    expect(screen.queryAllByRole("dialog")).toHaveLength(0);

    await act(async () => answer(THREE));
    await settle();
    expect(screen.queryAllByRole("dialog")).toHaveLength(0);
    expect(callsOf("updateNewsSeen")).toEqual([["0.12.0"]]);
  });

  test("nothing to show (a new installation, news read before, the switch off): no dialog", async () => {
    await started("0.12.0", NONE);
    expect(callsOf("getNewsAfterUpdate")).toHaveLength(1);
    expect(screen.queryAllByRole("dialog")).toHaveLength(0);
  });
});
