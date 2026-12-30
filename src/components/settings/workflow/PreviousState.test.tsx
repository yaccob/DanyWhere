// DanyWhere: the state a workflow had before its last change, on the page
// "Workflow": offered only where there is one, what the question says before
// it, what goes to the program, the way back, and a state that can't come
// back as it was.
import { describe, expect, setDefaultTimeout, test } from "bun:test";
import { act, screen, waitFor, within } from "@testing-library/react";
import type {
  PreviousWorkflow,
  WorkflowChanges,
  WorkflowEditing,
  WorkflowView,
} from "@/bindings";
import { SettingsScopeProvider } from "@/components/settings/profiles/scope/SettingsScope";
import { WorkflowGuard } from "@/components/shared/WorkflowGuard";
import i18n from "@/i18n";
import { SUPPORTED_LANGUAGES } from "@/i18n";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { openPanel, panelButton, panelOpen } from "@/test/workflowPanels";
import { rawTextIn, visibleText } from "@/test/visible";
import { blockedSentence, changeLines } from "./PreviousState";
import { WorkflowSettings } from "./WorkflowSettings";
import stored from "./testdata/views.json";

setDefaultTimeout(30_000);

const WORK = "profile_1795300000001";
const HOME = "profile_1795300000002";
const IN_WORK: Scope = { kind: "profile", id: WORK };
const settings = settingsWith({
  profiles: [
    { id: WORK, name: "Work" },
    { id: HOME, name: "Home" },
  ],
});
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
const EDITING: WorkflowEditing = {
  editable: true,
  runs: true,
  changed: true,
  hold_ms: 300,
  own_entries: 0,
  circles: [0],
  circle_names: [],
  keys_at: [],
  exits: [],
  defaults: FACTORY,
  factory: FACTORY,
  parameters: [],
};
const NOTHING: WorkflowChanges = {
  keys: [],
  commands: false,
  hold_ms: null,
  defaults: false,
  mode: null,
  follows_again: false,
  names: [],
  otherwise: false,
};
/** 23 December 2026, 14:32 on this computer's clock. */
const AT = new Date(2026, 11, 23, 14, 32, 10).getTime();
const PREVIOUS: PreviousWorkflow = {
  id: "5f1c",
  at_ms: AT,
  changes: { ...NOTHING, keys: ["f5", "ctrl+space"], hold_ms: 700 },
  missing: [],
  blocked: null,
};
const UNDO = { layer: "default", lists: {}, workflow: null };

const show = async (
  previous: PreviousWorkflow | null,
  scope: Scope = DEFAULTS_SCOPE,
  editing: WorkflowEditing = EDITING,
) => {
  mockCommand("getWorkflowView", async () => ok(structuredClone(VIEW)));
  mockCommand("getWorkflowEditing", async () => editing);
  mockCommand("getPreviousWorkflow", async () => ok(previous));
  mockCommand("restorePreviousWorkflow", async () => ok(UNDO));
  const page = await renderPage(
    <>
      <WorkflowSettings />
      <WorkflowGuard />
    </>,
    { settings, scope },
  );
  await waitFor(
    () => expect(panelButton("defaults") !== undefined).toBe(true),
    {
      timeout: 10_000,
    },
  );
  await settle();
  return page;
};

const button = () => screen.queryByRole("button", { name: "Previous State" });
const question = () => screen.getByTestId("workflow-previous");
const open = async () => {
  if (!panelOpen()) await openPanel("template");
  await press(button()!);
};
const bringBack = () =>
  press(within(question()).getByRole("button", { name: "Bring Back" }));
const message = () => screen.getByTestId("workflow-message").textContent;

