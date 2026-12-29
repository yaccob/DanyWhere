// DanyWhere: "Undo" on the page "Workflow" once when a dictation is
// post-processed was chosen since. What an "Undo" puts back is the whole
// workflow of then, that choice in it. A choice with an undo of its own, one
// that went into the drawn workflow or replaced it, is taken back first, and
// then what was changed before it can be too (user, 2026-12-28: "Rückgängig"
// was promised for a key taken away and gone after the choice). After any
// other choice the page offers none from before it.
import { useState } from "react";
import { describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type {
  AppSettings,
  EditableExit,
  JsonValue,
  PostProcessMode,
  PreviousWorkflow,
  WorkflowEditing,
  WorkflowView,
} from "@/bindings";
import { SettingsScopeProvider } from "@/components/settings/profiles/scope/SettingsScope";
import { WorkflowGuard } from "@/components/shared/WorkflowGuard";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { useSettingsStore } from "@/stores/settingsStore";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import {
  press,
  pressKeys,
  renderPage,
  setBackendSettings,
  settle,
  withValue,
} from "@/test/render";
import { inPanel, openPanel, panelButton } from "@/test/workflowPanels";
import en from "@/i18n/locales/en/translation.json";
import { WorkflowSettings } from "./WorkflowSettings";
import stored from "./testdata/views.json";

setDefaultTimeout(30_000);

const WORK = "profile_1795300000001";
const IN_WORK: Scope = { kind: "profile", id: WORK };
const VIEW = (stored as unknown as Record<string, WorkflowView>)[
  "factory-macos"
];
const FACTORY = {
  earlier_dictations: false,
  pieces: {
    text: { along: true, after: "disabled" },
    context: { along: true, after: "kept" },
  },
};
/** The exits of the view, as the page may change them. */
const exits = (): EditableExit[] => {
  const { transitions, states } = VIEW.diagram;
  const found = new Map<string, EditableExit>();
  for (const { exit, from, to, on, keys, steps } of transitions)
    if (exit && !found.has(exit))
      found.set(exit, {
        id: exit,
        from: states[from].circle,
        on,
        keys,
        ms: null,
        to: to === null ? 0 : states[to].circle,
        steps: steps.map((step) => ({ do: step.action })),
        pieces: null,
        end: steps.some((step) => step.action === "stop_recording")
          ? `end-${exit}`
          : null,
        phase: states[from].circle === 0 ? "idle" : "text",
        entry: null,
      });
  return [...found.values()];
};
const EXITS = exits();
const EDITING: WorkflowEditing = {
  editable: true,
  runs: true,
  changed: false,
  hold_ms: VIEW.hold_ms,
  own_entries: 0,
  circles: [...new Set([0, ...EXITS.flatMap(({ from, to }) => [from, to])])],
  circle_names: [],
  keys_at: [],
  exits: EXITS,
  defaults: FACTORY,
  factory: FACTORY,
  parameters: [],
};
const PREVIOUS: PreviousWorkflow = {
  id: "5f1c",
  at_ms: null,
  changes: {
    keys: ["f5"],
    commands: false,
    hold_ms: null,
    defaults: false,
    mode: "always",
    follows_again: false,
    names: [],
    otherwise: false,
  },
  missing: [],
  blocked: null,
};
/** What takes back the key's change, numbered, and the state brought back. */
const undoOfEdit = (n: number) => ({ op: "replace", n });
const undoOfRestore = { layer: "restored" };
const undoOfChoice = [{ layer: "chosen" }];

/** Goes to another layer, on the page as it is. */
let goTo: (scope: Scope) => void = () => {};
const Page = ({ first }: { first: Scope }) => {
  const [scope, setScope] = useState(first);
  goTo = setScope;
  return (
    <SettingsScopeProvider scope={scope}>
      <WorkflowSettings />
      <WorkflowGuard />
    </SettingsScopeProvider>
  );
};

/** The page, over a backend that stores the choice where it is made and
 * puts it back as the program does. */
const show = async (scope: Scope, mode: PostProcessMode) => {
  let now: AppSettings = settingsWith({
    defaults: { post_process_mode: mode },
    profiles: [{ id: WORK, name: "Work" }],
  });
  const store = (value: unknown, of: Scope = scope) => {
    now = withValue(now, of, "post_process_mode", value);
    setBackendSettings(now);
    // Told of as `SettingsChanged` is, once the command has answered.
    setTimeout(() => void useSettingsStore.getState().refreshSettings(), 0);
  };
  mockCommand("getWorkflowView", async () => ok(structuredClone(VIEW)));
  mockCommand("getWorkflowEditing", async () => structuredClone(EDITING));
  mockCommand("getPreviousWorkflow", async () => ok(PREVIOUS));
  let edits = 0;
  mockCommand("editWorkflow", async () => {
    edits += 1;
    return ok({
      told: { kind: "changed" as const },
      undo: undoOfEdit(edits) as unknown as JsonValue,
    });
  });
  mockCommand("restorePreviousWorkflow", async () => {
    store("always");
    return ok(undoOfRestore as unknown as JsonValue);
  });
  await renderPage(<Page first={scope} />, { settings: now, scope });
  mockCommand("setProfileValue", async (of, _field, value) => {
    store(value, of);
    return ok(null);
  });
  mockCommand("undoWorkflowTemplate", async () => {
    store(mode);
    return ok(null);
  });
  await waitFor(
    () => expect(panelButton("defaults") !== undefined).toBe(true),
    { timeout: 10_000 },
  );
  await screen.findByTestId("workflow-picture", {}, { timeout: 10_000 });
  await settle();
  return { store };
};

const undoButton = () => screen.getAllByRole("button", { name: "Undo" })[0];
const undoable = () => undoButton().getAttribute("aria-disabled") !== "true";
const closePanel = () =>
  press(inPanel().getAllByRole("button", { name: "Close" })[0]);
const choose = async (name: "Never" | "On Request" | "Always") => {
  await openPanel("postProcess");
  await press(inPanel().getByRole("button", { name }));
  await settle();
};
const mode = () => panelButton("postProcess").textContent ?? "";

/** Gives the end of a text recording another key, in its field. */
const changeKey = async (code: string) => {
  if (!screen.queryByTestId("workflow-list")?.closest("details")?.open)
    await press(screen.getByText("As a List"));
  const row = within(screen.getByTestId("workflow-list"))
    .getAllByRole("row")
    .find(
      ({ textContent }) =>
        (textContent ?? "").includes("finish text recording") &&
        (textContent ?? "").includes("back to rest"),
    )!;
  await press(within(row).getByRole("button", { name: /^Change “/ }));
  await press(
    within(screen.getByTestId("workflow-box")).getByRole("button", {
      name: /^Change Key \(Press and Release\): /,
    }),
  );
  await pressKeys("ControlLeft", code);
  await settle();
};
const bringBack = async () => {
  await openPanel("template");
  await press(screen.getByRole("button", { name: "Previous State" }));
  await press(
    within(screen.getByTestId("workflow-previous")).getByRole("button", {
      name: "Bring Back",
    }),
  );
  await settle();
};
/** ⌘Z, which takes back as the button does. */
const undoneByKeys = async () => {
  await act(async () => {
    fireEvent.keyDown(window, { code: "KeyZ", key: "z", metaKey: true });
  });
  await settle();
};
const edits = () => callsOf("editWorkflow").map(([, edit]) => edit);
/** The choice goes into the drawn workflow of the layer. */
const goesIn = () =>
  mockCommand("getWorkflowsReplacedBy", async () => ({
    layers: [],
    follows: [],
    carried: [WORK],
    undo: undoOfChoice as unknown as JsonValue,
  }));
/** Begins a key in the form of a new box at the state with a running recording. */
const beginKey = async () => {
  const state = [
    ...screen
      .getByTestId("workflow-picture")
      .querySelectorAll("svg [data-state] circle"),
  ][0];
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(state, where);
    fireEvent.pointerUp(state, where);
  });
  await settle();
  const circle = () => within(screen.getByTestId("workflow-circle"));
  await press(circle().getByRole("button", { name: "Add a Box" }));
  await press(circle().getByRole("button", { name: /^Choose Key/ }));
  await pressKeys("F9");
  await settle();
  expect(begun()).toContain("F9");
};
/** What the open field at a state holds; null where none is open. */
const begun = () =>
  screen.queryByTestId("workflow-circle")?.textContent ?? null;
