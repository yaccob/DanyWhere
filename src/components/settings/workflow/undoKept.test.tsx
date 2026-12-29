// DanyWhere: "Undo" and "Redo" on the page "Workflow" outlive the page: another page,
// another profile and back leave every step (`workflowStepsStore.ts`), and a
// change from elsewhere ends them, which the grey button says. The program's
// side is `pretendCore.ts`, which takes an undo only where its change is what
// stands there, as `workflow/stored/since.rs` does.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import { useState } from "react";
import type {
  AppSettings,
  JsonValue,
  PlannedChange,
  PreviousWorkflow,
} from "@/bindings";
import { SettingsScopeProvider } from "@/components/settings/profiles/scope/SettingsScope";
import { MOST_KEPT } from "@/lib/stepHistory";
import { DEFAULTS_SCOPE, placeOfScope, type Scope } from "@/lib/profileScope";
import { useSettingsStore } from "@/stores/settingsStore";
import {
  addStep,
  historyOf,
  useWorkflowSteps,
} from "@/stores/workflowStepsStore";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import {
  press,
  renderPage,
  setBackendSettings,
  settle,
  withValue,
} from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { guardWorkflows } from "@/stores/workflowGuardStore";
import { openPanel } from "@/test/workflowPanels";
import { rawTextIn } from "@/test/visible";
import i18n from "i18next";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { changeInWords } from "./changeWords";
import en from "@/i18n/locales/en/translation.json";
import {
  editedBy,
  editingOf,
  foreseenBy,
  NOTHING_YET,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";
import type { WorkflowEdit } from "./workflowEdits";
import { WorkflowSettings } from "./WorkflowSettings";

setDefaultTimeout(120_000);
afterEach(cleanup);

const WORK = "profile_1795300000001";
const IN_WORK: Scope = { kind: "profile", id: WORK };
const SAYS = {
  none: en.settings.workflow.undo.none,
  changed: en.settings.workflow.undo.changed.replace(
    "{{mode}}",
    en.settings.postProcessing.mode.title,
  ),
};

const adding = (
  from: number,
  on: string,
  keys: string,
  to: number,
  does = "",
): WorkflowEdit => ({
  op: "add_exit",
  from: { circle: from },
  on,
  keys,
  to: { circle: to },
  steps: does
    .split(" ")
    .filter(Boolean)
    .map((action) => ({ do: action })),
  like: null,
});
const made = (was: Pretended, edits: WorkflowEdit[]): Pretended => {
  const result = editedBy(was, { op: "several", edits });
  if (typeof result === "string") throw new Error(result);
  return result;
};
const SPACE = [
  adding(0, "press", "space", 1, "start_recording"),
  adding(1, "release", "space", 2),
  adding(2, "press", "space", 3, "stop_recording recognize history insert"),
  adding(3, "release", "space", 0),
];
const branch = (key: string, circle: number) => [
  adding(0, "press", key, circle),
  adding(circle, "release", key, 0),
];
/** The space bar records and inserts; F6 and F7 are branches of their own. */
const PLAN = made(NOTHING_YET, [
  ...SPACE,
  ...branch("f6", 4),
  ...branch("f7", 5),
]);
/** What something else than the page makes of it: F9 in the place of F6. */
const OTHER = made(NOTHING_YET, [
  ...SPACE,
  ...branch("f7", 4),
  ...branch("f9", 5),
]);

/** The program: each layer's workflow, and the settings that hold it. */
let stored: Record<string, Pretended> = {};
let settings: AppSettings;
const tell = () =>
  act(async () => {
    setBackendSettings(settings);
    await useSettingsStore.getState().refreshSettings();
  });
const put = (scope: Scope, next: Pretended) => {
  stored = { ...stored, [placeOfScope(scope)]: next };
  settings = withValue(settings, scope, "workflow", next);
  setBackendSettings(settings);
};
type Back = { left: string; back: Pretended };
const isUndo = (edit: unknown): edit is Back =>
  typeof edit === "object" && edit !== null && "back" in edit;
const tried = (scope: Scope, edit: unknown): Pretended | string => {
  const now = stored[placeOfScope(scope)];
  if (!isUndo(edit)) return editedBy(now, edit as WorkflowEdit);
  return edit.left === JSON.stringify(now) ? edit.back : "changed-since";
};
const answers = () => {
  mockCommand("getWorkflowView", async (scope) =>
    ok(viewOf(stored[placeOfScope(scope)])),
  );
  mockCommand("getWorkflowEditing", async (scope) =>
    editingOf(stored[placeOfScope(scope)]),
  );
  mockCommand("checkWorkflowEdit", async (scope, edit) => {
    const next = tried(scope, edit);
    return typeof next === "string" ? next : null;
  });
  mockCommand("foreseeWorkflowEdit", async (scope, edit) =>
    foreseenBy(stored[placeOfScope(scope)], edit as unknown as WorkflowEdit),
  );
  mockCommand("editWorkflow", async (scope, edit) => {
    const back = stored[placeOfScope(scope)];
    const next = tried(scope, edit);
    if (typeof next === "string") return err(next);
    put(scope, next);
    setTimeout(() => void useSettingsStore.getState().refreshSettings(), 0);
    return ok({
      told: { kind: "changed" as const },
      undo: { left: JSON.stringify(next), back } as unknown as JsonValue,
    });
  });
};

/** The window: the page of a layer, or another page. */
let goTo: (to: Scope | null) => void = () => {};
const Window = ({ first }: { first: Scope }) => {
  const [at, go] = useState<Scope | null>(first);
  goTo = go;
  return at === null ? (
    <main />
  ) : (
    <SettingsScopeProvider scope={at}>
      <WorkflowSettings />
    </SettingsScopeProvider>
  );
};
const go = async (to: Scope | null) => {
  await act(async () => goTo(to));
  await settle();
  if (to)
    await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
};
const show = async (
  scope: Scope = DEFAULTS_SCOPE,
  os: "macos" | "windows" | "linux" = "macos",
) => {
  setOsType(os);
  stored = { [placeOfScope(DEFAULTS_SCOPE)]: PLAN, [WORK]: PLAN };
  settings = settingsWith({ profiles: [{ id: WORK, name: "Work" }] });
  for (const each of [DEFAULTS_SCOPE, IN_WORK])
    settings = withValue(settings, each, "workflow", PLAN);
  answers();
  await renderPage(<Window first={scope} />, { settings, scope });
  await screen.findByTestId("workflow-picture", {}, { timeout: 60_000 });
  await settle();
};
const picture = () =>
  screen.getByTestId("workflow-picture").querySelector("svg")!;
/** The picture as the drawer wrote it, once the person goes on elsewhere:
 * neither the last change nor where the keyboard stands is marked. */
const drawn = async () => {
  await act(async () => {
    fireEvent.pointerDown(document.body);
    (document.activeElement as HTMLElement | null)?.blur();
  });
  await settle();
  return picture().outerHTML;
};
const has = (key: string) => (picture().textContent ?? "").includes(key);
/** The branch of `key` goes, by its own field. */
const removeBranch = async (key: string) => {
  const box = [...picture().querySelectorAll("[data-box]")].find((one) =>
    (one.textContent ?? "").includes(key),
  )!;
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(box.querySelector("rect")!, where);
    fireEvent.pointerUp(box.querySelector("rect")!, where);
  });
  await settle();
  await press(
    within(screen.getByTestId("workflow-field")).getByRole("button", {
      name: /^Remove (Key|Box)$/,
    }),
  );
  await settle();
  expect(has(key)).toBe(false);
};
const button = (name = "Undo") => screen.getByRole("button", { name });
const grey = (name?: string) =>
  button(name).getAttribute("aria-disabled") === "true";