describe("the previous state", () => {
  test("is offered only where there is one, beside the starting picture", async () => {
    const { unmount } = await show(null);
    await openPanel("template");
    expect(button() === null).toBe(true);
    expect(callsOf("getPreviousWorkflow")[0]).toEqual([DEFAULTS_SCOPE]);
    unmount();

    await show(PREVIOUS);
    await openPanel("template");
    const starting = screen.getByRole("button", { name: "Starting Picture" });
    expect(button()!.parentElement === starting.parentElement).toBe(true);
    expect(screen.queryByTestId("workflow-previous") === null).toBe(true);
  });

  test("says when it was changed and what is otherwise before anything is", async () => {
    await show(PREVIOUS);
    await open();
    const text = visibleText(question());
    expect(text).toContain(
      "Bring back the workflow as it was before its last change?",
    );
    expect(text).toContain("Changed on December 23, 2026");
    expect(text).toContain("02:32");
    expect(text).toContain("These keys do what they did then: F5 and ⌃ Space.");
    expect(text).toContain("The hold time is 700 ms again.");
    expect(callsOf("restorePreviousWorkflow")).toEqual([]);
    await press(within(question()).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByTestId("workflow-previous") === null).toBe(true);
    expect(callsOf("restorePreviousWorkflow")).toEqual([]);
  });

  test("comes back once the person says so, and undo takes that back", async () => {
    await show(PREVIOUS);
    await open();
    await bringBack();
    expect(callsOf("restorePreviousWorkflow")).toEqual([
      [DEFAULTS_SCOPE, "5f1c"],
    ]);
    expect(message()).toBe("The previous state is back; Undo takes it back.");
    // What is previous now is asked again.
    expect(callsOf("getPreviousWorkflow").length).toBeGreaterThan(1);
    await press(screen.getAllByRole("button", { name: "Undo" })[0]);
    expect(callsOf("undoWorkflowTemplate")).toEqual([[UNDO]]);
    expect(message()).toBe("Undone.");
  });

  test("kept without its time names none", async () => {
    await show({ ...PREVIOUS, at_ms: null });
    await open();
    expect(visibleText(question())).not.toContain("Changed on");
    await bringBack();
    expect(callsOf("restorePreviousWorkflow").length).toBe(1);
  });

  test("names what its steps need and isn't there any more", async () => {
    await show({
      ...PREVIOUS,
      missing: [
        { kind: "speech_model", name: "my-finetune.gguf" },
        { kind: "prompt", name: null },
      ],
    });
    await open();
    expect(visibleText(question())).toContain(
      "No longer there, but named in its actions: the speech model “my-finetune.gguf” and a prompt.",
    );
  });

  test("that can't come back as it was says why and brings nothing back", async () => {
    await show({ ...PREVIOUS, blocked: "key-of-shortcut:paste_last:e4" });
    await open();
    const text = visibleText(question());
    expect(text).toContain("can't come back whole, so nothing is changed.");
    expect(text).toContain(
      `One of its keys now belongs to the shortcut “${i18n.t("settings.general.shortcut.bindings.paste_last.name", { defaultValue: "paste_last" })}”.`,
    );
    expect(text).not.toContain("These keys do");
    const names = within(question())
      .getAllByRole("button")
      .map((b) => b.textContent);
    expect(names).toEqual(["Close"]);
  });

  test("refused at the last moment says why, and the page asks again what there is", async () => {
    await show(PREVIOUS);
    mockCommand("restorePreviousWorkflow", async () => err("previous-gone"));
    await open();
    const before = callsOf("getPreviousWorkflow").length;
    await bringBack();
    expect(message()).toBe(
      "That part of the workflow isn't there any more; the page shows it as it is now.",
    );
    expect(callsOf("getPreviousWorkflow").length).toBeGreaterThan(before);
    expect(
      screen
        .getAllByRole("button", { name: "Undo" })[0]
        .hasAttribute("disabled"),
    ).toBe(true);
  });

  test("of a workflow this build can't change is offered too, alone", async () => {
    const { unmount } = await show(null, DEFAULTS_SCOPE, {
      ...EDITING,
      editable: false,
    });
    expect(panelButton("template") === undefined).toBe(true);
    unmount();
    await show(PREVIOUS, DEFAULTS_SCOPE, { ...EDITING, editable: false });
    await open();
    await bringBack();
    expect(callsOf("restorePreviousWorkflow").length).toBe(1);
  });
});

