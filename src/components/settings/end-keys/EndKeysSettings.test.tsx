// DanyWhere: the page of the end shortcuts (qa 2026-11-22_2202, "Noch nicht
// geprüft"): each end's name field and combination, the hint for an end with
// a start shortcut's combination, the last end that can't go, "Add End
// Shortcut", and refusals of the backend as sentences. These replace the
// checks of the page that were left for a GUI run in Dev. Since Phase 2 (qa
// 2026-11-26_1810, "Schnittstelle Phase 2") an end says nothing of
// post-processing: no "Post-process", only "Send Context", which counts
// when the dictation is post-processed.
import { describe, expect, test } from "bun:test";
import { cleanup, fireEvent, screen } from "@testing-library/react";
import type { EndKey } from "@/bindings";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { EndKeysSettings } from "./EndKeysSettings";
import { callsOf, err, mockCommand } from "@/test/bindings-mock";
import { endKey, settingsWith, type SettingsSpec } from "@/test/fixtures";
import {
  pressKeys,
  press,
  raisedNotices,
  renderPage,
  settle,
  typeKeys,
} from "@/test/render";
import { switchTestLanguage } from "@/test/i18n";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";
import { OpenManualProvider } from "@/hooks/useOpenManual";

const PLAIN = endKey("plain", "ctrl+space");
const SEND = endKey("end_1795307754299", "ctrl+return", { name: "Senden" });
const UNNAMED = endKey("end_1795307800000", "ctrl+alt+j");
const WITH_CONTEXT = endKey("end_1795307811111", "ctrl+alt+k", {
  send_context: true,
});

/** The manual's chapters the page asked the settings window to show (none
 * for its home page). */
const openedChapters: (string | undefined)[] = [];

const renderEnds = (
  ends: EndKey[],
  scope: Scope = DEFAULTS_SCOPE,
  spec: SettingsSpec = {},
  acceptWrites = true,
) => {
  openedChapters.length = 0;
  return renderPage(
    <OpenManualProvider value={(page) => openedChapters.push(page)}>
      <EndKeysSettings />
    </OpenManualProvider>,
    {
      settings: settingsWith({
        ...spec,
        defaults: { end_keys: ends, ...spec.defaults },
      }),
      scope,
      acceptWrites,
    },
  );
};

/** The list the page last asked the backend to store. */
const storedEnds = (): EndKey[] => {
  const calls = callsOf("setProfileValue");
  expect(calls.length).toBeGreaterThan(0);
  const [scope, field, value] = calls[calls.length - 1];
  expect(scope).toEqual(DEFAULTS_SCOPE);
  expect(field).toBe("end_keys");
  return value as unknown as EndKey[];
};

const nameFields = () => screen.getAllByLabelText("Name") as HTMLInputElement[];