const undo = async () => {
  await press(button());
  await settle();
};
const redo = async () => {
  await press(button("Redo"));
  await settle();
};
const said = () => screen.getByTestId("workflow-message").textContent;
const why = (name?: string) =>
  document.getElementById(button(name).getAttribute("aria-describedby") ?? "")
    ?.textContent;

test("a branch deleted, another page and back: Undo brings it back, the picture letter for letter", async () => {
  await show();
  const before = await drawn();
  await removeBranch("F6");
  await go(null);
  expect(screen.queryByTestId("workflow-picture") === null).toBe(true);
  await go(DEFAULTS_SCOPE);
  expect(has("F6")).toBe(false);
  expect(grey()).toBe(false);
  await undo();
  expect((await drawn()) === before).toBe(true);
  expect(grey()).toBe(true);
  expect(button().title).toBe(`Undo (⌘Z)\n${SAYS.none}`);
  expect(rawTextIn()).toEqual([]);
});

test("each workflow has its own steps, newest first, whatever was shown meanwhile", async () => {
  await show();
  await removeBranch("F6");
  await go(IN_WORK);
  expect(grey()).toBe(true);
  await removeBranch("F7");
  await go(DEFAULTS_SCOPE);
  await removeBranch("F7");
  await go(null);
  await go(IN_WORK);
  await undo();
  expect(has("F7")).toBe(true);
  expect(grey()).toBe(true);
  await go(DEFAULTS_SCOPE);
  await undo();
  expect([has("F6"), has("F7")]).toEqual([false, true]);
  await undo();
  expect([has("F6"), has("F7")]).toEqual([true, true]);
  expect(grey()).toBe(true);
});

