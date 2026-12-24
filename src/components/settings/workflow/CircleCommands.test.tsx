// DanyWhere: the commands from outside in the field of their circle: closed
// below the rest with a sentence on what they are good for; opened, every
// change of them, read back from what is stored; those of circles the
// picture doesn't show in rest's field; and the picture where no key is
// heard (Wayland with the desktop's shortcuts, Keyboard Implementation on
// None), where they may be the only way to dictate.
import {
  beforeEach,
  describe,
  expect,
  setDefaultTimeout,
  test,
} from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { EditableExit, WorkflowEditing, WorkflowView } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { settingsWith } from "@/test/fixtures";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { press, pressKeys, renderPage } from "@/test/render";
import { expectSame } from "@/test/same";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import { WorkflowSettings } from "./WorkflowSettings";
import type { WorkflowEdit } from "./workflowEdits";
import stored from "./testdata/views.json";

setDefaultTimeout(30_000);

const viewOf = (name: string): WorkflowView =>
  structuredClone(
    (stored as unknown as Record<string, WorkflowView>)[name],
  ) as WorkflowView;

const exit = (
  id: string,
  from: number,
  on: string,
  keys: string | null,
  to: number,
  steps: string[],
): EditableExit => ({
  id,
  from,
  on,
  keys,
  ms: null,
  to,
  steps: steps.map((step) => ({ do: step })),
  pieces: null,
  end: steps.includes("stop_recording") ? `end-${id}` : null,
  phase: from === 0 ? "idle" : "text",
  entry: null,
});

const RULES = {
  text: { along: true, after: "disabled" },
  context: { along: true, after: "kept" },
};
const DEFAULTS = { earlier_dictations: false, pieces: RULES };

/** What the page may change of `view`, with `commands` among its exits. */
const editingOf = (
  view: WorkflowView,
  commands: EditableExit[],
): WorkflowEditing => {
  const exits = new Map<string, EditableExit>();
  for (const drawn of view.diagram.transitions) {
    if (!drawn.exit || exits.has(drawn.exit)) continue;
    exits.set(
      drawn.exit,
      exit(
        drawn.exit,
        view.diagram.states[drawn.from].circle,
        drawn.on,
        drawn.keys,
        drawn.to === null ? 0 : view.diagram.states[drawn.to].circle,
        drawn.steps.map((step) => step.action),
      ),
    );
  }
  const all = [...exits.values(), ...commands];
  return {
    editable: true,
    runs: true,
    changed: false,
    hold_ms: view.hold_ms,
    own_entries: 0,
    circles: [...new Set([0, ...all.flatMap(({ from, to }) => [from, to])])],
    exits: all,
    defaults: DEFAULTS,
    factory: DEFAULTS,
    parameters: [],
  };
};

const START = (id: string, keys: string, to = 5) =>
  exit(id, 0, "command", keys, to, ["start_recording"]);
const FINISH = (id: string, from: number, keys: string) =>
  exit(id, from, "command", keys, 0, ["stop_recording", "insert"]);

/** The workflow as stored; the page's changes go into it. */
let saved: WorkflowEditing;
let refuses: string | null = null;
let added = 0;

const store = (edit: WorkflowEdit): void => {
  const change = (id: string, part: Partial<EditableExit>) => {
    saved.exits = saved.exits.map((one) =>
      one.id === id ? { ...one, ...part } : one,
    );
  };
  switch (edit.op) {
    case "several":
      return edit.edits.forEach(store);
    case "set_event":
      return change(edit.exit, { on: edit.on, keys: edit.keys });
    case "set_target":
      return change(edit.exit, { to: (edit.to as { circle: number }).circle });
    case "remove_exit":
      saved.exits = saved.exits.filter((one) => one.id !== edit.exit);
      return;
    case "add_exit":
      saved.exits = [
        ...saved.exits,
        {
          ...exit(
            `added-${++added}`,
            (edit.from as { circle: number }).circle,
            edit.on,
            edit.keys,
            (edit.to as { circle: number }).circle,
            [],
          ),
          steps: edit.steps as never,
        },
      ];
      return;
    default:
      throw new Error(`not expected here: ${edit.op}`);
  }
};

