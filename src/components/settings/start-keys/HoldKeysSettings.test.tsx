// DanyWhere: the card Hold Shortcuts on General (sidecar qa 2026-11-26_1713,
// "Konzeptvorschlag" and question 4 a; 2026-11-26_1810): the editor of the
// end shortcuts, with a name that follows the keys ("⌃ Space held") until
// one is typed, and under each entry whether a short tap starts a recording
// too. Since 2026-12-06 (sidecar qa 2026-12-06_0545, question 1 (a)) a hold
// shortcut has the box "Post-process" again, as an end shortcut does, and
// its delete button sits in its row (question 3).
import { describe, expect, test } from "bun:test";
import { cleanup, fireEvent, screen, within } from "@testing-library/react";
import type { EndKey } from "@/bindings";
import { GeneralSettings } from "@/components/settings/general/GeneralSettings";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { callsOf } from "@/test/bindings-mock";
import {
  holdKey,
  settingsWith,
  startKey,
  type SettingsSpec,
} from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn, rowToggles, visibleText } from "@/test/visible";

const START = startKey("start", "ctrl+space");
const DIRECT = holdKey("hold_direct", "ctrl+space");
const POST = holdKey("hold_post", "ctrl+shift+space");

const renderGeneral = (
  spec: SettingsSpec = {},
  scope: Scope = DEFAULTS_SCOPE,
) =>
  renderPage(<GeneralSettings />, {
    settings: settingsWith(spec),
    scope,
    acceptWrites: true,
  });

const holdCard = (title = "Hold Shortcuts"): HTMLElement => {
  const heading = screen.getByRole("heading", { level: 2, name: title });
  const group = heading.closest(".space-y-2");
  if (!(group instanceof HTMLElement)) throw new Error(`no card ${title}`);
  return group;
};

const nameFields = () =>
  within(holdCard()).getAllByLabelText("Name") as HTMLInputElement[];

/** The hold shortcuts the page last asked the backend to store. */
const storedHolds = (): EndKey[] => {
  const calls = callsOf("setProfileValue").filter(
    ([, field]) => field === "hold_keys",
  );
  expect(calls.length).toBeGreaterThan(0);
  const [scope, , value] = calls[calls.length - 1];
  expect(scope).toEqual(DEFAULTS_SCOPE);
  return value as unknown as EndKey[];
};

/** Opens the compact row of the hold shortcut called `name`: its editor
 * shows below it (V2 of sidecar qa
 * 2026-12-02_2350_einstellungen-struktur-vorschlaege). */
const openRow = (name: string, title = "Hold Shortcuts") =>
  press(within(holdCard(title)).getByRole("button", { name, expanded: false }));

/** The names of the hold shortcuts' rows, top to bottom. */
const rowNames = (title = "Hold Shortcuts") =>
  rowToggles(holdCard(title)).map(
    (button) =>
      document.getElementById(button.getAttribute("aria-labelledby") ?? "")
        ?.textContent,
  );

/** The row of the hold shortcut called `name`, opened, with its editor. */
const rowOf = async (name: string): Promise<HTMLElement> => {
  const toggle = within(holdCard()).getByRole("button", { name });
  if (toggle.getAttribute("aria-expanded") !== "true") await press(toggle);
  const row = toggle.closest("li");
  if (!row) throw new Error(`no row for ${name}`);
  return row;
};

const ALSO_START =
  "Also a start shortcut: a short tap starts a recording that keeps running.";
const HOLD_ONLY =
  "Hold shortcut only: a short tap inserts nothing, and nothing of it leaves this computer.";
const ALSO_INSTRUCTION =
  "Also an instruction shortcut: during a recording it switches to the instruction.";