const asksFirst = (of: Scope = IN_WORK) =>
  mockCommand("getWorkflowsReplacedBy", async () => ({
    layers: [of.kind === "profile" ? of.id : "default"],
    follows: [],
    undo: undoOfChoice as unknown as JsonValue,
  }));
const answer = async (name: "Replace" | "Cancel") => {
  await press(
    within(
      screen.getByRole("dialog", { name: "Replace the changed workflow?" }),
    ).getByRole("button", { name }),
  );
  await settle();
};

for (const [layer, scope] of [
  ["the defaults", DEFAULTS_SCOPE],
  ["a profile", IN_WORK],
] as const)
  describe(`when to post-process, chosen since in ${layer}`, () => {
    test("leaves no Undo of a key changed before", async () => {
      await show(scope, "always");
      await changeKey("KeyE");
      expect(undoable()).toBe(true);
      await choose("On Request");
      expect(mode()).toContain("On Request");
      await closePanel();
      expect(undoable()).toBe(false);
      await undoneByKeys();
      expect(edits().length).toBe(1);
      expect(callsOf("undoWorkflowTemplate")).toEqual([]);
    });

    test("leaves no Undo of a state brought back before", async () => {
      await show(scope, "with_instruction_key");
      await bringBack();
      expect(mode()).toContain("Always");
      expect(undoable()).toBe(true);
      await choose("Never");
      await closePanel();
      expect(undoable()).toBe(false);
      await undoneByKeys();
      expect(callsOf("undoWorkflowTemplate")).toEqual([]);
      expect(mode()).toContain("Never");
    });

    test("after the question is taken back first, and then the key changed before", async () => {
      await show(scope, "always");
      await changeKey("KeyE");
      asksFirst();
      await choose("Never");
      await answer("Replace");
      expect(mode()).toContain("Never");
      expect(undoable()).toBe(true);
      await press(undoButton());
      await settle();
      expect(callsOf("undoWorkflowTemplate")).toEqual([
        [undoOfChoice as unknown as JsonValue],
      ]);
      expect(mode()).toContain("Always");
      expect(edits().length).toBe(1);
      expect(undoable()).toBe(true);
      // No other layer's workflow is in the way of this one.
      mockCommand("getWorkflowsReplacedBy", async () => ({
        layers: [],
        follows: [],
        undo: [] as unknown as JsonValue,
      }));
      await press(undoButton());
      await settle();
      expect(edits().slice(1)).toEqual([undoOfEdit(1) as unknown as JsonValue]);
      expect(callsOf("undoWorkflowTemplate").length).toBe(1);
      expect(undoable()).toBe(false);
    });

    test("that goes into the drawn workflow asks nothing and is taken back in one step", async () => {
      await show(scope, "always");
      await changeKey("KeyE");
      mockCommand("getWorkflowsReplacedBy", async () => ({
        layers: [],
        follows: [],
        carried: [WORK],
        undo: undoOfChoice as unknown as JsonValue,
      }));
      await choose("On Request");
      expect(screen.queryByText("Replace the changed workflow?") === null).toBe(
        true,
      );
      expect(mode()).toContain("On Request");
      await closePanel();
      expect(undoable()).toBe(true);
      await press(undoButton());
      await settle();
      expect(callsOf("undoWorkflowTemplate")).toEqual([
        [undoOfChoice as unknown as JsonValue],
      ]);
      expect(mode()).toContain("Always");
      // What was changed before it is the next step.
      expect(undoable()).toBe(true);
      await undoneByKeys();
      expect(edits().slice(1)).toEqual([undoOfEdit(1) as unknown as JsonValue]);
      expect(undoable()).toBe(false);
    });

    test("three choices in a row are each taken back, down to the first change", async () => {
      await show(scope, "always");
      await changeKey("KeyE");
      goesIn();
      await choose("On Request");
      await closePanel();
      await choose("Always");
      await closePanel();
      await choose("On Request");
      await closePanel();
      for (let left = 3; left > 0; left--) {
        expect(callsOf("undoWorkflowTemplate").length).toBe(3 - left);
        await press(undoButton());
        await settle();
      }
      expect(edits().length).toBe(1);
      await press(undoButton());
      await settle();
      expect(edits().slice(1)).toEqual([undoOfEdit(1) as unknown as JsonValue]);
      expect(undoable()).toBe(false);
    });

    test("without an undo of its own ends those before it, also after one that had one", async () => {
      await show(scope, "always");
      await changeKey("KeyE");
      goesIn();
      await choose("On Request");
      expect(undoable()).toBe(true);
      mockCommand("getWorkflowsReplacedBy", async () => ({
        layers: [],
        follows: [],
        undo: undoOfChoice as unknown as JsonValue,
      }));
      await choose("Never");
      await closePanel();
      expect(undoable()).toBe(false);
    });

    test("leaves a key begun in the open form, where it goes into the drawn workflow", async () => {
      await show(scope, "never");
      await beginKey();
      goesIn();
      await choose("On Request");
      await closePanel();
      expect(mode()).toContain("On Request");
      expect(begun()).toContain("F9");
      expect(document.body.textContent).not.toContain(
        en.settings.workflow.edit.told.begunGone,
      );
    });

    test("that replaces the workflow says that a key begun wasn't added", async () => {
      await show(scope, "never");
      await beginKey();
      asksFirst(scope);
      await choose("On Request");
      await answer("Replace");
      await closePanel();
      expect(begun()).toBe(null);
      expect(document.body.textContent).toContain(
        en.settings.workflow.edit.told.begunGone,
      );
    });

    test("that replaces it with nothing begun says nothing of one", async () => {
      await show(scope, "never");
      asksFirst(scope);
      await choose("On Request");
      await answer("Replace");
      await closePanel();
      expect(document.body.textContent).not.toContain(
        en.settings.workflow.edit.told.begunGone,
      );
    });

    test("leaves a change made after it its Undo, and only that one", async () => {
      await show(scope, "always");
      await changeKey("KeyE");
      await choose("On Request");
      await closePanel();
      await changeKey("KeyJ");
      expect(undoable()).toBe(true);
      await press(undoButton());
      await settle();
      expect(edits().slice(2)).toEqual([undoOfEdit(2) as unknown as JsonValue]);
      expect(undoable()).toBe(false);
      expect(mode()).toContain("On Request");
    });
  });