describe("End Shortcuts under the defaults", () => {
  test("each end shows its own name, or else its combination, under the label Name", async () => {
    await renderEnds([PLAIN, SEND, UNNAMED]);

    expect(nameFields().map((field) => field.value)).toEqual([
      "⌃ Space",
      "Senden",
      "⌥⌃J",
    ]);
    // The combinations on their buttons, written as macOS does.
    for (const keys of ["⌃ Space", "⌃↩", "⌥⌃J"]) {
      expect(screen.getAllByText(keys).length).toBeGreaterThan(0);
    }
    expect(rawTextIn()).toEqual([]);
  });

  // Out of the box ⌃ Space is a start and a hold shortcut, ⌃⇧ Space only a
  // hold shortcut (qa 2026-11-26_1810): an end with one of their keys ends
  // when it is tapped during a recording.
  test("an end with a start or hold shortcut's combination says so", async () => {
    await renderEnds([PLAIN, endKey("post_process", "ctrl+shift+space"), SEND]);

    const text = visibleText();
    const START_HINT =
      "Same combination as a start shortcut: tapping it again during a recording ends this way.";
    const HOLD_HINT =
      "Same combination as a hold shortcut: tapping it during a recording ends this way.";
    expect(text.split(START_HINT).length - 1).toBe(1);
    expect(text.split(HOLD_HINT).length - 1).toBe(1);
    expect(text.indexOf(START_HINT)).toBeLessThan(text.indexOf(HOLD_HINT));
    expect(text.match(/Same combination as/g)?.length).toBe(2);
  });

  test("a side of a start shortcut's keys is another combination", async () => {
    await renderEnds([endKey("plain", "ctrl_left+space"), SEND]);

    expect(visibleText()).not.toContain("Same combination as");
  });

  test("the last end can't be deleted, and its button says why", async () => {
    await renderEnds([SEND]);

    const remove = screen.getByRole("button", { name: "Delete Senden" });
    expect((remove as HTMLButtonElement).disabled).toBe(true);
    expect(remove.getAttribute("title")).toBe(
      "One end shortcut must stay, so that a recording can always be ended.",
    );
  });

  test("deleting an end stores the list without it", async () => {
    await renderEnds([PLAIN, SEND, UNNAMED]);

    const remove = screen.getByRole("button", { name: "Delete Senden" });
    expect((remove as HTMLButtonElement).disabled).toBe(false);
    await press(remove);

    expect(storedEnds().map((end) => end.id)).toEqual([
      "plain",
      "end_1795307800000",
    ]);
  });

  test("a typed name is stored when the field loses focus", async () => {
    await renderEnds([PLAIN, SEND, UNNAMED]);

    const field = nameFields()[2];
    fireEvent.change(field, { target: { value: "Absenden" } });
    fireEvent.blur(field);
    await settle();

    const stored = storedEnds();
    expect(stored.find((end) => end.id === UNNAMED.id)?.name).toBe("Absenden");
    expect(stored.find((end) => end.id === SEND.id)?.name).toBe("Senden");
  });

  test("a blank name stores no name, and the field shows the combination again", async () => {
    await renderEnds([PLAIN, SEND]);

    const field = nameFields()[1];
    fireEvent.change(field, { target: { value: "  " } });
    fireEvent.blur(field);
    await settle();

    expect(storedEnds().find((end) => end.id === SEND.id)?.name).toBe("");
    expect(nameFields()[1].value).toBe("⌃↩");
  });

  test("typing the combination itself as the name stores nothing", async () => {
    await renderEnds([PLAIN, UNNAMED]);

    const field = nameFields()[1];
    fireEvent.change(field, { target: { value: "⌥⌃J" } });
    fireEvent.blur(field);
    await settle();

    expect(callsOf("setProfileValue")).toEqual([]);
  });

  test("no Post-process; Send Context is usable on each end and stored", async () => {
    await renderEnds([PLAIN, WITH_CONTEXT]);

    expect(screen.queryAllByRole("checkbox", { name: "Post-process" })).toEqual(
      [],
    );
    const context = screen.getAllByRole("checkbox", {
      name: "Send Context",
    }) as HTMLInputElement[];
    expect(context.map((box) => [box.checked, box.disabled])).toEqual([
      [false, false],
      [true, false],
    ]);
    expect(context[0].closest("label")?.getAttribute("title")).toBe(
      "Earlier dictations from the same window and the text selected at the start go along as context. It counts only when the dictation is post-processed.",
    );

    await press(context[0]);
    expect(storedEnds()[0]).toEqual({ ...PLAIN, send_context: true });
  });

  // Where the selected text goes along (sidecar qa
  // 2026-12-01_1125_auftrag-markierung-ohne-bedienungshilfen, way D).
  const contextHint = () =>
    screen
      .getAllByRole("checkbox", { name: "Send Context" })[0]
      .closest("label")
      ?.getAttribute("title");

  test("without Accessibility, Send Context's hint names where the selected text is read", async () => {
    await renderEnds([WITH_CONTEXT], DEFAULTS_SCOPE, {
      app: { accessibility_skipped: true },
    });

    expect(contextHint()).toBe(
      "Earlier dictations from the same window go along as context. Without Accessibility, DanyWhere reads selected text from fields you can type into (with the DanyWhere input source added) and from iTerm2. It counts only when the dictation is post-processed.",
    );
  });

  test("on Linux and Windows, Send Context's hint promises no selected text", async () => {
    for (const os of ["linux", "windows"] as const) {
      setOsType(os);
      await renderEnds([WITH_CONTEXT]);

      expect(contextHint()).toBe(
        "Earlier dictations from the same window go along as context. It counts only when the dictation is post-processed.",
      );
      cleanup();
    }
  });
});

