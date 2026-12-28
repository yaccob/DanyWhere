// DanyWhere: what becomes of a form that is open on the page "Workflow" when
// the person goes on without confirming it, and what the program is asked for
// meanwhile: closed unchanged, left with something typed or with a new exit
// begun, and the workflow changed elsewhere under it. The program is a
// pretended one (`testdata/pretendCore.ts`): this holds what the page sends,
// not what the program makes of it.
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import type { EditableExit, JsonValue } from "@/bindings";
import SettingsWindow from "@/SettingsWindow";
import i18n from "@/i18n";
import type { Scope } from "@/lib/profileScope";
import { openLocation } from "@/stores/navigationRequestStore";
import { useScopedDrafts } from "@/stores/scopedDraftStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, pressKeys, renderPage, settle } from "@/test/render";
import { mockIpc, setOsType } from "@/test/tauri-mock";
import { asWindow } from "@/test/windows";
import { pressEscape } from "@/test/workflowPanels";
import { stepsOf } from "./stepsOfExit";
import {
  editedBy,
  editingOf,
  viewOf,
  type Pretended,
} from "./testdata/pretendCore";
import type { WorkflowEdit } from "./workflowEdits";

setDefaultTimeout(60_000);
afterEach(() => {
  cleanup();
  useScopedDrafts.setState({ drafts: {} });
});

const WORK = "profile_1795300000001";
const HOME = "profile_1795300000002";

type Steps = Record<string, unknown>[];
const START: Steps = [{ do: "start_recording" }];
const ending = (text: string): Steps => [
  { do: "stop_recording" },
  { do: "recognize" },
  { do: "insert" },
  { do: "type_text", text },
];
const exit = (
  id: string,
  from: number,
  on: string,
  keys: string,
  to: number,
  steps: Steps,
  ms: number | null = null,
): EditableExit =>
  ({
    id,
    from,
    on,
    keys,
    ms,
    to,
    steps,
    pieces: null,
    end: steps.some((step) => step.do === "stop_recording")
      ? `end-${id}`
      : null,
    phase: "idle",
    entry: null,
  }) as unknown as EditableExit;

/** Ctrl+F9 records, held it goes on in a second circle; F6 and F7 end the
 * recording, each with a text of its own. */
const workflow = (name: string): Pretended => ({
  exits: [
    exit("w1", 0, "press", "ctrl+f9", 1, START),
    exit("w2", 1, "time", "ctrl+f9", 2, [], 400),
    exit("w3", 1, "press", "f6", 0, ending(`${name} six`)),
    exit("w4", 1, "press", "f7", 0, ending(`${name} seven`)),
    exit("w5", 2, "press", "f8", 0, ending(`${name} eight`)),
  ],
  names: [],
});

/** The workflow each profile has in the program now. */
let core: Record<string, Pretended> = {};
/** What the program was asked to change: in which profile, what, and what the
 * exit or circle it named was there at that moment. */
let asked: string[] = [];

const idOf = (scope: unknown) => (scope as { id: string }).id;
const nameOf = (id: string) => (id === WORK ? "Work" : "Home");
const describeEdit = (of: Pretended, edit: WorkflowEdit): string => {
  if (edit.op === "several")
    return edit.edits.map((one) => describeEdit(of, one)).join(" + ");
  const named = "exit" in edit ? edit.exit : null;
  const found = of.exits.find(({ id }) => id === named);
  const at = named ? ` ${found ? `${found.on} ${found.keys}` : "nothing"}` : "";
  const value =
    edit.op === "set_exit_ms" || edit.op === "set_hold_ms"
      ? ` ${edit.ms}`
      : edit.op === "set_steps_of_end"
        ? ` ${JSON.stringify(
            (edit.steps as Steps).map(
              (step) => step.text ?? step.values ?? step.do,
            ),
          )}`
        : edit.op === "set_circle_name"
          ? ` ${JSON.stringify(edit.circle)} ${edit.name}`
          : "";
  return `${edit.op}${at}${value}`;
};
const changed = (of: Pretended, edit: WorkflowEdit): Pretended => {
  if (edit.op === "several") return edit.edits.reduce(changed, of);
  const at = (make: (one: EditableExit) => EditableExit, id: string) => ({
    ...of,
    exits: of.exits.map((one) => (one.id === id ? make(one) : one)),
  });
  if (edit.op === "set_exit_ms")
    return at((one) => ({ ...one, ms: edit.ms }), edit.exit);
  if (edit.op === "set_steps_of_end")
    return at(
      (one) => ({ ...one, steps: edit.steps as unknown as JsonValue }),
      edit.exit,
    );
  return editedBy(of, edit) as Pretended;
};

