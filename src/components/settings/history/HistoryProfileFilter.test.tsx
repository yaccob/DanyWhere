// DanyWhere: History's choice "Profile" (way A of the design "Den Verlauf
// nach Profil filtern"; user, 2026-12-17). The choice beside the field
// "App" lists the defaults, today's profiles by their present names, the
// profiles History knows and the settings don't as "‹name› (deleted)", and
// "No profile"; it goes by the profile's id. Set, a chip says which profile
// and how many entries History has of it, with "Show all". A click on the
// profile in an entry's line "How this version was made" sets it, and that
// line names the profile as it is called today.
import { afterEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import React from "react";
import type {
  EntryWindowContext,
  HistoryEntry,
  HistorySearchQuery,
  KnownProfile,
} from "@/bindings";
import { HistorySettings } from "./HistorySettings";
import { callsOf, emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { settingsWith } from "@/test/fixtures";
import { rawTextIn } from "@/test/visible";
import { useSettingsStore } from "@/stores/settingsStore";

const WORK = "profile_1795300000001";
const MAIL = "profile_1795300000002";
const MAIL_AGAIN = "profile_1795300000003";
const OLD_MAIL = "profile_1795300000004";

const windowOf = (app: string, appId: string): EntryWindowContext => ({
  window_app_id: appId,
  window_app_name: app,
  window_title: "Inbox",
  context_requested: false,
  context_entry_ids: [],
  sent_as_context_at: null,
  word_replacements: [],
});

const entry = (
  id: number,
  text: string,
  profile: { id: string; name: string } | null,
): HistoryEntry => ({
  id,
  file_name: `danywhere-${id}.opus`,
  timestamp: 1_795_300_000 + id * 60,
  saved: false,
  title: "",
  transcription_text: text,
  post_processed_text: null,
  post_process_prompt: null,
  post_process_requested: false,
  source_name: null,
  language: "en",
  language_source: null,
  transcription_model: null,
  recording_removed: false,
  recording_not_saved: false,
  versions: [
    { text, steps: [{ by: "transcription", at: 1_000, prompt_name: null }] },
  ],
  window_context: windowOf("Mail", "com.apple.mail"),
  spoken_instruction: null,
  spoken_instruction_file: null,
  selection: null,
  dictation: profile ? { profile, failed_requests: [] } : null,
});

// The newest is open in the compact view: dictated in "Work" when it was
// still called "Job".
const E3 = entry(3, "the build is green", { id: WORK, name: "Job" });
const E2 = entry(2, "dear Anna", { id: MAIL, name: "Mail" });
const E1 = entry(1, "from before", null);
const ENTRIES = [E3, E2, E1];

const KNOWN: KnownProfile[] = [
  { id: WORK, name: "Job", last_at: 1_795_300_180 },
  { id: MAIL, name: "Mail", last_at: 1_795_300_120 },
  { id: "default", name: "", last_at: 1_795_300_060 },
];

const TODAY = [
  { id: WORK, name: "Work" },
  { id: MAIL_AGAIN, name: "Mail" },
];

const pause = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 300));
  });

const lastQuery = (): HistorySearchQuery => {
  const calls = callsOf("searchHistoryEntries");
  expect(calls.length).toBeGreaterThan(0);
  return calls[calls.length - 1][0];
};

const showHistory = async ({
  known = KNOWN,
  today = TODAY,
  found = [E3],
  count = 12,
}: {
  known?: KnownProfile[];
  today?: { id: string; name: string }[];
  found?: HistoryEntry[];
  count?: number;
} = {}) => {
  mockCommand("getHistoryEntries", async () =>
    ok({ entries: ENTRIES, has_more: false }),
  );
  mockCommand("getHistoryProfiles", async () => ok(known));
  mockCommand("searchHistoryEntries", async () =>
    ok({ entries: found, has_more: false }),
  );
  mockCommand("countHistorySearchMatches", async () => ok(count));
  return renderPage(<HistorySettings />, {
    settings: settingsWith({ profiles: today }),
  });
};

const choice = (name = "Profile") => screen.getByRole("combobox", { name });

const optionNames = async () => {
  await press(choice());
  const list = screen.getByRole("listbox");
  const names = within(list)
    .getAllByRole("option")
    .map((option) => (option.textContent ?? "").trim());
  await press(choice());
  return names;
};

const choose = async (name: string, field = "Profile") => {
  await press(choice(field));
  await press(screen.getByRole("option", { name }));
  await pause();
  await settle();
};

