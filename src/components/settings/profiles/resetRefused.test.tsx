// DanyWhere: "Page to Defaults" and "Whole Profile to Defaults" are one
// command, whatever the profile has of its own, so that they come about as a
// whole or not at all; a refusal says that nothing was reset, which value
// can't follow the defaults, why, and what can be done.
import { describe, expect, test } from "bun:test";
import { cleanup, screen, within } from "@testing-library/react";
import type { ResetRefused } from "@/bindings";
import { DEFAULTS_PAGES, type DefaultsPage } from "@/lib/navigation";
import { fieldsOnPage, OWN_WORKFLOW } from "@/lib/profileFields";
import { useNoticeStore } from "@/stores/noticeStore";
import { callsOf, mockCommand } from "@/test/bindings-mock";
import { settingsWith, type ProfileSpec } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, raisedNotices, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { ProfileOverview } from "./ProfileOverview";
import { ProfileScopedPage } from "./ProfileScopedPage";
import { kindOf } from "./scope/fieldKinds";

const WORK = "profile_1795300000001";
const END = "end_1795307930077";
const COMMANDS = [
  "resetProfileValues",
  "resetProfileEntry",
  "resetWholeProfile",
] as const;

/** A profile that has every value of `page` as its own, of a list two
 * entries, one of them switched off. */
const withAllOf = (page: DefaultsPage): ProfileSpec => {
  const fields = fieldsOnPage(page);
  const lists = fields.filter((field) => kindOf(field).kind !== "value");
  return {
    id: WORK,
    name: "Work",
    own: [
      ...fields.filter((field) => !lists.includes(field)),
      ...(page === "workflow" ? [OWN_WORKFLOW] : []),
    ],
    ownEntries: Object.fromEntries(
      lists.map((field) => [field, { own: ["mine"], off: ["theirs"] }]),
    ),
  };
};

const ofItsOwn: ProfileSpec = {
  id: WORK,
  name: "Work",
  own: ["paste_method"],
  ownEntries: { end_keys: { own: [END], off: [] } },
  values: {
    paste_method: "none",
    end_keys: [
      {
        id: END,
        name: "Send",
        shortcut: "f7",
        append_text: "",
        send_context: false,
        post_processes: false,
        prompt_id: "",
        send_collected_context: true,
      },
    ],
  },
};

const refuse = (error: ResetRefused) => {
  for (const command of ["resetProfileValues", "resetWholeProfile"] as const)
    mockCommand(command, async () => ({ status: "error" as const, error }));
};

const renderScoped = (page: DefaultsPage, profile: ProfileSpec) =>
  renderPage(
    <ProfileScopedPage profileId={WORK} page={page}>
      <div />
    </ProfileScopedPage>,
    { settings: settingsWith({ profiles: [profile] }) },
  );

const confirm = async (button: string, reset = "Reset") => {
  await press(screen.getByRole("button", { name: button }));
  const dialog = screen.getByRole("dialog");
  await press(within(dialog).getByRole("button", { name: reset }));
  await settle();
};

describe("one command for all values", () => {
  for (const page of DEFAULTS_PAGES) {
    if (fieldsOnPage(page).length === 0) continue;
    test(`of the page ${page}`, async () => {
      setOsType("macos");
      await renderScoped(page, withAllOf(page));
      await press(screen.getByRole("button", { name: "Page to Defaults" }));
      const dialog = screen.queryByRole("dialog");
      if (dialog)
        await press(within(dialog).getByRole("button", { name: "Reset" }));
      await settle();
      const calls = COMMANDS.flatMap((command) =>
        callsOf(command).map(() => command),
      );
      expect(calls).toEqual(["resetProfileValues"]);
    });
  }
});

describe("a refused reset", () => {
  const CANCEL: ResetRefused = {
    reason: `conflict:workflow:w1@${WORK}`,
    value: { field: "end_keys", entry: END },
  };

  test("of a page names the value, the reason and what can be done", async () => {
    refuse(CANCEL);
    await renderScoped("workflow", ofItsOwn);
    await confirm("Page to Defaults");
    expect(raisedNotices()).toEqual([
      "Nothing was reset: “End Shortcuts: Send” can't follow the defaults | " +
        "Change the shortcuts in this profile or in the defaults, then reset again. " +
        "Reason: A key of the workflow of “Work” already uses this shortcut",
    ]);
    // Theirs to put right: no report of a fault is offered.
    expect(useNoticeStore.getState().local[0].fault).toBeUndefined();
  });

  test("of the whole profile says the same", async () => {
    refuse({ ...CANCEL, reason: "end-key-last" });
    await renderPage(<ProfileOverview profileId={WORK} />, {
      settings: settingsWith({ profiles: [ofItsOwn] }),
    });
    await confirm("Whole Profile to Defaults");
    expect(callsOf("resetWholeProfile")).toEqual([[WORK, []]]);
    expect(raisedNotices()).toEqual([
      "Nothing was reset: “End Shortcuts: Send” can't follow the defaults | " +
        "Change the shortcuts in this profile or in the defaults, then reset again. " +
        "Reason: The last end shortcut can't go: a recording must always be possible to end.",
    ]);
  });

  test("of a plain value names it alone", async () => {
    refuse({
      reason: "end-key-last",
      value: { field: "paste_method", entry: null },
    });
    await renderScoped("workflow", ofItsOwn);
    await confirm("Page to Defaults");
    expect(raisedNotices()[0]).toStartWith(
      "Nothing was reset: “Paste Method” can't follow",
    );
  });

  test("without a value to blame is told as before", async () => {
    refuse({ reason: "Profile 'gone' not found", value: null });
    await renderScoped("workflow", ofItsOwn);
    await confirm("Page to Defaults");
    expect(raisedNotices()).toEqual([
      "Couldn't save the change | Profile 'gone' not found",
    ]);
  });

  test("of one entry by its arrow says the same", async () => {
    mockCommand("resetProfileEntry", async () => ({
      status: "error" as const,
      error: "end-key-last",
    }));
    await renderPage(<ProfileOverview profileId={WORK} />, {
      settings: settingsWith({ profiles: [ofItsOwn] }),
    });
    await press(
      screen.getByRole("button", { name: "Reset End Shortcuts: Send" }),
    );
    await settle();
    expect(callsOf("resetProfileEntry")).toEqual([
      [WORK, "end_keys", END, []],
    ]);
    expect(raisedNotices()).toEqual([
      "Nothing was reset: “End Shortcuts: Send” can't follow the defaults | " +
        "Change the shortcuts in this profile or in the defaults, then reset again. " +
        "Reason: The last end shortcut can't go: a recording must always be possible to end.",
    ]);
  });

  test("without a value to blame still gives its reason in words", async () => {
    refuse({ reason: "end-key-last", value: null });
    await renderScoped("workflow", ofItsOwn);
    await confirm("Page to Defaults");
    expect(raisedNotices()).toEqual([
      "Couldn't save the change | " +
        "The last end shortcut can't go: a recording must always be possible to end.",
    ]);
    expect(useNoticeStore.getState().local[0].fault).toBeUndefined();
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    refuse(CANCEL);
    await renderScoped("workflow", ofItsOwn);
    await confirm("Seite auf Grundeinstellungen", "Zurücksetzen");
    const [told] = raisedNotices();
    cleanup();
    await switchTestLanguage("en");
    expect(told).toStartWith("Nichts zurückgesetzt: „Endtasten: Send“ kann");
    expect(told).toContain("Grund: Eine Taste des Workflows von „Work“");
  });
});
