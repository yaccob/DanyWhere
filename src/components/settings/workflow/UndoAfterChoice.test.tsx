// DanyWhere: "Undo" on the page "Workflow" once when a dictation is
// post-processed was chosen since. What an "Undo" puts back is the whole
// workflow of then, that choice in it, so the page offers none from before
// the choice as stored; the choice's own, after the question, is the only
// one left.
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
  others_unheard: null,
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

const undoButton = () => screen.getByRole("button", { name: "Undo" });
const undoable = () => !undoButton().hasAttribute("disabled");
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
      name: /^Change Key: /,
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
const asksFirst = () =>
  mockCommand("getWorkflowsReplacedBy", async () => ({
    layers: [WORK],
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

    test("after the question leaves its own Undo alone", async () => {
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
      expect(undoable()).toBe(false);
      expect(edits().length).toBe(1);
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
      expect(undoable()).toBe(false);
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