/** Circles drawn as one: two states no key is down in any more. */
const viewNow = (id: string) => {
  const view = viewOf(core[id]);
  for (const state of view.diagram.states)
    if (state.circle >= 3) state.held = state.main_keys = [];
  return view;
};

const wait = (ms: number) =>
  act(async () => {
    await new Promise((done) => setTimeout(done, ms));
  });
const go = async (profileId: string) => {
  await act(async () =>
    openLocation({ kind: "profile", profileId, page: "workflow" }),
  );
  await settle();
};
const picture = () =>
  screen.findByTestId("workflow-picture", {}, { timeout: 20_000 });

const show = async (work: Pretended = workflow("work")) => {
  core = { [WORK]: work, [HOME]: workflow("home") };
  asked = [];
  setOsType("linux");
  mockIpc("plugin:macos-permissions|check_accessibility_permission", () => true);
  mockIpc("plugin:macos-permissions|check_microphone_permission", () => true);
  mockCommand("getHistoryEntries", async () =>
    ok({ entries: [], has_more: false }),
  );
  mockCommand("getWorkflowView", async (scope: Scope) =>
    ok(viewNow(idOf(scope))),
  );
  mockCommand("getWorkflowEditing", async (scope: Scope) =>
    editingOf(core[idOf(scope)]),
  );
  mockCommand("editWorkflow", async (scope, edit) => {
    const id = idOf(scope);
    const before = core[id];
    const given = edit as unknown as WorkflowEdit & { back?: Pretended };
    if (given.back) {
      asked.push(`${nameOf(id)}: undo`);
      core[id] = given.back;
    } else {
      asked.push(`${nameOf(id)}: ${describeEdit(before, given)}`);
      core[id] = changed(before, given);
    }
    return ok({
      told: { kind: "changed" as const },
      undo: { op: "replace", back: before } as unknown as JsonValue,
    });
  });
  asWindow("settings");
  await renderPage(<SettingsWindow />, {
    settings: settingsWith({
      app: { onboarding_completed: true },
      profiles: [
        { id: WORK, name: "Work" },
        { id: HOME, name: "Home" },
      ],
      activeProfileId: WORK,
    }),
  });
  await go(WORK);
  await picture();
  await settle();
};

/** Another window, or the defaults a profile follows, changed the workflow. */
const changedElsewhere = async (next: Pretended) => {
  core[WORK] = next;
  await act(async () => useSettingsStore.getState().refreshSettings());
  await wait(1000);
};

/** A click as a browser makes it: a press nobody handles takes the cursor
 * out of the field it is in. */
const click = async (element: Element) => {
  const at = { button: 0, clientX: 10, clientY: 10 };
  await act(async () => {
    fireEvent.pointerDown(element, at);
    if (fireEvent.mouseDown(element, at))
      (document.activeElement as HTMLElement | null)?.blur();
    fireEvent.pointerUp(element, at);
    fireEvent.mouseUp(element, at);
    fireEvent.click(element, at);
  });
  await act(async () => {});
};
const boxes = () => [
  ...screen.getByTestId("workflow-picture").querySelectorAll("[data-box]"),
];
const textOf = (box: Element) =>
  [...box.querySelectorAll("text")].map((one) => one.textContent).join("|");