test("a change answered once the page was left is a step of its workflow", async () => {
  await show();
  let answer = () => {};
  const waits = new Promise<void>((done) => (answer = done));
  const next = OTHER;
  mockCommand("editWorkflow", async () => {
    await waits;
    put(DEFAULTS_SCOPE, next);
    return ok({
      told: { kind: "changed" as const },
      undo: {
        left: JSON.stringify(next),
        back: PLAN,
      } as unknown as JsonValue,
    });
  });
  const box = [...picture().querySelectorAll("[data-box]")].find((one) =>
    (one.textContent ?? "").includes("F6"),
  )!;
  await act(async () => {
    const where = { button: 0, clientX: 10, clientY: 10 };
    fireEvent.pointerDown(box.querySelector("rect")!, where);
    fireEvent.pointerUp(box.querySelector("rect")!, where);
  });
  await settle();
  await press(screen.getByRole("button", { name: /^Remove (Key|Box)$/ }));
  await go(null);
  await act(async () => answer());
  await tell();
  await go(DEFAULTS_SCOPE);
  expect(grey()).toBe(false);
  answers();
  await undo();
  expect(stored[placeOfScope(DEFAULTS_SCOPE)] === PLAN).toBe(true);
});

describe("a change from elsewhere ends the steps, and nothing of it is lost", () => {
  /** What was changed is there still, and "Undo" says why it does nothing. */
  const ends = async (text: string = SAYS.changed) => {
    const now = stored[placeOfScope(DEFAULTS_SCOPE)];
    const sent = callsOf("editWorkflow").length;
    expect(grey()).toBe(true);
    // The keyboard and a screen reader reach it.
    expect(button().hasAttribute("disabled")).toBe(false);
    expect(why()).toBe(text);
    expect(button().title).toBe(`Undo (⌘Z)\n${text}`);
    await undo();
    expect(said()).toBe(text);
    expect(callsOf("editWorkflow").length).toBe(sent);
    expect(stored[placeOfScope(DEFAULTS_SCOPE)] === now).toBe(true);
    expect(rawTextIn()).toEqual([]);
  };
  const elsewhere = () => put(DEFAULTS_SCOPE, OTHER);

  for (const [name, page] of [
    ["while another page is shown", null],
    ["while the page is shown", DEFAULTS_SCOPE],
  ] as const)
    test(`the workflow, as by a list of keys or an import, ${name}`, async () => {
      await show();
      await removeBranch("F6");
      if (!page) await go(null);
      elsewhere();
      await tell();
      if (!page) await go(DEFAULTS_SCOPE);
      await settle();
      await ends();
      expect(has("F9")).toBe(true);
    });

  test("when a dictation is post-processed, chosen on another page", async () => {
    await show();
    await removeBranch("F6");
    await go(null);
    settings = withValue(
      settings,
      DEFAULTS_SCOPE,
      "post_process_mode",
      "never",
    );
    await tell();
    await go(DEFAULTS_SCOPE);
    await ends();
  });

  test("before the window has read it: the program turns the undo down, and the page says why", async () => {
    await show();
    await removeBranch("F6");
    elsewhere();
    expect(grey()).toBe(false);
    await undo();
    expect(said()).toBe(SAYS.changed);
    await settle();
    await ends();
  });

  test("the steps before it are gone, those after it are taken back", async () => {
    await show();
    await removeBranch("F6");
    elsewhere();
    await tell();
    await settle();
    await removeBranch("F7");
    expect(grey()).toBe(false);
    await undo();
    expect([has("F6"), has("F7"), has("F9")]).toEqual([false, true, true]);
    await ends();
  });

  test("a profile deleted and brought back", async () => {
    await show(IN_WORK);
    await removeBranch("F6");
    await go(null);
    const { profiles } = settings;
    settings = { ...settings, profiles: [] };
    await tell();
    settings = { ...settings, profiles };
    await tell();
    await go(IN_WORK);
    expect(grey()).toBe(true);
    expect(why()).toBe(SAYS.changed);
    expect(has("F6")).toBe(false);
  });

  test("a change of another setting ends nothing", async () => {
    await show();
    await removeBranch("F6");
    await go(null);
    settings = { ...settings, audio_feedback: !settings.audio_feedback };
    await tell();
    await go(DEFAULTS_SCOPE);
    await undo();
    expect(has("F6")).toBe(true);
  });
});