const show = async (view: WorkflowView, commands: EditableExit[]) => {
  cleanup();
  saved = editingOf(view, commands);
  await showSaved(view);
};
const showSaved = async (view: WorkflowView) => {
  mockCommand("getWorkflowView", async () => ok(structuredClone(view)));
  mockCommand("getWorkflowEditing", async () => structuredClone(saved));
  mockCommand("editWorkflow", async (_scope, edit) => {
    if (refuses) return err(refuses);
    store(edit as WorkflowEdit);
    return ok({ told: { kind: "changed" as const }, undo: null });
  });
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
};
const drawnThere = async () => {
  await screen.findByTestId("workflow-picture", {}, { timeout: 20_000 });
  await act(async () => {});
};

/** The circle numbered `number` in the picture, to be clicked. */
const clickCircle = async (number: string) => {
  const picture = screen.getByTestId("workflow-picture");
  const circle = [...picture.querySelectorAll("svg [data-state]")].find(
    (one) => one.querySelector("text")?.textContent?.trim() === number,
  )!;
  const id = circle.getAttribute("data-state");
  const hit =
    picture.querySelector(
      `[data-testid=workflow-marks] [data-state="${id}"]`,
    ) ?? circle.querySelector("circle")!;
  await act(async () => {
    fireEvent.pointerDown(hit, { button: 0, clientX: 10, clientY: 10 });
    fireEvent.pointerUp(hit, { button: 0, clientX: 10, clientY: 10 });
  });
  await act(async () => {});
};

/** The workflow's circle a circle of the picture shows: circle 1's. */
const circleOne = (view: WorkflowView) => view.diagram.states[1].circle;

