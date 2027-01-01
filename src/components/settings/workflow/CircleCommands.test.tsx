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
import type {
  EditableExit,
  Lacks,
  WorkflowEditing,
  WorkflowView,
} from "@/bindings";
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
    circle_names: [],
    keys_at: [],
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
          // It stands for what the exit it is like stands for.
          end: saved.exits.find((one) => one.id === edit.like)?.end ?? null,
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
    const before = saved.exits;
    const back = edit as unknown as { exits_before?: EditableExit[] };
    if (back.exits_before) saved.exits = back.exits_before;
    else store(edit as WorkflowEdit);
    return ok({
      told: { kind: "changed" as const },
      undo: { exits_before: before } as never,
    });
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

/** The workflow's circle a circle of the picture shows: state 1's. */
const circleOne = (view: WorkflowView) => view.diagram.states[1].circle;

const row = () => within(screen.getByTestId("workflow-commands"));
const opener = (name: RegExp) => screen.getByRole("button", { name });
/** The form of a new box in the open field at a circle. */
const addBox = () =>
  press(screen.getByRole("button", { name: "Add a Transition" }));
const openRow = () => press(opener(/^Commands from outside \(/));
const newCommand = () => within(screen.getByTestId("workflow-add-command"));
/** Chooses in the form for a new command, the first of a list for no name. */
const chooseThere = async (list: string, option?: RegExp) => {
  await press(newCommand().getByRole("combobox", { name: list }));
  await press(
    screen
      .getAllByRole("option")
      .find((one) => !option || option.test(one.textContent ?? ""))!,
  );
};
const LEADS = "Where the new transition leads";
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
      row().getByRole("combobox", { name: "Command in rest (0)" }).textContent,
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
    await choose("Command in state 1", "--toggle-post-process");
    expect(commandsStored()).toEqual([
      { from: one, keys: "toggle_post_process", to: 0 },
    ]);
    await choose("--toggle-post-process in state 1: Leads to", "state 1");
    expect(commandsStored()).toEqual([
      { from: one, keys: "toggle_post_process", to: one },
    ]);
    await press(
      row().getByRole("button", { name: "Remove --toggle-post-process" }),
    );
    expect(commandsStored()).toEqual([]);
    expect(
      row().getByText("This state takes no command from outside."),
    ).toBeTruthy();
  });

  test("a new command begins empty, says what is still to be chosen, and can be added once nothing is", async () => {
    await show(view, [FINISH("c2", one, "toggle")]);
    await drawnThere();
    await clickCircle("1");
    await openRow();
    await press(row().getByRole("button", { name: "Add a Command" }));
    const add = () =>
      newCommand().getByRole("button", { name: "Add" }) as HTMLButtonElement;
    const missing = () =>
      newCommand().queryByTestId("workflow-still-missing")?.textContent ?? "";
    expect(
      newCommand()
        .getAllByRole("combobox")
        .map((list) => list.textContent),
    ).toEqual(["Choose…", "Choose…", "Choose…"]);
    for (const [list, name, option] of [
      ["Command", "Command", /^--toggle-post-process$/],
      ["Does", "Does", undefined],
      [LEADS, "Leads to", /rest/],
    ] as const) {
      expect(missing()).toContain(`“${name}”`);
      expect(add().disabled).toBe(true);
      await chooseThere(list, option);
      expect(missing()).not.toContain(`“${name}”`);
    }
    expect(missing()).toBe("");
    expect(add().disabled).toBe(false);
    expect(edits()).toEqual([]);
  });

  test("the missing command is added doing what the one there does, and the field stays", async () => {
    await show(view, [FINISH("c2", one, "toggle")]);
    await drawnThere();
    await clickCircle("1");
    await openRow();
    await press(row().getByRole("button", { name: "Add a Command" }));
    await chooseThere("Command", /^--toggle-post-process$/);
    // What the command there does is the first of what can be.
    await chooseThere("Does");
    await chooseThere(LEADS, /rest/);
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

  test("the form for a key at rest offers no event of a key that is down", async () => {
    await show(view, [START("c1", "toggle")]);
    await drawnThere();
    await clickCircle("0");
    expect(screen.queryAllByTestId("workflow-add")).toHaveLength(0);
    await addBox();
    expect(screen.queryAllByTestId("workflow-add")).toHaveLength(1);
    await press(screen.getByRole("combobox", { name: "Event" }));
    expect(
      screen
        .getAllByRole("option")
        .filter((one) => one.getAttribute("aria-disabled") !== "true")
        .map((one) => document.getElementById(`${one.id}-label`)!.textContent),
    ).toEqual(["tap", "press down"]);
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

  test("a command begun and not added stays with the row closed, and with the field", async () => {
    await show(view, [START("c1", "toggle")]);
    await drawnThere();
    await clickCircle("0");
    await openRow();
    await press(row().getByRole("button", { name: "Add a Command" }));
    const form = () => within(screen.getByTestId("workflow-add-command"));
    await press(form().getByRole("combobox", { name: "Command" }));
    await press(screen.getByRole("option", { name: "--toggle-transcription" }));
    // Its row closed and opened again.
    await openRow();
    expectSame(screen.queryByTestId("workflow-add-command"), null);
    await openRow();
    expect(
      form().getByRole("combobox", { name: "Command" }).textContent,
    ).toContain("--toggle-transcription");
    await act(async () => {
      fireEvent.keyDown(document.activeElement ?? document.body, {
        key: "Escape",
      });
    });
    expectSame(screen.queryByTestId("workflow-field"), null);
    await clickCircle("0");
    expect(
      form().getByRole("combobox", { name: "Command" }).textContent,
    ).toContain("--toggle-transcription");
    expect(edits()).toEqual([]);
  });

  test("a click on a circle answers the form that asked for it", async () => {
    await show(view, [START("c1", "toggle")]);
    await drawnThere();
    await clickCircle("0");
    await addBox();
    await openRow();
    await press(row().getByRole("button", { name: "Add a Command" }));
    const target = (form: string) =>
      within(screen.getByTestId(form)).getByRole("combobox", {
        name: /leads( to)?$/i,
        hidden: true,
      }).textContent;
    expect(target("workflow-add")).toBe("Choose…");
    await press(
      within(screen.getByTestId("workflow-add-command")).getByRole("button", {
        name: "Choose in the Picture",
      }),
    );
    await clickCircle("1");
    expect(target("workflow-add-command")).toContain("state 1");
    expect(target("workflow-add")).toBe("Choose…");
    await press(
      within(screen.getByTestId("workflow-add")).getByRole("button", {
        name: "Choose in the Picture",
      }),
    );
    await clickCircle("1");
    expect(target("workflow-add")).toContain("state 1");
  });
});

const CONTROLS =
  "Another program or a script can control DanyWhere here too, without a key.";
const ENDS_NOTHING = "A command from outside doesn't end the recording here.";

/** The sentence under the closed row, as it stands there and as the row is
 * described to a screen reader: one sentence, in one place, the row last in
 * the field. */
const said = (): string => {
  const commands = screen.getByTestId("workflow-commands");
  const button = within(commands).getByRole("button", {
    name: /^Commands from outside \(/,
  });
  const describing = document.getElementById(
    button.getAttribute("aria-describedby")!,
  )!;
  expect(describing.previousElementSibling === button).toBe(true);
  expect(
    screen.getByTestId("workflow-circle").lastElementChild === commands,
  ).toBe(true);
  return describing.textContent!;
};
const closed = () =>
  expect(
    opener(/^Commands from outside \(/).getAttribute("aria-expanded"),
  ).toBe("false");

describe("the sentence under the closed row", () => {
  const view = viewOf("factory-macos");
  const one = circleOne(view);
  /** A command that only goes on, to the spoken instruction. */
  const GOES_ON = (id: string, keys: string) =>
    exit(id, one, "command", keys, 4, ["start_instruction"]);

  const inCircleOne: [string, EditableExit[], string][] = [
    ["no command", [START("c1", "toggle", one)], ENDS_NOTHING],
    [
      "a command that only leads to another recording",
      [GOES_ON("c1", "toggle")],
      ENDS_NOTHING,
    ],
    [
      "both commands, neither ending it",
      [GOES_ON("c1", "toggle"), GOES_ON("c2", "toggle_post_process")],
      ENDS_NOTHING,
    ],
    [
      "a command that ends another circle's recording",
      [FINISH("c1", 99, "toggle")],
      ENDS_NOTHING,
    ],
    ["the first command ends it", [FINISH("c1", one, "toggle")], CONTROLS],
    [
      "the second command ends it",
      [FINISH("c1", one, "toggle_post_process")],
      CONTROLS,
    ],
    [
      "one command ends it, the other only goes on",
      [GOES_ON("c1", "toggle"), FINISH("c2", one, "toggle_post_process")],
      CONTROLS,
    ],
  ];
  for (const os of ["macos", "windows", "linux"] as const)
    for (const [what, commands, sentence] of inCircleOne)
      test(`${os}, in a recording, ${what}`, async () => {
        setOsType(os);
        await show(view, commands);
        await drawnThere();
        await clickCircle("1");
        closed();
        expect(said()).toBe(sentence);
        expect(rawTextIn()).toEqual([]);
      });

  test("at rest and in another circle without a recording it stays, with a command and without", async () => {
    for (const commands of [[], [START("c1", "toggle")]]) {
      await show(view, commands);
      saved.exits = saved.exits.map((one_) =>
        one_.from === one ? { ...one_, end: null } : one_,
      );
      cleanup();
      const { states, ...diagram } = view.diagram;
      await showSaved({
        ...view,
        diagram: {
          ...diagram,
          states: states.map((state) => ({ ...state, phase: "idle" })),
        },
      });
      await drawnThere();
      for (const circle of ["0", "1"]) {
        await clickCircle(circle);
        closed();
        expect(said()).toBe(CONTROLS);
      }
    }
  });

  test("it changes at once with a command added, removed and brought back", async () => {
    await show(view, [FINISH("c1", one, "toggle")]);
    await drawnThere();
    await clickCircle("1");
    expect(said()).toBe(CONTROLS);
    await openRow();
    await press(row().getByRole("button", { name: /^Remove --/ }));
    expect(said()).toBe(ENDS_NOTHING);
    const undo = () =>
      press(screen.getAllByRole("button", { name: "Undo" })[0]);
    await undo();
    expect(commandsStored().length).toBe(1);
    expect(said()).toBe(CONTROLS);
    // Added with what an end of the circle does, it ends the recording there.
    await clickCircle("2");
    expect(said()).toBe(ENDS_NOTHING);
    await openRow();
    await press(row().getByRole("button", { name: "Add a Command" }));
    await chooseThere("Command", /^--toggle-transcription$/);
    await chooseThere("Does");
    await chooseThere(LEADS, /rest/);
    await press(row().getByRole("button", { name: "Add" }));
    expect(commandsStored().length).toBe(2);
    expect(said()).toBe(CONTROLS);
    await undo();
    expect(commandsStored().length).toBe(1);
    expect(said()).toBe(ENDS_NOTHING);
    // Closed again, it says the same.
    await openRow();
    closed();
    expect(said()).toBe(ENDS_NOTHING);
  });
});

describe("a command that doesn't run", () => {
  const factory = viewOf("factory-macos");
  const one = circleOne(factory);
  const { held, phase } = factory.diagram.states[1];
  const GOES_ON =
    "Doesn’t run yet: The recording would go on. “finish text recording” or “discard text recording” is missing.";
  /** The workflow with the command `id` lacking `lack` at state 1. */
  const lacking = (id: string, lack: Lacks, state = one): WorkflowView => ({
    ...factory,
    not_running: [{ id, state, down: held, phase, lacks: [lack] }],
  });
  const stops = (id: string, state = one): WorkflowView =>
    lacking(id, { kind: "end-of-recording", state, keys: [] }, state);
  /** The workflow with something wrong with the command `id` itself. */
  const atFault = (id: string, code: string, state = one): WorkflowView =>
    lacking(id, { kind: "fault", exit: id, code }, state);
  /** An end by its name, whose actions are gone. */
  const EMPTY = (id: string, from: number, keys: string): EditableExit => ({
    ...exit(id, from, "command", keys, 0, []),
    end: `end-${id}`,
  });
  const why = (testId: string) =>
    within(screen.getByTestId(testId))
      .queryAllByTestId("command-not-running")
      .map((line) => line.textContent!.trim());

  test("ends nothing, and its row says why", async () => {
    await show(stops("c1"), [EMPTY("c1", one, "toggle")]);
    await drawnThere();
    await clickCircle("1");
    expect(said()).toBe(ENDS_NOTHING);
    await openRow();
    expect(why("workflow-commands")).toEqual([GOES_ON]);
    expect(rawTextIn()).toEqual([]);
  });

  test("beside one that ends the recording only its own row says so", async () => {
    await show(stops("c1"), [
      EMPTY("c1", one, "toggle"),
      FINISH("c2", one, "toggle_post_process"),
    ]);
    await drawnThere();
    await clickCircle("1");
    expect(said()).toBe(CONTROLS);
    await openRow();
    expect(why("workflow-commands")).toEqual([GOES_ON]);
    const rows = row().getAllByRole("listitem");
    expect(
      rows.map((li) =>
        Boolean(within(li).queryByTestId("command-not-running")),
      ),
    ).toEqual([true, false]);
  });

  test("in a state the picture doesn't show, and without a picture, its row says so too", async () => {
    const view = stops("c9", 99);
    await show(view, [EMPTY("c9", 99, "toggle")]);
    await drawnThere();
    await clickCircle("0");
    await press(opener(/^Commands in states the picture doesn't show \(1\)/));
    const line = /^Doesn’t run yet: No key ends the recording in state 99 /;
    expect(why("workflow-commands-elsewhere")).toEqual([
      expect.stringMatching(line),
    ]);
    cleanup();
    const broken = structuredClone(view);
    broken.diagram.transitions[0].steps = null as never;
    await showSaved(broken);
    await screen.findByTestId("workflow-commands", {}, { timeout: 20_000 });
    expect(why("workflow-commands")).toEqual([expect.stringMatching(line)]);
    expect(rawTextIn()).toEqual([]);
  });

  test("a state without a line into it: above the picture stands that commands lead there, and whether one runs", async () => {
    const view = stops("c9");
    view.diagram = structuredClone(view.diagram);
    view.diagram.states.push({
      ...view.diagram.states[0],
      circle: 99,
      number: 99,
    });
    const lines = async (commands: EditableExit[]) => {
      await show(view, commands);
      await drawnThere();
      const all = screen.getByTestId("workflow-messages").children;
      return [...all]
        .map((line) => line.textContent!)
        .filter((text) => text.includes("Commands"));
    };
    const stopped = exit("c9", one, "command", "toggle", 99, []);
    expect(await lines([stopped, START("c1", "toggle", one)])).toEqual([
      "State 99: Commands from outside (1) (doesn’t run yet)",
    ]);
    expect(await lines([stopped, START("c1", "toggle", 99)])).toEqual([
      "State 99: Commands from outside (2)",
    ]);
    expect(await lines([])).toEqual([]);
  });

  test("that post-processes where nothing ever is, says so at its row wherever that stands", async () => {
    const NEVER =
      "Doesn’t run yet: Post-processing is off in the defaults. Switch it on first.";
    await show(atFault("c1", "post-process-never"), [
      FINISH("c1", one, "toggle"),
    ]);
    await drawnThere();
    await clickCircle("1");
    await openRow();
    expect(why("workflow-commands")).toEqual([NEVER]);
    const view = atFault("c9", "post-process-never", 99);
    await show(view, [FINISH("c9", 99, "toggle")]);
    await drawnThere();
    await clickCircle("0");
    await press(opener(/^Commands in states the picture doesn't show \(1\)/));
    expect(why("workflow-commands-elsewhere")).toEqual([NEVER]);
    cleanup();
    const broken = structuredClone(view);
    broken.diagram.transitions[0].steps = null as never;
    await showSaved(broken);
    await screen.findByTestId("workflow-commands", {}, { timeout: 20_000 });
    expect(why("workflow-commands")).toEqual([NEVER]);
    expect(rawTextIn()).toEqual([]);
  });

  test("for a fault of its own is called as one types it, not as a key", async () => {
    await show(atFault("c1", "check-names-place"), [
      FINISH("c1", one, "toggle"),
    ]);
    await drawnThere();
    await clickCircle("1");
    await openRow();
    expect(why("workflow-commands")).toEqual([
      "Doesn’t run yet: --toggle-transcription checks the names elsewhere than right after the text is recognized.",
    ]);
  });

  describe("in a state the picture doesn't show, whose number another one has there", () => {
    const elsewhere = async (view: WorkflowView, command: EditableExit) => {
      view.diagram = structuredClone(view.diagram);
      Object.assign(view.diagram.states[1], { circle: 98, number: one });
      await show(view, [command]);
      await drawnThere();
      await clickCircle("0");
      await press(opener(/^Commands in states the picture doesn't show \(1\)/));
      return why("workflow-commands-elsewhere");
    };

    test("names its own state", async () => {
      const lack: Lacks = { kind: "not-carried-out", exit: "c9" };
      expect(
        await elsewhere(lacking("c9", lack), FINISH("c9", one, "toggle")),
      ).toEqual([
        `Doesn’t run yet: DanyWhere can’t carry out this transition’s actions in state ${one} of the workflow (not in the picture).`,
      ]);
    });

    test("that starts a recording and leads to rest, says that it would go on", async () => {
      for (const state of [one, 99]) {
        const starts = ["start_recording"];
        const command = exit("c9", state, "command", "toggle", 0, starts);
        expect(await elsewhere(stops("c9", state), command)).toEqual([
          expect.stringMatching(
            /^Doesn’t run yet: The recording would go on\. /,
          ),
        ]);
      }
    });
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
    await press(opener(/^Commands in states the picture doesn't show \(1\)/));
    const there = within(screen.getByTestId("workflow-commands-elsewhere"));
    expect(
      there.getByText("state 99 of the workflow (not in the picture):"),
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
    await press(screen.getByRole("button", { name: "Delete Transition" }));
    expect(saved.exits.length).toBeLessThan(before);

    await clickCircle("0");
    expect(note()).toContain("On Wayland the desktop hands out the shortcuts");
    await openRow();
    await choose("Command in rest (0)", "--toggle-post-process");
    expect(commandsStored()[0].keys).toBe("toggle_post_process");
  });

  for (const os of ["macos", "windows", "linux"] as const)
    test(`${os}, no keyboard library: boxes and circles open, and the field says that only the commands work`, async () => {
      setOsType(os);
      const view = viewOf(`factory-${os}`);
      view.keys_unheard = "no_library";
      const one = circleOne(view);
      await show(view, [
        START("c1", "toggle", one),
        START("c2", "toggle_post_process", one),
        FINISH("c3", one, "toggle"),
        FINISH("c4", one, "toggle_post_process"),
      ]);
      await drawnThere();
      const keys = saved.exits.filter(({ on }) => on !== "command");
      const marks = screen.getByTestId("workflow-marks");
      expect(marks.querySelectorAll("[data-box]").length).toBeGreaterThan(5);
      expect(screen.getByTestId("workflow-click-hint").textContent).not.toBe(
        "",
      );
      await clickCircle("1");
      expect(screen.getByTestId("workflow-unheard").textContent).toContain(
        "Keyboard Implementation is set to None",
      );
      await openRow();
      await press(
        row().getByRole("button", { name: "Remove --toggle-post-process" }),
      );
      await clickCircle("0");
      await openRow();
      expect(row().getAllByRole("button", { name: /^Remove --/ }).length).toBe(
        2,
      );
      expect(commandsStored().length).toBe(3);
      // Only the four commands above are there: state 10 of Linux, which
      // others lead to in the factory's workflow, goes along here.
      expect(saved.exits.filter(({ on }) => on !== "command")).toEqual(
        keys.filter(
          ({ from }) => from === 0 || keys.some(({ to }) => to === from),
        ),
      );
      expect(rawTextIn()).toEqual([]);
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

test("a tapped key is still added at the circle beside the commands: its press and its release, and no way back", async () => {
  const view = viewOf("factory-macos");
  await show(view, [START("c1", "toggle")]);
  await drawnThere();
  await clickCircle("0");
  await addBox();
  await press(screen.getByRole("button", { name: "Choose Key" }));
  await pressKeys("ControlLeft", "KeyE");
  await choose("Event", "tap");
  await choose("Leads to", "a new state");
  await press(
    within(screen.getByTestId("workflow-add")).getByRole("button", {
      name: "Add",
    }),
  );
  const goes = (on: string) => ({ op: "add_exit", on, keys: "ctrl+e" });
  expect(edits()[0]).toMatchObject({
    op: "several",
    edits: [goes("press"), goes("release")],
  });
});