test(`${MOST_KEPT} steps of each workflow are kept, the newest`, async () => {
  await show();
  for (let n = 0; n < MOST_KEPT + 5; n++)
    await act(async () =>
      addStep(JSON.stringify(DEFAULTS_SCOPE), {
        edit: { n } as unknown as JsonValue,
        renamed: null,
      }),
    );
  const sent: unknown[] = [];
  mockCommand("editWorkflow", async (_scope, edit) => {
    sent.push((edit as { n: number }).n);
    return ok({ told: { kind: "changed" as const }, undo: null });
  });
  for (let n = 0; n < MOST_KEPT; n++) await undo();
  expect([sent[0], sent[sent.length - 1]]).toEqual([MOST_KEPT + 4, 5]);
  expect(grey()).toBe(true);
});

describe("Redo", () => {
  const REDO = en.settings.workflow.redo;
  const keys = async (
    init: KeyboardEventInit,
    at: Element | Window = window,
  ) => {
    await act(async () => {
      fireEvent.keyDown(at, init);
    });
    await settle();
  };

  test("makes again what was taken back, step by step, over another page too, the pictures letter for letter", async () => {
    await show();
    const none = await drawn();
    expect(grey("Redo")).toBe(true);
    expect(button("Redo").title).toBe(`Redo (⇧⌘Z)\n${REDO.none}`);
    await removeBranch("F6");
    const one = await drawn();
    await removeBranch("F7");
    const two = await drawn();
    await undo();
    await go(null);
    await go(DEFAULTS_SCOPE);
    await undo();
    expect((await drawn()) === none).toBe(true);
    await redo();
    expect(said()).toBe("Redone: “tap F6” in rest (0).");
    expect((await drawn()) === one).toBe(true);
    await go(IN_WORK);
    expect(grey("Redo")).toBe(true);
    await go(DEFAULTS_SCOPE);
    await redo();
    expect((await drawn()) === two).toBe(true);
    expect(grey("Redo")).toBe(true);
    await undo();
    expect((await drawn()) === one).toBe(true);
    expect(rawTextIn()).toEqual([]);
  });

  test("a new change leaves nothing to redo", async () => {
    await show();
    await removeBranch("F6");
    await undo();
    expect(grey("Redo")).toBe(false);
    await removeBranch("F7");
    expect(grey("Redo")).toBe(true);
    expect(why("Redo")).toBe(REDO.none);
    expect(button("Redo").hasAttribute("disabled")).toBe(true);
  });

  test("a change from elsewhere stays: nothing is redone over it, and the grey button says why", async () => {
    await show();
    await removeBranch("F6");
    await undo();
    put(DEFAULTS_SCOPE, OTHER);
    // Before the window has read it, the program turns it down.
    expect(grey("Redo")).toBe(false);
    await redo();
    expect(said()).toBe(REDO.changed);
    expect(has("F9") || stored[placeOfScope(DEFAULTS_SCOPE)] === OTHER).toBe(
      true,
    );
    await tell();
    await settle();
    expect(grey("Redo")).toBe(true);
    expect(why("Redo")).toBe(REDO.changed);
    expect(button("Redo").hasAttribute("disabled")).toBe(false);
    await redo();
    expect(stored[placeOfScope(DEFAULTS_SCOPE)] === OTHER).toBe(true);
  });

  for (const [os, again] of [
    ["macos", [{ metaKey: true, shiftKey: true, key: "Z", code: "KeyZ" }]],
    [
      "windows",
      [
        { ctrlKey: true, key: "y", code: "KeyY" },
        { ctrlKey: true, shiftKey: true, key: "Z", code: "KeyZ" },
        // The same two on a German keyboard, where Z and Y change places.
        { ctrlKey: true, key: "y", code: "KeyZ" },
        { ctrlKey: true, shiftKey: true, key: "Z", code: "KeyY" },
      ],
    ],
    [
      "linux",
      [
        { ctrlKey: true, key: "y", code: "KeyY" },
        { ctrlKey: true, shiftKey: true, key: "Z", code: "KeyZ" },
      ],
    ],
  ] as const)
    test(`by its keys on ${os}, but not where one types`, async () => {
      await show(DEFAULTS_SCOPE, os);
      const back =
        os === "macos"
          ? { metaKey: true, key: "z", code: "KeyZ" }
          : { ctrlKey: true, key: "z", code: "KeyZ" };
      await removeBranch("F6");
      for (const press of again) {
        await keys(back);
        expect(has("F6")).toBe(true);
        const field = document.body.appendChild(
          document.createElement("input"),
        );
        await keys(press, field);
        field.remove();
        await keys({ ...press, altKey: true });
        expect(has("F6")).toBe(true);
        await keys(press);
        expect(has("F6")).toBe(false);
      }
    });

  test("with the keyboard: the focus is never lost once nothing is left", async () => {
    await show();
    await removeBranch("F6");
    await undo();
    button("Redo").focus();
    await redo();
    expect(document.activeElement === document.body).toBe(false);
    expect(document.activeElement?.matches(":disabled")).toBe(false);
  });
});