describe("Hold Shortcuts: names", () => {
  test("a hold shortcut without a name of its own is called after its keys, held", async () => {
    await renderGeneral();

    expect(rowNames()).toEqual(["⌃ Space held", "⌃⇧ Space held"]);
    await openRow("⌃⇧ Space held");
    expect(nameFields().map((field) => field.value)).toEqual(["⌃⇧ Space held"]);
    expect(rawTextIn()).toEqual([]);
  });

  test("a typed name is stored when the field loses focus", async () => {
    await renderGeneral();
    await openRow("⌃⇧ Space held");

    const field = nameFields()[0];
    fireEvent.change(field, { target: { value: "Polieren" } });
    fireEvent.blur(field);
    await settle();

    expect(storedHolds()).toEqual([DIRECT, { ...POST, name: "Polieren" }]);
  });

  test("a blank name stores no name, and the field follows the keys again", async () => {
    await renderGeneral({
      defaults: { hold_keys: [DIRECT, { ...POST, name: "Polieren" }] },
    });

    await openRow("Polieren");
    const field = nameFields()[0];
    fireEvent.change(field, { target: { value: "  " } });
    fireEvent.blur(field);
    await settle();

    expect(storedHolds()[1].name).toBe("");
    expect(nameFields()[0].value).toBe("⌃⇧ Space held");
  });

  test("typing the name it follows stores nothing", async () => {
    await renderGeneral();
    await openRow("⌃ Space held");

    const field = nameFields()[0];
    fireEvent.change(field, { target: { value: "⌃ Space held" } });
    fireEvent.blur(field);
    await settle();

    expect(callsOf("setProfileValue")).toEqual([]);
  });
});

describe("Hold Shortcuts: what a short tap does", () => {
  test("a hold shortcut that is a start shortcut too says that a tap starts", async () => {
    await renderGeneral();

    expect(visibleText(await rowOf("⌃ Space held"))).toContain(ALSO_START);
    expect(visibleText(await rowOf("⌃ Space held"))).not.toContain(HOLD_ONLY);
    expect(visibleText(await rowOf("⌃⇧ Space held"))).toContain(HOLD_ONLY);
  });

  test("a start shortcut on a side of the keys is another combination", async () => {
    await renderGeneral({
      defaults: { start_keys: [startKey("start", "ctrl_left+space")] },
    });

    expect(visibleText(await rowOf("⌃ Space held"))).toContain(HOLD_ONLY);
  });
});

