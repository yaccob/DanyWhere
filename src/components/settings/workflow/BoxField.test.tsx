// DanyWhere: what the field at a box of the page "Workflow" changes (W11):
// the steps as the picture draws them, one per line in their order, a step
// added, removed and moved, what a step holds of its own opened by a click
// on its line ("Deviate in", "Default"), and below "More" the steps that
// stand in no box and the pieces at the exit; each change goes for the whole
// end (`set_steps_of_end`, `set_pieces_of_end`), by mouse and by keyboard.
import { describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { useState } from "react";
import type { EditableExit } from "@/bindings";
import type { DrawAction, Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";
import type { OSType } from "@/lib/utils/keyboard";
import { fieldSaved } from "@/lib/fieldSaves";
import { useUnsavedInputNote } from "@/hooks/useUnsavedInputNote";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { settingsWith } from "@/test/fixtures";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { setLaptop } from "@/test/laptop";
import { useKeyLabelsStore } from "@/stores/keyLabelsStore";
import { setOsType } from "@/test/tauri-mock";
import { press, renderPage } from "@/test/render";
import { switchTestLanguage } from "@/test/i18n";
import { rawTextIn, visibleText } from "@/test/visible";
import { stepsOfBox } from "./sharedEnd";
import type { WorkflowEdit } from "./workflowEdits";
import { BoxField, type Opened } from "./BoxField";

setDefaultTimeout(30_000);

const END: EditableExit = {
  id: "x30",
  from: 4,
  on: "press",
  keys: "ctrl+space",
  ms: null,
  to: 0,
  steps: [
    { do: "stop_recording" },
    { do: "recognize" },
    { do: "history" },
    { do: "insert" },
    { do: "send_key", key: "enter" },
  ],
  pieces: null,
  end: "Ends(plain)",
  phase: "text",
  entry: { list: "end_keys", id: "plain" },
};

const PARAMETERS = [
  { name: "paste_method", actions: ["insert", "clipboard"] },
  { name: "selected_model", actions: ["recognize"] },
  { name: "done_sound", actions: ["insert", "clipboard"] },
];

const edits: WorkflowEdit[] = [];
/** Whether the page makes the changes, or refuses them. */
let makes = true;

const SETTINGS = settingsWith({ defaults: { paste_method: "ctrl_v" } });

const DRAWN: Drawn = {
  svg: "",
  width: 0,
  height: 0,
  circles: [],
  boxes: [],
  states: [],
  problems: [],
  heads: { line: "", dead: "" },
  lines: [],
};

/** The field at the box of `exit`, one of `sameEnd` exits of its end, or of
 * its end with `others` too; the picture draws `lines` in the box. */
const Field = ({
  exit,
  sameEnd = 1,
  others = Array.from({ length: sameEnd - 1 }, (_, i) => ({
    ...exit,
    id: `other${i}`,
  })),
  lines = [],
  parameters = PARAMETERS,
  os = "macos",
}: {
  exit: EditableExit;
  sameEnd?: number;
  others?: EditableExit[];
  lines?: (string | DrawAction)[];
  parameters?: typeof PARAMETERS;
  os?: OSType;
}) => {
  const [opened, setOpened] = useState<Opened>({
    steps: [],
    other: [],
    alone: null,
    more: false,
    commands: [],
  });
  const box: DrawnBox = {
    from: 4,
    event: "press ⌃ Space",
    text: "",
    steps: [],
    actions: lines.map((line) =>
      typeof line === "string" ? { does: line, with: [] } : line,
    ),
    caps: [],
    to: null,
    muted: false,
    k: 0,
    exits: [exit.id],
    on: "press",
    key: "ctrl+space",
    names: "ctrl+space",
    other: false,
    at: { x: 0, y: 0, width: 10, height: 10 },
  };
  return (
    <BoxField
      notesOf={() => []}
      box={box}
      editing={{
        editable: true,
        runs: true,
        changed: false,
        hold_ms: 400,
        own_entries: 0,
        circles: [0, 4],
        circle_names: [],
        keys_at: [],
        exits: [exit, ...others],
        defaults: {} as never,
        factory: {} as never,
        parameters,
      }}
      drawn={DRAWN}
      scope={DEFAULTS_SCOPE}
      os={os}
      onAdd={() => {}}
      onAddRelease={() => {}}
      onAdded={() => {}}
      onEdit={async (edit) => {
        edits.push(edit);
        return makes;
      }}
      picking={false}
      onPicking={() => {}}
      onTarget={() => {}}
      onCapturing={() => {}}
      onClose={() => {}}
      prompts={[]}
      opened={opened}
      onOpened={setOpened}
    />
  );
};

const show = async (
  exit: EditableExit = END,
  sameEnd = 1,
  settings = SETTINGS,
  lines: (string | DrawAction)[] = [],
) => {
  cleanup();
  edits.length = 0;
  makes = true;
  await renderPage(<Field exit={exit} sameEnd={sameEnd} lines={lines} />, {
    settings,
  });
};

const field = () => screen.getByTestId("workflow-box");
const stepItems = () =>
  within(screen.getByTestId("box-steps")).getAllByRole("listitem", {
    name: /^Action|^Aktion/,
  });
/** The line of the step that reads `name`, in the box's words. */
const step = (name: string) =>
  stepItems().find((item) =>
    (item.getAttribute("aria-label") ?? "").endsWith(`: ${name}`),
  )!;
/** Opens what the step holds of its own, by a click on its line. */
const openStep = async (name: string) => {
  await press(within(step(name)).getByRole("button", { expanded: false }));
  return step(name);
};
const openMore = () =>
  press(within(field()).getByRole("button", { name: "More" }));
const stepsOf = (edit: WorkflowEdit) =>
  edit.op === "set_steps_of_end"
    ? (edit.steps as { do: string }[]).map((s) => s.do)
    : null;

describe("the steps of a box", () => {
  test("as the picture draws them: its words, one per line, in its order; those always part of it can't be taken away", async () => {
    await show();
    expect(stepItems().map((s) => s.getAttribute("aria-label"))).toEqual([
      "Action 1: finish text recording",
      "Action 2: insert",
      "Action 3: enter",
    ]);
    // Recognizing and History stand in no box, and so under "More".
    expect(visibleText(field())).not.toContain("recognize");
    // What can't go has its × grey: the key pressed last needs the text in the
    // app.
    expect(
      stepItems().map((item) =>
        within(item)
          .getByRole("button", { name: /^Remove/ })
          .getAttribute("aria-disabled"),
      ),
    ).toEqual(["false", "true", "false"]);
    await openStep("finish text recording");
    expect(visibleText(stepItems()[0])).toContain("finish: Microphone off.");
    expect(rawTextIn(field())).toEqual([]);
  });

  test("the steps that stand in no box are under “More”, with all they hold", async () => {
    await show();
    await openMore();
    const unseen = screen.getByTestId("box-steps-unseen");
    expect(
      within(unseen)
        .getAllByRole("listitem")
        .map((item) => item.getAttribute("aria-label")),
    ).toEqual(["recognize", "into History"]);
    await press(within(unseen).getByRole("button", { name: /recognize/ }));
    expect(visibleText(unseen)).toContain("Speech becomes text.");
    await press(within(unseen).getByRole("combobox", { name: "Deviate in" }));
    await press(screen.getAllByRole("option")[0]);
    expect(
      Object.keys(
        (edits[0] as { steps: { values?: object }[] }).steps[1].values!,
      ),
    ).toEqual(["selected_model"]);
  });

  test("two steps that read alike both have their line, so either can go", async () => {
    await show({
      ...END,
      steps: [
        { do: "stop_recording" },
        { do: "insert" },
        { do: "type_text", text: " " },
        { do: "send_key", key: "enter" },
        { do: "type_text", text: " " },
      ],
    });
    expect(
      stepItems().map((s) => s.getAttribute("aria-label")?.split(": ")[1]),
    ).toEqual(["finish text recording", "insert", "space", "enter", "space"]);
  });

  test("what the box says beside its steps stands there too", async () => {
    await show(END, 1, SETTINGS, [
      "finish text recording",
      { does: "insert", with: ["without text pieces"] },
      "enter",
      "disable context",
    ]);
    const lines = within(screen.getByTestId("box-steps"))
      .getAllByRole("listitem")
      .map((item) => visibleText(item));
    expect(lines.length).toBe(4);
    // What an action is done with stands below it, without a bullet.
    expect(lines[1]).toMatch(/^• insert.*without text pieces/);
    expect(lines[1].match(/•/g)!.length).toBe(1);
    expect(lines[3]).toContain("disable context");
    await show({ ...END, steps: [], end: null }, 1, SETTINGS, []);
    expect(visibleText(field())).toContain("does nothing here yet");
  });

  test("a step removed goes for the whole end", async () => {
    await show();
    await press(
      within(field()).getByRole("button", { name: "Remove “enter”" }),
    );
    expect(edits.length).toBe(1);
    expect(edits[0].op).toBe("set_steps_of_end");
    expect(stepsOf(edits[0])).toEqual([
      "stop_recording",
      "recognize",
      "history",
      "insert",
    ]);
  });

  test("a step moves among those that deliver, never before the fixed ones", async () => {
    await show();
    await press(
      within(field()).getByRole("button", { name: "Move “enter” up" }),
    );
    expect(stepsOf(edits[0])).toEqual([
      "stop_recording",
      "recognize",
      "history",
      "send_key",
      "insert",
    ]);
    expect(
      within(field()).queryAllByRole("button", { name: "Move “insert” up" })
        .length,
    ).toBe(0);
  });

  test("a step added comes last", async () => {
    await show();
    await press(
      within(field()).getByRole("combobox", { name: "Add an action" }),
    );
    await press(screen.getByRole("option", { name: "append a text" }));
    // There once it is typed.
    expect(edits.length).toBe(0);
    const text = within(field()).getByRole("textbox", { name: "Text" });
    await act(async () => {
      fireEvent.change(text, { target: { value: "!" } });
      text.blur();
    });
    expect(stepsOf(edits[0])).toEqual([
      "stop_recording",
      "recognize",
      "history",
      "insert",
      "send_key",
      "type_text",
    ]);
  });

  test("the text goes to the clipboard once it isn't inserted any more", async () => {
    await show({
      ...END,
      steps: [{ do: "stop_recording" }, { do: "recognize" }, { do: "history" }],
    });
    await press(
      within(field()).getByRole("combobox", { name: "Add an action" }),
    );
    await press(screen.getByRole("option", { name: "to the clipboard" }));
    expect(stepsOf(edits[0])).toEqual([
      "stop_recording",
      "recognize",
      "history",
      "clipboard",
    ]);
  });

  test("a value that differs here is added from the defaults' and taken back", async () => {
    await show();
    const insert = await openStep("insert");
    await press(within(insert).getByRole("combobox", { name: "Deviate in" }));
    await press(screen.getByRole("option", { name: "Paste Method" }));
    expect(edits[0]).toEqual({
      op: "set_steps_of_end",
      exit: "x30",
      steps: [
        { do: "stop_recording" },
        { do: "recognize" },
        { do: "history" },
        { do: "insert", values: { paste_method: "ctrl_v" } },
        { do: "send_key", key: "enter" },
      ],
    });
  });

  test("a step's own value says the default beside it and goes back to it", async () => {
    const steps = structuredClone(END.steps) as Record<string, unknown>[];
    steps[3].values = { paste_method: "none" };
    await show({ ...END, steps: steps as unknown as EditableExit["steps"] });
    // Closed, the line says it as the picture does.
    expect(visibleText(step("insert"))).toContain('paste_method: "none"');
    const insert = await openStep("insert");
    expect(visibleText(insert)).toContain("Paste Method: None");
    expect(visibleText(insert)).toContain("Default: Clipboard");
    await press(
      within(insert).getByRole("button", {
        name: "Paste Method: back to the default",
      }),
    );
    expect(edits[0]).toEqual({
      op: "set_steps_of_end",
      exit: "x30",
      steps: END.steps,
    });
  });

  test("an exit without steps only leads on", async () => {
    await show({ ...END, steps: [], end: null, phase: "idle", entry: null });
    expect(visibleText(field())).toContain(
      "This key does nothing here yet; it only leads on. Give it an action with “+ Add an action”.",
    );
  });

  test("the pieces at the exit differ for the whole end and go back", async () => {
    await show(END, 3);
    await openMore();
    expect(visibleText(field())).toContain("As the defaults of the workflow.");
    await press(
      within(field()).getByRole("combobox", { name: "Text pieces afterwards" }),
    );
    await press(screen.getByRole("option", { name: "remove" }));
    expect(edits[0]).toEqual({
      op: "set_pieces_of_end",
      exit: "x30",
      pieces: { text: { after: "removed" } },
    });
    await show({ ...END, pieces: { text: { after: "removed" } } });
    await openMore();
    await press(
      within(field()).getByRole("combobox", { name: "Text pieces afterwards" }),
    );
    await press(
      screen.getByRole("option", { name: "as the workflow's defaults" }),
    );
    expect(edits[0]).toEqual({
      op: "set_pieces_of_end",
      exit: "x30",
      pieces: null,
    });
  });

  test("the keyboard reaches every step's buttons", async () => {
    await show();
    const remove = within(field()).getByRole("button", {
      name: "Remove “enter”",
    });
    act(() => remove.focus());
    expect(document.activeElement === remove).toBe(true);
    await act(async () => {
      fireEvent.keyDown(remove, { key: "Enter" });
      fireEvent.click(remove);
    });
    expect(edits.length).toBe(1);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await show();
    expect(visibleText(field())).toContain("Textaufnahme abschließen");
    await openStep("Textaufnahme abschließen");
    expect(visibleText(field())).toContain("beenden: Mikrofon aus.");
    expect(rawTextIn(field())).toEqual([]);
  });

  test("Deviate in offers clamshell_microphone only on a laptop Mac", async () => {
    const startExit: EditableExit = {
      ...END,
      steps: [{ do: "start_recording" }],
      end: null,
      phase: "idle",
      entry: null,
    };
    const recordingParams = [
      { name: "selected_microphone", actions: ["start_recording"] },
      { name: "clamshell_microphone", actions: ["start_recording"] },
    ];
    const openDeviate = async (
      os: "windows" | "linux" | "macos",
      laptop: boolean,
    ) => {
      cleanup();
      setOsType(os);
      setLaptop(laptop);
      await renderPage(
        <Field exit={startExit} parameters={recordingParams} os={os} />,
        { settings: SETTINGS },
      );
      await press(
        within(await openStep("start text recording")).getByRole("combobox", {
          name: "Deviate in",
        }),
      );
      return screen.getAllByRole("option").map((option) => option.textContent);
    };

    expect(await openDeviate("windows", true)).toEqual(["Microphone"]);
    expect(await openDeviate("linux", true)).toEqual(["Microphone"]);
    expect(await openDeviate("macos", false)).toEqual(["Microphone"]);
    expect(await openDeviate("macos", true)).toEqual([
      "Microphone",
      "Clamshell Microphone",
    ]);
  });
});

describe("an end other keys reach too", () => {
  const way = (
    keys: string,
    over: Partial<EditableExit> = {},
  ): EditableExit => ({
    ...END,
    id: `${keys} ${over.on} ${over.from}`,
    keys,
    ...over,
  });
  const OWN = way("f5");
  /** The field at the box of `exit`, whose end `others` reach too. */
  const showWith = async (others: EditableExit[], exit = OWN) => {
    cleanup();
    edits.length = 0;
    makes = true;
    await renderPage(<Field exit={exit} others={others} />, {
      settings: SETTINGS,
    });
  };
  const said = () => screen.queryByTestId("shared-end");
  const saysOf = async (others: EditableExit[], exit = OWN) => {
    await showWith(others, exit);
    return said()?.textContent ?? null;
  };
  const APPLIES =
    "the same actions, the same prompt. What you change in them applies there too.";
  /** What the choice of a step says below `name`. */
  const saysAt = async (label: string, name: string) => {
    await press(within(field()).getByRole("combobox", { name: label }));
    const option = screen.getByRole("option", { name });
    const by = option.getAttribute("aria-describedby");
    return by && document.getElementById(by)!.textContent;
  };

  test("reached one way alone, nothing is said, in the field or in the choice of a step", async () => {
    expect(await saysOf([])).toBeNull();
    expect(await saysAt("Add an action", "post-process")).toBeNull();
    // An exit of another end is no other way to this one.
    expect(await saysOf([way("alt+d", { end: "Ends(other)" })])).toBeNull();
  });

  test("the other key is named before the steps, in the field's own type", async () => {
    expect(await saysOf([way("ctrl+space")])).toBe(
      `This is also the end of ⌃ Space: ${APPLIES}`,
    );
    expect(
      said()!.compareDocumentPosition(stepItems()[0]) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(said()!.className).not.toMatch(/text-(xs|ink)/);
  });

  test("letting go says so, a command from outside as it is typed, and last", async () => {
    expect(
      await saysOf([
        way("toggle", { on: "command" }),
        way("ctrl+space", { on: "release" }),
        way("alt+d"),
      ]),
    ).toBe(
      `This is also the end of ⌃ Space (release), ⌥D, and the command --toggle-transcription: ${APPLIES}`,
    );
  });

  test("one key out of several circles is named once", async () => {
    expect(
      await saysOf([
        way("ctrl+space", { from: 2 }),
        way("ctrl+space", { from: 6 }),
      ]),
    ).toBe(`This is also the end of ⌃ Space: ${APPLIES}`);
  });

  test("the box's own key elsewhere says where, and what it does there", async () => {
    expect(await saysOf([way("f5", { from: 6 })])).toBe(
      `This is also the end of F5 in state 6 of the workflow (not in the picture): ${APPLIES}`,
    );
    expect(await saysOf([way("f5", { on: "release", from: 6 })])).toBe(
      `This is also the end of F5 (release): ${APPLIES}`,
    );
    expect(await saysOf([OWN], way("f5", { on: "release", from: 6 }))).toBe(
      `This is also the end of F5 (press): ${APPLIES}`,
    );
  });

  test("of more than three, two are named and the others counted", async () => {
    const four = ["ctrl+space", "alt+d", "f6", "f7"].map((keys) => way(keys));
    expect(await saysOf(four.slice(0, 3))).toBe(
      `This is also the end of ⌃ Space, ⌥D, and F6: ${APPLIES}`,
    );
    expect(await saysOf(four)).toBe(
      `This is also the end of ⌃ Space, ⌥D, and 2 more: ${APPLIES}`,
    );
  });

  test("where post-processing or a key is chosen, it says what that does there", async () => {
    await showWith([way("ctrl+space")]);
    expect(await saysAt("Add an action", "post-process")).toBe(
      "The text then goes to a language model for ⌃ Space too.",
    );
    await showWith([way("ctrl+space")]);
    expect(await saysAt("Add an action", "press a key")).toBe(
      "Presses a key such as ↩ or ⇥ in the app in front after the text, for example to send it. The key is then pressed for ⌃ Space too.",
    );
    await showWith([way("ctrl+space")]);
    expect(await saysAt("Add an action", "insert")).toBe(
      "Already in this box.",
    );
  });

  test("in German, with the key as a German keyboard has it", async () => {
    await switchTestLanguage("de");
    useKeyLabelsStore.setState({ labels: { y: "Z" } });
    try {
      expect(await saysOf([way("ctrl+space"), way("ctrl+y")])).toBe(
        "Das ist auch das Ende von ⌃ Leertaste und ⌃Z: dieselben Aktionen, derselbe Prompt. Was du daran änderst, gilt auch dort.",
      );
      expect(await saysAt("Aktion hinzufügen", "nachbearbeiten")).toBe(
        "Dann geht der Text auch bei ⌃ Leertaste und ⌃Z an ein Sprachmodell.",
      );
      expect(rawTextIn(field())).toEqual([]);
    } finally {
      useKeyLabelsStore.setState({ labels: {} });
    }
  });

  test.each(["he", "ar"])(
    "in %s the keys and commands keep their order from left to right",
    async (language) => {
      await switchTestLanguage(language);
      const text = await saysOf([
        way("ctrl+alt+d", { on: "release" }),
        way("toggle", { on: "command" }),
      ]);
      expect(text).toContain("\u2066⌥⌃D\u2069 (");
      expect(text).toContain("\u2068--toggle-transcription\u2069");
      expect(rawTextIn(field())).toEqual([]);
    },
  );
});

describe("the prompt of a post-processing step", () => {
  const MAIL = { id: "prompt_mail", name: "Mail", prompt: "Write a mail." };
  const SHORT = { id: "prompt_short", name: "Shorter", prompt: "Shorten." };
  const WITH_LIBRARY = settingsWith({
    defaults: {
      post_process_prompt_order: [{ id: "prompt_short", active: true }],
    },
    app: { post_process_prompts: [MAIL, SHORT] },
  });
  const POST_PROCESSING: EditableExit = {
    ...END,
    steps: [
      { do: "stop_recording" },
      { do: "recognize" },
      { do: "post_process" },
      { do: "history" },
      { do: "insert" },
    ],
  };
  const promptBox = () =>
    within(field()).getByRole("combobox", { name: "Prompt" });

  test("without a prompt of its own it says the defaults' prompts", async () => {
    await show(POST_PROCESSING, 1, WITH_LIBRARY);
    await openStep("post-process");
    expect(promptBox().textContent ?? "").toContain("Default: Shorter");
    expect(rawTextIn(field())).toEqual([]);
  });

  test("a prompt chosen from the library goes as the step's prompt_id, for the whole end", async () => {
    await show(POST_PROCESSING, 1, WITH_LIBRARY);
    await openStep("post-process");
    await press(promptBox());
    await press(screen.getByRole("option", { name: "Mail" }));
    expect(edits).toEqual([
      {
        op: "set_steps_of_end",
        exit: "x30",
        steps: [
          { do: "stop_recording" },
          { do: "recognize" },
          { do: "post_process", prompt_id: "prompt_mail" },
          { do: "history" },
          { do: "insert" },
        ],
      },
    ]);
  });

  test("a step with a prompt says it, and the default takes it off again", async () => {
    const steps = [...(POST_PROCESSING.steps as { do: string }[])];
    steps[2] = { do: "post_process", prompt_id: "prompt_mail" } as never;
    await show({ ...POST_PROCESSING, steps }, 1, WITH_LIBRARY);
    await openStep("post-process");
    await press(promptBox());
    await press(screen.getByRole("option", { name: "Default: Shorter" }));
    expect(edits.length).toBe(1);
    const sent = (edits[0] as { steps: Record<string, unknown>[] }).steps;
    expect(sent[2]).toEqual({ do: "post_process" });
  });

  test("a prompt deleted since says so", async () => {
    const steps = [...(POST_PROCESSING.steps as { do: string }[])];
    steps[2] = { do: "post_process", prompt_id: "prompt_gone" } as never;
    await show({ ...POST_PROCESSING, steps }, 1, WITH_LIBRARY);
    await openStep("post-process");
    expect(promptBox().textContent ?? "").toContain("Prompt missing");
  });

  test("the instruction's post-processing has the choice too", async () => {
    await show(
      {
        ...POST_PROCESSING,
        steps: [
          { do: "stop_recording" },
          { do: "recognize" },
          { do: "post_process_with_instruction" },
          { do: "history" },
          { do: "insert" },
        ],
        phase: "instruction",
      },
      1,
      WITH_LIBRARY,
    );
    await openStep("post-process");
    await press(promptBox());
    await press(screen.getByRole("option", { name: "Mail" }));
    const sent = (edits[0] as { steps: Record<string, unknown>[] }).steps;
    expect(sent[2]).toEqual({
      do: "post_process_with_instruction",
      prompt_id: "prompt_mail",
    });
  });

  test("a post-processing step added takes the defaults' prompts", async () => {
    await show(END, 1, WITH_LIBRARY);
    await press(
      within(field()).getByRole("combobox", { name: "Add an action" }),
    );
    await press(screen.getByRole("option", { name: "post-process" }));
    const sent = (edits[0] as { steps: Record<string, unknown>[] }).steps;
    expect(sent[2]).toEqual({ do: "post_process" });
  });
});

describe("the name of the key an end stands for", () => {
  test("it shows the entry's name, else its keys, and a name typed goes into that entry", async () => {
    await show();
    await openMore();
    const name = within(field()).getByRole("textbox", { name: "Name" });
    expect((name as HTMLInputElement).value).toBe("");
    expect(name.getAttribute("placeholder")).toBe("⌃ Space");
    await act(async () => {
      fireEvent.change(name, { target: { value: "Send" } });
    });
    await act(async () => {
      fireEvent.blur(name);
    });
    const calls = callsOf("setProfileEntry");
    expect(calls.length).toBe(1);
    const [scope, list, id, entry] = calls[0] as [
      unknown,
      string,
      string,
      { name: string; shortcut: string },
    ];
    expect(scope).toEqual(DEFAULTS_SCOPE);
    expect([list, id]).toEqual(["end_keys", "plain"]);
    expect(entry.name).toBe("Send");
    expect(entry.shortcut).toBe("ctrl+space");
    expect(edits.length).toBe(0);
  });

  /** Types a name and asks for a Quit with the cursor still in the field,
   * the backend's answers held back. */
  const quitWhileTyped = async () => {
    await show();
    await openMore();
    let answerAsked = () => {};
    let answerStored = () => {};
    mockCommand("getWorkflowsReplacedBy", async () => {
      await new Promise<void>((resolve) => (answerAsked = resolve));
      return { layers: [], follows: [], undo: [] };
    });
    mockCommand("setProfileEntry", async () => {
      await new Promise<void>((resolve) => (answerStored = resolve));
      return ok(null);
    });
    const name = within(field()).getByRole("textbox", { name: "Name" });
    const quit = { saved: false };
    await act(async () => {
      name.focus();
      fireEvent.change(name, { target: { value: "Send" } });
    });
    await act(async () => {
      void fieldSaved().then(() => (quit.saved = true));
    });
    expect(callsOf("getWorkflowsReplacedBy").length).toBe(1);
    return {
      quit,
      asked: () => act(async () => answerAsked()),
      stored: () => act(async () => answerStored()),
    };
  };

  test("a Quit waits for a name from the moment its field is left, also while the backend is asked whom it reaches", async () => {
    const { quit, asked, stored } = await quitWhileTyped();
    expect(quit.saved).toBe(false);
    await asked();
    expect(callsOf("setProfileEntry").length).toBe(1);
    expect(quit.saved).toBe(false);
    await stored();
    await waitFor(() => expect(quit.saved).toBe(true));
  });

  test("a Quit doesn't wait for ever where the backend never says whom a name reaches", async () => {
    const { quit, asked, stored } = await quitWhileTyped();
    await act(() => new Promise((resolve) => setTimeout(resolve, 1000)));
    expect(quit.saved).toBe(false);
    await waitFor(() => expect(quit.saved).toBe(true), { timeout: 2000 });
    expect(callsOf("setProfileEntry")).toEqual([]);
    // Every test file shares the savings under way: none is left behind.
    await asked();
    await stored();
  });

  test("a hold shortcut's name follows its held keys", async () => {
    await show({ ...END, entry: { list: "hold_keys", id: "hold_direct" } });
    await openMore();
    const name = within(field()).getByRole("textbox", { name: "Name" });
    expect(name.getAttribute("placeholder")).toBe("⌃ Space held");
  });

  test("an exit that stands for no entry has no name", async () => {
    await show({ ...END, entry: null });
    await openMore();
    expect(
      within(field()).queryAllByRole("textbox", { name: "Name" }).length,
    ).toBe(0);
  });
});

describe("the hold time at a box that waits for it", () => {
  const HOLD: EditableExit = {
    ...END,
    id: "x12",
    on: "time",
    steps: [],
    end: null,
    entry: null,
  };
  const ownMs = () =>
    within(field()).getByRole("spinbutton", {
      name: "Hold time (ms)",
    }) as HTMLInputElement;
  const only = (name: RegExp) =>
    within(field()).getByRole("radio", { name }) as HTMLInputElement;
  const leaveWith = (input: HTMLInputElement, value: string) =>
    act(async () => {
      input.focus();
      fireEvent.change(input, { target: { value } });
      input.blur();
    });

  test("stands in the field straight away, for all boxes until one has its own", async () => {
    await show(HOLD);
    expect(ownMs().value).toBe("400");
    expect(only(/^for all/).checked).toBe(true);
    await leaveWith(ownMs(), "700");
    expect(edits).toEqual([{ op: "set_hold_ms", ms: 700 }]);

    await show({ ...HOLD, ms: 700 });
    expect(ownMs().value).toBe("700");
    expect(only(/^only here$/).checked).toBe(true);
    // What the others have is named beside the way back to it.
    expect(only(/^for all \(400 ms\)$/).checked).toBe(false);
    // Left as it is, nothing is changed.
    await leaveWith(ownMs(), "700");
    expect(edits).toEqual([]);
    await leaveWith(ownMs(), "900");
    expect(edits).toEqual([{ op: "set_exit_ms", exit: "x12", ms: 900 }]);
  });

  test("goes from all to this box and back, and emptied it is the workflow's again", async () => {
    await show(HOLD);
    await press(only(/^only here$/));
    expect(edits).toEqual([{ op: "set_exit_ms", exit: "x12", ms: 400 }]);
    await show({ ...HOLD, ms: 700 });
    await press(only(/^for all/));
    expect(edits).toEqual([{ op: "set_exit_ms", exit: "x12", ms: null }]);
    await show({ ...HOLD, ms: 700 });
    await leaveWith(ownMs(), "");
    expect(edits).toEqual([{ op: "set_exit_ms", exit: "x12", ms: null }]);
    // Emptied where it is everybody's, it stays what it was.
    await show(HOLD);
    await leaveWith(ownMs(), "");
    expect(edits).toEqual([]);
    expect(ownMs().value).toBe("400");
  });

  test("a number typed and then given to this box or to all is one change", async () => {
    const typeAndChoose = async (name: RegExp) => {
      await act(async () => {
        ownMs().focus();
        fireEvent.change(ownMs(), { target: { value: "900" } });
      });
      // A press on the choice leaves the cursor in the number.
      const kept = fireEvent.mouseDown(only(name).closest("label")!);
      expect(kept).toBe(false);
      await press(only(name));
      await act(async () => ownMs().blur());
    };
    await show(HOLD);
    await typeAndChoose(/^only here$/);
    expect(edits).toEqual([{ op: "set_exit_ms", exit: "x12", ms: 900 }]);
    await show({ ...HOLD, ms: 700 });
    await typeAndChoose(/^for all/);
    expect(edits).toEqual([
      {
        op: "several",
        edits: [
          { op: "set_exit_ms", exit: "x12", ms: null },
          { op: "set_hold_ms", ms: 900 },
        ],
      },
    ]);
    // By keyboard: from the number to a choice nothing is stored yet.
    await show(HOLD);
    await act(async () => {
      ownMs().focus();
      fireEvent.change(ownMs(), { target: { value: "900" } });
      only(/^only here$/).focus();
    });
    expect(edits).toEqual([]);
    await press(only(/^only here$/));
    expect(edits).toEqual([{ op: "set_exit_ms", exit: "x12", ms: 900 }]);
  });

  test("only a box at the hold time has it", async () => {
    await show({ ...HOLD, on: "press" });
    expect(within(field()).queryAllByLabelText("Hold time (ms)").length).toBe(
      0,
    );
  });

  test("refused, it shows what is stored again, as a step's text does", async () => {
    await show({ ...HOLD, ms: 700 });
    makes = false;
    await leaveWith(ownMs(), "900");
    expect(edits.length).toBe(1);
    expect(ownMs().value).toBe("700");

    await show({
      ...END,
      steps: [{ do: "stop_recording" }, { do: "type_text", text: "Bye" }],
    });
    const typed = await openStep("“Bye”");
    makes = false;
    const text = within(typed).getByRole("textbox", {
      name: "Text",
    }) as HTMLInputElement;
    await leaveWith(text, "Bye for now");
    expect(edits.length).toBe(1);
    expect(text.value).toBe("Bye");
  });
});

describe("a text stored as its field is left", () => {
  const Told = () => {
    useUnsavedInputNote();
    return null;
  };
  const told = () => callsOf("noteUnsavedInput").slice(-1)[0];
  /** Types `value` as a person does, and leaves the field. */
  const typeAndLeave = async (input: HTMLElement, value: string) => {
    await act(async () => input.focus());
    await act(async () => {
      fireEvent.input(input, { target: { value } });
    });
    // A restart by itself waits for it, one asked for has it stored first.
    expect(told()).toEqual([true, false]);
    await act(async () => input.blur());
    expect(told()).toEqual([false, false]);
  };

  test("is told as unsaved only while it is typed, and never as lost by a restart asked for", async () => {
    await show({
      ...END,
      steps: [{ do: "stop_recording" }, { do: "type_text", text: "Bye" }],
    });
    render(<Told />);
    const typed = await openStep("“Bye”");
    await typeAndLeave(
      within(typed).getByRole("textbox", { name: "Text" }),
      "Bye for now",
    );
    expect(edits.length).toBe(1);

    await show();
    render(<Told />);
    await openMore();
    await typeAndLeave(
      within(field()).getByRole("textbox", { name: "Name" }),
      "Send",
    );
    expect(callsOf("setProfileEntry").length).toBe(1);
  });
});

describe("the step Check names", () => {
  const PROVIDERS = [
    { id: "openai", label: "OpenAI", base_url: "https://api.openai.com/v1" },
    { id: "own", label: "Own", base_url: "http://localhost:11434/v1" },
  ];
  const withProviders = settingsWith({
    defaults: { paste_method: "ctrl_v" },
    app: { post_process_providers: PROVIDERS },
  });
  const CHECKING: EditableExit = {
    ...END,
    steps: [
      { do: "stop_recording" },
      { do: "recognize" },
      { do: "check_names" },
      { do: "history" },
      { do: "insert" },
    ],
  };

  test("is added right after the recognition", async () => {
    await show();
    await press(
      within(field()).getByRole("combobox", { name: "Add an action" }),
    );
    await press(screen.getByRole("option", { name: "check names" }));
    expect(stepsOf(edits[0])).toEqual([
      "stop_recording",
      "recognize",
      "check_names",
      "history",
      "insert",
      "send_key",
    ]);
  });

  test("is grey with its reason in an end that post-processes", async () => {
    await show({
      ...END,
      steps: [
        { do: "stop_recording" },
        { do: "recognize" },
        { do: "post_process" },
        { do: "history" },
        { do: "insert" },
      ],
    });
    await press(
      within(field()).getByRole("combobox", { name: "Add an action" }),
    );
    const option = screen.getByRole("option", { name: /check names/ });
    expect(option.getAttribute("aria-disabled")).toBe("true");
    expect(visibleText(option)).toContain(
      "Post-processing gets the word lists already.",
    );
    expect(edits.length).toBe(0);
  });

  test("says whom the text goes to, and that it leaves this computer", async () => {
    mockCommand("getWordListCheckAsks", async () => ({
      kind: "provider",
      provider_id: "openai",
    }));
    await show(CHECKING, 1, withProviders);
    const checking = step("check names");
    expect(visibleText(checking)).toContain(
      "Check names – the text goes to “OpenAI”",
    );
    expect(visibleText(checking)).toContain(
      "Not post-processed – yet the text still goes out: to “OpenAI”, whenever a word resembles an entry in your word lists.",
    );
    expect(
      within(checking).getAllByRole("button", { name: "Remove “check names”" })
        .length,
    ).toBe(1);
    expect(rawTextIn(field())).toEqual([]);
  });

  test("a provider on this computer: no hint, the text stays here", async () => {
    mockCommand("getWordListCheckAsks", async () => ({
      kind: "provider",
      provider_id: "own",
    }));
    await show(CHECKING, 1, withProviders);
    const checking = step("check names");
    expect(visibleText(checking)).toContain(
      "Check names – the text goes to “Own”",
    );
    expect(
      within(checking).queryAllByTestId("check-names-sends-text").length,
    ).toBe(0);
  });

  test("a server that hands on names both", async () => {
    mockCommand("getWordListCheckAsks", async () => ({
      kind: "server",
      name: "office",
      own_service: false,
      provider_id: "openai",
    }));
    await show(CHECKING, 1, withProviders);
    expect(visibleText(step("check names"))).toContain(
      "Check names – the text goes to office → “OpenAI”",
    );
  });

  test("where nobody can check it says why", async () => {
    for (const [asks, why] of [
      [{ kind: "never" }, "Doesn't check: "],
      [{ kind: "missing" }, "Doesn't check: "],
      [
        { kind: "unsupported", provider_id: "apple_intelligence" },
        "Doesn't check: ",
      ],
    ] as const) {
      mockCommand("getWordListCheckAsks", async () => asks as never);
      await show(CHECKING, 1, withProviders);
      const checking = step("check names");
      expect(visibleText(checking)).toContain(why);
      expect(
        within(checking).queryAllByTestId("check-names-sends-text").length,
      ).toBe(0);
      expect(rawTextIn(field())).toEqual([]);
    }
  });

  test("a speech model that takes the word lists itself: nobody is asked, no hint", async () => {
    mockCommand("getWordListCheckAsks", async () => ({
      kind: "provider",
      provider_id: "openai",
    }));
    mockCommand("getModelTakesWordLists", async () => true);
    await show(CHECKING, 1, withProviders);
    const checking = step("check names");
    expect(visibleText(checking)).toContain("Doesn't check: ");
    expect(visibleText(checking)).toContain(
      "uses the word lists while it recognizes speech.",
    );
    expect(
      within(checking).queryAllByTestId("check-names-sends-text").length,
    ).toBe(0);
    expect(callsOf("getModelTakesWordLists").slice(-1)[0]).toEqual([
      DEFAULTS_SCOPE,
      null,
    ]);
    // The exit's own speech model is asked about, not the scope's.
    mockCommand("getModelTakesWordLists", async (_, model) => model === null);
    await show(
      {
        ...CHECKING,
        steps: [
          { do: "stop_recording" },
          { do: "recognize", values: { selected_model: "parakeet" } },
          { do: "check_names" },
          { do: "insert" },
        ],
      },
      1,
      withProviders,
    );
    expect(callsOf("getModelTakesWordLists").slice(-1)[0]).toEqual([
      DEFAULTS_SCOPE,
      "parakeet",
    ]);
    expect(
      within(step("check names")).queryAllByTestId("check-names-sends-text")
        .length,
    ).toBe(1);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    mockCommand("getWordListCheckAsks", async () => ({
      kind: "provider",
      provider_id: "openai",
    }));
    await show(CHECKING, 1, withProviders);
    expect(visibleText(screen.getByTestId("check-names-sends-text"))).toContain(
      "Ohne Nachbearbeitung – und doch geht der Text hinaus: an „OpenAI“, sobald ein Wort einem Eintrag deiner Wortlisten ähnelt.",
    );
  });
});

test("new steps go to every exit a box stands for: one change for each end, one for each exit that ends nothing", () => {
  const exit = (id: string, end: string | null) =>
    ({ id, end }) as unknown as EditableExit;
  const steps = [{ do: "insert" }];
  const of = (...exits: EditableExit[]) => {
    const edit = stepsOfBox(exits, steps);
    const edits = edit.op === "several" ? edit.edits : [edit];
    return edits.map((one) => "exit" in one && one.exit);
  };
  expect(of(exit("w1", null), exit("w2", null))).toEqual(["w1", "w2"]);
  expect(of(exit("x1", "a"), exit("x2", "a"))).toEqual(["x1"]);
  expect(of(exit("x1", "a"), exit("x2", "b"), exit("w1", null))).toEqual([
    "x1",
    "x2",
    "w1",
  ]);
});
