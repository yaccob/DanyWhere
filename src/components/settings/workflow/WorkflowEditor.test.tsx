// DanyWhere: changing the workflow on the page "Workflow" (W10): every
// operation by mouse (a click on the picture) and by keyboard (the list's
// buttons and the selections' keys), undo, the starting picture, the
// sentences after a change and for each refusal, and the keys as each
// system writes them. The view is the program's own (`testdata/views.json`);
// what the page may change is made from it as `get_workflow_editing` gives
// it (`danywhere_core::workflow::page::editing`).
import { describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import { ADD_ACTION, actionsPart, inActions } from "@/test/keyForm";
import type { EditableExit, WorkflowEditing, WorkflowView } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { SettingsScopeProvider } from "@/components/settings/profiles/scope/SettingsScope";
import { settingsWith } from "@/test/fixtures";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { setOsType } from "@/test/tauri-mock";
import { press, pressKeys, renderPage } from "@/test/render";
import { switchTestLanguage } from "@/test/i18n";
import i18n from "@/i18n";
import { inPanel, openPanel, panelOpen } from "@/test/workflowPanels";
import { rawTextIn } from "@/test/visible";
import { WorkflowGuard } from "@/components/shared/WorkflowGuard";
import { WorkflowSettings } from "./WorkflowSettings";
import { refusalSentence } from "./workflowEdits";
import stored from "./testdata/views.json";

setDefaultTimeout(30_000);

const WORK = "profile_1795300000001";
const HOME = "profile_1795300000002";
const settings = settingsWith({
  profiles: [
    { id: WORK, name: "Work" },
    { id: HOME, name: "Home" },
  ],
});

type Stored = Record<string, WorkflowView | { same_as: string }>;
const viewOf = (name: string): WorkflowView =>
  structuredClone((stored as unknown as Stored)[name]) as WorkflowView;

/** What `get_workflow_editing` gives for `view`'s workflow: its exits as
 * the diagram takes them, and a command from outside at rest. */
const editingOf = (view: WorkflowView): WorkflowEditing => {
  const exits = new Map<string, EditableExit>();
  for (const transition of view.diagram.transitions) {
    if (!transition.exit || exits.has(transition.exit)) continue;
    exits.set(transition.exit, {
      id: transition.exit,
      from: view.diagram.states[transition.from].circle,
      on: transition.on,
      keys: transition.keys,
      ms: null,
      to:
        transition.to === null ? 0 : view.diagram.states[transition.to].circle,
      steps: transition.steps.map((step) => ({ do: step.action })),
      pieces: null,
      // Every exit that finishes a recording is an end of its own here.
      end: transition.steps.some((step) => step.action === "stop_recording")
        ? `end-${transition.exit}`
        : null,
      phase:
        view.diagram.states[transition.from].circle === 0 ? "idle" : "text",
      entry: null,
    });
  }
  const all = [
    ...exits.values(),
    {
      id: "c1",
      from: 0,
      on: "command",
      keys: "toggle",
      ms: null,
      to: 1,
      steps: [{ do: "start_recording" }],
      pieces: null,
      end: null,
      phase: "idle",
      entry: null,
    },
  ];
  const circles = [0];
  for (const exit of all)
    for (const c of [exit.from, exit.to])
      if (!circles.includes(c)) circles.push(c);
  return {
    editable: true,
    runs: true,
    changed: false,
    hold_ms: view.hold_ms,
    own_entries: 0,
    circles,
    circle_names: [],
    keys_at: [],
    exits: all,
    defaults: FACTORY_DEFAULTS,
    factory: FACTORY_DEFAULTS,
    parameters: [{ name: "paste_method", actions: ["insert", "clipboard"] }],
  };
};

const FACTORY_DEFAULTS = {
  earlier_dictations: false,
  pieces: {
    text: { along: true, after: "disabled" },
    context: { along: true, after: "kept" },
  },
};

const VIEW = viewOf("factory-macos");
const EDITING = editingOf(VIEW);
/** The same with ends that type no text after the one they insert, which
 * would need that. */
const PLAIN: WorkflowEditing = {
  ...EDITING,
  exits: EDITING.exits.map((exit) => ({
    ...exit,
    steps: (exit.steps as { do: string }[]).filter(
      (step) => step.do !== "type_text",
    ),
  })),
};
const UNDO = { op: "replace", workflow: { format: 1 }, entries: [] };

const show = async ({
  view = VIEW,
  editing = EDITING,
  scope = DEFAULTS_SCOPE,
  guarded = false,
}: {
  view?: WorkflowView;
  editing?: WorkflowEditing | null;
  /** With the question's dialog, which the window has beside the page. */
  guarded?: boolean;
  scope?: typeof DEFAULTS_SCOPE | { kind: "profile"; id: string };
} = {}) => {
  cleanup();
  mockCommand("getWorkflowView", async () => ok(view));
  mockCommand("getWorkflowEditing", async () => editing);
  mockCommand("editWorkflow", async () =>
    ok({ told: { kind: "changed" as const }, undo: UNDO }),
  );
  const page = await renderPage(
    <>
      <WorkflowSettings />
      {guarded && <WorkflowGuard />}
    </>,
    { settings, scope },
  );
  await screen.findByTestId("workflow-picture", {}, { timeout: 10_000 });
  await screen.findByTestId("workflow-messages", {}, { timeout: 10_000 });
  return page;
};

const svg = () => screen.getByTestId("workflow-picture").querySelector("svg")!;

/** A click on the picture, as a press and release in one place. */
const clickOn = async (element: Element) => {
  await act(async () => {
    fireEvent.pointerDown(element, { button: 0, clientX: 10, clientY: 10 });
    fireEvent.pointerUp(element, { button: 0, clientX: 10, clientY: 10 });
  });
  await act(async () => {});
};

/** Clicks the picture's box `index`. */
const clickBox = async (index: number) => {
  const box = [...svg().querySelectorAll("[data-box]")][index];
  await clickOn(box.querySelector("rect")!);
};

const editCalls = () => callsOf("editWorkflow");
const lastEdit = () => {
  const calls = editCalls();
  return calls[calls.length - 1];
};
const message = () => screen.getByTestId("workflow-message").textContent;

/** Chooses `option` of the selection named `name`: by mouse, or by the
 * keyboard (Enter opens, the arrows move, Enter chooses). */
const choose = async (
  name: string | RegExp,
  option: string | RegExp,
  by: "mouse" | "keyboard" = "mouse",
) => {
  const box = screen.getByRole("combobox", { name });
  if (by === "mouse") {
    await press(box);
    await press(screen.getByRole("option", { name: option }));
    return;
  }
  await act(async () => {
    box.focus();
    fireEvent.keyDown(box, { key: "Enter" });
  });
  const options = screen.getAllByRole("option");
  const at = options.findIndex((o) =>
    typeof option === "string"
      ? o.textContent === option
      : option.test(o.textContent ?? ""),
  );
  const from = options.findIndex(
    (o) => o.getAttribute("aria-selected") === "true",
  );
  for (let i = Math.max(from, 0); i < at; i++)
    await act(async () => {
      fireEvent.keyDown(box, { key: "ArrowDown" });
    });
  for (let i = Math.max(from, 0); i > at; i--)
    await act(async () => {
      fireEvent.keyDown(box, { key: "ArrowUp" });
    });
  await act(async () => {
    fireEvent.keyDown(box, { key: "Enter" });
  });
  await act(async () => {});
};

/** Opens the list and chooses, by its button (the keyboard's way), a
 * box that finishes a text recording and leads back to rest. */
const chooseEndInList = async () => {
  if (!screen.queryByTestId("workflow-list")?.closest("details")?.open)
    await press(screen.getByText("As a List"));
  const row = within(screen.getByTestId("workflow-list"))
    .getAllByRole("row")
    .find(
      (r) =>
        (r.textContent ?? "").includes("finish text recording") &&
        (r.textContent ?? "").includes("back to rest"),
    )!;
  await press(within(row).getByRole("button", { name: /^Change “/ }));
};

/** The button for another key of a box, which names the key it has. */
const CHANGE_KEY = /^Change Key \(Press and Release\): /;

/** In the field at a state, the form of a new box, which is empty. */
const addBox = () => press(screen.getByRole("button", { name: "Add a Box" }));

/** Chooses key, event and target of the new box whose form is open, and what
 * finishes the recording where one runs and the box leads to rest. */
const fillIn = async (
  key: string,
  to: string | RegExp = /^rest/,
  by: "mouse" | "keyboard" = "mouse",
) => {
  const form = within(screen.getByTestId("workflow-add"));
  await press(form.getByRole("button", { name: "Choose Key" }));
  await pressKeys("ControlLeft", key);
  await choose("Event", /^tap/, by);
  if (to !== "a new state") {
    await press(inActions("press").getByRole("combobox", { name: ADD_ACTION }));
    await press(
      screen.getAllByRole("option", { name: /^finish text recording/ })[0],
    );
  }
  await choose("Leads to", to, by);
};

describe("changing the workflow", () => {
  /** Opens the field at a circle by the list, the keyboard's way. */
  const addFromInList = async (circle: string) => {
    if (!screen.queryByTestId("workflow-list")?.closest("details")?.open)
      await press(screen.getByText("As a List"));
    await press(
      within(screen.getByTestId("workflow-list")).getByRole("button", {
        name: `New box in ${circle}`,
      }),
    );
  };

  test("a click on a box chooses it; its event changes for every exit it stands for", async () => {
    // The key it waits for is down there, so it can be let go of or held.
    const held = VIEW.diagram.transitions.find(({ on }) => on === "time")!;
    const { circle } = VIEW.diagram.states[held.from];
    const down = {
      keys: held.keys,
      main_key: held.main_key,
      always: true,
      held: false,
      pressable: false,
    };
    await show({
      editing: {
        ...EDITING,
        keys_at: [{ circle, phase: "text", down: [down], leads_to_rest: true }],
      },
    });
    // Every box and circle is marked for a click.
    expect(svg().querySelectorAll("[data-box]").length > 3).toBe(true);
    expect(svg().querySelectorAll("[data-state]").length > 2).toBe(true);
    await clickBox(
      [...svg().querySelectorAll("[data-box]")].findIndex((one) =>
        [...one.querySelectorAll("text")]
          .map((text) => text.textContent)
          .join(" ")
          .startsWith("hold"),
      ),
    );
    const panel = screen.getByTestId("workflow-box");
    expect(within(panel).getByText(/^Event$/)).toBeTruthy();
    await choose("Event", /^let go/);
    const [scope, edit] = lastEdit() as [unknown, { op: string }];
    expect(scope).toEqual(DEFAULTS_SCOPE);
    expect(["set_event", "several"].includes(edit.op)).toBe(true);
    expect(JSON.stringify(edit)).toContain('"on":"release"');
    expect(message()).toBe("Saved.");
    expect(rawTextIn()).toEqual([]);
  });

  test("by keyboard: the list's button chooses a box and the selection's keys change its target", async () => {
    await show();
    await chooseEndInList();
    expect(screen.getByTestId("workflow-box")).toBeTruthy();
    await choose("Leads to", "state 1", "keyboard");
    const edit = JSON.stringify(lastEdit()[1]);
    expect(edit).toContain('"op":"set_target"');
    expect(edit).toContain('"to":{"circle":');
  });

  test("a key is changed with the keys pressed, for the press and the release, as its button says", async () => {
    await show();
    await chooseEndInList();
    const panel = screen.getByTestId("workflow-box");
    const button = within(panel).getByRole("button", { name: CHANGE_KEY });
    const before = button.getAttribute("aria-label");
    await press(button);
    await pressKeys("ControlLeft", "KeyE");
    const edit = lastEdit()[1] as { op: string; exits: string[]; keys: string };
    expect(edit.op).toBe("change_key");
    expect(edit.exits.length).toBe(1);
    expect(edit.keys).toBe("ctrl+e");
    expect(before).toContain("Space");
  });

  test("a key of a whole app's shortcut is refused with a sentence that names it, and nothing is stored", async () => {
    await show();
    await chooseEndInList();
    mockCommand("editWorkflow", async () =>
      err("key-of-shortcut:paste_last_transcript:x8"),
    );
    const panel = screen.getByTestId("workflow-box");
    await press(within(panel).getByRole("button", { name: CHANGE_KEY }));
    await pressKeys("ControlLeft", "ShiftLeft", "KeyV");
    expect((lastEdit()[1] as { op: string }).op).toBe("change_key");
    expect(message()).toBe(
      "Not saved: that key belongs to the shortcut “Paste Last Transcript”; one press would set off both.",
    );
    expect(
      screen
        .getAllByRole("button", { name: "Undo" })[0]
        .hasAttribute("disabled"),
    ).toBe(true);
  });

  test("post-processing refused where it is off: the defaults' page names the defaults, a profile's the profile", async () => {
    for (const [scope, says] of [
      [
        DEFAULTS_SCOPE,
        "Post-processing is off in the defaults. Switch it on first.",
      ],
      [
        { kind: "profile", id: "profile_1795300000001" },
        "This profile never post-processes. Switch post-processing on for it first.",
      ],
    ] as const) {
      await show({ scope });
      await chooseEndInList();
      mockCommand("editWorkflow", async () => err("post-process-never:x8"));
      const panel = screen.getByTestId("workflow-box");
      await press(within(panel).getByRole("button", { name: CHANGE_KEY }));
      await pressKeys("ControlLeft", "ShiftLeft", "KeyV");
      expect(message()).toBe(says);
    }
  });

  test("the target is chosen in the picture with a click on a circle", async () => {
    await show();
    await chooseEndInList();
    await press(screen.getByRole("button", { name: "Choose in the Picture" }));
    expect(screen.getByText(/^Click the state it should lead to/)).toBeTruthy();
    const circle = [...svg().querySelectorAll("[data-state]")][1];
    await clickOn(circle.querySelector("circle")!);
    const edit = JSON.stringify(lastEdit()[1]);
    expect(edit).toContain('"op":"set_target"');
    expect(
      screen.queryAllByText(/^Click the state it should lead to/).length,
    ).toBe(0);
  });

  test("a box is deleted, and the state it was in is open in its place", async () => {
    await show();
    await chooseEndInList();
    await press(screen.getByRole("button", { name: "Delete Box" }));
    expect(JSON.stringify(lastEdit()[1])).toContain('"op":"remove_exit"');
    expect(screen.queryByTestId("workflow-box") === null).toBe(true);
    expect(screen.getByTestId("workflow-circle")).toBeTruthy();
    expect(editCalls().length).toBe(1);
  });

  test("a chosen box shows its steps; a change goes for its whole end", async () => {
    await show({ editing: PLAIN });
    await chooseEndInList();
    const steps = actionsPart();
    expect(within(steps).getByText(/finish text recording/)).toBeTruthy();
    await press(within(steps).getByRole("button", { name: "Remove “insert”" }));
    const edit = lastEdit()[1] as { op: string; steps: { do: string }[] };
    expect(edit.op).toBe("set_steps_of_end");
    expect(edit.steps.some((step) => step.do === "insert")).toBe(false);
    expect(message()).toBe("Saved.");
  });

  test("a step changed right after another one never takes that change back", async () => {
    await show({ editing: PLAIN });
    await chooseEndInList();
    // The program stores the steps at once and hands them out late.
    let stored = structuredClone(PLAIN);
    const reads: (() => void)[] = [];
    mockCommand("getWorkflowEditing", () => {
      const now = structuredClone(stored);
      return new Promise((resolve) => reads.push(() => resolve(now)));
    });
    mockCommand("editWorkflow", async (_scope, edit) => {
      const { exit, steps } = edit as unknown as {
        exit: string;
        steps: EditableExit["steps"];
      };
      const end = stored.exits.find((e) => e.id === exit)?.end;
      stored = {
        ...stored,
        exits: stored.exits.map((e) => (e.end === end ? { ...e, steps } : e)),
      };
      return ok({ told: { kind: "changed" as const }, undo: UNDO });
    });
    const steps = () => within(actionsPart());
    const add = async (action: string) => {
      await press(steps().getByRole("combobox", { name: "Add an action" }));
      await press(screen.getByRole("option", { name: action }));
    };
    const storedSteps = () => {
      const { exit } = editCalls()[0][1] as unknown as { exit: string };
      return (
        stored.exits.find((e) => e.id === exit)?.steps as { do: string }[]
      ).map((step) => step.do);
    };

    await press(steps().getByRole("button", { name: "Remove “insert”" }));
    // The page still shows the steps as they were.
    await add("append a text");
    expect(storedSteps()).not.toContain("insert");

    while (reads.length > 0) {
      await act(async () => reads.splice(0).forEach((read) => read()));
      await act(async () => {});
    }
    await add("to the clipboard");
    expect(storedSteps()).not.toContain("insert");
    expect(storedSteps()).toContain("clipboard");
  });

  test("a change answered once the page shows another profile is nothing to undo there", async () => {
    const { rerender } = await show({
      scope: { kind: "profile", id: WORK },
      editing: PLAIN,
    });
    await chooseEndInList();
    let answer = () => {};
    mockCommand(
      "editWorkflow",
      () =>
        new Promise((resolve) => {
          answer = () =>
            resolve(ok({ told: { kind: "changed" as const }, undo: UNDO }));
        }),
    );
    await press(
      within(actionsPart()).getByRole("button", {
        name: "Remove “insert”",
      }),
    );
    await act(async () =>
      rerender(
        <SettingsScopeProvider scope={{ kind: "profile", id: HOME }}>
          <WorkflowSettings />
        </SettingsScopeProvider>,
      ),
    );
    await act(async () => answer());
    await act(async () => {});

    // It would put the first profile's workflow into this one.
    expect(
      screen
        .getAllByRole("button", { name: "Undo" })[0]
        .hasAttribute("disabled"),
    ).toBe(true);
    expect(editCalls().map(([scope]) => scope)).toEqual([
      { kind: "profile", id: WORK },
    ]);
  });

  test("a stored workflow with a step's prompt is only read: opening it and its box writes nothing", async () => {
    const editing = structuredClone(EDITING);
    for (const exit of editing.exits) {
      const steps = exit.steps as { do: string }[];
      const at = steps.findIndex((step) => step.do === "recognize");
      if (at >= 0 && steps.some((step) => step.do === "stop_recording"))
        steps.splice(at + 1, 0, {
          do: "post_process",
          prompt_id: "prompt_mail",
        } as never);
    }
    await show({ editing });
    await chooseEndInList();
    const steps = actionsPart();
    const [own] = within(steps).getAllByRole("button", {
      name: /^• post-process/,
    });
    await press(own);
    expect(
      within(steps).getByRole("combobox", { name: "Prompt" }).textContent,
    ).toContain("Prompt missing");
    await act(async () => {});
    expect(editCalls().length).toBe(0);
    expect(callsOf("setProfileValue").length).toBe(0);
    expect(callsOf("setProfileEntry").length).toBe(0);
  });

  test("the button Defaults … opens the field of the workflow's defaults", async () => {
    await show();
    expect(screen.queryByTestId("workflow-defaults") === null).toBe(true);
    await openPanel("defaults");
    const field = screen.getByTestId("workflow-defaults");
    expect(within(field).getAllByRole("tab").length).toBe(6);
  });

  test("a click on a circle opens the state; “Add a Box” there begins one that is empty, added with its key, event, target and what it does", async () => {
    await show();
    const circle = [...svg().querySelectorAll("[data-state]")].find(
      (g) => g.getAttribute("data-state") !== "0",
    )!;
    await clickOn(circle.querySelector("circle")!);
    expect(screen.queryByTestId("workflow-add") === null).toBe(true);
    await addBox();
    const form = screen.getByTestId("workflow-add");
    const add = within(form).getByRole("button", { name: "Add" });
    const missing = () =>
      within(form).queryByTestId("workflow-still-missing")?.textContent ?? null;
    expect(add.hasAttribute("disabled")).toBe(true);
    expect(missing()).toBe("Still to choose: “Key”, “Event”, and “Leads to”.");
    await fillIn("KeyE");
    expect(within(form).getByText("Key: ⌃E")).toBeTruthy();
    expect(missing()).toBe(null);
    expect(editCalls().length).toBe(0);
    await press(add);
    const edit = JSON.stringify(lastEdit()[1]);
    expect(edit).toContain('"op":"add_exit"');
    expect(edit).toContain('"keys":"ctrl+e"');
    expect(edit).toContain('"to":{"circle":0}');
  });

  for (const end of ["Cancel", "Add"]) {
    test(`after "${end}" a circle clicked again offers a new box in it, with nothing of the one before`, async () => {
      await show();
      // The stand-in stores nothing, so the picture stays as it is.
      const click = async (state: string) => {
        await clickOn(svg().querySelector(`[data-state="${state}"] circle`)!);
        // Nothing begun waits here: the state opens, not a form.
        expect(screen.queryByTestId("workflow-add") === null).toBe(true);
        await addBox();
      };
      const circles = [...svg().querySelectorAll("[data-state]")]
        .map((g) => g.getAttribute("data-state")!)
        .filter((state) => state !== "0");
      const [one, other] = [circles[0], circles[circles.length - 1]];
      const form = () => screen.getByTestId("workflow-add");
      await click(one);
      const fresh = form().textContent;
      await fillIn("KeyE", "a new state", "keyboard");
      await act(async () => {
        fireEvent.change(
          within(form()).getByRole("textbox", { name: "Name (optional)" }),
          { target: { value: "Pause" } },
        );
      });
      expect(form().textContent === fresh).toBe(false);
      await press(within(form()).getByRole("button", { name: end }));
      // Added, it stays as it was until its box is drawn, and takes no press.
      const left = screen.queryByTestId("workflow-add");
      expect(left === null).toBe(end === "Cancel");
      expect(!left || left.closest("[inert]") !== null).toBe(true);
      const before = callsOf("editWorkflow").length;
      expect(before).toBe(end === "Add" ? 1 : 0);

      await click(other);
      await click(one);
      expect(form().textContent).toBe(fresh);
      // Closed again, the circle still chosen opens it with the next click.
      await press(within(form()).getByRole("button", { name: "Cancel" }));
      await click(one);
      expect(form().textContent).toBe(fresh);
      await fillIn("KeyG");
      await press(within(form()).getByRole("button", { name: "Add" }));
      expect(callsOf("editWorkflow").length).toBe(before + 1);
      const edit = JSON.stringify(lastEdit()[1]);
      expect(edit).toContain('"keys":"ctrl+g"');
      expect(edit).not.toContain('"from":{"circle":0}');
      expect(edit).toContain('"to":{"circle":0}');
    });
  }

  test("by keyboard: a tap into a new state adds its press and its release, and no way out of that state", async () => {
    await show();
    await addFromInList("rest (0)");
    await fillIn("KeyE", "a new state", "keyboard");
    const form = screen.getByTestId("workflow-add");
    // Of the new state it asks for the name alone.
    expect(within(form).queryAllByText(/Leave with|Back to/).length).toBe(0);
    await press(within(form).getByRole("button", { name: "Add" }));
    const edit = lastEdit()[1] as {
      op: string;
      edits: { to: unknown; from: unknown; on: string; steps: unknown }[];
    };
    expect(edit.op).toBe("several");
    expect(
      edit.edits.map(({ from, on, to, steps }) => [from, on, to, steps]),
    ).toEqual([
      [{ circle: 0 }, "press", { new: 1 }, []],
      [{ new: 1 }, "release", { new: 0 }, []],
    ]);
  });

  test("undo hands back the change that undoes the last one, for the page's session", async () => {
    await show();
    const undo = screen.getAllByRole("button", { name: "Undo" })[0];
    expect(undo.hasAttribute("disabled")).toBe(true);
    await chooseEndInList();
    await press(screen.getByRole("button", { name: "Delete Box" }));
    expect(
      screen
        .getAllByRole("button", { name: "Undo" })[0]
        .hasAttribute("disabled"),
    ).toBe(false);
    await press(screen.getAllByRole("button", { name: "Undo" })[0]);
    expect(lastEdit()[1]).toEqual(UNDO);
    expect(message()).toBe("Undone.");
    expect(
      screen
        .getAllByRole("button", { name: "Undo" })[0]
        .hasAttribute("disabled"),
    ).toBe(true);
  });

  test("the starting picture asks first in the defaults, and not in a profile that follows them", async () => {
    await show();
    await openPanel("template");
    await press(screen.getByRole("button", { name: "Starting Picture" }));
    expect(callsOf("startWorkflowOver")).toEqual([]);
    const ask = screen.getByRole("alertdialog");
    expect(ask.textContent ?? "").toContain("Undo can't bring them back.");
    await press(within(ask).getByRole("button", { name: "Cancel" }));
    expect(callsOf("startWorkflowOver")).toEqual([]);
    await press(screen.getByRole("button", { name: "Starting Picture" }));
    await press(screen.getByRole("button", { name: "Back to the Factory's" }));
    expect(callsOf("startWorkflowOver")).toEqual([[DEFAULTS_SCOPE]]);
    // It is in place: nothing more to choose, and the page says so.
    expect(panelOpen()).toBe(false);
    expect(message()).toBe("The starting picture is back.");

    const profile = { kind: "profile" as const, id: WORK };
    await show({ scope: profile, view: { ...VIEW, follows_defaults: true } });
    await openPanel("template");
    await press(screen.getByRole("button", { name: "Starting Picture" }));
    expect(screen.queryByRole("alertdialog") === null).toBe(true);
    expect(callsOf("startWorkflowOver").slice(-1)).toEqual([[profile]]);
  });

  test("in a profile whose workflow was changed the starting picture asks first, without any shortcut of its own", async () => {
    const profile = { kind: "profile" as const, id: WORK };
    await show({ scope: profile, editing: { ...EDITING, changed: true } });
    await openPanel("template");
    await press(screen.getByRole("button", { name: "Starting Picture" }));
    expect(callsOf("startWorkflowOver")).toEqual([]);
    const ask = screen.getByRole("alertdialog");
    expect(ask.textContent ?? "").toContain(
      "This profile's own workflow goes, and Undo can't bring it back. “Previous State” brings it all back.",
    );
    await press(within(ask).getByRole("button", { name: "Cancel" }));
    expect(callsOf("startWorkflowOver")).toEqual([]);
    await press(screen.getByRole("button", { name: "Starting Picture" }));
    await press(screen.getByRole("button", { name: "Back to the Defaults'" }));
    expect(callsOf("startWorkflowOver")).toEqual([[profile]]);
  });

  test("in a profile with entries of its own the starting picture asks first and says how many go", async () => {
    const profile = { kind: "profile" as const, id: WORK };
    await show({ scope: profile, editing: { ...EDITING, own_entries: 3 } });
    await openPanel("template");
    await press(screen.getByRole("button", { name: "Starting Picture" }));
    expect(callsOf("startWorkflowOver")).toEqual([]);
    const ask = screen.getByRole("alertdialog");
    expect(ask.textContent ?? "").toContain("3");
    expect(ask.textContent ?? "").toContain("can't bring them back");
    await press(within(ask).getByRole("button", { name: "Cancel" }));
    expect(callsOf("startWorkflowOver")).toEqual([]);
    await press(screen.getByRole("button", { name: "Starting Picture" }));
    await press(screen.getByRole("button", { name: "Back to the Defaults'" }));
    expect(callsOf("startWorkflowOver")).toEqual([[profile]]);
  });

  test("a workflow this build can't change says so and offers nothing", async () => {
    await show({ editing: { ...EDITING, editable: false, exits: [] } });
    expect(
      screen.getByText(/written by a newer DanyWhere or can't be read/),
    ).toBeTruthy();
    expect(
      screen.queryAllByRole("button", { name: /^New box in/ }).length,
    ).toBe(0);
    await clickOn(svg().querySelector("[data-box] rect")!);
    expect(screen.queryByTestId("workflow-box") === null).toBe(true);
  });

  test("a changed workflow that doesn't run here says so", async () => {
    await show({ editing: { ...EDITING, changed: true, runs: false } });
    expect(screen.getByText(/doesn't run here/)).toBeTruthy();
  });
});

describe("the keys as each system writes them", () => {
  const keyLine = async () => {
    await show();
    await chooseEndInList();
    return within(screen.getByTestId("workflow-box"))
      .getByRole("button", { name: CHANGE_KEY })
      .getAttribute("aria-label");
  };
  test("macOS: symbols", async () => {
    setOsType("macos");
    expect(await keyLine()).toMatch(/[⌃⌥⌘⇧]/);
  });
  test("Windows and Linux: Ctrl, Alt, Shift, Win in words", async () => {
    for (const os of ["windows", "linux"] as const) {
      setOsType(os);
      const line = await keyLine();
      expect(line).not.toMatch(/[⌃⌥⌘⇧]/);
      expect(line).toMatch(/Ctrl|Alt|Shift|Win|Super/);
    }
  });
  test("an end's key that ends its recording on Linux says nothing of Linux", async () => {
    setOsType("linux");
    await show();
    await chooseEndInList();
    expect(screen.queryByText(/On Linux/) === null).toBe(true);
  });
});

describe("the sentences", () => {
  const t = i18n.t.bind(i18n);
  test("every refusal's code has its own sentence, an unknown one its code", () => {
    const codes: [string, RegExp][] = [
      ["hold-time-out-of-range:50-3000", /50 to 3000 ms/],
      ["breaks:key-twice", /two things in one state/],
      ["breaks:no-way-to-rest", /no way would lead back to rest/],
      ["breaks:release-without-press", /released where it can't be down/],
      ["breaks:time-where-none-runs", /no hold time can run/],
      ["breaks:recording-left-running", /left running/],
      ["unnamed:w1", /has to do what one of the existing keys does/],
      ["key-not-taken:w1", /can't register that key/],
      [
        "end-not-on-linux:ctrl+f12",
        /on Linux Ctrl\+F12 would never end .* Use the same key to start and to end\./,
      ],
      ["steps-not-carried-out:x3", /can't carry out these actions/],
      ["post-process-place:x3", /right after the text is recognized/],
      ["post-process-never:x3", /never post-processes/],
      ["key-not-pressed:x3", /can't press one of the keys/],
      ["key-without-insert:x3", /only pressed once the text is in.*“insert”/],
      ["two-deliveries:x3", /only one place/],
      ["command-actions:x3", /actions of this command can't be changed/],
      ["exit-not-found:x3", /isn't there any more/],
      ["key-in-state:x3", /two things in one state/],
      ["circle-not-found:9", /isn't there any more/],
      ["not-editable", /newer DanyWhere/],
      ["entries-not-back:list", /couldn't bring back/],
      ["ms-only-for-time:x3", /hold time of its own/],
      ["key-of-shortcut:cancel:x3", /the shortcut “Cancel Shortcut”/],
      ["key-of-shortcut:cycle_profile:x3", /the shortcut “Switch Profile”/],
      ["rings-a-bell:x", /Not saved \(rings-a-bell:x\)/],
    ];
    for (const [code, sentence] of codes)
      expect(refusalSentence(code, t, false, "linux")).toMatch(sentence);
  });
  test("a following profile's own shortcut is named with its profile", () => {
    const layer = (id: string) =>
      id === "profile_1795300000001" ? "Work" : null;
    expect(
      refusalSentence(
        "key-of-shortcut:cancel:x3@profile_1795300000001",
        t,
        false,
        "linux",
        layer,
      ),
    ).toMatch(/profile “Work”.*the shortcut “Cancel Shortcut”/);
    expect(
      refusalSentence(
        "key-of-shortcut:cancel:x3@profile_gone",
        t,
        false,
        "linux",
        layer,
      ),
    ).toMatch(/the shortcut “Cancel Shortcut”/);
  });
  test("in German too", async () => {
    await switchTestLanguage("de");
    expect(
      refusalSentence("hold-time-out-of-range:50-3000", t, false, "linux"),
    ).toContain("3000");
    expect(
      refusalSentence("breaks:key-twice", t, false, "linux"),
    ).not.toContain("circle");
    await switchTestLanguage("en");
  });
});

// The templates (the three simple proposals for beginners): each makes the
// layer's whole workflow, named after what it does; the page asks first,
// and Undo takes it back as any change.
const TEMPLATE_UNDO = { layer: "default", lists: {}, workflow: null };
const TEMPLATE_NAMES = [
  "One key to tap or hold, inserted as spoken; an instruction post-processes",
  "One key: tapped, it post-processes; held, it inserts as spoken (as it comes)",
  "One key to tap and another to hold, inserted as spoken; an instruction post-processes",
];

// Of a workflow the person changed that another change replaces (its
// question: components/shared/WorkflowGuard.test.tsx).
describe("a changed workflow that is replaced", () => {
  const BACK = [{ layer: "default" }];
  const replaces = (...layers: string[]) =>
    mockCommand("getWorkflowsReplacedBy", async () => ({
      layers,
      follows: [],
      undo: BACK,
    }));
  const showGuarded = async (scope?: { kind: "profile"; id: string }) => {
    await show({ scope, guarded: true });
    mockCommand("setProfileValue", async () => ok(null));
    mockCommand("undoWorkflowTemplate", async () => ok(null));
  };
  // Beside the field at the box, which is a dialog too.
  const question = () =>
    screen.getByRole("dialog", { name: "Replace the changed workflow?" });
  const answer = (name: string) =>
    press(within(question()).getByRole("button", { name }));

  test("comes back with Undo after another choice of when a dictation is post-processed", async () => {
    await showGuarded();
    replaces("default");
    await openPanel("postProcess");
    await press(screen.getByRole("button", { name: "Always" }));
    await answer("Replace");
    expect(callsOf("setProfileValue").length).toBe(1);

    const undo = screen.getAllByRole("button", { name: "Undo" })[0];
    expect(undo.hasAttribute("disabled")).toBe(false);
    await press(undo);
    expect(callsOf("undoWorkflowTemplate")).toEqual([[BACK]]);
    expect(message()).toBe("Undone.");
    expect(
      screen
        .getAllByRole("button", { name: "Undo" })[0]
        .hasAttribute("disabled"),
    ).toBe(true);
  });

  test("a no to the question leaves nothing to undo", async () => {
    await showGuarded();
    replaces("default");
    await openPanel("postProcess");
    await press(screen.getByRole("button", { name: "Always" }));
    await answer("Cancel");
    expect(callsOf("setProfileValue")).toEqual([]);
    expect(
      screen
        .getAllByRole("button", { name: "Undo" })[0]
        .hasAttribute("disabled"),
    ).toBe(true);
  });

  test("the defaults' starting picture asks for a profile whose workflow goes with it", async () => {
    await showGuarded();
    replaces(WORK);
    await openPanel("template");
    await press(screen.getByRole("button", { name: "Starting Picture" }));
    await press(screen.getByRole("button", { name: "Back to the Factory's" }));
    expect(callsOf("getWorkflowsReplacedBy")).toEqual([
      [[{ kind: "start_over", scope: DEFAULTS_SCOPE }]],
    ]);
    expect(question().textContent ?? "").toContain("Work");
    await answer("Cancel");
    expect(callsOf("startWorkflowOver")).toEqual([]);
  });

  test("a change in the defaults' diagram asks for a profile whose workflow goes with it, and Undo brings both back", async () => {
    await showGuarded();
    replaces(WORK);
    await chooseEndInList();
    await press(screen.getByRole("button", { name: "Delete Box" }));
    await answer("Cancel");
    expect(callsOf("editWorkflow")).toEqual([]);

    await press(screen.getByRole("button", { name: "Delete Box" }));
    await answer("Replace");
    expect(callsOf("editWorkflow").length).toBe(1);
    await press(screen.getAllByRole("button", { name: "Undo" })[0]);
    expect(callsOf("undoWorkflowTemplate")).toEqual([[BACK]]);
    expect(callsOf("editWorkflow").length).toBe(1);
  });

  test("a change in a profile's own diagram asks nothing", async () => {
    await showGuarded({ kind: "profile", id: WORK });
    replaces(HOME);
    await chooseEndInList();
    await press(screen.getByRole("button", { name: "Delete Box" }));
    expect(callsOf("getWorkflowsReplacedBy")).toEqual([]);
    expect(callsOf("editWorkflow").length).toBe(1);
  });
});

describe("the templates", () => {
  const showWithTemplates = async (
    scope:
      | typeof DEFAULTS_SCOPE
      | { kind: "profile"; id: string } = DEFAULTS_SCOPE,
  ) => {
    await show({ scope });
    await openPanel("template");
    mockCommand("applyWorkflowTemplate", async () => ok(TEMPLATE_UNDO));
    mockCommand("undoWorkflowTemplate", async () => ok(null));
  };

  test("are offered by what they do, each a button of its own", async () => {
    await showWithTemplates();
    const group = inPanel().getByRole("group");
    expect(
      within(group)
        .getAllByRole("button")
        .map((button) => button.textContent),
    ).toEqual(TEMPLATE_NAMES);
    expect(rawTextIn()).toEqual([]);
  });

  test("ask before one replaces the workflow, and Cancel changes nothing", async () => {
    await showWithTemplates();
    await press(screen.getByRole("button", { name: TEMPLATE_NAMES[2] }));
    expect(callsOf("applyWorkflowTemplate")).toEqual([]);
    const ask = screen.getByRole("alertdialog");
    expect(ask.textContent ?? "").toContain(TEMPLATE_NAMES[2]);
    expect(ask.textContent ?? "").toContain("Undo brings");
    await press(within(ask).getByRole("button", { name: "Cancel" }));
    expect(callsOf("applyWorkflowTemplate")).toEqual([]);
    expect(screen.queryByRole("alertdialog") === null).toBe(true);
  });

  test("one confirmed makes the layer's workflow from it, and Undo takes it back", async () => {
    const profile = { kind: "profile" as const, id: WORK };
    await showWithTemplates(profile);
    await press(screen.getByRole("button", { name: TEMPLATE_NAMES[2] }));
    await press(screen.getByRole("button", { name: "Use Template" }));
    expect(callsOf("applyWorkflowTemplate")).toEqual([
      [profile, "separate_keys"],
    ]);
    expect(message()).toBe(
      "The workflow is made from the template. ⌃⇧I starts a spoken instruction.",
    );
    const undo = screen.getAllByRole("button", { name: "Undo" })[0];
    expect(undo.hasAttribute("disabled")).toBe(false);
    await press(undo);
    expect(callsOf("undoWorkflowTemplate")).toEqual([[TEMPLATE_UNDO]]);
    expect(callsOf("editWorkflow")).toEqual([]);
    expect(message()).toBe("Undone.");
    expect(
      screen
        .getAllByRole("button", { name: "Undo" })[0]
        .hasAttribute("disabled"),
    ).toBe(true);
  });

  // A circle is a number and an exit's steps are named by its id: both may
  // mean something else in the workflow that takes the place of the one
  // before.
  for (const replacedBy of ["Use Template", "Undo", "Starting Picture"]) {
    test(`an exit begun at a circle goes with the workflow it was begun in: "${replacedBy}"`, async () => {
      await showWithTemplates({ kind: "profile", id: WORK });
      const click = async (name: string) => {
        if (name !== "Undo" && !panelOpen()) await openPanel("template");
        await press(screen.getByRole("button", { name }));
      };
      const replace = async () => {
        if (replacedBy === "Use Template") await click(TEMPLATE_NAMES[2]);
        await click(replacedBy);
        // In a profile with a workflow of its own the page asks first.
        if (replacedBy === "Starting Picture")
          await click("Back to the Defaults'");
      };
      if (replacedBy === "Undo") {
        await click(TEMPLATE_NAMES[2]);
        await click("Use Template");
      }
      const circle = async () => {
        await clickOn(
          svg().querySelector('[data-state]:not([data-state="0"]) circle')!,
        );
        expect(screen.queryByTestId("workflow-add") === null).toBe(true);
        await addBox();
      };
      const form = () => screen.getByTestId("workflow-add");
      await circle();
      const fresh = form().textContent;
      await press(within(form()).getByRole("button", { name: "Choose Key" }));
      await pressKeys("ControlLeft", "KeyE");
      expect(form().textContent === fresh).toBe(false);

      await replace();
      expect(screen.queryByTestId("workflow-add") === null).toBe(true);
      expect(message()).toEndWith(
        "The key you had begun wasn't added: another workflow is here now.",
      );
      expect(screen.queryByTestId("workflow-begun") === null).toBe(true);
      await circle();
      expect(form().textContent).toBe(fresh);
    });
  }

  test("a refusal is said, and nothing is to undo", async () => {
    await showWithTemplates();
    mockCommand("applyWorkflowTemplate", async () =>
      err("template:conflict:start_key:start"),
    );
    await press(screen.getByRole("button", { name: TEMPLATE_NAMES[0] }));
    await press(screen.getByRole("button", { name: "Use Template" }));
    // It is said where it was chosen, and another one may do.
    expect(inPanel().getByTestId("workflow-message").textContent).toBe(
      "The template couldn't be used.",
    );
    expect(
      screen
        .getAllByRole("button", { name: "Undo" })[0]
        .hasAttribute("disabled"),
    ).toBe(true);
  });

  test("name the instruction's key as Windows writes it", async () => {
    setOsType("windows");
    await showWithTemplates();
    await press(screen.getByRole("button", { name: TEMPLATE_NAMES[1] }));
    await press(screen.getByRole("button", { name: "Use Template" }));
    expect(callsOf("applyWorkflowTemplate")).toEqual([
      [DEFAULTS_SCOPE, "one_key_tap_post_processes"],
    ]);
    expect(message()).toContain("Ctrl+Shift+I");
  });

  test("in German, with no raw keys", async () => {
    await switchTestLanguage("de");
    await showWithTemplates();
    await press(
      screen.getByRole("button", {
        name: i18n.t("settings.workflow.templates.names.separate_keys"),
      }),
    );
    expect(screen.getByRole("alertdialog").textContent ?? "").toContain(
      "Rückgängig",
    );
    expect(rawTextIn()).toEqual([]);
    await switchTestLanguage("en");
  });
});