// DanyWhere: a key without Ctrl, Alt or Cmd as a hold shortcut (user,
// 2026-12-06; sidecar qa 2026-12-06_0715_auftrag-haltetaste-durchreichen):
// where its tap reaches the app the hint says so; where it would take the
// key from typing it isn't taken, and its row says why and what helps.
describe("Hold Shortcuts: a key without Ctrl, Alt or Cmd", () => {
  const SPACE = holdKey("hold_space", "space");
  const TAP_THROUGH =
    "Hold shortcut only: the microphone turns on as soon as you press it. If you only tap the key, it goes to the app in front, and what was recorded is discarded at once, never saved or sent. If you hold it for the hold time, dictation starts.";
  const NOT_TAKEN =
    "Not taken here: without Ctrl, Alt or ⌘/Win, the system shortcuts DanyWhere listens through would take this key from typing. Add one of them.";

  test("on macOS with Accessibility its tap reaches the app, and nothing is wrong", async () => {
    await renderGeneral({
      app: { keyboard_implementation: "handy_keys" },
      defaults: { start_keys: [START], hold_keys: [DIRECT, SPACE] },
    });

    expect(visibleText(await rowOf("Space held"))).toContain(TAP_THROUGH);
    expect(visibleText(holdCard())).not.toContain("Not taken");
    // A combination that is a start shortcut too still starts on a tap.
    expect(visibleText(await rowOf("⌃ Space held"))).toContain(ALSO_START);
  });

  test("on macOS without Accessibility it isn't taken, and Accessibility helps", async () => {
    await renderGeneral({
      defaults: { start_keys: [START], hold_keys: [DIRECT, SPACE] },
    });

    const text = visibleText(holdCard());
    expect(text).toContain(
      `${NOT_TAKEN} Or give DanyWhere the “Accessibility” permission.`,
    );
    expect(text).not.toContain(TAP_THROUGH);
  });

  test("on Linux with system shortcuts it isn't taken, and reading the keyboard helps", async () => {
    setOsType("linux");
    await renderGeneral({
      defaults: { start_keys: [START], hold_keys: [DIRECT, SPACE] },
    });

    expect(visibleText(holdCard())).toContain(
      `${NOT_TAKEN} Or choose “Read the keyboard directly” under “Keyboard Implementation” in App Settings › Accessibility.`,
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("on Windows with the keyboard read directly it waits for a real check", async () => {
    setOsType("windows");
    await renderGeneral({
      app: { keyboard_implementation: "handy_keys" },
      defaults: { start_keys: [START], hold_keys: [DIRECT, SPACE] },
    });

    const text = visibleText(holdCard());
    expect(text).toContain("Not taken on Windows and Linux yet");
    expect(text).not.toContain(TAP_THROUGH);
  });

  test("the row reads in German", async () => {
    await switchTestLanguage("de");
    await renderGeneral({
      app: { keyboard_implementation: "handy_keys" },
      defaults: { start_keys: [START], hold_keys: [DIRECT, SPACE] },
    });

    await openRow("Leertaste gehalten", "Haltetasten");
    expect(visibleText(holdCard("Haltetasten"))).toContain(
      "Nur Haltetaste: Das Mikrofon geht schon beim Drücken an. Tippst du die Taste nur kurz an, bekommt sie die App im Vordergrund, und das Aufgenommene wird sofort verworfen, nicht gespeichert und nicht verschickt.",
    );
    expect(rawTextIn()).toEqual([]);
  });
});

describe("Hold Shortcuts: values", () => {
  test("Post-process is usable on each, off out of the box, and stored with the list", async () => {
    await renderGeneral();
    const post = () =>
      within(holdCard()).getByRole("checkbox", {
        name: "Post-process",
      }) as HTMLInputElement;
    await openRow("⌃⇧ Space held");
    expect([post().checked, post().disabled]).toEqual([false, false]);

    await press(post());
    expect(storedHolds()[1]).toEqual({ ...POST, post_processes: true });
  });

  // Stage 1 of the workflows (user, 2026-12-11, 272 a): a hold shortcut
  // post-processes with a prompt of the library too, chosen beside its box.
  test("a prompt of the library is chosen beside the box and stored with the list", async () => {
    await renderGeneral({
      app: {
        post_process_prompts: [
          {
            id: "prompt_1797000000001",
            name: "Auf Englisch",
            prompt: "Translate into English.",
          },
        ],
      },
    });
    await openRow("⌃⇧ Space held");

    const prompt = within(holdCard()).getByRole("combobox", { name: "Prompt" });
    expect(prompt.textContent).toBe("Only the profile's prompts");
    await press(prompt);
    await press(
      within(holdCard()).getByRole("option", { name: "Auf Englisch" }),
    );
    expect(storedHolds()[1]).toEqual({
      ...POST,
      post_processes: true,
      prompt_id: "prompt_1797000000001",
    });
  });

  test("with Never the box is greyed out and says why", async () => {
    await renderGeneral({ defaults: { post_process_mode: "never" } });
    await openRow("⌃⇧ Space held");

    const post = within(holdCard()).getByRole("checkbox", {
      name: "Post-process",
    }) as HTMLInputElement;
    expect(post.disabled).toBe(true);
    expect(visibleText(holdCard())).toContain(
      "Post Processing is set to Never here, so nothing goes to a provider.",
    );
  });

  // The row says it too (user, 2026-12-06: it showed only Context, though
  // context counts only with post-processing): since stage 1 of the
  // workflows (user, 2026-12-11, 271 a) as the first step of its sequence,
  // before the mark "Context", as in an end shortcut's row.
  test("a hold shortcut that post-processes says so in its row, before Context", async () => {
    await renderGeneral({
      defaults: {
        hold_keys: [
          DIRECT,
          { ...POST, post_processes: true, send_context: true },
        ],
      },
    });
    const rowOfHold = (name: string) =>
      within(holdCard())
        .getByRole("button", { name, expanded: false })
        .closest("li") as HTMLElement;
    const marks = (name: string) =>
      Array.from(
        rowOfHold(name).querySelectorAll("[data-mark], [data-step]"),
      ).map((mark) => mark.textContent);

    expect(marks("⌃⇧ Space held")).toEqual([
      "Post-process",
      "Insert",
      "Context",
    ]);
    expect(marks("⌃ Space held")).toEqual(["Insert"]);
    expect(rawTextIn()).toEqual([]);
  });

  test("with Always every hold shortcut's row says Post-process, with Never none", async () => {
    for (const [mode, marked] of [
      ["always", ["Post-process"]],
      ["never", []],
    ] as const) {
      await renderGeneral({ defaults: { post_process_mode: mode } });
      const rows = Array.from(holdCard().querySelectorAll("li")).map((row) =>
        Array.from(
          row.querySelectorAll('[data-mark], [data-step="post_process"]'),
        ).map((mark) => mark.textContent),
      );
      expect(rows).toEqual([[...marked], [...marked]]);
      cleanup();
    }
  });

  test("Send Context is usable on each and stored with the list", async () => {
    await renderGeneral();
    const box = () =>
      within(holdCard()).getByRole("checkbox", {
        name: "Send Context",
      }) as HTMLInputElement;
    await openRow("⌃⇧ Space held");
    expect(box().disabled).toBe(false);
    await openRow("⌃ Space held");
    expect(box().disabled).toBe(false);
    // Its tooltip says when it counts.
    expect(box().closest("label")?.getAttribute("title")).toBe(
      "Earlier dictations from the same window or the same app go along as context. It counts only when the dictation is post-processed.",
    );

    await press(box());
    expect(storedHolds()[0]).toEqual({ ...DIRECT, send_context: true });
  });

  test("deleting a hold shortcut from its row stores the list without it", async () => {
    await renderGeneral();

    const remove = within(holdCard()).getByRole("button", {
      name: "Delete ⌃⇧ Space held",
    });
    expect(remove.closest("li")?.id).toBe("hold-key-row-hold_post");
    await press(remove);
    expect(storedHolds()).toEqual([DIRECT]);
  });
});

describe("Add Hold Shortcut", () => {
  test("records a combination first and adds the hold shortcut only with it", async () => {
    await renderGeneral();

    await press(screen.getByRole("button", { name: "Add Hold Shortcut" }));
    expect(
      screen.getByText("Press the combination for the new hold shortcut"),
    ).toBeTruthy();
    expect(callsOf("setProfileValue")).toEqual([]);

    await pressKeys("ControlLeft", "KeyE");

    const holds = storedHolds();
    expect(holds.slice(0, 2)).toEqual([DIRECT, POST]);
    expect(holds).toHaveLength(3);
    expect(holds[2].id).toMatch(/^hold_\d+$/);
    expect(holds[2]).toEqual({
      id: holds[2].id,
      name: "",
      shortcut: "ctrl+e",
      append_text: "",
      send_context: false,
      post_processes: false,
      prompt_id: "",
      send_collected_context: true,
    });
    expect(callsOf("resumeAllBindings")).toEqual([[]]);
  });

  test("Escape adds nothing", async () => {
    await renderGeneral();

    await press(screen.getByRole("button", { name: "Add Hold Shortcut" }));
    await pressKeys("Escape");

    expect(callsOf("setProfileValue")).toEqual([]);
  });
});

// A hold shortcut with an instruction shortcut's keys: during a recording
// that combination switches to the instruction (qa 2026-11-26_1810,
// "Regeln": allowed, the state tells them apart).
describe("Hold Shortcuts and instruction shortcuts", () => {
  test("a hold shortcut with an instruction shortcut's keys says so", async () => {
    await renderGeneral({
      defaults: {
        instruction_keys: [holdKey("instruction_shift", "ctrl+shift+space")],
      },
    });

    expect(visibleText(await rowOf("⌃⇧ Space held"))).toContain(
      ALSO_INSTRUCTION,
    );
    expect(visibleText(await rowOf("⌃ Space held"))).not.toContain(
      ALSO_INSTRUCTION,
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("nothing about being taken only while post-processing is on", async () => {
    await renderGeneral({ defaults: { post_process_mode: "never" } });

    const text = visibleText(holdCard());
    expect(text).not.toContain("Taken only while post-processing is on");
    expect(text).not.toContain("Post-processing is off");
  });
});

describe("Hold Shortcuts in a profile", () => {
  const WORK = "profile_1795300000001";
  const OWN = holdKey("hold_1795307930035", "ctrl+alt+h", {
    name: "Polieren",
  });
  const spec: SettingsSpec = {
    profiles: [
      {
        id: WORK,
        name: "Work",
        values: { hold_keys: [DIRECT, OWN] },
        ownEntries: { hold_keys: { own: [OWN.id], off: [POST.id] } },
      },
    ],
  };

  test("the profile's own and switched-off hold shortcuts are named", async () => {
    await renderGeneral(spec, { kind: "profile", id: WORK });

    const text = visibleText(holdCard());
    expect(text).toContain("Polieren own");
    expect(text).toContain("⌃⇧ Space held off");
    expect(screen.getByRole("button", { name: "Reset Polieren" })).toBeTruthy();
    expect(rawTextIn()).toEqual([]);
  });

  test("under the defaults, the deviating profile lists them by name", async () => {
    await renderGeneral(spec);

    expect(visibleText(holdCard())).toContain(
      "Work own: Polieren · off: ⌃⇧ Space held",
    );
    expect(rawTextIn()).toEqual([]);
  });
});

describe("Hold Shortcuts in German", () => {
  test("names, hints and buttons read in German", async () => {
    await switchTestLanguage("de");
    await renderGeneral();

    expect(rowNames("Haltetasten")).toEqual([
      "⌃ Leertaste gehalten",
      "⌃⇧ Leertaste gehalten",
    ]);
    await openRow("⌃ Leertaste gehalten", "Haltetasten");
    expect(
      (
        within(holdCard("Haltetasten")).getAllByLabelText(
          "Name",
        ) as HTMLInputElement[]
      ).map((field) => field.value),
    ).toEqual(["⌃ Leertaste gehalten"]);
    expect(visibleText(holdCard("Haltetasten"))).toContain(
      "Gedrückt halten nimmt auf, Loslassen beendet die Aufnahme.",
    );
    // The whole description, behind the info button next to the title.
    await press(
      within(holdCard("Haltetasten")).getByRole("button", {
        name: "Weitere Informationen Haltetasten",
        expanded: false,
      }),
    );
    const text = visibleText(holdCard("Haltetasten"));
    expect(text).toContain(
      "Gedrückt halten nimmt auf. Das Loslassen beendet die Aufnahme so",
    );
    expect(text).not.toContain("Nur belegt, solange die Nachbearbeitung");
    // The box "Post-process" (sidecar qa 2026-12-06_0545), in German.
    expect(text).toContain(
      "Mit „Nachbearbeiten“ wird ein Diktat, das so endet, nachbearbeitet",
    );
    expect(
      within(holdCard("Haltetasten")).getByRole("checkbox", {
        name: "Nachbearbeiten",
      }),
    ).toBeTruthy();
    expect(
      screen.getByRole("button", { name: "Haltetaste hinzufügen" }),
    ).toBeTruthy();
    expect(rawTextIn()).toEqual([]);
  });
});

// DanyWhere: compact rows (sidecar qa
// 2026-12-02_2350_einstellungen-struktur-vorschlaege, V2): a hold shortcut is
// one row until it is opened; what a short tap does waits behind the row's
// info icon, and the card says one sentence with the rest behind an info
// button next to its title.
describe("Hold Shortcuts as compact rows", () => {
  const toggle = (name: string, expanded = false) =>
    within(holdCard()).getByRole("button", { name, expanded });

  test("each hold shortcut is one row; its hint shows only when it is opened", async () => {
    await renderGeneral({
      defaults: { start_keys: [START], hold_keys: [DIRECT, POST] },
    });

    expect(within(holdCard()).queryAllByLabelText("Name").length).toBe(0);
    expect(visibleText(holdCard())).not.toContain(HOLD_ONLY);
    expect(toggle("⌃ Space held")).toBeTruthy();

    await press(toggle("⌃⇧ Space held"));

    expect(visibleText(holdCard())).toContain(HOLD_ONLY);
    expect(nameFields().map((field) => field.value)).toEqual(["⌃⇧ Space held"]);
  });

  test("one sentence; the info button next to the title shows the whole description", async () => {
    await renderGeneral();
    const SUMMARY = "Hold to record; releasing ends the recording.";
    const MORE = "whether earlier dictations go along as context";

    expect(visibleText(holdCard())).toContain(SUMMARY);
    expect(visibleText(holdCard())).not.toContain(MORE);

    const heading = screen.getByRole("heading", { name: "Hold Shortcuts" });
    await press(
      within(heading.parentElement as HTMLElement).getByRole("button", {
        name: "More information Hold Shortcuts",
        expanded: false,
      }),
    );

    expect(visibleText(holdCard())).toContain(MORE);
    expect(rawTextIn()).toEqual([]);
  });
});
