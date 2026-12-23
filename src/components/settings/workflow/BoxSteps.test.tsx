// DanyWhere: the field of a box's steps on the page "Workflow" (W11): the
// steps in their order, the ones always part of it grey and fixed, a step
// added, removed and moved, a value that differs from the workflow's
// defaults added and taken back ("Deviate in", "Default"), and the pieces
// at the exit; each change goes for the whole end (`set_steps_of_end`,
// `set_pieces_of_end`), by mouse and by keyboard.
import { describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import type { EditableExit } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { settingsWith } from "@/test/fixtures";
import { callsOf, mockCommand } from "@/test/bindings-mock";
import { setLaptop } from "@/test/laptop";
import { setOsType } from "@/test/tauri-mock";
import { press, renderPage } from "@/test/render";
import { switchTestLanguage } from "@/test/i18n";
import { rawTextIn, visibleText } from "@/test/visible";
import type { WorkflowEdit } from "./workflowEdits";
import { BoxSteps } from "./BoxSteps";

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

const SETTINGS = settingsWith({ defaults: { paste_method: "ctrl_v" } });

const show = async (
  exit: EditableExit = END,
  sameEnd = 1,
  settings = SETTINGS,
) => {
  cleanup();
  edits.length = 0;
  await renderPage(
    <BoxSteps
      exit={exit}
      sameEnd={sameEnd}
      parameters={PARAMETERS}
      scope={DEFAULTS_SCOPE}
      os="macos"
      onEdit={async (edit) => {
        edits.push(edit);
        return true;
      }}
    />,
    { settings },
  );
};

const field = () => screen.getByTestId("box-steps");
const stepItems = () =>
  within(field()).getAllByRole("listitem", { name: /^Step/ });
const stepsOf = (edit: WorkflowEdit) =>
  edit.op === "set_steps_of_end"
    ? (edit.steps as { do: string }[]).map((s) => s.do)
    : null;

describe("the steps of a box", () => {
  test("in their order, with what each does; the fixed ones grey without a removal", async () => {
    await show();
    expect(stepItems().map((s) => s.getAttribute("aria-label"))).toEqual([
      "Step 1: finish",
      "Step 2: recognize",
      "Step 3: into History",
      "Step 4: insert",
      "Step 5: press a key",
    ]);
    expect(visibleText(stepItems()[0])).toContain("Microphone off.");
    expect(visibleText(stepItems()[1])).toContain("always part of it");
    expect(
      within(stepItems()[1]).queryAllByRole("button", { name: /Remove/ })
        .length,
    ).toBe(0);
    expect(
      within(stepItems()[3]).getAllByRole("button", { name: "Remove “insert”" })
        .length,
    ).toBe(1);
    expect(rawTextIn(field())).toEqual([]);
  });

  test("a step removed goes for the whole end", async () => {
    await show();
    await press(
      within(field()).getByRole("button", { name: "Remove “insert”" }),
    );
    expect(edits.length).toBe(1);
    expect(edits[0].op).toBe("set_steps_of_end");
    expect(stepsOf(edits[0])).toEqual([
      "stop_recording",
      "recognize",
      "history",
      "send_key",
    ]);
  });

  test("a step moves among those that deliver, never before the fixed ones", async () => {
    await show();
    await press(
      within(field()).getByRole("button", { name: "Move “press a key” up" }),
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
    await press(within(field()).getByRole("combobox", { name: "Add a step" }));
    await press(screen.getByRole("option", { name: "to the clipboard" }));
    expect(stepsOf(edits[0])).toEqual([
      "stop_recording",
      "recognize",
      "history",
      "insert",
      "send_key",
      "clipboard",
    ]);
  });

  test("a value that differs here is added from the defaults' and taken back", async () => {
    await show();
    const insert = stepItems()[3];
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
    const insert = within(field()).getByRole("listitem", {
      name: "Step 4: insert",
    });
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
      "This exit only leads on; it has no steps.",
    );
  });

  test("the pieces at the exit differ for the whole end and go back", async () => {
    await show(END, 3);
    expect(visibleText(field())).toContain(
      "This holds for this end on all 3 ways it is reached.",
    );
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
      name: "Remove “insert”",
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
    expect(visibleText(field())).toContain("Schritte, in ihrer Reihenfolge");
    expect(visibleText(field())).toContain("immer dabei");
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
        <BoxSteps
          exit={startExit}
          sameEnd={1}
          parameters={recordingParams}
          scope={DEFAULTS_SCOPE}
          os={os}
          onEdit={async () => true}
        />,
        { settings: SETTINGS },
      );
      await press(
        within(stepItems()[0]).getByRole("combobox", { name: "Deviate in" }),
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
    expect(promptBox().textContent ?? "").toContain("Default: Shorter");
    expect(rawTextIn(field())).toEqual([]);
  });

  test("a prompt chosen from the library goes as the step's prompt_id, for the whole end", async () => {
    await show(POST_PROCESSING, 1, WITH_LIBRARY);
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
    expect(visibleText(stepItems()[2])).toContain("Prompt: Mail");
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
    await press(within(field()).getByRole("combobox", { name: "Add a step" }));
    await press(screen.getByRole("option", { name: "post-process" }));
    const sent = (edits[0] as { steps: Record<string, unknown>[] }).steps;
    expect(sent[2]).toEqual({ do: "post_process" });
  });
});

describe("the name of the key an end stands for", () => {
  test("it shows the entry's name, else its keys, and a name typed goes into that entry", async () => {
    await show();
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

  test("a hold shortcut's name follows its held keys", async () => {
    await show({ ...END, entry: { list: "hold_keys", id: "hold_direct" } });
    const name = within(field()).getByRole("textbox", { name: "Name" });
    expect(name.getAttribute("placeholder")).toBe("⌃ Space held");
  });

  test("an exit that stands for no entry has no name", async () => {
    await show({ ...END, entry: null });
    expect(
      within(field()).queryAllByRole("textbox", { name: "Name" }).length,
    ).toBe(0);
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
    await press(within(field()).getByRole("combobox", { name: "Add a step" }));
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
    await press(within(field()).getByRole("combobox", { name: "Add a step" }));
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
    const step = stepItems()[2];
    expect(visibleText(step)).toContain(
      "Check names – the text goes to “OpenAI”",
    );
    expect(visibleText(step)).toContain(
      "Not post-processed – yet the text still goes out: to “OpenAI”, whenever a word resembles an entry in your word lists.",
    );
    expect(
      within(step).getAllByRole("button", { name: "Remove “check names”" })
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
    const step = stepItems()[2];
    expect(visibleText(step)).toContain("Check names – the text goes to “Own”");
    expect(within(step).queryAllByTestId("check-names-sends-text").length).toBe(
      0,
    );
  });

  test("a server that hands on names both", async () => {
    mockCommand("getWordListCheckAsks", async () => ({
      kind: "server",
      name: "office",
      own_service: false,
      provider_id: "openai",
    }));
    await show(CHECKING, 1, withProviders);
    expect(visibleText(stepItems()[2])).toContain(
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
      const step = stepItems()[2];
      expect(visibleText(step)).toContain(why);
      expect(
        within(step).queryAllByTestId("check-names-sends-text").length,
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
    const step = stepItems()[2];
    expect(visibleText(step)).toContain("Doesn't check: ");
    expect(visibleText(step)).toContain(
      "uses the word lists while it recognizes speech.",
    );
    expect(within(step).queryAllByTestId("check-names-sends-text").length).toBe(
      0,
    );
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
      within(stepItems()[2]).queryAllByTestId("check-names-sends-text").length,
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