describe("what leaves every Undo", () => {
  test("no choice at all: each change is taken back, newest first", async () => {
    await show(DEFAULTS_SCOPE, "always");
    await changeKey("KeyE");
    await changeKey("KeyJ");
    // Another setting stored since is no choice of when.
    await act(async () => useSettingsStore.getState().refreshSettings());
    await press(undoButton());
    await settle();
    await press(undoButton());
    await settle();
    expect(edits().slice(2)).toEqual(
      [2, 1].map((n) => undoOfEdit(n) as unknown as JsonValue),
    );
    expect(undoable()).toBe(false);
  });

  test("a state brought back, which may bring its own choice: that and the change before are taken back", async () => {
    await show(DEFAULTS_SCOPE, "with_instruction_key");
    await changeKey("KeyE");
    await bringBack();
    expect(mode()).toContain("Always");
    await press(undoButton());
    await settle();
    expect(callsOf("undoWorkflowTemplate").length).toBe(1);
    expect(mode()).toContain("On Request");
    expect(undoable()).toBe(true);
    await press(undoButton());
    await settle();
    expect(edits().slice(1)).toEqual([undoOfEdit(1) as unknown as JsonValue]);
  });

  test("a choice the program refused", async () => {
    await show(DEFAULTS_SCOPE, "always");
    await changeKey("KeyE");
    mockCommand("setProfileValue", async () => err("not stored"));
    await choose("Never");
    expect(callsOf("setProfileValue").length).toBe(1);
    expect(mode()).toContain("Always");
    await closePanel();
    expect(undoable()).toBe(true);
  });

  test("a no to the question", async () => {
    await show(DEFAULTS_SCOPE, "always");
    await changeKey("KeyE");
    asksFirst();
    await choose("Never");
    await answer("Cancel");
    expect(callsOf("setProfileValue")).toEqual([]);
    expect(undoable()).toBe(true);
  });
});