describe("Add End Shortcut", () => {
  test("records a combination first and adds the end only with it", async () => {
    await renderEnds([PLAIN, SEND]);

    await press(screen.getByRole("button", { name: "Add End Shortcut" }));
    expect(
      screen.getByText("Press the combination for the new end shortcut"),
    ).toBeTruthy();
    expect(callsOf("suspendAllBindings")).toEqual([[]]);
    expect(callsOf("setProfileValue")).toEqual([]);

    await pressKeys("ControlLeft", "KeyE");

    const stored = storedEnds();
    expect(stored.slice(0, 2)).toEqual([PLAIN, SEND]);
    expect(stored).toHaveLength(3);
    const added = stored[2];
    expect(added.id).toMatch(/^end_\d+$/);
    expect(added).toEqual({
      id: added.id,
      name: "",
      shortcut: "ctrl+e",
      append_text: "",
      send_context: false,
    });
    expect(callsOf("resumeAllBindings")).toEqual([[]]);
    expect(
      screen.getByRole("button", { name: "Add End Shortcut" }),
    ).toBeTruthy();
  });

  test("Escape adds nothing", async () => {
    await renderEnds([PLAIN, SEND]);

    await press(screen.getByRole("button", { name: "Add End Shortcut" }));
    await pressKeys("Escape");

    expect(callsOf("setProfileValue")).toEqual([]);
    expect(callsOf("resumeAllBindings")).toEqual([[]]);
    expect(
      screen.getByRole("button", { name: "Add End Shortcut" }),
    ).toBeTruthy();
  });

  test("a press elsewhere adds nothing", async () => {
    await renderEnds([PLAIN, SEND]);

    await press(screen.getByRole("button", { name: "Add End Shortcut" }));
    fireEvent.pointerDown(document.body);
    await settle();

    expect(callsOf("setProfileValue")).toEqual([]);
    expect(
      screen.getByRole("button", { name: "Add End Shortcut" }),
    ).toBeTruthy();
  });
});

// Without Accessibility (the Tauri backend) a combination is recorded from
// this window's own key events, one at a time, and the page renders after
// each (qa 2026-11-23_1747, point 2: on the company Mac only the last key
// stayed, and the capture never ended).
describe("recording key by key, as without Accessibility", () => {
  const TAURI = { app: { keyboard_implementation: "tauri" as const } };

  test("Add End Shortcut takes every key of the combination", async () => {
    await renderEnds([PLAIN, SEND], DEFAULTS_SCOPE, TAURI);

    await press(screen.getByRole("button", { name: "Add End Shortcut" }));
    await typeKeys("ControlLeft", "ShiftLeft", "KeyY");

    const stored = storedEnds();
    expect(stored).toHaveLength(3);
    expect(stored[2].shortcut).toBe("ctrl+shift+y");
    expect(callsOf("resumeAllBindings")).toEqual([[]]);
    expect(
      screen.getByRole("button", { name: "Add End Shortcut" }),
    ).toBeTruthy();
  });

  test("an end's own combination takes a modifier with Enter", async () => {
    await renderEnds([PLAIN, SEND], DEFAULTS_SCOPE, TAURI);

    await press(screen.getByRole("button", { name: "⌃↩" }));
    await typeKeys("ShiftLeft", "Enter");

    expect(storedEnds().find((end) => end.id === SEND.id)?.shortcut).toBe(
      "shift+enter",
    );
    expect(callsOf("resumeAllBindings")).toEqual([[]]);
  });
});

describe("refusals of the backend", () => {
  const refuse = async (error: string) => {
    mockCommand("setProfileValue", async () => err(error));
    await renderEnds([PLAIN, SEND], DEFAULTS_SCOPE, {}, false);
    await press(screen.getByRole("button", { name: "Delete Senden" }));
    return raisedNotices();
  };

  test("an end shortcut's own refusal reads as its sentence", async () => {
    const notices = await refuse("end-key-shortcut-twice:ctrl+return");
    expect(notices).toEqual(["Two end shortcuts can't share a shortcut."]);
  });

  test("a combination another shortcut has names that shortcut", async () => {
    const notices = await refuse("conflict:paste_last_transcript");
    expect(notices).toEqual([
      "Paste Last Transcript already uses this shortcut",
    ]);
  });

  test("on Linux, a change that would leave no way to end says so", async () => {
    const notices = await refuse("end-key-cannot-end");
    expect(notices).toEqual([
      "On Linux a recording could no longer be ended: keep an end shortcut with a start shortcut's combination.",
    ]);
  });

  test("a combination of another end shortcut names that end shortcut", async () => {
    const notices = await refuse("conflict:end_key:end_1795307754299");
    expect(notices).toEqual(["End shortcut Senden already uses this shortcut"]);
  });
});