describe("whole workflows put in the place of the one before", () => {
  const PREVIOUS: PreviousWorkflow = {
    id: "5f1c",
    at_ms: null,
    changes: {
      keys: ["f9"],
      commands: false,
      hold_ms: null,
      defaults: false,
      mode: null,
      follows_again: false,
      names: [],
      otherwise: false,
    },
    missing: [],
    blocked: null,
  };
  const now = () => stored[placeOfScope(DEFAULTS_SCOPE)];
  /** `next` in the place of what stands there, by a command of its own; what
   * turns that round, as the program notes it. */
  const replace = async (next: Pretended) => {
    const back = now();
    put(DEFAULTS_SCOPE, next);
    return ok({
      whole: true,
      left: JSON.stringify(next),
      back,
    } as unknown as JsonValue);
  };
  const wouldGo = (undo: unknown) =>
    (undo as Back).left === JSON.stringify(now()) ? null : "changed-since";
  const showWhole = async () => {
    mockCommand("getPreviousWorkflow", async () => ok(PREVIOUS));
    await show();
    mockCommand("applyWorkflowTemplate", () => replace(OTHER));
    mockCommand("restorePreviousWorkflow", () => replace(OTHER));
    mockCommand("startWorkflowOver", async () => {
      put(DEFAULTS_SCOPE, OTHER);
      return ok(null);
    });
    mockCommand("checkWorkflowUndo", async (undo) => wouldGo(undo));
    mockCommand("undoWorkflowTemplate", async (undo) =>
      wouldGo(undo) === null
        ? replace((undo as unknown as Back).back)
        : err("changed-since"),
    );
  };
  const template = async () => {
    await openPanel("template");
    await press(screen.getByRole("button", { name: /^One key: tapped/ }));
    await press(screen.getByRole("button", { name: "Use Template" }));
    await settle();
  };
  const previousState = async () => {
    await openPanel("template");
    await press(screen.getByRole("button", { name: "Previous State" }));
    await press(
      within(screen.getByTestId("workflow-previous")).getByRole("button", {
        name: "Bring Back",
      }),
    );
    await settle();
  };

  for (const [name, make] of [
    ["a template", template],
    ["the previous state", previousState],
  ] as const) {
    test(`${name} is a step like every other, over another page too, back and again`, async () => {
      await showWhole();
      await removeBranch("F6");
      const before = now();
      await make();
      expect(now() === OTHER).toBe(true);
      await go(null);
      await go(DEFAULTS_SCOPE);
      await undo();
      expect(now() === before).toBe(true);
      await undo();
      expect(now() === PLAN).toBe(true);
      expect(grey()).toBe(true);
      await go(IN_WORK);
      await go(DEFAULTS_SCOPE);
      await redo();
      expect(now() === before).toBe(true);
      await redo();
      expect(now() === OTHER).toBe(true);
      expect(grey("Redo")).toBe(true);
    });

    test(`${name}, and then a change from elsewhere: that stays, and the grey button says why`, async () => {
      await showWhole();
      await make();
      await go(null);
      put(DEFAULTS_SCOPE, PLAN);
      await tell();
      await go(DEFAULTS_SCOPE);
      expect(grey()).toBe(true);
      expect(why()).toBe(SAYS.changed);
      await undo();
      expect(callsOf("undoWorkflowTemplate")).toEqual([]);
      expect(now() === PLAN).toBe(true);
    });
  }

  test("one the program can't make again exactly leaves nothing to redo", async () => {
    await showWhole();
    await template();
    mockCommand("undoWorkflowTemplate", async (undo) => {
      put(DEFAULTS_SCOPE, (undo as unknown as Back).back);
      return ok(null);
    });
    await undo();
    expect(now() === PLAN).toBe(true);
    expect(grey("Redo")).toBe(true);
    expect(why("Redo")).toBe(en.settings.workflow.redo.none);
  });

  for (const [there, more] of [
    [
      PREVIOUS,
      " “Previous State” under “Template …” shows what can be brought back.",
    ],
    [null, ""],
  ] as const)
    test(`the starting picture ends the steps, and the button names "Previous State" only where that is there: ${there !== null}`, async () => {
      await showWhole();
      mockCommand("getPreviousWorkflow", async () => ok(there));
      await removeBranch("F6");
      await openPanel("template");
      await press(screen.getByRole("button", { name: "Starting Picture" }));
      await press(
        screen.getByRole("button", { name: "Back to the Factory's" }),
      );
      await settle();
      await go(null);
      await go(DEFAULTS_SCOPE);
      expect(grey()).toBe(true);
      const text = "Undo doesn't go back past the starting picture." + more;
      expect(why()).toBe(text);
      await undo();
      expect(said()).toBe(text);
      expect(now() === OTHER).toBe(true);
    });

  test("another profile in use changes no workflow and ends nothing", async () => {
    await show();
    await removeBranch("F6");
    settings = { ...settings, active_profile_id: WORK };
    await tell();
    await settle();
    await undo();
    expect(now() === PLAN).toBe(true);
  });

  test("a template whose old workflow has a key that starts something else by now: the reason is said", async () => {
    await showWhole();
    await template();
    for (const [code, text] of [
      ["key-of-shortcut:cancel:end-1", "Cancel"],
      ["template-undo:key-of-shortcut:cancel:end-1", "Cancel"],
      ["not stored", en.settings.workflow.edit.failed],
    ]) {
      mockCommand("undoWorkflowTemplate", async () => err(code));
      await undo();
      expect(said()).toContain(text);
      expect(said()).not.toContain("key-of-shortcut");
      // Once the key is free again it goes in.
      expect(grey()).toBe(false);
    }
  });
});