/** The chip's text, `null` without one. */
const chip = (): string | null => {
  const found = screen.queryAllByText(/^(Profile?: |No profile \()/u);
  return found.length === 0 ? null : (found[0].textContent ?? "");
};

/** An answer the test gives when it likes. */
const later = <T,>() => {
  let give: (value: T) => void = () => {};
  const promise = new Promise<T>((resolve) => {
    give = resolve;
  });
  return { promise, give };
};

afterEach(() => {
  switchTestLanguage("en");
});

describe("the choice Profile", () => {
  test("lists the defaults, today's profiles, the deleted ones and No profile", async () => {
    await showHistory();
    expect(await optionNames()).toEqual([
      "All profiles",
      "Defaults",
      "Work",
      "Mail",
      "Mail (deleted)",
      "No profile",
    ]);
    // Its list is read again when it opens, for a profile used since.
    expect(callsOf("getHistoryProfiles").length).toBeGreaterThan(1);
    expect(rawTextIn()).toEqual([]);
  });

  test("a deleted and a read-in profile of one name each find their own entries", async () => {
    await showHistory();
    await choose("Mail (deleted)");
    expect(lastQuery().profile).toEqual({ kind: "profile", id: MAIL });
    await choose("Mail");
    expect(lastQuery().profile).toEqual({ kind: "profile", id: MAIL_AGAIN });
  });

  test("two deleted profiles of one name are told apart by their last day", async () => {
    await showHistory({
      known: [
        // Noon UTC, the same day in every time zone a test runs in.
        { id: MAIL, name: "Mail", last_at: 1_795_176_000 },
        { id: OLD_MAIL, name: "Mail", last_at: 1_779_969_600 },
      ],
      today: [],
    });
    const names = await optionNames();
    expect(names.filter((name) => name.startsWith("Mail (deleted"))).toEqual([
      "Mail (deleted, last used November 20, 2026)",
      "Mail (deleted, last used May 28, 2026)",
    ]);
  });

  test("chosen, it asks the backend and shows a chip with the number and Show all", async () => {
    await showHistory();
    await choose("Work");
    expect(lastQuery().profile).toEqual({ kind: "profile", id: WORK });
    // The number is of every entry of the profile, whatever else is asked.
    const counted = callsOf("countHistorySearchMatches").map(
      ([query]) => query,
    );
    expect(
      counted.some(
        (query) =>
          query.profile?.kind === "profile" &&
          query.profile.id === WORK &&
          query.text === "" &&
          query.same_app === null,
      ),
    ).toBe(true);
    expect(chip()).toBe("Profile: Work (12)");
    expect(document.getElementById("history-entry-3")).not.toBeNull();
    expect(document.getElementById("history-entry-2") === null).toBe(true);
    await press(screen.getByRole("button", { name: "Show all" }));
    await pause();
    await settle();
    expect(chip() === null).toBe(true);
    expect(choice().textContent).toContain("All profiles");
    expect(document.getElementById("history-entry-2")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("No profile finds the entries without one", async () => {
    await showHistory({ found: [E1], count: 1 });
    await choose("No profile");
    expect(lastQuery().profile).toEqual({ kind: "without" });
    // "No profile" says what it is without "Profile: " before it.
    expect(chip()).toBe("No profile (1)");
  });

  test("the defaults go by their id", async () => {
    await showHistory();
    await choose("Defaults");
    expect(lastQuery().profile).toEqual({ kind: "profile", id: "default" });
    expect(chip()).toBe("Profile: Defaults (12)");
  });

  test("combines with the app, the text and the switches", async () => {
    await showHistory();
    await choose("Work");
    fireEvent.change(screen.getByPlaceholderText("App"), {
      target: { value: "mail" },
    });
    fireEvent.change(screen.getByPlaceholderText("Search History"), {
      target: { value: "build" },
    });
    await press(
      screen.getByRole("button", { name: "Only post-processed entries" }),
    );
    await pause();
    await settle();
    expect(lastQuery()).toMatchObject({
      text: "build",
      app: "mail",
      post_processed: true,
      profile: { kind: "profile", id: WORK },
    });
    // An app's dictations from an entry, inside the profile.
    await press(
      within(document.getElementById("history-entry-3")!).getByRole("button", {
        name: "Mail",
      }),
    );
    await pause();
    await settle();
    expect(lastQuery()).toMatchObject({
      same_app: "com.apple.mail",
      profile: { kind: "profile", id: WORK },
    });
    expect(chip()).toBe("Profile: Work (12)");
  });

  test("a new dictation in the profile joins the list and is counted in", async () => {
    let count = 12;
    await showHistory();
    mockCommand("countHistorySearchMatches", async () => ok(count));
    await choose("Work");
    expect(chip()).toBe("Profile: Work (12)");
    const E9 = entry(9, "one more build", { id: WORK, name: "Work" });
    mockCommand("historyEntryMatchesSearch", async () => ok(true));
    count = 13;
    await act(async () => {
      emitEvent("historyUpdatePayload", { action: "added", entry: E9 });
    });
    await settle();
    const asked = callsOf("historyEntryMatchesSearch");
    expect(asked.length).toBe(1);
    expect(asked[0][0]).toBe(9);
    expect(asked[0][1].profile).toEqual({ kind: "profile", id: WORK });
    expect(document.getElementById("history-entry-9")).not.toBeNull();
    expect(chip()).toBe("Profile: Work (13)");
  });

  test("deleting the profile chosen keeps the choice, now as deleted", async () => {
    // "Work" has no entry yet that History knows of.
    await showHistory({ known: [], found: [], count: 0 });
    await choose("Work");
    expect(chip()).toBe("Profile: Work (0)");
    await act(async () => {
      useSettingsStore.setState({
        settings: settingsWith({
          profiles: [{ id: MAIL_AGAIN, name: "Mail" }],
        }),
      });
    });
    await settle();
    expect(chip()).toBe("Profile: Work (deleted) (0)");
    expect(choice().textContent).toContain("Work (deleted)");
    expect(lastQuery().profile).toEqual({ kind: "profile", id: WORK });
  });

  test("a deleted profile chosen keeps its chip once its last entry is gone", async () => {
    let known = KNOWN;
    await showHistory();
    mockCommand("getHistoryProfiles", async () => ok(known));
    await choose("Mail (deleted)");
    expect(chip()).toBe("Profile: Mail (deleted) (12)");
    // Its last entry is deleted: History no longer names the profile.
    known = KNOWN.filter((profile) => profile.id !== MAIL);
    mockCommand("countHistorySearchMatches", async () => ok(0));
    await act(async () => {
      emitEvent("historyUpdatePayload", { action: "deleted", id: 2 });
    });
    await settle();
    // The list is read again when it opens.
    await press(choice());
    await settle();
    await press(choice());
    expect(lastQuery().profile).toEqual({ kind: "profile", id: MAIL });
    expect(chip()).toBe("Profile: Mail (deleted) (0)");
    expect(choice().textContent).toContain("Mail (deleted)");
  });

  test("a late count of the profile never overwrites a newer one", async () => {
    await showHistory();
    const answers: ReturnType<typeof later<number>>[] = [];
    mockCommand("countHistorySearchMatches", async () => {
      const answer = later<number>();
      answers.push(answer);
      return ok(await answer.promise);
    });
    await choose("Work");
    const first = answers.length;
    // A new dictation: the chosen profile is counted again.
    mockCommand("historyEntryMatchesSearch", async () => ok(false));
    await act(async () => {
      emitEvent("historyUpdatePayload", {
        action: "added",
        entry: entry(9, "elsewhere", { id: MAIL_AGAIN, name: "Mail" }),
      });
    });
    await settle();
    expect(answers.length).toBeGreaterThan(first);
    // The newer count answers first, the older one after it.
    await act(async () => {
      for (const answer of answers.slice(first)) answer.give(13);
    });
    await settle();
    await act(async () => {
      for (const answer of answers.slice(0, first)) answer.give(12);
    });
    await settle();
    expect(chip()).toBe("Profile: Work (13)");
  });

  test("with the profile alone, the chip and the search share one count", async () => {
    await showHistory();
    await choose("Work");
    const counted = callsOf("countHistorySearchMatches").filter(
      ([query]) => query.profile?.kind === "profile",
    );
    expect(counted.length).toBe(1);
    expect(chip()).toBe("Profile: Work (12)");
    // With a text beside it, the chip still counts the profile's entries.
    fireEvent.change(screen.getByPlaceholderText("Search History"), {
      target: { value: "build" },
    });
    await pause();
    await settle();
    const now = callsOf("countHistorySearchMatches").map(([query]) => query);
    expect(now.some((query) => query.text === "build")).toBe(true);
    expect(chip()).toBe("Profile: Work (12)");
  });

  test("Show all searches once", async () => {
    await showHistory();
    fireEvent.change(screen.getByPlaceholderText("Search History"), {
      target: { value: "build" },
    });
    await pause();
    await settle();
    await choose("Work");
    const before = callsOf("searchHistoryEntries").length;
    await press(screen.getByRole("button", { name: "Show all" }));
    await pause();
    await settle();
    expect(callsOf("searchHistoryEntries").length - before).toBe(1);
    expect(lastQuery()).toMatchObject({ text: "build", profile: null });
  });

  test("works with the keyboard alone", async () => {
    await showHistory();
    const field = choice();
    field.focus();
    await act(async () => {
      fireEvent.keyDown(field, { key: "ArrowDown" });
    });
    expect(field.getAttribute("aria-expanded")).toBe("true");
    for (let i = 0; i < 2; i += 1) {
      await act(async () => {
        fireEvent.keyDown(field, { key: "ArrowDown" });
      });
    }
    await act(async () => {
      fireEvent.keyDown(field, { key: "Enter" });
    });
    await pause();
    await settle();
    expect(lastQuery().profile).toEqual({ kind: "profile", id: WORK });
    expect(chip()).toBe("Profile: Work (12)");
  });

  test("speaks German", async () => {
    switchTestLanguage("de");
    await showHistory();
    await choose("Mail (gelöscht)", "Profil");
    expect(chip()).toBe("Profil: Mail (gelöscht) (12)");
    expect(rawTextIn()).toEqual([]);
  });
});

describe("the profile in an entry's line How this version was made", () => {
  const profileButton = () =>
    within(document.getElementById("history-entry-3")!).getByRole("button", {
      name: "Profile “Work (formerly Job)”",
    });

  test("names it as it is called today, with its name of then", async () => {
    await showHistory();
    expect(profileButton().getAttribute("title")).toBe(
      "Show only dictations with this profile",
    );
  });

  test("a click chooses it", async () => {
    await showHistory();
    await press(profileButton());
    await pause();
    await settle();
    expect(lastQuery().profile).toEqual({ kind: "profile", id: WORK });
    expect(chip()).toBe("Profile: Work (12)");
    expect(choice().textContent).toContain("Work");
  });

  test("a click searches once", async () => {
    await showHistory();
    const before = callsOf("searchHistoryEntries").length;
    await press(profileButton());
    await pause();
    await settle();
    expect(callsOf("searchHistoryEntries").length - before).toBe(1);
  });

  test("a click on the profile already chosen does nothing", async () => {
    // A page further down stays where it is: nothing is searched or
    // counted again.
    await showHistory();
    await press(profileButton());
    await pause();
    await settle();
    const searched = callsOf("searchHistoryEntries").length;
    const counted = callsOf("countHistorySearchMatches").length;
    await press(profileButton());
    await pause();
    await settle();
    expect(callsOf("searchHistoryEntries").length).toBe(searched);
    expect(callsOf("countHistorySearchMatches").length).toBe(counted);
    expect(chip()).toBe("Profile: Work (12)");
  });

  test("a version post-processed in another profile names it without a button", async () => {
    // Dictated in "Work", post-processed later in "Mail": the entry stands
    // under "Work", so a click on "Mail" would hide it.
    const E5: HistoryEntry = {
      ...entry(5, "the build", { id: WORK, name: "Work" }),
      post_processed_text: "The build.",
      versions: [
        {
          text: "the build",
          steps: [{ by: "transcription", at: 1_000, prompt_name: null }],
        },
        {
          text: "The build.",
          steps: [
            {
              by: "ai",
              at: 2_000,
              prompt_name: "Email",
              profile: { id: MAIL_AGAIN, name: "Mail" },
              added_later: true,
            },
          ],
        },
      ],
    };
    const E6: HistoryEntry = {
      ...E5,
      id: 6,
      file_name: "danywhere-6.opus",
      versions: [
        E5.versions[0],
        {
          ...E5.versions[1],
          steps: [
            { ...E5.versions[1].steps[0], profile: { id: WORK, name: "Work" } },
          ],
        },
      ],
    };
    mockCommand("getHistoryEntries", async () =>
      ok({ entries: [E6, E5], has_more: false }),
    );
    mockCommand("getHistoryProfiles", async () => ok(KNOWN));
    await renderPage(<HistorySettings />, {
      settings: settingsWith({ profiles: TODAY }),
    });
    await press(
      within(document.getElementById("history-entry-5")!).getByRole("button", {
        name: /The build\./u,
      }),
    );
    const five = document.getElementById("history-entry-5")!;
    expect(within(five).getByText(/Profile “Mail”/u)).toBeTruthy();
    expect(
      within(five).queryAllByRole("button", { name: /Profile “Mail”/u }),
    ).toHaveLength(0);
    const six = document.getElementById("history-entry-6")!;
    expect(
      within(six).queryAllByRole("button", { name: "Profile “Work”" }),
    ).toHaveLength(1);
  });

  test("a deleted profile is named as deleted and can be chosen", async () => {
    const E4 = entry(4, "an old note", { id: OLD_MAIL, name: "Notes" });
    mockCommand("getHistoryEntries", async () =>
      ok({ entries: [E4], has_more: false }),
    );
    mockCommand("getHistoryProfiles", async () => ok([]));
    mockCommand("searchHistoryEntries", async () =>
      ok({ entries: [E4], has_more: false }),
    );
    mockCommand("countHistorySearchMatches", async () => ok(1));
    await renderPage(<HistorySettings />, {
      settings: settingsWith({ profiles: TODAY }),
    });
    const button = within(
      document.getElementById("history-entry-4")!,
    ).getByRole("button", { name: "Profile “Notes (deleted)”" });
    await press(button);
    await pause();
    await settle();
    expect(lastQuery().profile).toEqual({ kind: "profile", id: OLD_MAIL });
    expect(chip()).toBe("Profile: Notes (deleted) (1)");
  });
});