const row = () => within(screen.getByTestId("workflow-commands"));
const opener = (name: RegExp) => screen.getByRole("button", { name });
const openRow = () => press(opener(/^Commands from outside \(/));
const choose = async (label: string | RegExp, option: string) => {
  await press(screen.getByRole("combobox", { name: label }));
  await press(screen.getByRole("option", { name: option }));
  await act(async () => {});
};
const commandsStored = () =>
  saved.exits
    .filter(({ on }) => on === "command")
    .map(({ from, keys, to }) => ({ from, keys, to }));
const edits = () => callsOf("editWorkflow").map(([, edit]) => edit);

beforeEach(() => {
  refuses = null;
  setOsType("macos");
});

describe("the row in a circle's field", () => {
  const view = viewOf("factory-macos");
  const one = circleOne(view);

  test("stands closed at the field's end, says what it is good for, and nowhere below the picture", async () => {
    await show(view, [START("c1", "toggle"), FINISH("c2", one, "toggle")]);
    await drawnThere();
    expect(screen.queryAllByText(/commands from outside/i).length).toBe(0);
    await clickCircle("0");
    const button = opener(/^Commands from outside \(1\)/);
    expect(button.getAttribute("aria-expanded")).toBe("false");
    const says =
      "Another program or a script can control DanyWhere here too, without a key.";
    expect(row().getByText(says)).toBeTruthy();
    expect(
      document.getElementById(button.getAttribute("aria-describedby")!)
        ?.textContent,
    ).toBe(says);
    expectSame(row().queryByText(/--toggle/), null);
    const field = screen.getByTestId("workflow-circle");
    expect(
      field.lastElementChild === screen.getByTestId("workflow-commands"),
    ).toBe(true);
    await openRow();
    expect(button.getAttribute("aria-expanded")).toBe("true");
    expect(
      row().getByRole("combobox", { name: "Command in rest" }).textContent,
    ).toContain("--toggle-transcription");
    expect(rawTextIn()).toEqual([]);
  });

  test("each circle has its own commands and no other's", async () => {
    await show(view, [START("c1", "toggle"), FINISH("c2", one, "toggle")]);
    await drawnThere();
    await clickCircle("1");
    await openRow();
    expect(row().getAllByRole("button", { name: /^Remove --/ }).length).toBe(1);
    await press(row().getByRole("button", { name: /^Remove --/ }));
    expect(commandsStored()).toEqual([{ from: 0, keys: "toggle", to: 5 }]);
  });

  test("another command, another target and the removal are stored", async () => {
    await show(view, [FINISH("c2", one, "toggle")]);
    await drawnThere();
    await clickCircle("1");
    await openRow();
    await choose("Command in circle 1", "--toggle-post-process");
    expect(commandsStored()).toEqual([
      { from: one, keys: "toggle_post_process", to: 0 },
    ]);
    await choose("--toggle-post-process in circle 1: Leads to", "circle 1");
    expect(commandsStored()).toEqual([
      { from: one, keys: "toggle_post_process", to: one },
    ]);
    await press(
      row().getByRole("button", { name: "Remove --toggle-post-process" }),
    );
    expect(commandsStored()).toEqual([]);
    expect(
      row().getByText("This circle takes no command from outside."),
    ).toBeTruthy();
  });

  test("the missing command is added doing what the one there does, and the field stays", async () => {
    await show(view, [FINISH("c2", one, "toggle")]);
    await drawnThere();
    await clickCircle("1");
    await openRow();
    await press(row().getByRole("button", { name: "Add a Command" }));
    await press(row().getByRole("button", { name: "Add" }));
    expect(commandsStored()).toEqual([
      { from: one, keys: "toggle", to: 0 },
      { from: one, keys: "toggle_post_process", to: 0 },
    ]);
    expect(edits()[0]).toMatchObject({
      op: "add_exit",
      like: "c2",
      steps: [{ do: "stop_recording" }, { do: "insert" }],
    });
    expectSame(screen.queryByTestId("workflow-add-command"), null);
    await waitFor(() =>
      expect(row().getAllByRole("button", { name: /^Remove --/ }).length).toBe(
        2,
      ),
    );
    // Both are there: no third one can be added.
    expectSame(row().queryByRole("button", { name: "Add a Command" }), null);
  });

  test("the form for a key has no commands among its events", async () => {
    await show(view, [START("c1", "toggle")]);
    await drawnThere();
    await clickCircle("0");
    await press(
      screen.getByRole("combobox", { name: "Event of the new exit" }),
    );
    expect(
      screen.getAllByRole("option").map((option) => option.textContent),
    ).toEqual(["press", "release", "hold for the hold time"]);
  });

  test("a refused change says why and leaves what is stored", async () => {
    await show(view, [
      START("c1", "toggle"),
      START("c3", "toggle_post_process"),
    ]);
    await drawnThere();
    await clickCircle("0");
    await openRow();
    refuses = "breaks:key-twice";
    await press(
      row().getByRole("button", { name: "Remove --toggle-transcription" }),
    );
    expect(screen.getByTestId("workflow-message").textContent).toContain(
      "that key would then do two things",
    );
    expect(commandsStored().length).toBe(2);
  });

  test("a command and a key begun and not added are both there again after Escape", async () => {
    await show(view, [START("c1", "toggle")]);
    await drawnThere();
    await clickCircle("0");
    await openRow();
    await press(row().getByRole("button", { name: "Add a Command" }));
    const form = () => within(screen.getByTestId("workflow-add-command"));
    await press(form().getByRole("combobox", { name: "Command" }));
    await press(screen.getByRole("option", { name: "--toggle-transcription" }));
    await act(async () => {
      fireEvent.keyDown(document.activeElement ?? document.body, {
        key: "Escape",
      });
    });
    expectSame(screen.queryByTestId("workflow-field"), null);
    await clickCircle("0");
    // Closed, as each time a field opens.
    expectSame(screen.queryByTestId("workflow-add-command"), null);
    await openRow();
    expect(
      form().getByRole("combobox", { name: "Command" }).textContent,
    ).toContain("--toggle-transcription");
    expect(edits()).toEqual([]);
  });

  test("a click on a circle answers the form that asked for it", async () => {
    await show(view, [START("c1", "toggle")]);
    await drawnThere();
    await clickCircle("0");
    await openRow();
    await press(row().getByRole("button", { name: "Add a Command" }));
    const target = (form: string) =>
      within(screen.getByTestId(form)).getByRole("combobox", {
        name: "Where the new exit leads",
        hidden: true,
      }).textContent;
    expect(target("workflow-add")).toContain("rest");
    await press(
      within(screen.getByTestId("workflow-add-command")).getByRole("button", {
        name: "Choose in the Picture",
      }),
    );
    await clickCircle("1");
    expect(target("workflow-add-command")).toContain("circle 1");
    expect(target("workflow-add")).toContain("rest");
    await press(
      within(screen.getByTestId("workflow-add")).getByRole("button", {
        name: "Choose in the Picture",
      }),
    );
    await clickCircle("1");
    expect(target("workflow-add")).toContain("circle 1");
  });
});

describe("circles the picture doesn't show", () => {
  const view = viewOf("factory-macos");

  test("their commands stand in rest's field, in a row of their own", async () => {
    await show(view, [START("c1", "toggle"), FINISH("c9", 99, "toggle")]);
    await drawnThere();
    await clickCircle("1");
    expectSame(screen.queryByTestId("workflow-commands-elsewhere"), null);
    await clickCircle("0");
    expect(opener(/^Commands from outside \(1\)/)).toBeTruthy();
    await press(opener(/^Commands in circles the picture doesn't show \(1\)/));
    const there = within(screen.getByTestId("workflow-commands-elsewhere"));
    expect(
      there.getByText("circle 99 of the workflow (not in the picture):"),
    ).toBeTruthy();
    await press(there.getByRole("button", { name: /^Remove --/ }));
    expect(commandsStored()).toEqual([{ from: 0, keys: "toggle", to: 5 }]);
    expectSame(screen.queryByTestId("workflow-commands-elsewhere"), null);
  });
});

describe("where no key is heard", () => {
  test("Wayland with the desktop's shortcuts: boxes and circles open, and the field says that the keys don't work", async () => {
    setOsType("linux");
    const view = viewOf("factory-linux");
    view.keys_unheard = "desktop";
    await show(view, [START("c1", "toggle", circleOne(view))]);
    await drawnThere();
    const marks = screen.getByTestId("workflow-marks");
    expect(marks.querySelectorAll("[data-box]").length).toBeGreaterThan(5);
    await act(async () => {
      const box = marks.querySelector("[data-box]")!;
      fireEvent.pointerDown(box, { button: 0, clientX: 10, clientY: 10 });
      fireEvent.pointerUp(box, { button: 0, clientX: 10, clientY: 10 });
    });
    const note = () => screen.getByTestId("workflow-unheard").textContent;
    expect(screen.getByTestId("workflow-box")).toBeTruthy();
    expect(note()).toContain("On Wayland the desktop hands out the shortcuts");
    const before = saved.exits.length;
    await press(screen.getByRole("button", { name: "Remove Exit" }));
    expect(saved.exits.length).toBeLessThan(before);

    await clickCircle("0");
    expect(note()).toContain("On Wayland the desktop hands out the shortcuts");
    await openRow();
    await choose("Command in rest", "--toggle-post-process");
    expect(commandsStored()[0].keys).toBe("toggle_post_process");
  });

  /** As the program stores it without a keyboard library: the commands
   * alone, under ids the picture gives to keys. */
  const withoutKeys = async (os: "macos" | "windows" | "linux") => {
    setOsType(os);
    cleanup();
    const view = viewOf(`factory-${os}`);
    view.keys_unheard = "no_library";
    saved = {
      ...editingOf(view, []),
      circles: [0, 1],
      exits: [
        START("x1", "toggle", 1),
        START("x2", "toggle_post_process", 1),
        FINISH("x3", 1, "toggle"),
        FINISH("x4", 1, "toggle_post_process"),
      ],
    };
    await showSaved(view);
    await drawnThere();
  };

  for (const os of ["macos", "windows", "linux"] as const)
    test(`${os}, no keyboard library: only rest opens, with every command of the workflow`, async () => {
      await withoutKeys(os);
      const marks = screen.getByTestId("workflow-marks");
      expect(marks.querySelectorAll("[data-box]").length).toBe(0);
      expect(marks.querySelectorAll("[data-state].cursor-pointer").length).toBe(
        1,
      );
      expect(screen.getByTestId("workflow-click-hint").textContent).toBe(
        "Click circle 0 (rest) to change the commands from outside.",
      );
      await clickCircle("1");
      expectSame(screen.queryByTestId("workflow-field"), null);
      await clickCircle("0");
      expect(screen.getByTestId("workflow-unheard").textContent).toContain(
        "Keyboard Implementation is set to None",
      );
      // No key can be added where none is registered.
      expectSame(screen.queryByTestId("workflow-add"), null);
      await openRow();
      expect(row().getAllByRole("button", { name: /^Remove --/ }).length).toBe(
        2,
      );
      await press(
        opener(/^Commands in circles the picture doesn't show \(2\)/),
      );
      const there = within(screen.getByTestId("workflow-commands-elsewhere"));
      await press(
        there.getByRole("button", { name: "Remove --toggle-post-process" }),
      );
      expect(saved.exits.map(({ id }) => id)).toEqual(["x1", "x2", "x3"]);
      expect(rawTextIn()).toEqual([]);
    });

  test("no keyboard library: the list leads to rest's commands and to no box", async () => {
    await withoutKeys("linux");
    await press(screen.getByText("As a List"));
    const list = within(screen.getByTestId("workflow-list"));
    const buttons = list.getAllByRole("button");
    expect(buttons.map((button) => button.textContent)).toEqual([
      "Commands from outside",
    ]);
    await press(buttons[0]);
    expect(
      screen.getByTestId("workflow-field").contains(document.activeElement),
    ).toBe(true);
    expect(opener(/^Commands from outside \(2\)/)).toBeTruthy();
  });
});

test("a picture that can't be drawn has the commands in its place", async () => {
  const view = viewOf("factory-macos");
  await show(view, [START("c1", "toggle"), FINISH("c9", 99, "toggle")]);
  await drawnThere();
  expectSame(screen.queryByTestId("workflow-commands"), null);
  cleanup();
  const broken = structuredClone(view);
  broken.diagram.transitions[0].steps = null as never;
  await showSaved(broken);
  await screen.findByTestId("workflow-commands", {}, { timeout: 20_000 });
  expectSame(screen.queryByTestId("workflow-picture"), null);
  refuses = "breaks:key-twice";
  await press(row().getAllByRole("button", { name: /^Remove --/ })[1]);
  expect(row().getByTestId("workflow-message").textContent).toContain(
    "that key would then do two things",
  );
  refuses = null;
  await press(row().getAllByRole("button", { name: /^Remove --/ })[1]);
  expect(commandsStored()).toEqual([{ from: 0, keys: "toggle", to: 5 }]);
});

test("a key is still added at the circle beside the commands", async () => {
  const view = viewOf("factory-macos");
  await show(view, [START("c1", "toggle")]);
  await drawnThere();
  await clickCircle("0");
  await press(screen.getByRole("button", { name: "Choose Key" }));
  await pressKeys("ControlLeft", "KeyE");
  await press(screen.getByRole("button", { name: "Cancel" }));
  await press(
    within(screen.getByTestId("workflow-add")).getByRole("button", {
      name: "Add",
    }),
  );
  expect(edits()[0]).toMatchObject({ op: "add_exit", on: "press" });
});