describe("what was taken back or made again is named", () => {
  test("a box with its state, as the picture had it, after another page too", async () => {
    await show();
    await removeBranch("F6");
    await go(null);
    await go(DEFAULTS_SCOPE);
    await undo();
    expect(said()).toBe("Undone: “tap F6” in rest (0).");
    await redo();
    expect(said()).toBe("Redone: “tap F6” in rest (0).");
    await undo();
    expect(said()).toBe("Undone: “tap F6” in rest (0).");
  });

  test("every kind of change in the picture's words", async () => {
    const editing = editingOf(PLAN);
    const drawn = {
      states: [{ number: 0, circles: [0] }],
      boxes: [],
    } as unknown as Drawn;
    const says = (edit: WorkflowEdit) =>
      changeInWords(edit, {
        exits: editing.exits,
        drawn,
        os: "macos",
        t: i18n.t,
      });
    const f6 = editing.exits.find(
      ({ keys, on }) => keys === "f6" && on === "press",
    )!.id;
    const f7 = editing.exits.find(
      ({ keys, on }) => keys === "f7" && on === "press",
    )!.id;
    const inRest = "“press F6” in rest (0)";
    const defaults = en.settings.workflow.defaults.title;
    for (const [edit, text] of [
      [{ op: "remove_exit", exit: f6 }, inRest],
      [{ op: "set_steps_of_end", exit: f6, steps: [] }, inRest],
      [{ op: "set_target", exit: f6, to: { circle: 0 } }, inRest],
      [{ op: "rename_key", from: "f6", to: "f9" }, "F6 → F9"],
      [{ op: "change_key", exits: [f6], keys: "f9" }, `${inRest} → F9`],
      [
        { op: "set_event", exit: f6, on: "release", keys: "f6" },
        `${inRest} → release F6`,
      ],
      [adding(0, "press", "f9", 9), "“press F9” in rest (0)"],
      [{ op: "set_hold_ms", ms: 400 }, defaults],
      [{ op: "set_earlier_dictations", value: true }, defaults],
      [{ op: "set_circle_name", circle: { circle: 0 }, name: "x" }, "rest (0)"],
      [
        {
          op: "several",
          edits: [f6, f6, f7].map((exit) => ({ op: "remove_exit", exit })),
        },
        `${inRest}, “press F7” in rest (0)`,
      ],
      [
        {
          op: "several",
          edits: [
            { op: "remove_exit", exit: f6 },
            { op: "remove_exit", exit: f7 },
            adding(0, "press", "f9", 9),
          ],
        },
        `${inRest}, “press F7” in rest (0) …`,
      ],
      [{ op: "remove_exit", exit: "gone" }, ""],
    ] as [WorkflowEdit, string][])
      expect(says(edit)).toBe(text);
  });
});