const clickBox = async (starts: string) => {
  const box = boxes().find((one) => textOf(one).startsWith(starts));
  if (!box)
    throw new Error(`no box "${starts}" in ${boxes().map(textOf).join(" // ")}`);
  await click(box.querySelector("rect")!);
};
const clickCircle = (state: number) =>
  click(
    screen
      .getByTestId("workflow-picture")
      .querySelector(`[data-state="${state}"] circle`)!,
  );
const field = () => screen.queryByTestId("workflow-field");
const inField = <E extends Element>(selector: string) => {
  const found = field()?.querySelector<E & HTMLElement>(selector);
  if (!found)
    throw new Error(`no ${selector} in ${field()?.textContent ?? "no field"}`);
  return found;
};
/** Opens the step that types a text, in the field at a box. */
const openText = async () => {
  const line = [
    ...inField("[data-testid=box-steps]").querySelectorAll("li button"),
  ].find((one) => (one.textContent ?? "").includes("“"));
  if (!line) throw new Error(`no text in ${field()?.textContent}`);
  await press(line);
};
const TEXT = "[data-testid=step-details] input[type=text]";
const HOLD = "[data-testid=workflow-hold] input[type=number]";
const NAME = "input[data-saves-on-blur]";
const type = async (selector: string, text: string) => {
  const input = inField<HTMLInputElement>(selector);
  await act(async () => {
    input.focus();
    fireEvent.change(input, { target: { value: text } });
  });
};
const said = () =>
  screen.queryByTestId("workflow-message")?.textContent?.trim() || null;
const shownIn = async (open: () => Promise<void>, selector: string) => {
  await open();
  return inField<HTMLInputElement>(selector).value;
};
const lastTold = () => callsOf("noteUnsavedInput").slice(-1)[0] ?? null;

const timeBox = () => clickBox("hold Ctrl+F9");
const f6 = async () => {
  await clickBox("press F6");
  await openText();
};
const f7 = async () => {
  await clickBox("press F7");
  await openText();
};
const circle = () => clickCircle(1);

/** A form at something that exists: how it opens, its field, what is typed,
 * and what the program is asked for then. */
const FORMS = [
  ["hold time", timeBox, HOLD, "400", "700", "set_exit_ms time ctrl+f9 700"],
  [
    "text",
    f6,
    TEXT,
    "work six",
    "typed",
    'set_steps_of_end press f6 ["stop_recording","recognize","insert","typed"]',
  ],
  ["name", circle, NAME, "", "Typed", 'set_circle_name {"circle":1} Typed'],
] as const;

/** Ends whatever is typed: the ways out of a form without confirming it. */
const WAYS = {
  "another box": () => clickBox("press F7"),
  Escape: () => pressEscape(),
  "another profile": () => go(HOME),
  Undo: () => click(screen.getByRole("button", { name: "Undo" })),
};
type Way = keyof typeof WAYS;
/** A change made before, so that there is something to take back. */
const BEFORE =
  'Work: set_steps_of_end press f7 ["stop_recording","recognize","insert","Before"]';
const changeBefore = async () => {
  await f7();
  await type(TEXT, "Before");
  await act(async () => {
    fireEvent.keyDown(inField(TEXT), { key: "Enter" });
  });
  await wait(300);
  expect(asked).toEqual([BEFORE]);
};
/** Back at the profile the form was open in. */
const backIn = async (way: Way) => {
  if (way !== "another profile") return;
  await go(WORK);
  await picture();
  await settle();
};
const dialogs = () => screen.queryAllByRole("dialog").length;