describe("the previous state of a profile", () => {
  test("is the profile's own, and the question goes with the page", async () => {
    const page = await show(
      { ...PREVIOUS, changes: { ...NOTHING, follows_again: true } },
      IN_WORK,
    );
    expect(callsOf("getPreviousWorkflow")[0]).toEqual([IN_WORK]);
    await open();
    expect(visibleText(question())).toContain(
      "This profile follows the workflow of the defaults again.",
    );
    // The page turns to another profile, which has another one to offer.
    mockCommand("getPreviousWorkflow", async () =>
      ok({ ...PREVIOUS, id: "77aa" }),
    );
    await act(async () => {
      page.rerender(
        <SettingsScopeProvider scope={{ kind: "profile", id: HOME }}>
          <WorkflowSettings />
        </SettingsScopeProvider>,
      );
    });
    await settle();
    expect(screen.queryByTestId("workflow-previous") === null).toBe(true);
    await open();
    await bringBack();
    expect(callsOf("restorePreviousWorkflow")).toEqual([
      [{ kind: "profile", id: HOME }, "77aa"],
    ]);
  });

  test("whose changed workflow the defaults' state would replace is named first", async () => {
    await show(PREVIOUS);
    mockCommand("getWorkflowsReplacedBy", async () => ({
      layers: [WORK],
      follows: [],
      undo: [{ layer: "default" }, { layer: WORK }],
    }));
    await open();
    await bringBack();
    expect(callsOf("getWorkflowsReplacedBy").slice(-1)).toEqual([
      [[{ kind: "restore_previous", scope: DEFAULTS_SCOPE, state: "5f1c" }]],
    ]);
    const dialog = screen.getByRole("dialog", {
      name: "Replace the changed workflow?",
    });
    expect(visibleText(dialog)).toContain("Work");
    expect(callsOf("restorePreviousWorkflow")).toEqual([]);
    await press(within(dialog).getByRole("button", { name: "Replace" }));
    expect(callsOf("restorePreviousWorkflow").length).toBe(1);
    // Undo brings back both.
    await press(screen.getAllByRole("button", { name: "Undo" })[0]);
    expect(callsOf("undoWorkflowTemplate")).toEqual([
      [[{ layer: "default" }, { layer: WORK }]],
    ]);
  });
});

describe("a name the starting picture took", () => {
  test("is said to come back", async () => {
    await show({
      ...PREVIOUS,
      changes: { ...NOTHING, names: ["Mail", "Letter"] },
    });
    await open();
    expect(visibleText(question())).toContain(
      "These names of shortcuts come back: Mail and Letter.",
    );
  });
});

describe("its sentences", () => {
  const EVERY: WorkflowChanges = {
    keys: ["f5"],
    commands: true,
    hold_ms: 700,
    defaults: true,
    mode: "with_instruction_key",
    follows_again: true,
    names: ["Mail"],
    otherwise: true,
  };
  const CODES = [
    "key-of-shortcut:cancel:e4",
    `key-of-shortcut:cancel:e4@${WORK}`,
    "previous-key-not-taken:fn+f9",
    "previous-of-a-newer-version",
    "previous-stands-for-nothing",
    "breaks:key-twice",
  ];
  const naming = (id: string) => (id === WORK ? "Work" : null);

  for (const { code: language } of SUPPORTED_LANGUAGES)
    test(`are whole in ${language}`, async () => {
      await switchTestLanguage(language);
      const t = i18n.t.bind(i18n) as Parameters<typeof changeLines>[3];
      const lines = [
        ...changeLines(EVERY, "macos", language, t),
        ...CODES.map((code) => blockedSentence(code, "macos", t, naming)),
      ];
      expect(lines.length).toBe(8 + CODES.length);
      expect(new Set(lines).size).toBe(lines.length);
      for (const line of lines) {
        expect(line).not.toContain("{{");
        expect(line).not.toContain("settings.workflow");
        expect(line).not.toContain(WORK);
      }
    });

  test("hold no raw text in German, on Linux", async () => {
    setOsType("linux");
    await switchTestLanguage("de");
    await show({ ...PREVIOUS, changes: EVERY });
    await openPanel("template");
    await press(screen.getByRole("button", { name: "Voriger Stand" }));
    const text = visibleText(question());
    expect(text).toContain("Geändert am 23. Dezember 2026");
    expect(text).toContain(
      "Die Nachbearbeitung steht wieder auf „Auf Wunsch“.",
    );
    expect(rawTextIn(question())).toEqual([]);
  });
});
