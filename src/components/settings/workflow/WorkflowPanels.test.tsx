// DanyWhere: what the buttons above the diagram of the page "Workflow" open
// (`WorkflowBar`, `WorkflowPanel`): every change made there is looked for in
// what is stored, a text typed there is stored by every way out, and the
// buttons do their work where the diagram can't be drawn. The templates and
// the starting picture are in `WorkflowEditor.test.tsx`, the previous state
// in `PreviousState.test.tsx`.
import {
  beforeEach,
  describe,
  expect,
  setDefaultTimeout,
  test,
} from "bun:test";
import {
  act,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { WorkflowView } from "@/bindings";
import { fieldSaved } from "@/lib/fieldSaves";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { openLocation } from "@/stores/navigationRequestStore";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { acceptValueWrites, press, renderPage } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { asWindow } from "@/test/windows";
import { rawTextIn } from "@/test/visible";
import { editingOfView } from "@/test/workflowEditing";
import {
  inPanel,
  openPanel,
  panelButton,
  panelOpen,
  pressEscape,
} from "@/test/workflowPanels";
import { switchTestLanguage } from "@/test/i18n";
import { useSettingJump } from "../profiles/scope/settingJumpStore";
import { WorkflowSettings } from "./WorkflowSettings";
import stored from "./testdata/views.json";

setDefaultTimeout(30_000);

const WORK = "profile_1795300000001";
const settings = settingsWith({
  defaults: { post_process_mode: "with_instruction_key" },
  profiles: [{ id: WORK, name: "Work" }],
});
const viewOf = (name: string): WorkflowView =>
  structuredClone((stored as unknown as Record<string, WorkflowView>)[name]);

let view: WorkflowView;
beforeEach(() => {
  asWindow("settings");
  view = viewOf("factory-macos");
});

const show = async (scope: Scope = DEFAULTS_SCOPE, drawn = true) => {
  mockCommand("getWorkflowView", async () => ok(structuredClone(view)));
  const editing = editingOfView(drawn ? view : viewOf("factory-macos"));
  mockCommand("getWorkflowEditing", async () => editing);
  mockCommand("editWorkflow", async () =>
    ok({ told: { kind: "changed" as const }, undo: null }),
  );
  acceptValueWrites(settings);
  await renderPage(<WorkflowSettings />, { settings, scope });
  if (drawn)
    await screen.findByTestId("workflow-picture", {}, { timeout: 10_000 });
  await waitFor(() => expect(panelButton("defaults") !== undefined).toBe(true));
};

const edits = () => callsOf("editWorkflow").map(([, edit]) => edit as unknown);
const message = () => screen.getByTestId("workflow-message").textContent;

/** Opens the row of `field` in the tab named `tab` of the defaults. */
const openRow = async (tab: string, field: string) => {
  await press(inPanel().getByRole("tab", { name: new RegExp(`^${tab}`) }));
  const row = () => screen.queryByTestId(`defaults-row-${field}`);
  if (!row())
    await press(
      within(inPanel().getByRole("tabpanel")).getByRole("button", {
        name: /^Show the other/,
      }),
    );
  await press(within(row()!).getByRole("button", { name: /^Change/ }));
  return within(row()!);
};
const type = (input: HTMLElement, value: string) =>
  act(async () => {
    input.focus();
    fireEvent.change(input, { target: { value } });
  });

describe("the buttons above the diagram", () => {
  test("stand in one row in the order of Tab, before the diagram", async () => {
    await show();
    const row = document.querySelector("[data-workflow-bar]")!;
    const buttons = [...row.querySelectorAll("button")];
    expect(buttons.map((button) => button.textContent)).toEqual([
      "Undo",
      "Template …",
      "Defaults …",
      "Post-Process: On Request …",
      "Find",
      "Compact View",
    ]);
    // Their order in the document is the one Tab takes.
    expect(buttons.some((button) => button.tabIndex !== 0)).toBe(false);
    expect(
      (row.compareDocumentPosition(screen.getByTestId("workflow-picture")) &
        Node.DOCUMENT_POSITION_FOLLOWING) !==
        0,
    ).toBe(true);
    expect(rawTextIn()).toEqual([]);
  });

  test("open and change what they do where the diagram can't be drawn", async () => {
    // A step the drawer can't read.
    view.diagram.transitions[0].steps = null as never;
    await show(DEFAULTS_SCOPE, false);
    await screen.findByText("The diagram couldn't be drawn.");
    expect(screen.queryByTestId("workflow-picture") === null).toBe(true);
    // Nothing is there to click on.
    expect(screen.queryByText(/^Click a transition or/) === null).toBe(true);
    await openPanel("defaults");
    const row = await openRow("Time", "hold_ms");
    await type(row.getByRole("spinbutton"), "700");
    await pressEscape();
    expect(edits()).toEqual([{ op: "set_hold_ms", ms: 700 }]);
    expect(message()).toBe("Saved.");

    mockCommand("applyWorkflowTemplate", async () => ok({}));
    await openPanel("template");
    await press(inPanel().getByRole("button", { name: /^One key to tap and/ }));
    await press(inPanel().getByRole("button", { name: "Use Template" }));
    expect(callsOf("applyWorkflowTemplate")).toEqual([
      [DEFAULTS_SCOPE, "separate_keys"],
    ]);
    await openPanel("postProcess");
    await press(inPanel().getByRole("button", { name: "Never" }));
    expect(callsOf("setProfileValue")).toEqual([
      [DEFAULTS_SCOPE, "post_process_mode", "never"],
    ]);
  });

  test("the focus goes into what opens and back to its button", async () => {
    await show();
    const button = panelButton("template");
    await act(async () => button.focus());
    await press(button);
    await waitFor(() =>
      expect(
        document.activeElement!.closest('[aria-modal="true"]') !== null,
      ).toBe(true),
    );
    await pressEscape();
    expect(panelOpen()).toBe(false);
    expect(document.activeElement === button).toBe(true);
  });

  test("Escape closes what they opened, and only then the field at the box", async () => {
    await show();
    await press(screen.getByText("As a List"));
    await press(screen.getAllByRole("button", { name: /^Change “/ })[0]);
    expect(screen.queryByTestId("workflow-field") === null).toBe(false);
    await openPanel("postProcess");
    await pressEscape();
    expect(panelOpen()).toBe(false);
    expect(screen.queryByTestId("workflow-field") === null).toBe(false);
    await pressEscape();
    expect(screen.queryByTestId("workflow-field") === null).toBe(true);
  });
});

describe("a jump from the page Profile to a value of its own", () => {
  const PROFILE: Scope = { kind: "profile", id: WORK };
  const jumpTo = (field: string) =>
    act(async () =>
      useSettingJump.getState().request({ profileId: WORK, field }),
    );
  beforeEach(() => useSettingJump.setState({ jump: null }));

  test("opens when a dictation is post-processed", async () => {
    await jumpTo("post_process_mode");
    await show(PROFILE);
    expect(panelOpen()).toBe(true);
    expect(inPanel().queryByRole("button", { name: "Always" }) === null).toBe(
      false,
    );
  });

  for (const [field, tab] of [
    ["audio_feedback", "Recording"],
    // These two have their own page elsewhere, and one another name here.
    ["custom_words", "Recognize"],
    ["context_max_entries", "Post-Process"],
    ["paste_method", "Insert"],
  ])
    test(`opens the defaults at ${tab} for ${field}`, async () => {
      await jumpTo(field);
      await show(PROFILE);
      expect(panelOpen()).toBe(true);
      expect(
        inPanel()
          .getByRole("tab", { selected: true })
          .textContent?.startsWith(tab),
      ).toBe(true);
      // Closed, it stays so, and the button opens the first tab again.
      await pressEscape();
      expect(panelOpen()).toBe(false);
      await openPanel("defaults");
      expect(
        inPanel()
          .getByRole("tab", { selected: true })
          .textContent?.startsWith("Recording"),
      ).toBe(true);
    });

  test("goes to the value where the defaults are open already", async () => {
    await show(PROFILE);
    await openPanel("defaults");
    const tab = () =>
      inPanel().getByRole("tab", { selected: true }).textContent ?? "";
    const shows = (field: string) =>
      screen.queryByTestId(`defaults-row-${field}`) !== null;
    // Folded away on the tab that shows, as it is as from the factory.
    expect([tab().startsWith("Recording"), shows("vad_enabled")]).toEqual([
      true,
      false,
    ]);
    await jumpTo("vad_enabled");
    expect([tab().startsWith("Recording"), shows("vad_enabled")]).toEqual([
      true,
      true,
    ]);
    await jumpTo("paste_method");
    expect([tab().startsWith("Insert"), shows("paste_method")]).toEqual([
      true,
      true,
    ]);
    // Asked for again after one went elsewhere, it comes back.
    await openRow("Recording", "audio_feedback");
    await jumpTo("paste_method");
    expect([tab().startsWith("Insert"), shows("paste_method")]).toEqual([
      true,
      true,
    ]);
  });

  test("opens nothing for what stands in the diagram, or in another profile", async () => {
    await jumpTo("start_keys");
    await show(PROFILE);
    expect(panelOpen()).toBe(false);
    await act(async () =>
      useSettingJump
        .getState()
        .request({ profileId: "profile_other", field: "paste_method" }),
    );
    expect(panelOpen()).toBe(false);
  });
});

describe("when a dictation is post-processed", () => {
  for (const [scope, name] of [
    [DEFAULTS_SCOPE, "the defaults"],
    [{ kind: "profile", id: WORK } as const, "a profile"],
  ] as const)
    test(`is chosen behind its button, which then names the choice, in ${name}`, async () => {
      await show(scope);
      await openPanel("postProcess");
      await press(inPanel().getByRole("button", { name: "Always" }));
      expect(callsOf("setProfileValue")).toEqual([
        [scope, "post_process_mode", "always"],
      ]);
      await pressEscape();
      expect(panelButton("postProcess").textContent).toBe(
        "Post-Process: Always …",
      );
    });
});

test("the profiles that can have a choice of their own lie over its window", async () => {
  await show();
  await openPanel("postProcess");
  await press(
    inPanel().getByRole("button", { name: "Different value for a profile …" }),
  );
  // Inside it they would be cut off at its edge.
  expect(inPanel().getByRole("menu").style.position).toBe("fixed");
  await press(inPanel().getByRole("menuitem", { name: "Work" }));
  expect(callsOf("holdProfileValue")).toEqual([[WORK, "post_process_mode"]]);
});

describe("the workflow's defaults", () => {
  test("a value of each tab is changed there", async () => {
    await show();
    await openPanel("defaults");
    const sound = await openRow("Recording", "audio_feedback");
    await press(sound.getByRole("checkbox"));
    const chunks = await openRow("Recognize", "language_detection");
    await press(chunks.getByRole("combobox"));
    await press(screen.getAllByRole("option")[1]);
    const context = await openRow("Post-Process", "context_max_entries");
    const entries = context.getByRole("spinbutton");
    await type(entries, "7");
    await act(async () => entries.blur());
    const paste = await openRow("Insert", "paste_method");
    await press(paste.getByRole("combobox"));
    await press(screen.getByRole("option", { name: "None" }));
    expect(callsOf("setProfileValue").map(([, ...what]) => what)).toEqual([
      ["audio_feedback", true],
      ["language_detection", "always"],
      ["context_max_entries", 7],
      ["paste_method", "none"],
    ]);

    const pieces = await openRow("Pieces", "text_along");
    await press(pieces.getByRole("checkbox"));
    expect(edits()).toEqual([
      {
        op: "set_default_pieces",
        pieces: {
          text: { along: false, after: "disabled" },
          context: { along: true, after: "kept" },
        },
      },
    ]);
    // What came of it is said where it was made.
    expect(inPanel().getByTestId("workflow-message").textContent).toBe(
      "Saved.",
    );
    expect(screen.getAllByTestId("workflow-message").length).toBe(1);
  });

  const WAYS: [string, () => Promise<void>][] = [
    ["Escape", pressEscape],
    [
      "its cross",
      async () => {
        await press(inPanel().getByRole("button", { name: "Close" }));
      },
    ],
    [
      "a click beside it",
      async () => {
        await act(async () => {
          fireEvent.mouseDown(
            document.querySelector('[aria-modal="true"]')!.parentElement!,
          );
        });
      },
    ],
    [
      "another page asked for",
      async () => {
        await act(async () => {
          openLocation({ kind: "about" });
        });
      },
    ],
    [
      "a Quit",
      async () => {
        await act(async () => fieldSaved());
      },
    ],
  ];
  for (const [name, leave] of WAYS)
    test(`a number typed there is stored by ${name}`, async () => {
      await show();
      await openPanel("defaults");
      const row = await openRow("Time", "hold_ms");
      await type(row.getByRole("spinbutton"), "700");
      expect(edits()).toEqual([]);
      await leave();
      expect(edits()).toEqual([{ op: "set_hold_ms", ms: 700 }]);
      expect(panelOpen()).toBe(name === "a Quit");
    });

  test("one refused as it closes is said on the page", async () => {
    await show();
    mockCommand("editWorkflow", async () =>
      err("hold-time-out-of-range:50-3000"),
    );
    await openPanel("defaults");
    // The field holds itself to its limits, so the program says no here.
    const row = await openRow("Time", "hold_ms");
    await type(row.getByRole("spinbutton"), "700");
    await pressEscape();
    expect(panelOpen()).toBe(false);
    expect(message()).toBe("The hold time takes 50 to 3000 ms.");
  });
});

describe("what is about one box alone", () => {
  const openBox = async (event: RegExp) => {
    await press(screen.getByText("As a List"));
    await press(screen.getAllByRole("button", { name: event })[0]);
    return screen.getByTestId("workflow-box").textContent ?? "";
  };

  test("a grey box says in its field why, and the page only names the others", async () => {
    setOsType("windows");
    view = viewOf("windows-unregistered-f8");
    await show();
    const grey = "No key leads here at the moment, so nothing happens here.";
    expect(document.body.textContent).not.toContain("Grey and dashed");
    expect(await openBox(/^Change “press F8/)).toContain(grey);
    await press(screen.getByRole("button", { name: "Close" }));
    await press(screen.getByText("As a List"));
    expect(await openBox(/^Change “press Ctrl/)).not.toContain(grey);
  });

  test("an end no key ends on Linux says so in each of its boxes, and the page once", async () => {
    setOsType("linux");
    view = viewOf("factory-linux");
    const ends = view.diagram.transitions.filter(
      (one) => one.on === "press" && one.from !== 0 && one.exit !== null,
    );
    const exits = [...new Set(ends.map((one) => one.exit!))].slice(0, 2);
    expect(exits.length).toBe(2);
    view.hints = exits.map((exit) => ({
      code: "end-not-on-linux",
      error: false,
      exit,
      keys: "ctrl+f12",
      command: null,
    }));
    await show();
    const says = "On Linux Ctrl+F12 never ends the recording here";
    const said = () => document.body.textContent!.split(says).length - 1;
    expect(said()).toBe(1);
    await press(screen.getByText("As a List"));
    const changes = screen.getAllByRole("button", { name: /^Change “press/ });
    let boxes = 0;
    for (let at = 0; at < changes.length; at++) {
      const all = screen.getAllByRole("button", { name: /^Change “press/ });
      await press(all[at]);
      const box = screen.getByTestId("workflow-box").textContent ?? "";
      if (box.includes(says)) {
        boxes++;
        expect(box).toContain("Use the same key to start and to end.");
      }
      await press(screen.getByRole("button", { name: "Close" }));
      if (!screen.queryAllByRole("button", { name: /^Change “press/ }).length)
        await press(screen.getByText("As a List"));
    }
    expect(boxes >= 2).toBe(true);
  });

  test("a hint of the checks stands in its box's field too", async () => {
    const exit = view.diagram.transitions[0].exit!;
    view.hints = [
      {
        code: "unknown-prompt",
        error: false,
        exit,
        keys: "ctrl+space",
        command: null,
      },
    ];
    await show();
    expect(await openBox(/^Change “press ⌃ Space” in rest/)).toContain(
      "names a prompt that's no longer there",
    );
  });

  test("in its box's field too, a hint names the defaults on their page", async () => {
    view.hints = [
      {
        code: "instruction-as-dictation",
        error: false,
        exit: view.diagram.transitions[0].exit!,
        keys: "ctrl+space",
        command: null,
      },
    ];
    await show();
    const box = await openBox(/^Change “press ⌃ Space” in rest/);
    expect(box).toContain("but post-processing is off in the defaults");
    expect(box).not.toContain("this profile");
  });
});

test("in German, with no raw keys", async () => {
  await switchTestLanguage("de");
  await show();
  for (const panel of ["template", "defaults", "postProcess"] as const) {
    await openPanel(panel);
    expect(rawTextIn()).toEqual([]);
    await pressEscape();
  }
  expect(panelButton("postProcess").textContent).toBe(
    "Nachbearbeiten: Auf Wunsch …",
  );
  await switchTestLanguage("en");
});