describe("answers that come once the page was left", () => {
  const CHOICE: PlannedChange = {
    kind: "set_value",
    scope: DEFAULTS_SCOPE,
    field: "post_process_mode",
    value: "never",
  };
  test("a choice of when to post-process, begun on the page, is a step of its workflow; one from elsewhere isn't", async () => {
    await show();
    await removeBranch("F6");
    const undoOf = { layer: "default" } as unknown as JsonValue;
    mockCommand("getWorkflowsReplacedBy", async () => ({
      layers: [],
      follows: [],
      carried: ["default"],
      undo: undoOf,
    }));
    const steps = () =>
      historyOf(useWorkflowSteps.getState(), JSON.stringify(DEFAULTS_SCOPE))
        .done;
    let answer = () => {};
    const waits = new Promise<boolean>((done) => {
      answer = () => done(true);
    });
    let made: Promise<boolean>;
    await act(async () => {
      made = guardWorkflows([CHOICE], () => waits);
    });
    await go(null);
    await act(async () => {
      answer();
      await made;
    });
    expect(steps().length).toBe(2);
    expect(steps()[1]).toMatchObject({
      replaced: undoOf,
      what: en.settings.postProcessing.mode.title,
    });
    await act(async () => {
      await guardWorkflows([CHOICE], async () => true);
    });
    expect(steps().length).toBe(2);
  });
});