describe("a form at a box or a circle that exists", () => {
  for (const [what, open, selector, stored] of FORMS)
    test(`opened and closed unchanged asks for nothing: ${what}`, async () => {
      await show();
      for (const close of [
        () => press(within(field()!).getByRole("button", { name: "Close" })),
        WAYS.Escape,
        WAYS["another box"],
        WAYS["another profile"],
      ]) {
        await go(WORK);
        await picture();
        await open();
        await act(async () => inField<HTMLInputElement>(selector).focus());
        await close();
        await wait(100);
        expect(asked).toEqual([]);
      }
      await go(WORK);
      await picture();
      expect(await shownIn(open, selector)).toBe(stored);
    });

  for (const [what, open, selector, stored, typed, edit] of FORMS)
    for (const way of Object.keys(WAYS) as Way[])
      test(`typed in and left by ${way}, it is stored where it was typed: ${what}`, async () => {
        await show();
        const undone = way === "Undo";
        if (undone) await changeBefore();
        await open();
        await type(selector, typed);
        const home = structuredClone(core[HOME]);
        await WAYS[way]();
        await wait(500);
        expect(asked).toEqual(
          undone
            ? [BEFORE, `Work: ${edit}`, "Work: undo"]
            : [`Work: ${edit}`],
        );
        expect(core[HOME]).toEqual(home);
        expect(JSON.stringify(core[WORK]).includes("Before")).toBe(undone);
        // The box clicked is the one that is open, with its own text.
        if (way === "another box") {
          await openText();
          expect(inField<HTMLInputElement>(TEXT).value).toBe("work seven");
        }
        await backIn(way);
        expect(await shownIn(open, selector)).toBe(undone ? stored : typed);
        expect(dialogs()).toBe(0);
      });

  test("typed while the change before is still being made, it isn't stored, and the page says so", async () => {
    await show();
    let answer = () => {};
    const made = new Promise<void>((done) => (answer = done));
    mockCommand("editWorkflow", async (scope, edit) => {
      asked.push(describeEdit(core[idOf(scope)], edit as never));
      await made;
      return ok({ told: { kind: "changed" as const }, undo: null });
    });
    await timeBox();
    await type(HOLD, "700");
    await f6();
    await type(TEXT, "typed");
    await clickBox("press F7");
    await wait(100);
    expect(asked).toEqual(["set_exit_ms time ctrl+f9 700"]);
    const sentence = said();
    await act(async () => answer());
    await wait(500);
    expect(asked.length).toBe(1);
    expect([sentence, said()]).toEqual([
      "The second change came too soon after the first and isn't saved. Make it again.",
      "Saved. The second change came too soon after the first and isn't saved. Make it again.",
    ]);
    expect(await shownIn(f6, TEXT)).toBe("work six");
  });
});

describe("a new exit begun and not added", () => {
  for (const way of Object.keys(WAYS) as Way[])
    test(`left by ${way}`, async () => {
      await show();
      if (way === "Undo") await changeBefore();
      await clickCircle(0);
      await press(within(field()!).getByRole("button", { name: "Choose Key" }));
      await pressKeys("ControlLeft", "F7");
      expect(field()!.textContent).toContain("Key: Ctrl+F7");
      const held = lastTold();
      await WAYS[way]();
      await wait(500);
      const after = { said: said(), dialogs: dialogs(), told: lastTold() };
      await backIn(way);
      await clickCircle(0);
      expect({
        asked,
        held,
        ...after,
        fresh: field()!.textContent!.includes("No key chosen yet"),
      }).toEqual({
        asked: way === "Undo" ? [BEFORE, "Work: undo"] : [],
        held: [true, true],
        said:
          way === "Undo"
            ? i18n.t("settings.workflow.edit.told.undone")
            : null,
        dialogs: 0,
        told: [false, false],
        fresh: true,
      });
    });
});

