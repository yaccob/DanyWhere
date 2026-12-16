// DanyWhere: the page of the end shortcuts (qa 2026-11-22_2202, "Noch nicht
// geprüft"): each end's name field and combination, the hint for an end with
// a start shortcut's combination, the last end that can't go, "Add End
// Shortcut", and refusals of the backend as sentences. These replace the
// checks of the page that were left for a GUI run in Dev. Since 2026-12-06
// (sidecar qa 2026-12-06_0545, question 1 (a)) an end has its box
// "Post-process" again, which counts where the mode is "On Request", and
// "Send Context", which counts when the dictation is post-processed; its
// delete button sits in its row (question 3).
import { describe, expect, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import type { AppendKey, AppendPart, EndKey } from "@/bindings";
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
import { rawTextIn, rowToggles, visibleText } from "@/test/visible";
import { OpenManualProvider } from "@/hooks/useOpenManual";
import { expectSame } from "@/test/same";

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

/** Opens the compact row of the end called `name`: its editor shows below
 * it (V2 of sidecar qa 2026-12-02_2350_einstellungen-struktur-vorschlaege). */
const openRow = (name: string) =>
  press(screen.getByRole("button", { name, expanded: false }));

/** Opens the row at `index`, whatever its name is written like. */
const openRowAt = (index: number) => press(rowToggles()[index]);

/** The names of the ends' rows, top to bottom. */
const rowNames = () =>
  rowToggles().map(
    (button) =>
      document.getElementById(button.getAttribute("aria-labelledby") ?? "")
        ?.textContent,
  );

describe("End Shortcuts under the defaults", () => {
  test("each end shows its own name, or else its combination, in its row and under the label Name", async () => {
    await renderEnds([PLAIN, SEND, UNNAMED]);

    expect(rowNames()).toEqual(["⌃ Space", "Senden", "⌥⌃J"]);
    // The combinations in their rows, written as macOS does.
    for (const keys of ["⌃ Space", "⌃↩", "⌥⌃J"]) {
      expect(screen.getAllByText(keys).length).toBeGreaterThan(0);
    }
    for (const name of ["⌃ Space", "Senden", "⌥⌃J"]) {
      await openRow(name);
      expect(nameFields().map((field) => field.value)).toEqual([name]);
    }
    expect(rawTextIn()).toEqual([]);
  });

  // Out of the box ⌃ Space is a start and a hold shortcut, ⌃⇧ Space only a
  // hold shortcut (qa 2026-11-26_1810): an end with one of their keys ends
  // when it is tapped during a recording.
  test("an end with a start or hold shortcut's combination says so", async () => {
    await renderEnds([PLAIN, endKey("post_process", "ctrl+shift+space"), SEND]);
    const START_HINT =
      "Same combination as a start shortcut: tapping it again during a recording ends this way.";
    const HOLD_HINT =
      "Same combination as a hold shortcut: tapping it during a recording ends this way.";

    // Each in its open editor (and behind its row's info icon).
    await openRow("⌃ Space");
    let text = visibleText();
    expect(text.split(START_HINT).length - 1).toBe(1);
    expect(text).not.toContain(HOLD_HINT);
    await openRow("⌃⇧ Space");
    text = visibleText();
    expect(text.split(HOLD_HINT).length - 1).toBe(1);
    expect(text).not.toContain(START_HINT);
    await openRow("Senden");
    expect(visibleText()).not.toContain("Same combination as");
  });

  test("a side of a start shortcut's keys is another combination", async () => {
    await renderEnds([endKey("plain", "ctrl_left+space"), SEND]);
    await openRowAt(0);

    expect(visibleText()).not.toContain("Same combination as");
  });

  test("the last end can't be deleted, and its button in the row says why", async () => {
    await renderEnds([SEND]);

    const remove = screen.getByRole("button", { name: "Delete Senden" });
    expect((remove as HTMLButtonElement).disabled).toBe(true);
    expect(remove.getAttribute("title")).toBe(
      "One end shortcut must stay, so that a recording can always be ended.",
    );
  });

  test("deleting an end from its row stores the list without it, and opens nothing", async () => {
    await renderEnds([PLAIN, SEND, UNNAMED]);

    const remove = screen.getByRole("button", { name: "Delete Senden" });
    expect((remove as HTMLButtonElement).disabled).toBe(false);
    expect(remove.closest("li")?.id).toBe("end-key-row-end_1795307754299");
    await press(remove);

    expect(storedEnds().map((end) => end.id)).toEqual([
      "plain",
      "end_1795307800000",
    ]);
    expect(screen.queryAllByLabelText("Name").length).toBe(0);
  });

  test("an open end's editor has no delete button of its own", async () => {
    await renderEnds([PLAIN, SEND]);
    await openRow("Senden");

    expect(
      screen.getAllByRole("button", { name: "Delete Senden" }).length,
    ).toBe(1);
    expect(
      within(screen.getByRole("group", { name: "Senden" })).queryAllByRole(
        "button",
        { name: "Delete Senden" },
      ).length,
    ).toBe(0);
  });

  test("a typed name is stored when the field loses focus", async () => {
    await renderEnds([PLAIN, SEND, UNNAMED]);
    await openRow("⌥⌃J");

    const field = nameFields()[0];
    fireEvent.change(field, { target: { value: "Absenden" } });
    fireEvent.blur(field);
    await settle();

    const stored = storedEnds();
    expect(stored.find((end) => end.id === UNNAMED.id)?.name).toBe("Absenden");
    expect(stored.find((end) => end.id === SEND.id)?.name).toBe("Senden");
  });

  test("a blank name stores no name, and the field shows the combination again", async () => {
    await renderEnds([PLAIN, SEND]);
    await openRow("Senden");

    const field = nameFields()[0];
    fireEvent.change(field, { target: { value: "  " } });
    fireEvent.blur(field);
    await settle();

    expect(storedEnds().find((end) => end.id === SEND.id)?.name).toBe("");
    expect(nameFields()[0].value).toBe("⌃↩");
  });

  test("typing the combination itself as the name stores nothing", async () => {
    await renderEnds([PLAIN, UNNAMED]);
    await openRow("⌥⌃J");

    const field = nameFields()[0];
    fireEvent.change(field, { target: { value: "⌥⌃J" } });
    fireEvent.blur(field);
    await settle();

    expect(callsOf("setProfileValue")).toEqual([]);
  });

  test("Post-process is usable on each end, off out of the box, and stored", async () => {
    await renderEnds([PLAIN, WITH_CONTEXT]);
    const post = () =>
      screen.getByRole("checkbox", {
        name: "Post-process",
      }) as HTMLInputElement;
    await openRow("⌃ Space");
    expect([post().checked, post().disabled]).toEqual([false, false]);
    expect(post().closest("label")?.getAttribute("title")).toBe(
      "A dictation that ends this way is post-processed, as after an instruction shortcut. It counts while Post Processing is set to On Request.",
    );

    await press(post());
    expect(storedEnds()[0]).toEqual({ ...PLAIN, post_processes: true });
  });

  test("Send Context is usable on each end and stored", async () => {
    await renderEnds([PLAIN, WITH_CONTEXT]);
    const box = () =>
      screen.getByRole("checkbox", {
        name: "Send Context",
      }) as HTMLInputElement;
    await openRow("⌥⌃K");
    expect([box().checked, box().disabled]).toEqual([true, false]);
    await openRow("⌃ Space");
    expect([box().checked, box().disabled]).toEqual([false, false]);
    expect(box().closest("label")?.getAttribute("title")).toBe(
      "Earlier dictations from the same window or the same app go along as context. It counts only when the dictation is post-processed.",
    );

    await press(box());
    expect(storedEnds()[0]).toEqual({ ...PLAIN, send_context: true });
  });

  // "Send Context" sends earlier dictations only: a dictation no longer
  // looks at what is selected, on no system and with or without
  // Accessibility (the user, 2026-12-16).
  const contextHint = () =>
    screen
      .getAllByRole("checkbox", { name: "Send Context" })[0]
      .closest("label")
      ?.getAttribute("title");

  test("Send Context's hint promises no selected text, on any system or without Accessibility", async () => {
    const cases = [
      ["macos", false],
      ["macos", true],
      ["linux", false],
      ["windows", false],
    ] as const;
    for (const [os, skipped] of cases) {
      setOsType(os);
      await renderEnds([WITH_CONTEXT], DEFAULTS_SCOPE, {
        app: { accessibility_skipped: skipped },
      });
      await openRowAt(0);

      expect(`${os} ${skipped}: ${contextHint()}`).toBe(
        `${os} ${skipped}: Earlier dictations from the same window or the same app go along as context. It counts only when the dictation is post-processed.`,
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
      post_processes: false,
      prompt_id: "",
      send_collected_context: true,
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
    await openRow("Senden");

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
    await openRow("Senden");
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
    expect(text).not.toContain("Private");
    expect(rawTextIn()).toEqual([]);
  });
});

// The box "Post-process" counts only while the mode of the level being
// edited is "On Request" (sidecar qa 2026-12-06_0545, section 3): with
// "Never" and "Always" it is greyed out and says why.
describe("End Shortcuts and the post-processing mode", () => {
  const NEVER =
    "Post Processing is set to Never here, so nothing goes to a provider.";
  const ALWAYS =
    "Post Processing is set to Always here, so every dictation is post-processed.";
  const post = () =>
    screen.getByRole("checkbox", { name: "Post-process" }) as HTMLInputElement;
  const POLISH = endKey("end_1795307822222", "option+return", {
    post_processes: true,
  });

  test("with Never or Always the box is greyed out and says why", async () => {
    for (const [mode, hint] of [
      ["never", NEVER],
      ["always", ALWAYS],
    ] as const) {
      await renderEnds([PLAIN, POLISH], DEFAULTS_SCOPE, {
        defaults: { post_process_mode: mode },
      });
      await openRow("⌥↩");
      expect([post().checked, post().disabled]).toEqual([true, true]);
      expect(visibleText()).toContain(hint);
      expect(rawTextIn()).toEqual([]);
      cleanup();
    }
  });

  test("with On Request the box is usable and nothing is said of the mode", async () => {
    await renderEnds([PLAIN, POLISH], DEFAULTS_SCOPE, {
      defaults: { post_process_mode: "with_instruction_key" },
    });
    await openRow("⌥↩");
    expect([post().checked, post().disabled]).toEqual([true, false]);
    expect(visibleText()).not.toContain(NEVER);
    expect(visibleText()).not.toContain(ALWAYS);
  });

  test("in a profile its own mode counts, not the defaults'", async () => {
    await renderEnds(
      [PLAIN, POLISH],
      { kind: "profile", id: "profile_1795300000001" },
      {
        defaults: { post_process_mode: "with_instruction_key" },
        profiles: [
          {
            id: "profile_1795300000001",
            name: "Arbeit",
            values: { post_process_mode: "never" },
            own: ["post_process_mode"],
          },
        ],
      },
    );
    await openRow("⌥↩");
    expect(post().disabled).toBe(true);
    expect(visibleText()).toContain(NEVER);
  });

  /** The closed row of the end called `name`. */
  const closedRow = (name: string) =>
    screen
      .getByRole("button", { name, expanded: false })
      .closest("li") as HTMLElement;
  /** A row's mark "Context", if it shows. */
  const mark = (row: HTMLElement, label: string) =>
    within(row).queryByText(label)?.closest("[data-mark]") ?? null;
  /** The step "Post-process" of a row's sequence, if it has one. */
  const postStep = (row: HTMLElement) =>
    row.querySelector<HTMLElement>('[data-step="post_process"]');
  const appendsSpace = () => {
    mockCommand("splitAppendText", async (value) => ({
      text: value as string,
      keys: [],
      kept: false,
    }));
    mockCommand("composeAppendText", async (text) => ({
      value: text as string,
      parts: text === "\\s" ? [{ kind: "space" as const }] : [],
    }));
  };

  // The row says whether a dictation that ends this way is post-processed
  // (user, 2026-12-06: the row showed only Context, though context counts
  // only with post-processing): what the level's mode makes of the box.
  // Since stage 1 of the workflows (user, 2026-12-11, 271 a) the row's
  // sequence says it, as its first step, instead of a mark.
  test("the row's sequence starts with Post-process: its box with On Request, every end with Always, none with Never", async () => {
    appendsSpace();
    const SPACE = { ...POLISH, append_text: "\\s" };
    for (const [mode, polish, plain] of [
      ["with_instruction_key", true, false],
      ["always", true, true],
      ["never", false, false],
    ] as const) {
      await renderEnds([PLAIN, SPACE], DEFAULTS_SCOPE, {
        defaults: { post_process_mode: mode },
      });
      await settle();
      expect(postStep(closedRow("⌥↩")) !== null).toBe(polish);
      expect(postStep(closedRow("⌃ Space")) !== null).toBe(plain);
      expect(visibleText(closedRow("⌥↩"))).toContain(
        polish ? "Post-process ▸ Insert ▸ Space" : "Insert ▸ Space",
      );
      // Said once, by the step: no mark beside it.
      expectSame(document.querySelector('[data-mark="post-process"]'), null);
      expect(visibleText()).not.toContain("post-processed");
      expect(rawTextIn()).toEqual([]);
      cleanup();
    }
  });

  test("the step says why: the box with On Request, the mode with Always", async () => {
    for (const [mode, why] of [
      [
        "with_instruction_key",
        "A dictation that ends this way is post-processed, as after an instruction shortcut. It counts while Post Processing is set to On Request.",
      ],
      ["always", ALWAYS],
    ] as const) {
      await renderEnds([PLAIN, POLISH], DEFAULTS_SCOPE, {
        defaults: { post_process_mode: mode },
      });
      expect(postStep(closedRow("⌥↩"))?.getAttribute("title")).toBe(why);
      cleanup();
    }
  });

  test("Post-process comes before Context, and the row's button is described by both", async () => {
    const BOTH = { ...POLISH, send_context: true };
    await renderEnds([PLAIN, BOTH], DEFAULTS_SCOPE, {
      defaults: { post_process_mode: "with_instruction_key" },
    });

    const row = closedRow("⌥↩");
    const text = visibleText(row);
    expect(text).toContain("Post-process");
    expect(text.indexOf("Post-process")).toBeLessThan(text.indexOf("Context"));
    const described = (
      screen
        .getByRole("button", { name: "⌥↩", expanded: false })
        .getAttribute("aria-describedby") ?? ""
    )
      .split(" ")
      .map((id) => document.getElementById(id)?.textContent ?? "")
      .join(" ");
    expect(described).toContain("Post-process");
    expect(described).toContain("Context");
  });

  // Context counts only when the dictation is post-processed: the mark
  // shows only where it goes along without more (`contextReach`); an end
  // without the box sends it only after an instruction shortcut, which its
  // editor says, and with Never nothing goes out.
  test("Context is marked only where it goes along without an instruction shortcut", async () => {
    const BOXED = endKey("end_1795307822222", "ctrl+alt+m", {
      send_context: true,
      post_processes: true,
    });
    for (const [mode, plain, boxed] of [
      ["with_instruction_key", false, true],
      ["always", true, true],
      ["never", false, false],
    ] as const) {
      await renderEnds([PLAIN, WITH_CONTEXT, BOXED], DEFAULTS_SCOPE, {
        defaults: { post_process_mode: mode },
      });
      expect(mark(closedRow("⌥⌃K"), "Context") !== null, mode).toBe(plain);
      expect(mark(closedRow("⌥⌃M"), "Context") !== null, mode).toBe(boxed);
      expectSame(mark(closedRow("⌃ Space"), "Context"), null);
      cleanup();
    }
  });

  test("in a profile the row follows the profile's own mode", async () => {
    await renderEnds(
      [PLAIN, POLISH],
      { kind: "profile", id: "profile_1795300000001" },
      {
        defaults: { post_process_mode: "with_instruction_key" },
        profiles: [
          {
            id: "profile_1795300000001",
            name: "Arbeit",
            values: { post_process_mode: "always" },
            own: ["post_process_mode"],
          },
        ],
      },
    );
    expect(postStep(closedRow("⌃ Space"))).not.toBeNull();
  });

  test("in German the row says Nachbearbeiten", async () => {
    await switchTestLanguage("de");
    await renderEnds(
      [PLAIN, { ...POLISH, send_context: true }],
      DEFAULTS_SCOPE,
      {
        defaults: { post_process_mode: "with_instruction_key" },
      },
    );

    const row = closedRow("⌥↩");
    expect(postStep(row)?.textContent).toBe("Nachbearbeiten");
    expect(mark(row, "Kontext")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("the description names the box", async () => {
    await renderEnds([PLAIN]);
    // The whole description, behind the info button next to the title.
    await press(
      screen.getByRole("button", {
        name: "More information End Shortcuts",
        expanded: false,
      }),
    );

    expect(visibleText()).toContain(
      "With Post-process ticked, a dictation that ends this way is post-processed while Post Processing is set to On Request.",
    );
  });

  test("in German: Nachbearbeiten, and why it is greyed out", async () => {
    await switchTestLanguage("de");
    await renderEnds([PLAIN, POLISH], DEFAULTS_SCOPE, {
      defaults: { post_process_mode: "never" },
    });
    await openRow("⌥↩");

    expect(
      screen.getByRole("checkbox", { name: "Nachbearbeiten" }),
    ).toBeTruthy();
    expect(visibleText()).toContain(
      "Die Nachbearbeitung steht hier auf „Nie“: Es geht nichts an einen Anbieter.",
    );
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

    // Each in its open editor (and behind its row's info icon).
    await openRow("⌃ Space");
    let text = visibleText();
    expect(text).toContain(SERVICE);
    expect(text).not.toContain(INPUT_SOURCE);
    expect(text).not.toContain(WAITS);
    await openRow("Senden");
    text = visibleText();
    expect(text).toContain(INPUT_SOURCE);
    expect(text).not.toContain(SERVICE);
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

    await openRow("⌃ Space");
    expect(visibleText().split(WAITS).length - 1).toBe(1);
    await openRow("Senden");
    const text = visibleText();
    expect(text).not.toContain(WAITS);
    expect(text).not.toContain(SERVICE);
    expect(text).not.toContain(INPUT_SOURCE);
  });

  test("with Accessibility the list asks nothing and says nothing of it", async () => {
    await renderEnds([PLAIN, SEND]);
    await settle();
    await openRow("⌃ Space");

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

    await openRow("⌃ Leertaste");
    expect(visibleText()).toContain(
      "Fügt über den macOS-Dienst ein: Die App fügt den Text selbst ein, ersetzt eine Markierung und sendet danach keinen Tastendruck.",
    );
    await openRow("Senden");
    expect(visibleText()).toContain(
      "Der Text wartet auf „Letzte Transkription einfügen“.",
    );
    expect(rawTextIn()).toEqual([]);
  });
});

// DanyWhere: each end is one compact row (sidecar qa
// 2026-12-02_2350_einstellungen-struktur-vorschlaege, V2): its name, its
// combination, what follows in words and whether it sends context; a click
// opens today's editor below it, one at a time. Hints wait behind an info
// icon, problems show in the collapsed row.
describe("End Shortcuts as compact rows", () => {
  const toggle = (name: string, expanded = false) =>
    screen.getByRole("button", { name, expanded });
  const rowOf = (name: string, expanded = false) => {
    const row = toggle(name, expanded).closest("li");
    if (!(row instanceof HTMLElement)) throw new Error(`no row ${name}`);
    return row;
  };
  const editorOf = (name: string) => screen.getByRole("group", { name });
  const START_HINT =
    "Same combination as a start shortcut: tapping it again during a recording ends this way.";

  test("each end is one row: name, combination, what follows and Context; no editor until one opens", async () => {
    mockCommand("splitAppendText", async (value) => ({
      text: value as string,
      keys: [],
      kept: false,
    }));
    mockCommand("composeAppendText", async (text) => ({
      value: text as string,
      parts: text === "\\s" ? [{ kind: "space" as const }] : [],
    }));
    // Its box makes Context go along without an instruction shortcut, so
    // the row marks it.
    await renderEnds([
      PLAIN,
      { ...SEND, append_text: "\\s" },
      { ...WITH_CONTEXT, post_processes: true },
    ]);
    await settle();

    expect(screen.queryAllByLabelText("Name").length).toBe(0);
    const plain = visibleText(rowOf("⌃ Space"));
    expect(plain).toContain("⌃ Space");
    // What follows, as its sequence (stage 1 of the workflows): an end
    // that appends nothing only inserts.
    expect(plain).toContain("Insert");
    expect(plain).not.toContain("Context");
    const send = visibleText(rowOf("Senden"));
    expect(send).toContain("⌃↩");
    expect(send).toContain("Insert ▸ Space");
    expect(visibleText(rowOf("⌥⌃K"))).toContain("Context");
    expect(rawTextIn()).toEqual([]);
  });

  test("a click on a row opens its editor below it, a second click closes it", async () => {
    await renderEnds([PLAIN, SEND]);

    await press(toggle("Senden"));

    const editor = editorOf("Senden");
    expect(
      (within(editor).getByLabelText("Name") as HTMLInputElement).value,
    ).toBe("Senden");
    expect(within(editor).getByRole("button", { name: "⌃↩" })).toBeTruthy();
    expect(within(editor).getByLabelText("Append")).toBeTruthy();
    expect(
      within(editor).getByRole("checkbox", { name: "Send Context" }),
    ).toBeTruthy();
    expect(
      within(editor).getByRole("checkbox", { name: "Post-process" }),
    ).toBeTruthy();
    // Its delete button stays in the row (sidecar qa 2026-12-06_0545).
    expect(
      within(editor).queryAllByRole("button", { name: "Delete Senden" }).length,
    ).toBe(0);
    expect(toggle("Senden", true).getAttribute("aria-controls")).toBe(
      editor.id,
    );

    await press(toggle("Senden", true));

    expect(screen.queryAllByLabelText("Name").length).toBe(0);
    expect(toggle("Senden")).toBeTruthy();
  });

  test("a click anywhere on the row opens it too", async () => {
    await renderEnds([PLAIN, SEND]);

    await press(within(rowOf("Senden")).getByText("Insert"));

    expect(toggle("Senden", true)).toBeTruthy();
    expect(screen.getAllByLabelText("Name").length).toBe(1);
  });

  test("one row is open at a time", async () => {
    await renderEnds([PLAIN, SEND]);

    await press(toggle("Senden"));
    await press(toggle("⌃ Space"));

    expect(toggle("Senden")).toBeTruthy();
    expect(toggle("⌃ Space", true)).toBeTruthy();
    expect(nameFields().map((field) => field.value)).toEqual(["⌃ Space"]);
  });

  test("Escape closes the open row and gives the focus back to it", async () => {
    await renderEnds([PLAIN, SEND]);

    await press(toggle("Senden"));
    nameFields()[0].focus();
    await pressKeys("Escape");

    expect(screen.queryAllByLabelText("Name").length).toBe(0);
    expect(document.activeElement === toggle("Senden")).toBe(true);
  });

  test("Escape while recording a combination is recorded, and the row stays open", async () => {
    await renderEnds([PLAIN, SEND], DEFAULTS_SCOPE, {
      app: { keyboard_implementation: "tauri" },
    });

    await press(toggle("Senden"));
    await press(
      within(editorOf("Senden")).getByRole("button", { name: "⌃↩" }),
    );
    await typeKeys("Escape");

    expect(storedEnds().find((end) => end.id === SEND.id)?.shortcut).toBe(
      "esc",
    );
    expect(toggle("Senden", true)).toBeTruthy();
  });

  test("a new end opens right away, with its name field focused", async () => {
    await renderEnds([PLAIN, SEND]);

    await press(screen.getByRole("button", { name: "Add End Shortcut" }));
    await pressKeys("ControlLeft", "KeyE");
    await settle();

    const editor = editorOf("⌃E");
    expect(toggle("⌃E", true)).toBeTruthy();
    expect(
      document.activeElement === within(editor).getByLabelText("Name"),
    ).toBe(true);
  });

  test("a hint waits behind the row's info icon and shows in the open editor", async () => {
    await renderEnds([PLAIN, SEND]);

    expect(visibleText()).not.toContain(START_HINT);
    expect(
      within(rowOf("Senden")).queryAllByRole("button", {
        name: "More information Senden",
      }).length,
    ).toBe(0);
    const info = within(rowOf("⌃ Space")).getByRole("button", {
      name: "More information ⌃ Space",
    });
    await act(async () => {
      fireEvent.pointerDown(info);
    });
    expect(screen.getByRole("tooltip").textContent).toContain(START_HINT);
    // The icon explains; it doesn't open the row.
    await press(info);
    expect(toggle("⌃ Space")).toBeTruthy();

    await press(toggle("⌃ Space"));

    expect(visibleText(editorOf("⌃ Space"))).toContain(START_HINT);
  });

  test("an end with an instruction shortcut's combination shows the conflict in its collapsed row", async () => {
    const TABBED = endKey("end_1795307822222", "tab", { name: "Tabulator" });
    await renderEnds([PLAIN, TABBED]);

    const conflict = "Instruction shortcut ⇥ already uses this shortcut";
    expect(visibleText(rowOf("Tabulator"))).toContain(conflict);
    expect(visibleText(rowOf("⌃ Space"))).not.toContain(conflict);
    expect(
      rowOf("Tabulator").querySelector("[data-problem='error']"),
    ).toBeTruthy();
    expect(rawTextIn()).toEqual([]);
  });

  test("an end without a combination says in its row that it needs one", async () => {
    await renderEnds([
      PLAIN,
      endKey("end_1795307844444", "", { name: "Leer" }),
    ]);

    expect(visibleText(rowOf("Leer"))).toContain(
      "Every end shortcut needs a key combination.",
    );
  });
});

// DanyWhere: the card says one sentence; the whole description waits behind
// an info button next to its title (V2).
// DanyWhere: stage 1 of the workflows (user, 2026-12-11, 271 a and 272 a):
// an end's row shows what follows as a sequence, "Post-process: Auf
// Englisch ▸ Insert ▸ The ↩ key", in the one order the delivery runs
// (276 a); an end or hold shortcut post-processes with a prompt of the
// library in a spoken instruction's place, chosen beside its box; and its
// key presses may be several, "Tab, then Enter".
describe("an end's sequence and its prompt", () => {
  const ENGLISH = "prompt_1797000000001";
  const LIBRARY = [
    { id: "diktat_de", name: "Diktat (DE/EN)", prompt: "Fix the dictation." },
    { id: ENGLISH, name: "Auf Englisch", prompt: "Translate into English." },
  ];
  const E = endKey("end_1797000000002", "ctrl+e", { name: "Englisch" });
  const ON_REQUEST = "with_instruction_key";
  const ALWAYS =
    "Post Processing is set to Always here, so every dictation is post-processed.";

  /** The "Append" commands as the backend answers them, for key presses
   * written `{enter}` here. */
  const appendWithKeys = () => {
    mockCommand("appendKeyOptions", async () => [
      "enter",
      "shift_enter",
      "cmd_enter",
      "ctrl_enter",
      "tab",
    ]);
    mockCommand("splitAppendText", async (value) => {
      const keys = Array.from(
        (value as string).matchAll(/\{(\w+)\}/g),
        (found) => found[1] as AppendKey,
      );
      return {
        text: (value as string).replace(/\{\w+\}/g, ""),
        keys,
        kept: keys.length > 1,
      };
    });
    mockCommand("composeAppendText", async (text, keys) => {
      const parts: AppendPart[] = [
        ...(text ? [{ kind: "text" as const, text }] : []),
        ...keys.map((key) => ({ kind: "key" as const, key })),
      ];
      return {
        value: `${text}${keys.map((key) => `{${key}}`).join("")}`,
        parts,
      };
    });
  };

  const renderWith = (
    ends: EndKey[],
    mode: "never" | "with_instruction_key" | "always" = ON_REQUEST,
  ) => {
    appendWithKeys();
    return renderEnds(ends, DEFAULTS_SCOPE, {
      defaults: { post_process_mode: mode },
      app: { post_process_prompts: LIBRARY },
    });
  };

  const closedRow = (name: string, expanded = false) =>
    screen.getByRole("button", { name, expanded }).closest("li") as HTMLElement;
  const button = (name: string) => screen.getByRole("button", { name });
  /** The selection that shows `shown` now. */
  const field = (shown: string) => {
    const found = screen
      .getAllByRole("combobox")
      .find((candidate) => candidate.textContent === shown);
    if (!found) throw new Error(`no selection shows “${shown}”`);
    return found;
  };
  /** The entry `name` of the open selection. */
  const entry = (name: string) => screen.getByRole("option", { name });
  /** The arguments of the last "Append" value composed. */
  const lastCompose = () => {
    const calls = callsOf("composeAppendText");
    return calls[calls.length - 1];
  };
  /** Chooses `option` in the selection that shows `shown` now. */
  const choose = async (shown: string, option: string) => {
    await press(field(shown));
    await press(entry(option));
  };

  test("the row shows the steps: post-process with the end's prompt, insert, then the key press", async () => {
    await renderWith([
      PLAIN,
      {
        ...E,
        append_text: "{enter}",
        post_processes: true,
        prompt_id: ENGLISH,
      },
    ]);
    await settle();

    expect(visibleText(closedRow("Englisch"))).toContain(
      "Post-process: Auf Englisch ▸ Insert ▸ The ↩ key",
    );
    expect(visibleText(closedRow("⌃ Space"))).toContain("Insert");
    expect(visibleText(closedRow("⌃ Space"))).not.toContain("Post-process");
    expect(rawTextIn()).toEqual([]);
  });

  test("in German: Nachbearbeiten: Auf Englisch ▸ Einfügen ▸ Taste ↩", async () => {
    await switchTestLanguage("de");
    await renderWith([
      PLAIN,
      {
        ...E,
        append_text: "{enter}",
        post_processes: true,
        prompt_id: ENGLISH,
      },
    ]);
    await settle();

    expect(visibleText(closedRow("Englisch"))).toContain(
      "Nachbearbeiten: Auf Englisch ▸ Einfügen ▸ Taste ↩",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("the prompt and each key press are named by their labels for a screen reader", async () => {
    await renderWith([PLAIN, E]);
    await openRow("Englisch");
    expectSame(
      screen.getByRole("combobox", { name: "Prompt" }),
      field("Only the profile's prompts"),
    );
    expect(
      screen.getByRole("combobox", { name: "Then a key press…" }),
    ).toBeTruthy();
  });

  test("beside the box, the library's prompts; out of the box only the profile's", async () => {
    await renderWith([PLAIN, E]);
    await openRow("Englisch");

    await press(field("Only the profile's prompts"));
    expect(entry("Diktat (DE/EN)")).toBeTruthy();
    await press(entry("Auf Englisch"));

    // Choosing a prompt ticks the box: the prompt goes only with it.
    expect(storedEnds()[1]).toEqual({
      ...E,
      post_processes: true,
      prompt_id: ENGLISH,
    });
    expect(rawTextIn()).toEqual([]);
  });

  test("Only the profile's prompts takes the prompt off and leaves the box", async () => {
    await renderWith([
      PLAIN,
      { ...E, post_processes: true, prompt_id: ENGLISH },
    ]);
    await openRow("Englisch");

    await choose("Auf Englisch", "Only the profile's prompts");
    expect(storedEnds()[1]).toEqual({
      ...E,
      post_processes: true,
      prompt_id: "",
    });
  });

  test("unticking Post-process takes the prompt off too", async () => {
    await renderWith([
      PLAIN,
      { ...E, post_processes: true, prompt_id: ENGLISH },
    ]);
    await openRow("Englisch");

    await press(screen.getByRole("checkbox", { name: "Post-process" }));
    expect(storedEnds()[1]).toEqual({
      ...E,
      post_processes: false,
      prompt_id: "",
    });
  });

  test("with Never no prompt can be chosen; with Always a chosen prompt ticks the greyed box", async () => {
    await renderWith([PLAIN, E], "never");
    await openRow("Englisch");
    expect(
      (field("Only the profile's prompts") as HTMLButtonElement).disabled,
    ).toBe(true);
    cleanup();

    await renderWith([PLAIN, E], "always");
    await openRow("Englisch");
    await choose("Only the profile's prompts", "Auf Englisch");
    expect(storedEnds()[1]).toEqual({
      ...E,
      post_processes: true,
      prompt_id: ENGLISH,
    });
    expect(closedRowTitle(ALWAYS)).toBeTruthy();
  });

  /** Whether a step of a row has `title` as its tooltip. */
  const closedRowTitle = (title: string) =>
    Array.from(document.querySelectorAll("[data-step]")).some(
      (step) => step.getAttribute("title") === title,
    );

  test("a deleted prompt says so, in the row and in the editor", async () => {
    await renderWith([
      PLAIN,
      { ...E, post_processes: true, prompt_id: "prompt_1797000000099" },
    ]);
    await settle();

    expect(visibleText(closedRow("Englisch"))).toContain(
      "Post-process (prompt missing) ▸ Insert",
    );
    await openRow("Englisch");
    expect(field("Prompt missing")).toBeTruthy();
    expect(rawTextIn()).toEqual([]);
  });

  test("several key presses: Tab, then Enter", async () => {
    await renderWith([PLAIN, { ...E, append_text: "{tab}" }]);
    await openRow("Englisch");
    await settle();

    expect(field("⇥")).toBeTruthy();
    await choose("Then a key press…", "↩");
    expect(lastCompose()).toEqual(["", ["tab", "enter"]]);
    expect(storedEnds()[1].append_text).toBe("{tab}{enter}");
    expect(visibleText(closedRow("Englisch", true))).toContain(
      "Insert ▸ The ⇥ key ▸ The ↩ key",
    );
  });

  test("No key press takes that key press out, and the others stay", async () => {
    await renderWith([PLAIN, { ...E, append_text: "{tab}{enter}" }]);
    await openRow("Englisch");
    await settle();

    await choose("⇥", "No key press");
    expect(lastCompose()).toEqual(["", ["enter"]]);
    expect(storedEnds()[1].append_text).toBe("{enter}");
  });

  test("on Linux an end no start or hold shortcut shares says in its row that it doesn't work there", async () => {
    setOsType("linux");
    await renderWith([PLAIN, E]);
    const warning = (row: HTMLElement) =>
      row.querySelector('[data-problem="warning"]')?.textContent ?? null;

    expect(warning(closedRow("Englisch"))).toBe(
      "Doesn't work on Linux: this combination isn't taken during a recording, and no start or hold shortcut has it.",
    );
    // Linux writes the start shortcut's keys as "Ctrl+Space".
    expect(warning(closedRow("Ctrl+Space"))).toBeNull();
    cleanup();

    setOsType("macos");
    await renderWith([PLAIN, E]);
    expectSame(document.querySelector('[data-problem="warning"]'), null);
  });
});

describe("End Shortcuts: the card's description", () => {
  const SUMMARY = "How a recording ends and what follows.";
  const MORE = "Each end shortcut has a key combination of its own";
  const infoButton = (expanded: boolean) =>
    within(
      screen.getByRole("heading", { name: "End Shortcuts" })
        .parentElement as HTMLElement,
    ).getByRole("button", {
      name: "More information End Shortcuts",
      expanded,
    });

  test("one sentence; the info button next to the title shows the whole description and hides it again", async () => {
    await renderEnds([PLAIN, SEND]);

    expect(visibleText()).toContain(SUMMARY);
    expect(visibleText()).not.toContain(MORE);

    await press(infoButton(false));
    expect(visibleText()).toContain(MORE);

    await press(infoButton(true));
    expect(visibleText()).not.toContain(MORE);
    expect(visibleText()).toContain(SUMMARY);
  });

  test("says it in German", async () => {
    await switchTestLanguage("de");
    await renderEnds([PLAIN, SEND]);

    expect(visibleText()).toContain("Wie eine Aufnahme endet und was folgt.");
    expect(visibleText()).not.toContain("Jede Endtaste hat eine eigene");
    expect(rawTextIn()).toEqual([]);
  });
});

// A new installation's end post-processes (2026-12-16): without a setup,
// the card says what a dictation that ends with such an end does.
describe("End Shortcuts with Post-process ticked, nothing set up", () => {
  const NOT_SET_UP =
    "Nothing is set up for post-processing yet: an end shortcut with Post-process ticked inserts the text as heard, and a notice offers to set it up.";
  const PRESS = endKey("press", "ctrl+space", { post_processes: true });
  const READY = {
    post_process_provider_id: "openai",
    post_process_providers: [
      { id: "openai", label: "OpenAI", base_url: "https://api.openai.com/v1" },
    ],
    post_process_models: { openai: "gpt-5-mini" },
    post_process_api_keys: { openai: "sk-test" },
  };

  test("the card says what such an end does until it is set up", async () => {
    await renderEnds([PRESS]);
    expect(visibleText()).toContain(NOT_SET_UP);
    expect(rawTextIn()).toEqual([]);
  });

  test("set up, without such an end, or with Never, nothing of it", async () => {
    const cases: [EndKey[], SettingsSpec][] = [
      [[PRESS], { defaults: READY }],
      [[PLAIN], {}],
      [[PRESS], { defaults: { post_process_mode: "never" } }],
    ];
    for (const [ends, spec] of cases) {
      await renderEnds(ends, DEFAULTS_SCOPE, spec);
      expect(visibleText()).not.toContain(NOT_SET_UP);
      cleanup();
    }
  });
});