test("a choice made elsewhere, in the defaults a profile follows, leaves none either", async () => {
  const { store } = await show(IN_WORK, "always");
  await changeKey("KeyE");
  expect(undoable()).toBe(true);
  store("never", DEFAULTS_SCOPE);
  await settle();
  expect(mode()).toContain("Never");
  expect(undoable()).toBe(false);
});

// The program knows the choice in force before this window has read it.
describe("an Undo the program turns down for another choice", () => {
  const turnedDown = async () => {
    const before = document.body.textContent ?? "";
    expect(before).toContain("Undo");
    await press(undoButton());
    await settle();
    expect(undoable()).toBe(false);
    const text = document.body.textContent ?? "";
    expect(text).not.toContain("Undone.");
    expect(text).not.toContain("changed-since");
    expect(text).not.toContain(en.settings.workflow.edit.failed);
  };

  test("goes with those before it, and nothing is said of a failure", async () => {
    await show(DEFAULTS_SCOPE, "always");
    await changeKey("KeyE");
    await changeKey("KeyJ");
    mockCommand("editWorkflow", async () => err("changed-since"));
    await turnedDown();
    expect(edits().length).toBe(3);
  });

  test("goes too where it brings back what was replaced", async () => {
    await show(DEFAULTS_SCOPE, "with_instruction_key");
    await changeKey("KeyE");
    await bringBack();
    mockCommand("undoWorkflowTemplate", async () => err("changed-since"));
    await turnedDown();
    expect(edits().length).toBe(1);
  });

  test("stays where it was turned down for something else, and that is said", async () => {
    await show(DEFAULTS_SCOPE, "with_instruction_key");
    await bringBack();
    mockCommand("undoWorkflowTemplate", async () => err("not stored"));
    await press(undoButton());
    await settle();
    expect(undoable()).toBe(true);
    expect(document.body.textContent).toContain(
      en.settings.workflow.edit.failed,
    );
  });
});

describe("an Undo of a profile that has the defaults' choice", () => {
  const go = async (scope: Scope) => {
    await act(async () => goTo(scope));
    await settle();
  };

  for (const to of ["On Request", "Never"] as const)
    test(`is gone once the defaults' was made ${to} on their page`, async () => {
      await show(IN_WORK, "always");
      await changeKey("KeyE");
      expect(undoable()).toBe(true);
      await go(DEFAULTS_SCOPE);
      await choose(to);
      await settle();
      await go(IN_WORK);
      expect(mode()).toContain(to);
      expect(undoable()).toBe(false);
      await undoneByKeys();
      expect(edits().length).toBe(1);
    });

  test("goes where it was asked for before the window read the defaults' new choice", async () => {
    const { store } = await show(IN_WORK, "always");
    await changeKey("KeyE");
    mockCommand("editWorkflow", async () => {
      store("with_instruction_key", DEFAULTS_SCOPE);
      return err("changed-since");
    });
    await press(undoButton());
    await settle();
    expect(mode()).toContain("On Request");
    expect(undoable()).toBe(false);
    expect(document.body.textContent).not.toContain(
      en.settings.workflow.edit.failed,
    );
    expect(edits().length).toBe(2);
  });
});
