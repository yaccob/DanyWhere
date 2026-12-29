// DanyWhere: "Undo" on the page "Workflow" outlives the page: another page,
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
import type { AppSettings, JsonValue } from "@/bindings";
import { SettingsScopeProvider } from "@/components/settings/profiles/scope/SettingsScope";
import { MOST_KEPT } from "@/lib/stepHistory";
import { DEFAULTS_SCOPE, placeOfScope, type Scope } from "@/lib/profileScope";
import { useSettingsStore } from "@/stores/settingsStore";
import { addStep } from "@/stores/workflowStepsStore";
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
import { rawTextIn } from "@/test/visible";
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
const show = async (scope: Scope = DEFAULTS_SCOPE) => {
  setOsType("macos");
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
const button = () => screen.getAllByRole("button", { name: "Undo" })[0];
const grey = () => button().getAttribute("aria-disabled") === "true";
const undo = async () => {
  await press(button());
  await settle();
};
const said = () => screen.getByTestId("workflow-message").textContent;
const why = () =>
  document.getElementById(button().getAttribute("aria-describedby") ?? "")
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
