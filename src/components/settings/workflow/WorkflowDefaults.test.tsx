// DanyWhere: the field of the workflow's defaults on the page "Workflow"
// (W11): six tabs, what differs from the factory first and the rest on a
// click or all at once, "Change" and "From the Factory" writing the same
// values the other pages write (`set_profile_value`) or, for the
// workflow's own defaults and its hold time, through `edit_workflow`; grey
// values say why, the keyboard reaches everything, and opening it writes
// nothing.
import { describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import type { WorkflowDefaultsView, WorkflowEditing } from "@/bindings";
import { useUnsavedInputNote } from "@/hooks/useUnsavedInputNote";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { settingsWith } from "@/test/fixtures";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { setLaptop } from "@/test/laptop";
import { setOsType } from "@/test/tauri-mock";
import { acceptValueWrites, press, renderPage } from "@/test/render";
import { switchTestLanguage } from "@/test/i18n";
import { rawTextIn, visibleText } from "@/test/visible";
import { useSettingsStore } from "@/stores/settingsStore";
import type { WorkflowEdit } from "./workflowEdits";
import { WorkflowDefaults } from "./WorkflowDefaults";

setDefaultTimeout(30_000);

const WORK = "profile_1795300000001";

const FACTORY: WorkflowDefaultsView = {
  earlier_dictations: false,
  pieces: {
    text: { along: true, after: "disabled" },
    context: { along: true, after: "kept" },
  },
};

const editingWith = (
  defaults: WorkflowDefaultsView = FACTORY,
  hold_ms = 500,
): WorkflowEditing => ({
  editable: true,
  runs: true,
  changed: false,
  hold_ms,
  own_entries: 0,
  others_unheard: null,
  circles: [0],
  circle_names: [],
  keys_at: [],
  exits: [],
  defaults,
  factory: FACTORY,
  parameters: [],
});

const edits: WorkflowEdit[] = [];

const show = async ({
  defaults = {},
  profile,
  editing = editingWith(),
  scope = DEFAULTS_SCOPE,
  os = "macos",
  makes = true,
}: {
  defaults?: Record<string, unknown>;
  profile?: Record<string, unknown>;
  editing?: WorkflowEditing;
  scope?: Scope;
  os?: "macos" | "windows" | "linux";
  /** Whether the page makes the changes, or refuses them. */
  makes?: boolean;
} = {}) => {
  cleanup();
  edits.length = 0;
  setOsType(os);
  const settings = settingsWith({
    defaults,
    profiles: [
      {
        id: WORK,
        name: "Work",
        values: profile,
        own: Object.keys(profile ?? {}),
      },
    ],
    app: { hold_threshold_ms: 500 },
  });
  await renderPage(
    <WorkflowDefaults
      scope={scope}
      editing={editing}
      os={os}
      onEdit={async (edit) => {
        edits.push(edit);
        return makes;
      }}
    />,
    { settings, scope },
  );
  // The factory's values: the defaults as the fixtures ship them.
  await act(async () => {
    useSettingsStore.setState({
      defaultSettings: settingsWith({ app: { hold_threshold_ms: 500 } }),
    });
  });
};

const field = () => screen.getByTestId("workflow-defaults");
const tab = (name: RegExp) => within(field()).getByRole("tab", { name });
const panel = () => within(field()).getByRole("tabpanel");

describe("the field of the workflow's defaults", () => {
  test("six tabs in the pattern's order, the first chosen", async () => {
    await show();
    const tabs = within(field()).getAllByRole("tab");
    expect(tabs.map((t) => t.textContent)).toEqual([
      "Recording",
      "Recognize",
      "Post-Process",
      "Insert",
      "Pieces",
      "Time",
    ]);
    expect(tabs[0].getAttribute("aria-selected")).toBe("true");
    expect(rawTextIn(field())).toEqual([]);
  });

  test("with nothing changed, a tab says so and keeps its values behind a click", async () => {
    await show();
    expect(visibleText(panel())).toContain(
      "Nothing. Everything is as it comes from the factory.",
    );
    expect(visibleText(panel())).not.toContain("Microphone");
    await press(
      within(panel()).getByRole("button", {
        name: /Show the other \d+ values/,
      }),
    );
    expect(visibleText(panel())).toContain("Audio Feedback");
    await press(
      within(panel()).getByRole("button", { name: /Hide the \d+ values/ }),
    );
    expect(visibleText(panel())).not.toContain("Audio Feedback");
  });

  test("a value that differs stands first, with the factory's beside it, and goes back", async () => {
    await show({ defaults: { audio_feedback: true } });
    expect(tab(/Recording, 1 different/).textContent).toBe("Recording (1)");
    const text = visibleText(panel());
    expect(text).toContain("Different from the factory (1)");
    expect(text).toContain("Audio Feedback");
    expect(text).toContain("from the factory: off");
    await press(
      within(panel()).getByRole("button", {
        name: "Audio Feedback: from the factory",
      }),
    );
    const writes = callsOf("setProfileValue");
    expect(writes.length).toBe(1);
    expect(writes[0]).toEqual([DEFAULTS_SCOPE, "audio_feedback", false]);
  });

  test("Change opens the value's control and writes what is chosen", async () => {
    await show();
    await press(
      within(panel()).getByRole("button", { name: /Show the other/ }),
    );
    await press(
      within(panel()).getByRole("button", { name: "Change Audio Feedback" }),
    );
    await press(
      within(panel()).getByRole("checkbox", { name: "Audio Feedback" }),
    );
    const writes = callsOf("setProfileValue");
    expect(writes.length).toBe(1);
    expect(writes[0]).toEqual([DEFAULTS_SCOPE, "audio_feedback", true]);
  });

  test("a click beside a switch, on its line, writes nothing", async () => {
    await show();
    await press(
      within(panel()).getByRole("button", { name: /Show the other/ }),
    );
    await press(
      within(panel()).getByRole("button", { name: "Change Audio Feedback" }),
    );
    // What fills the line: the row's own child that holds the switch.
    const line = within(panel()).getByTestId(
      "defaults-row-audio_feedback",
    ).lastElementChild!;
    const box = within(panel()).getByRole("checkbox", {
      name: "Audio Feedback",
    });
    expect(line.contains(box)).toBe(true);
    await press(line);
    expect(callsOf("setProfileValue").length).toBe(0);
    await press(box.nextElementSibling!);
    expect(callsOf("setProfileValue")).toEqual([
      [DEFAULTS_SCOPE, "audio_feedback", true],
    ]);
  });

  test("a choice is opened by its name and writes the value chosen", async () => {
    await show();
    await press(tab(/^Insert/));
    await press(
      within(panel()).getByRole("button", { name: /Show the other/ }),
    );
    await press(
      within(panel()).getByRole("button", { name: "Change Paste Method" }),
    );
    await press(
      within(panel()).getByRole("combobox", { name: "Paste Method" }),
    );
    await press(screen.getByRole("option", { name: "None" }));
    const writes = callsOf("setProfileValue");
    expect(writes.length).toBe(1);
    expect(writes[0]).toEqual([DEFAULTS_SCOPE, "paste_method", "none"]);
  });

  test("a number is written as stored, the volume in hundredths", async () => {
    await show({
      defaults: { audio_feedback: true, audio_feedback_volume: 0.5 },
    });
    await press(
      within(panel()).getByRole("button", { name: /Show the other/ }),
    );
    await press(
      within(panel()).getByRole("button", { name: /^Change Volume/ }),
    );
    const input = within(panel()).getByRole("spinbutton", { name: /Volume/ });
    expect((input as HTMLInputElement).value).toBe("50");
    await act(async () => {
      fireEvent.change(input, { target: { value: "70" } });
      fireEvent.blur(input);
    });
    const writes = callsOf("setProfileValue");
    expect(writes[writes.length - 1]).toEqual([
      DEFAULTS_SCOPE,
      "audio_feedback_volume",
      0.7,
    ]);
  });

  test("a value typed is told as unsaved only while its field has the cursor", async () => {
    const Told = () => {
      useUnsavedInputNote();
      return null;
    };
    const told = () => callsOf("noteUnsavedInput").slice(-1)[0];
    for (const [defaults, on, change, typed] of [
      [
        { audio_feedback: true, audio_feedback_volume: 0.5 },
        /^Recording/,
        /^Change Volume/,
        "70",
      ],
      [
        {
          paste_method: "external_script",
          external_script_path: "/opt/a.sh",
        },
        /^Insert/,
        /^Change .*Script/,
        "/opt/b.sh",
      ],
      [
        {
          filler_word_removal_enabled: true,
          custom_filler_words: ["uh", "um"],
        },
        /^Recognize/,
        /^Change Own Filler Words/,
        "uh, er",
      ],
    ] as const) {
      await show({
        os: "linux",
        defaults: defaults as unknown as Record<string, unknown>,
      });
      render(<Told />);
      await press(
        within(field()).getByRole("radio", { name: "everything at once" }),
      );
      await press(tab(on));
      await press(within(panel()).getByRole("button", { name: change }));
      const input = panel().querySelector<HTMLInputElement>(
        "input[type=text], input[type=number]",
      )!;
      await act(async () => input.focus());
      await act(async () => {
        fireEvent.input(input, { target: { value: typed } });
      });
      expect(told()).toEqual([true, false]);
      await act(async () => input.blur());
      expect(told()).toEqual([false, false]);
    }
  });

  test("a value without effect is grey and says why", async () => {
    await show({ defaults: { overlay_style: "none" } });
    await press(
      within(panel()).getByRole("button", { name: /Show the other/ }),
    );
    const row = within(panel()).getByTestId("defaults-row-overlay_position");
    expect(row.getAttribute("aria-disabled")).toBe("true");
    expect(visibleText(row)).toContain(
      "Without an overlay (“None”) there is no position.",
    );
  });

  test("the switch shows every value of every tab at once", async () => {
    await show();
    await press(
      within(field()).getByRole("radio", { name: "everything at once" }),
    );
    expect(visibleText(panel())).toContain("Microphone");
    expect(
      within(panel()).queryAllByRole("button", { name: /Show the other/ })
        .length,
    ).toBe(0);
  });

  test("the keyboard moves between the tabs with the arrows, Home and End", async () => {
    await show();
    const first = tab(/^Recording/);
    act(() => first.focus());
    await act(async () => {
      fireEvent.keyDown(first, { key: "ArrowRight" });
    });
    expect(document.activeElement === tab(/^Recognize/)).toBe(true);
    expect(tab(/^Recognize/).getAttribute("aria-selected")).toBe("true");
    await act(async () => {
      fireEvent.keyDown(document.activeElement!, { key: "End" });
    });
    expect(document.activeElement === tab(/^Time/)).toBe(true);
    await act(async () => {
      fireEvent.keyDown(document.activeElement!, { key: "Home" });
    });
    expect(document.activeElement === tab(/^Recording/)).toBe(true);
    await act(async () => {
      fireEvent.keyDown(document.activeElement!, { key: "ArrowLeft" });
    });
    expect(document.activeElement === tab(/^Time/)).toBe(true);
  });

  test("a profile shows its own values against the factory and writes into itself", async () => {
    const scope: Scope = { kind: "profile", id: WORK };
    await show({ scope, profile: { paste_method: "none" } });
    await press(tab(/^Insert/));
    expect(visibleText(panel())).toContain("Different from the factory (1)");
    await press(
      within(panel()).getByRole("button", {
        name: /Paste Method: from the factory/,
      }),
    );
    expect(callsOf("setProfileValue")[0]).toEqual([
      scope,
      "paste_method",
      "ctrl_v",
    ]);
  });

  test("the pieces are the workflow's: they differ and go back through the workflow", async () => {
    await show({
      editing: editingWith({
        earlier_dictations: false,
        pieces: {
          text: { along: true, after: "removed" },
          context: { along: true, after: "kept" },
        },
      }),
    });
    await press(tab(/^Pieces/));
    expect(tab(/Pieces, 1 different/).textContent).toBe("Pieces (1)");
    expect(visibleText(panel())).toContain("Text pieces afterwards");
    await press(
      within(panel()).getByRole("button", {
        name: "Text pieces afterwards: from the factory",
      }),
    );
    expect(edits).toEqual([
      {
        op: "set_default_pieces",
        pieces: {
          text: { along: true, after: "disabled" },
          context: { along: true, after: "kept" },
        },
      },
    ]);
    expect(callsOf("setProfileValue").length).toBe(0);
  });

  test("earlier dictations and the hold time are the workflow's too", async () => {
    await show({ editing: editingWith(FACTORY, 700) });
    await press(tab(/^Time/));
    expect(visibleText(panel())).toContain("from the factory: 500 ms");
    await press(
      within(panel()).getByRole("button", {
        name: "Hold Threshold: from the factory",
      }),
    );
    await press(tab(/^Post-Process/));
    await press(
      within(panel()).getByRole("button", { name: /Show the other/ }),
    );
    await press(
      within(panel()).getByRole("button", { name: "Change Send Context" }),
    );
    await press(
      within(panel()).getByRole("checkbox", { name: "Send Context" }),
    );
    expect(edits).toEqual([
      { op: "set_hold_ms", ms: 500 },
      { op: "set_earlier_dictations", value: true },
    ]);
  });

  test("a number the page doesn't make is what is stored again", async () => {
    for (const makes of [true, false]) {
      await show({ editing: editingWith(FACTORY, 700), makes });
      await press(tab(/^Time/));
      await press(
        within(panel()).getByRole("button", { name: "Change Hold Threshold" }),
      );
      const input = within(panel()).getByRole("spinbutton", {
        name: "Hold Threshold",
      }) as HTMLInputElement;
      await act(async () => {
        input.focus();
        fireEvent.change(input, { target: { value: "900" } });
        // Enter and then a click elsewhere is one change.
        fireEvent.keyDown(input, { key: "Enter" });
      });
      await act(async () => input.blur());
      expect(edits).toEqual([{ op: "set_hold_ms", ms: 900 }]);
      expect(input.value).toBe(makes ? "900" : "700");
    }
  });

  test("the word lists are plural in the field", async () => {
    await show({ defaults: { custom_words: ["Sharplight"] } });
    await press(tab(/^Recognize/));
    expect(visibleText(panel())).toContain("Word Lists");
    await switchTestLanguage("de");
    // In a profile, whose additional words the hint is about.
    await show({
      scope: { kind: "profile", id: WORK },
      defaults: { custom_words: ["Sharplight"] },
    });
    await press(tab(/^Erkennen/));
    expect(visibleText(panel())).toContain("Wortlisten");
    await press(within(panel()).getByRole("button", { name: /übrigen/ }));
    expect(visibleText(panel())).toContain(
      "Wörter, die nur dieses Profil hinzufügt, vor den Wortlisten.",
    );
  });

  test("opening every tab writes nothing", async () => {
    await show();
    for (const name of [
      /^Recognize/,
      /^Post-Process/,
      /^Insert/,
      /^Pieces/,
      /^Time/,
    ])
      await press(tab(name));
    expect(callsOf("setProfileValue").length).toBe(0);
    expect(edits.length).toBe(0);
  });

  // A field only entered and left writes nothing, whatever the value
  // stored: one the field would round or hold to its limits stays as it is.
  for (const [what, stored] of [
    ["beyond its limits", 1.5],
    ["finer than the field shows", 0.1234567],
  ] as const)
    test(`a number ${what}, entered and left, writes nothing`, async () => {
      await show({
        defaults: { audio_feedback: true, audio_feedback_volume: stored },
      });
      await press(
        within(field()).getByRole("radio", { name: "everything at once" }),
      );
      await press(
        within(panel()).getByRole("button", { name: /^Change Volume/ }),
      );
      const input = within(panel()).getByRole("spinbutton", {
        name: /Volume/,
      });
      await act(async () => {
        fireEvent.focus(input);
        fireEvent.blur(input);
        fireEvent.keyDown(input, { key: "Enter" });
      });
      expect(callsOf("setProfileValue").length).toBe(0);
      expect(edits.length).toBe(0);
    });

  test("an empty text, entered and left, writes nothing", async () => {
    await show({
      os: "linux",
      defaults: { paste_method: "external_script", external_script_path: "" },
    });
    await press(
      within(field()).getByRole("radio", { name: "everything at once" }),
    );
    await press(tab(/^Insert/));
    await press(
      within(panel()).getByRole("button", { name: /^Change .*Script/ }),
    );
    const input = within(panel()).getByRole("textbox", { name: /Script/ });
    await act(async () => {
      fireEvent.focus(input);
      fireEvent.blur(input);
    });
    expect(callsOf("setProfileValue").length).toBe(0);
    expect(edits.length).toBe(0);
  });

  test("a text changed and left is written, emptied as none", async () => {
    await show({
      os: "linux",
      defaults: {
        paste_method: "external_script",
        external_script_path: "/opt/paste.sh",
      },
    });
    await press(
      within(field()).getByRole("radio", { name: "everything at once" }),
    );
    await press(tab(/^Insert/));
    await press(
      within(panel()).getByRole("button", { name: /^Change .*Script/ }),
    );
    const input = within(panel()).getByRole("textbox", { name: /Script/ });
    await act(async () => {
      fireEvent.change(input, { target: { value: "" } });
      fireEvent.blur(input);
    });
    const writes = callsOf("setProfileValue");
    expect(writes[writes.length - 1]).toEqual([
      DEFAULTS_SCOPE,
      "external_script_path",
      null,
    ]);
  });

  test("the own filler words are typed in the field, comma by comma", async () => {
    await show({ defaults: { filler_word_removal_enabled: true } });
    await press(
      within(field()).getByRole("radio", { name: "everything at once" }),
    );
    await press(tab(/^Recognize/));
    await press(
      within(panel()).getByRole("button", { name: "Change Own Filler Words" }),
    );
    const input = within(panel()).getByRole("textbox", {
      name: /Filler Words/,
    });
    await act(async () => {
      fireEvent.change(input, { target: { value: "uh,  um , ,hmm" } });
      fireEvent.blur(input);
    });
    const writes = callsOf("setProfileValue");
    expect(writes[writes.length - 1]).toEqual([
      DEFAULTS_SCOPE,
      "custom_filler_words",
      ["uh", "um", "hmm"],
    ]);
  });

  test("own filler words emptied are none, and the factory's are the built-in ones", async () => {
    await show({
      defaults: {
        filler_word_removal_enabled: true,
        custom_filler_words: ["uh", "um"],
      },
    });
    await press(tab(/^Recognize/));
    const row = within(panel()).getByTestId("defaults-row-custom_filler_words");
    await press(
      within(row).getByRole("button", { name: "Change Own Filler Words" }),
    );
    const input = within(row).getByRole("textbox", { name: /Filler Words/ });
    expect((input as HTMLInputElement).value).toBe("uh, um");
    await act(async () => {
      fireEvent.focus(input);
      fireEvent.blur(input);
    });
    expect(callsOf("setProfileValue").length).toBe(0);
    await act(async () => {
      fireEvent.change(input, { target: { value: " " } });
      fireEvent.blur(input);
    });
    let writes = callsOf("setProfileValue");
    expect(writes[writes.length - 1]).toEqual([
      DEFAULTS_SCOPE,
      "custom_filler_words",
      [],
    ]);
    await press(
      within(row).getByRole("button", {
        name: /Filler Words: from the factory/,
      }),
    );
    writes = callsOf("setProfileValue");
    expect(writes[writes.length - 1]).toEqual([
      DEFAULTS_SCOPE,
      "custom_filler_words",
      null,
    ]);
  });

  test("the language detector's audio is set under Recognize", async () => {
    await show({ defaults: { selected_language: "auto" } });
    await press(
      within(field()).getByRole("radio", { name: "everything at once" }),
    );
    await press(tab(/^Recognize/));
    expect(
      within(panel()).getByTestId(
        "defaults-row-language_detection_window_secs",
      ),
    ).toBeTruthy();
  });

  test("an AirPods value only on macOS, the typing tool only on Linux", async () => {
    await show({ os: "linux" });
    await press(
      within(field()).getByRole("radio", { name: "everything at once" }),
    );
    expect(visibleText(panel())).not.toContain("AirPods");
    await press(tab(/^Insert/));
    expect(visibleText(panel())).toContain("Typing Tool");
  });

  // For these two, nothing stored and "Default" are both the system's
  // default device; the closed lid's microphone has its own tests below.
  for (const [deviceField, label, command] of [
    ["selected_microphone", "Microphone", "getAvailableMicrophones"],
    ["selected_output_device", "Output Device", "getAvailableOutputDevices"],
  ] as const) {
    test(`${deviceField}: stored "Default" and "default" match factory null`, async () => {
      for (const stored of ["Default", "default"]) {
        await show({ defaults: { [deviceField]: stored } });
        expect(tab(/^Recording/).textContent).toBe("Recording");
        const text = visibleText(panel());
        expect(text).toContain(
          "Nothing. Everything is as it comes from the factory.",
        );
        expect(text).not.toContain("from the factory:");
      }
    });

    test(`${deviceField}: offers System default once and writes null when chosen`, async () => {
      for (const stored of [null, "Default", "default"]) {
        mockCommand(command, async () => ({
          status: "ok",
          data: [
            { index: "default", name: "Default", is_default: true },
            { index: "usb", name: "USB Device", is_default: false },
          ],
        }));
        await show({ defaults: { [deviceField]: stored } });
        await press(
          within(field()).getByRole("radio", { name: "everything at once" }),
        );
        const row = within(panel()).getByTestId(`defaults-row-${deviceField}`);
        await press(
          within(row).getByRole("button", { name: `Change ${label}` }),
        );
        await press(within(row).getByRole("combobox", { name: label }));
        const options = screen
          .getAllByRole("option")
          .map((option) => option.textContent);
        expect(options).toEqual(["System default", "USB Device"]);
        await press(screen.getByRole("option", { name: "System default" }));
        const writes = callsOf("setProfileValue");
        expect(writes[writes.length - 1]).toEqual([
          DEFAULTS_SCOPE,
          deviceField,
          null,
        ]);
      }
    });
  }

  // The closed lid's microphone: nothing stored is the microphone used
  // otherwise (the recorder doesn't ask about the lid then), "Default" the
  // system's default device while the lid is closed.
  const clamshellRow = () =>
    within(panel()).getByTestId("defaults-row-clamshell_microphone");
  const microphones = () => {
    setLaptop(true);
    mockCommand("getAvailableMicrophones", async () => ({
      status: "ok",
      data: [
        { index: "default", name: "Default", is_default: true },
        { index: "usb", name: "USB Device", is_default: false },
      ],
    }));
  };
  const everything = () =>
    press(within(field()).getByRole("radio", { name: "everything at once" }));
  const openClamshell = async () => {
    await press(
      within(clamshellRow()).getByRole("button", {
        name: "Change Clamshell Microphone",
      }),
    );
    await press(
      within(clamshellRow()).getByRole("combobox", {
        name: "Clamshell Microphone",
      }),
    );
  };
  const offered = () =>
    screen.getAllByRole("option").map((option) => option.textContent);
  const chosen = () =>
    within(clamshellRow()).getByRole("combobox", {
      name: "Clamshell Microphone",
    }).textContent;

  for (const [scopeName, scope] of [
    ["the defaults", DEFAULTS_SCOPE],
    ["a profile", { kind: "profile", id: WORK }],
  ] as const) {
    test(`clamshell_microphone in ${scopeName}: "Same as usual" and "System default" are two choices, each shown after a reload`, async () => {
      microphones();
      await show({ scope, profile: { clamshell_microphone: null } });
      acceptValueWrites(useSettingsStore.getState().settings!);
      await everything();
      await openClamshell();
      expect(offered()).toEqual([
        "Same as usual",
        "System default",
        "USB Device",
      ]);
      expect(callsOf("setProfileValue")).toEqual([]);

      for (const [choice, stored] of [
        ["System default", "Default"],
        ["USB Device", "USB Device"],
        ["Same as usual", null],
      ] as const) {
        await press(screen.getByRole("option", { name: choice }));
        const writes = callsOf("setProfileValue");
        expect(writes[writes.length - 1]).toEqual([
          scope,
          "clamshell_microphone",
          stored,
        ]);
        // The page opened anew over what the backend holds now.
        const settings = useSettingsStore.getState().settings!;
        cleanup();
        await renderPage(
          <WorkflowDefaults
            scope={scope}
            editing={editingWith()}
            os="macos"
            onEdit={async () => true}
          />,
          { settings, scope },
        );
        await act(async () => {
          useSettingsStore.setState({
            defaultSettings: settingsWith({
              app: { hold_threshold_ms: 500 },
            }),
          });
        });
        acceptValueWrites(settings);
        await everything();
        await openClamshell();
        expect(chosen()).toContain(choice);
      }
    });
  }

  for (const stored of ["Default", "default"]) {
    test(`clamshell_microphone: a stored "${stored}" is the system default and differs from the factory`, async () => {
      microphones();
      await show({ defaults: { clamshell_microphone: stored } });
      expect(tab(/^Recording/).textContent).toContain("1");
      const row = clamshellRow();
      expect(visibleText(row)).toContain("System default");
      expect(visibleText(row)).toContain("from the factory: Same as usual");
      await openClamshell();
      expect(chosen()).toContain("System default");
      expect(offered()).toEqual([
        "Same as usual",
        "System default",
        "USB Device",
      ]);
      expect(callsOf("setProfileValue")).toEqual([]);
      await press(
        within(row).getByRole("button", {
          name: "Clamshell Microphone: from the factory",
        }),
      );
      expect(callsOf("setProfileValue")).toEqual([
        [DEFAULTS_SCOPE, "clamshell_microphone", null],
      ]);
    });
  }

  test("clamshell_microphone: one no longer connected stays the choice, beside the two", async () => {
    microphones();
    await show({ defaults: { clamshell_microphone: "Desk Microphone" } });
    expect(tab(/^Recording/).textContent).toContain("1");
    await openClamshell();
    expect(chosen()).toContain("Desk Microphone");
    expect(offered()).toEqual([
      "Desk Microphone",
      "Same as usual",
      "System default",
      "USB Device",
    ]);
    expect(callsOf("setProfileValue")).toEqual([]);
  });

  test('clamshell_microphone: nothing stored is "Same as usual", as from the factory', async () => {
    setLaptop(true);
    await show({ defaults: { clamshell_microphone: null } });
    expect(tab(/^Recording/).textContent).toBe("Recording");
    await everything();
    expect(visibleText(clamshellRow())).toContain("Same as usual");
    expect(visibleText(clamshellRow())).not.toContain("System default");
    expect(callsOf("setProfileValue")).toEqual([]);
  });
});

describe("clamshell microphone visibility", () => {
  test("hidden on Windows, Linux, and a desktop Mac; asks is_laptop only on macOS", async () => {
    for (const os of ["windows", "linux"] as const) {
      setLaptop(true);
      await show({ os });
      await press(
        within(field()).getByRole("radio", { name: "everything at once" }),
      );
      expect(
        within(panel()).queryByTestId("defaults-row-clamshell_microphone") ===
          null,
      ).toBe(true);
      expect(callsOf("isLaptop").length).toBe(0);
    }

    setLaptop(false);
    await show({ os: "macos" });
    await press(
      within(field()).getByRole("radio", { name: "everything at once" }),
    );
    expect(callsOf("isLaptop").length).toBe(1);
    expect(
      within(panel()).queryByTestId("defaults-row-clamshell_microphone") ===
        null,
    ).toBe(true);
  });

  test("hidden on macOS until is_laptop answers, then shown when true", async () => {
    let answer!: (result: ReturnType<typeof ok<boolean>>) => void;
    mockCommand(
      "isLaptop",
      () =>
        new Promise((resolve) => {
          answer = resolve;
        }),
    );
    await show({ os: "macos" });
    await press(
      within(field()).getByRole("radio", { name: "everything at once" }),
    );
    expect(
      within(panel()).queryByTestId("defaults-row-clamshell_microphone") ===
        null,
    ).toBe(true);

    await act(async () => {
      answer(ok(true));
    });
    expect(
      within(panel()).queryByTestId("defaults-row-clamshell_microphone") !==
        null,
    ).toBe(true);
  });

  test("stays hidden on macOS when is_laptop fails", async () => {
    mockCommand("isLaptop", async () => err("pmset failed"));
    await show({ os: "macos" });
    await press(
      within(field()).getByRole("radio", { name: "everything at once" }),
    );
    expect(
      within(panel()).queryByTestId("defaults-row-clamshell_microphone") ===
        null,
    ).toBe(true);
  });

  test("a stored clamshell microphone stays untouched and uncounted off a laptop Mac", async () => {
    for (const os of ["windows", "linux", "macos"] as const) {
      for (const scope of [
        DEFAULTS_SCOPE,
        { kind: "profile", id: WORK } as const,
      ]) {
        setLaptop(false);
        const stored = { clamshell_microphone: "Desk Mic" };
        await show({
          os,
          scope,
          defaults: scope.kind === "defaults" ? stored : {},
          profile: scope.kind === "profile" ? stored : undefined,
        });
        expect(tab(/^Recording/).textContent).toBe("Recording");
        const text = visibleText(panel());
        expect(text).toContain(", 0 different from the factory");
        expect(text).toContain(
          "Nothing. Everything is as it comes from the factory.",
        );
        await press(
          within(field()).getByRole("radio", { name: "everything at once" }),
        );
        expect(
          within(panel()).queryByTestId("defaults-row-clamshell_microphone") ===
            null,
        ).toBe(true);
        expect(callsOf("setProfileValue")).toEqual([]);
        const current = useSettingsStore.getState().settings;
        const held =
          scope.kind === "defaults"
            ? current?.default_values?.clamshell_microphone
            : current?.profiles?.find((p) => p.id === WORK)?.values
                ?.clamshell_microphone;
        expect(held).toBe("Desk Mic");
      }
    }

    setLaptop(true);
    await show({
      os: "macos",
      scope: { kind: "profile", id: WORK },
      profile: { clamshell_microphone: "Desk Mic" },
    });
    expect(tab(/Recording, 1 different/).textContent).toBe("Recording (1)");
    const row = within(panel()).getByTestId(
      "defaults-row-clamshell_microphone",
    );
    expect(visibleText(row)).toContain("Desk Mic");
  });
});
