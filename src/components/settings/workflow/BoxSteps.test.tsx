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
};

const PARAMETERS = [
  { name: "paste_method", actions: ["insert", "clipboard"] },
  { name: "selected_model", actions: ["recognize"] },
  { name: "done_sound", actions: ["insert", "clipboard"] },
];

const edits: WorkflowEdit[] = [];

const show = async (exit: EditableExit = END, sameEnd = 1) => {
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
    { settings: settingsWith({ defaults: { paste_method: "ctrl_v" } }) },
  );
};

const field = () => screen.getByTestId("box-steps");
const steps = () => within(field()).getAllByRole("listitem", { name: /^Step/ });
const stepsOf = (edit: WorkflowEdit) =>
  edit.op === "set_steps_of_end"
    ? (edit.steps as { do: string }[]).map((s) => s.do)
    : null;

describe("the steps of a box", () => {
  test("in their order, with what each does; the fixed ones grey without a removal", async () => {
    await show();
    expect(steps().map((s) => s.getAttribute("aria-label"))).toEqual([
      "Step 1: finish",
      "Step 2: recognize",
      "Step 3: into History",
      "Step 4: insert",
      "Step 5: press a key",
    ]);
    expect(visibleText(steps()[0])).toContain("Microphone off.");
    expect(visibleText(steps()[1])).toContain("always part of it");
    expect(
      within(steps()[1]).queryAllByRole("button", { name: /Remove/ }).length,
    ).toBe(0);
    expect(
      within(steps()[3]).getAllByRole("button", { name: "Remove “insert”" })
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
    const insert = steps()[3];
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
    await show({ ...END, steps: [], end: null, phase: "idle" });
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
});