describe("the workflow changed elsewhere while a form is open", () => {
  const rekeyed = (keys: Record<string, string>): Pretended => {
    const now = workflow("work");
    return {
      ...now,
      exits: now.exits.map((one) => ({
        ...one,
        keys: keys[one.keys!] ?? one.keys,
      })),
    };
  };
  /** What is typed at F6 once `next` is the workflow, and what is asked for
   * as the form is left then. */
  const typedAt6 = async (next: Pretended) => {
    await show();
    await f6();
    await type(TEXT, "typed");
    await changedElsewhere(next);
    const open = field() !== null;
    const input = field()?.querySelector<HTMLInputElement>(TEXT);
    const kept = input?.value ?? null;
    if (open) await pressEscape();
    await wait(500);
    return { open, kept, asked, said: said() };
  };
  const STORED =
    'Work: set_steps_of_end press f6 ["stop_recording","recognize","insert","typed"]';

  test("the exits have other ids: the form means the same box", async () => {
    const next = workflow("work");
    // F6 has the id F7 had, and the other way round.
    next.exits = next.exits.map((one) => ({
      ...one,
      id: { w3: "w4", w4: "w3" }[one.id] ?? one.id,
    }));
    expect(await typedAt6(next)).toEqual({
      open: true,
      kept: "typed",
      asked: [STORED],
      said: "Saved.",
    });
  });

  test("another box has another key: the form means the same box", async () => {
    expect(await typedAt6(rekeyed({ f7: "f10" }))).toEqual({
      open: true,
      kept: "typed",
      asked: [STORED],
      said: "Saved.",
    });
  });

  test("its own box has another key", async () => {
    expect(await typedAt6(rekeyed({ f6: "f10" }))).toEqual({
      open: false,
      kept: null,
      asked: [],
      said: null,
    });
  });

  test("its key and another box's are exchanged", async () => {
    expect(await typedAt6(rekeyed({ f6: "f7", f7: "f6" }))).toEqual({
      open: true,
      kept: "typed",
      asked: [STORED],
      said: "Saved.",
    });
  });
});

describe("a box that stands for two exits and ends nothing", () => {
  const muted: Steps = [
    { do: "start_recording", values: { mute_while_recording: true } },
  ];
  /** Two states without a name that do the same, drawn as one circle. */
  const twoStates = (): Pretended => {
    const { exits, names } = workflow("work");
    return {
      names,
      exits: [
        ...exits,
        exit("w6", 0, "press", "ctrl+f1", 3, []),
        exit("w7", 0, "press", "ctrl+f2", 4, []),
        exit("w8", 3, "press", "f5", 1, muted),
        exit("w9", 4, "press", "f5", 1, muted),
      ],
    };
  };
  const f5 = () => clickBox("press F5");

  test("its removal goes for both", async () => {
    await show(twoStates());
    expect(boxes().filter((b) => textOf(b).startsWith("press F5")).length).toBe(
      1,
    );
    await f5();
    await press(within(field()!).getByRole("button", { name: "Remove Exit" }));
    await wait(300);
    expect(asked).toEqual(["Work: remove_exit press f5 + remove_exit press f5"]);
  });

  test("a step changed in it goes for the first alone", async () => {
    await show(twoStates());
    await f5();
    await press(inField("[data-testid=box-steps] li button[aria-expanded]"));
    await press(
      within(inField("[data-testid=step-details]"))
        .getAllByRole("button")
        .find((one) => /default/i.test(one.getAttribute("aria-label") ?? ""))!,
    );
    await wait(1000);
    expect(asked).toEqual([
      'Work: set_steps_of_end press f5 ["start_recording"]',
    ]);
    const stepsAt = (id: string) =>
      stepsOf(core[WORK].exits.find((one) => one.id === id)!);
    expect([stepsAt("w8"), stepsAt("w9")] as unknown).toEqual([
      [{ do: "start_recording" }],
      muted,
    ]);
    // The picture shows it: two boxes where one was.
    expect({
      boxes: boxes().filter((b) => textOf(b).startsWith("press F5")).length,
      said: said(),
    }).toEqual({ boxes: 2, said: "Saved." });
  });
});