describe("the hint for Linux", () => {
  const HINT = "On Linux, the combinations of end shortcuts aren't taken";

  test("shows on Linux", async () => {
    setOsType("linux");
    await renderEnds([PLAIN]);
    expect(visibleText()).toContain(HINT);
  });

  test("doesn't show on macOS", async () => {
    await renderEnds([PLAIN]);
    expect(visibleText()).not.toContain(HINT);
  });
});

describe("End Shortcuts in a profile", () => {
  const WORK = "profile_1795300000001";
  const OWN = endKey("end_1795307930035", "ctrl+alt+l", { name: "PEnde" });
  const spec: SettingsSpec = {
    profiles: [
      {
        id: WORK,
        name: "Work",
        values: { end_keys: [PLAIN, OWN] },
        ownEntries: { end_keys: { own: [OWN.id], off: [SEND.id] } },
      },
      { id: "profile_1795300000002", name: "Private" },
    ],
  };

  test("the profile's own and switched-off ends are named, not shown by their id", async () => {
    await renderEnds([PLAIN, SEND], { kind: "profile", id: WORK }, spec);

    const text = visibleText();
    expect(text).toContain("PEnde own");
    expect(text).toContain("Senden off");
    expect(screen.getByRole("button", { name: "Reset PEnde" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Reset Senden" })).toBeTruthy();
    expect(rawTextIn()).toEqual([]);
  });

  test("under the defaults, the deviating profile lists its ends by name", async () => {
    await renderEnds([PLAIN, SEND], DEFAULTS_SCOPE, spec);

    const text = visibleText();
    expect(text).toContain("Work own: PEnde · off: Senden");
    expect(text).toContain("Private follows");
    expect(rawTextIn()).toEqual([]);
  });
});

// The hint "Post-processing is off" belonged to an end's "Post-process"
// (user, 2026-11-23, option a); with the box gone an end says nothing of
// the profile's mode, whatever it is.
describe("End Shortcuts and the post-processing mode", () => {
  test("no end speaks of post-processing being off, in any mode", async () => {
    for (const mode of ["never", "with_instruction_key", "always"] as const) {
      await renderEnds([PLAIN, WITH_CONTEXT], DEFAULTS_SCOPE, {
        defaults: { post_process_mode: mode },
      });
      expect(visibleText()).not.toContain("Post-processing is off");
      expect(visibleText()).not.toContain("Post-process");
      expect(rawTextIn()).toEqual([]);
      cleanup();
    }
  });

  test("the description says nothing of post-processing", async () => {
    await renderEnds([PLAIN]);

    expect(visibleText()).toContain(
      "says what is appended and whether earlier dictations and the selected text go along as context",
    );
    expect(visibleText()).not.toContain("whether the text is post-processed");
  });

  test("in German, no Nachbearbeiten either", async () => {
    await switchTestLanguage("de");
    await renderEnds([PLAIN, WITH_CONTEXT]);

    expect(visibleText()).not.toContain("Nachbearbeiten");
    expect(visibleText()).not.toContain("Die Nachbearbeitung ist aus");
    expect(rawTextIn()).toEqual([]);
  });
});

// DanyWhere: the "?" next to the group's title opens the manual's chapter on
// start and end shortcuts, on the manual's page of the settings window
// (`OpenManualProvider`; what that page shows: ManualPage.test.tsx).
describe("the manual's chapter from End Shortcuts", () => {
  const CHAPTER = "how-it-works/start-and-end-shortcuts/";
  const helpButton = () =>
    screen.getByRole("button", {
      name: "Open the manual: Start and End Shortcuts",
    });

  test("a button next to the title opens the chapter", async () => {
    await renderEnds([PLAIN, SEND]);

    const title = screen.getByRole("heading", { name: "End Shortcuts" });
    expect(title.parentElement?.contains(helpButton())).toBe(true);

    await press(helpButton());

    expect(openedChapters).toEqual([CHAPTER]);
    expect(callsOf("setProfileValue")).toEqual([]);
  });

  test("shows a question mark icon and a tooltip", async () => {
    await renderEnds([PLAIN, SEND]);

    // Lucide's CircleHelp, the same "?" in a circle as the Models legend.
    const icon = helpButton().querySelector("svg");
    expect(icon?.getAttribute("class")).toContain(
      "lucide-circle-question-mark",
    );
    expect(icon?.getAttribute("aria-hidden")).toBe("true");
    expect(helpButton().textContent).toBe("");
    expect(helpButton().getAttribute("title")).toBe(
      "Open the manual: Start and End Shortcuts",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("is there in a profile too", async () => {
    const work = "profile_1795300000001";
    await renderEnds(
      [PLAIN, SEND],
      { kind: "profile", id: work },
      { profiles: [{ id: work, name: "Work" }] },
    );

    await press(helpButton());

    expect(openedChapters).toEqual([CHAPTER]);
  });

  test("names the chapter in German", async () => {
    await switchTestLanguage("de");
    await renderEnds([PLAIN, SEND]);

    await press(
      screen.getByRole("button", {
        name: "Handbuch öffnen: Start- und Endtasten",
      }),
    );

    expect(openedChapters).toEqual([CHAPTER]);
    expect(rawTextIn()).toEqual([]);
  });

  test("outside the settings window there is no button that does nothing", async () => {
    await renderPage(<EndKeysSettings />, {
      settings: settingsWith({ defaults: { end_keys: [PLAIN, SEND] } }),
      scope: DEFAULTS_SCOPE,
    });

    expect(screen.getByRole("heading", { name: "End Shortcuts" })).toBeTruthy();
    const button = screen.queryByRole("button", {
      name: "Open the manual: Start and End Shortcuts",
    });
    expect(button === null).toBe(true);
  });
});

// DanyWhere: without Accessibility each end says how its text gets in
// (sidecar qa 2026-12-01_1125_auftrag-markierung-ohne-bedienungshilfen,
// question 3; user's go 2026-12-01): an end with the keys of a dictation
// shortcut DanyWhere releases during a recording ends through the macOS
// service, the others through the input source or by waiting for Paste Last
// Transcript. The backend decides which (`getEndKeyInsertions`).
describe("How each end inserts without Accessibility", () => {
  const WITHOUT: SettingsSpec = { app: { accessibility_skipped: true } };
  const SERVICE =
    "Inserts through the macOS service: the app inserts the text itself, replaces a selection and sends no key press after it.";
  const INPUT_SOURCE = "Inserts through the DanyWhere input source.";
  const WAITS = "The text waits for Paste Last Transcript.";

  test("names the service for one end and the input source for another", async () => {
    mockCommand("getEndKeyInsertions", async () => [
      { id: PLAIN.id, insertion: "service" },
      { id: SEND.id, insertion: "input_source" },
    ]);
    await renderEnds([PLAIN, SEND], DEFAULTS_SCOPE, WITHOUT);
    await settle();

    const text = visibleText();
    expect(text).toContain(SERVICE);
    expect(text).toContain(INPUT_SOURCE);
    expect(text).not.toContain(WAITS);
    expect(callsOf("getEndKeyInsertions")[0]).toEqual([DEFAULTS_SCOPE]);
    expect(rawTextIn()).toEqual([]);
  });

  test("an end whose text waits names Paste Last Transcript, one of no way of these says nothing", async () => {
    mockCommand("getEndKeyInsertions", async () => [
      { id: PLAIN.id, insertion: "waits_for_insert_last" },
      { id: SEND.id, insertion: "other" },
    ]);
    await renderEnds([PLAIN, SEND], DEFAULTS_SCOPE, WITHOUT);
    await settle();

    const text = visibleText();
    expect(text.split(WAITS).length - 1).toBe(1);
    expect(text).not.toContain(SERVICE);
    expect(text).not.toContain(INPUT_SOURCE);
  });

  test("with Accessibility the list asks nothing and says nothing of it", async () => {
    await renderEnds([PLAIN, SEND]);
    await settle();

    expect(callsOf("getEndKeyInsertions")).toEqual([]);
    expect(visibleText()).not.toContain("Inserts through");
  });

  test("says it in German", async () => {
    await switchTestLanguage("de");
    mockCommand("getEndKeyInsertions", async () => [
      { id: PLAIN.id, insertion: "service" },
      { id: SEND.id, insertion: "waits_for_insert_last" },
    ]);
    await renderEnds([PLAIN, SEND], DEFAULTS_SCOPE, WITHOUT);
    await settle();

    const text = visibleText();
    expect(text).toContain(
      "Fügt über den macOS-Dienst ein: Die App fügt den Text selbst ein, ersetzt eine Markierung und sendet danach keinen Tastendruck.",
    );
    expect(text).toContain(
      "Der Text wartet auf „Letzte Transkription einfügen“.",
    );
    expect(rawTextIn()).toEqual([]);
  });
});
