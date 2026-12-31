// DanyWhere: "Find" on the page "Workflow": a list of circles and boxes that
// grows shorter as one types, the boxes of the next key pressed, and the way
// to the one chosen, with the keys back in the picture. A key is recorded
// with every shortcut off, which has to end by whatever ends the recording.
import {
  afterEach,
  beforeEach,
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
import { useState } from "react";
import type { WorkflowEditing, WorkflowView } from "@/bindings";
import { SettingsScopeProvider } from "@/components/settings/profiles/scope/SettingsScope";
import { keyCaptureRuns } from "@/lib/keyCapture";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { useNavigationRequest } from "@/stores/navigationRequestStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { callsOf, emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { saidText } from "@/test/drawnTexts";
import { binding, prompt, settingsWith } from "@/test/fixtures";
import { withSizes } from "@/test/layout";
import { TYPED } from "@/test/keyForm";
import { expectSame } from "@/test/same";
import {
  press,
  renderPage,
  setBackendSettings,
  settle,
  typeKeys,
} from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import { asWindow } from "@/test/windows";
import {
  openPanel,
  panelButton,
  panelOpen,
  pressEscape,
} from "@/test/workflowPanels";
import { drawnAlone, standing } from "@/test/workflowWays";
import { WorkflowSettings } from "./WorkflowSettings";
import stored from "./testdata/views.json";

setDefaultTimeout(60_000);

const VIEWS = stored as unknown as Record<string, WorkflowView>;
const FACTORY = {
  earlier_dictations: false,
  pieces: {
    text: { along: true, after: "disabled" },
    context: { along: true, after: "kept" },
  },
};

const WORK = "profile_1795300000001";
/** What the factory's workflow on macOS has: the list names each of its states
 * and each of its boxes. */
const { states: CIRCLES, transitions: BOXES } = VIEWS["factory-macos"].diagram;

/** Whether the shortcuts are off now, by the commands that say so. */
let off = 0;
beforeEach(() => {
  off = 0;
  asWindow("settings");
  withSizes({
    '[data-testid="workflow-picture"]': {
      clientWidth: 420,
      clientHeight: 300,
      width: 420,
    },
  });
});
afterEach(() => {
  useNavigationRequest.setState({ requested: null });
});

/** The page of the defaults, or of the profile it is turned to. */
let turnTo: (scope: Scope) => void = () => {};
const Page = () => {
  const [scope, setScope] = useState<Scope>(DEFAULTS_SCOPE);
  turnTo = setScope;
  return (
    <SettingsScopeProvider scope={scope}>
      <WorkflowSettings />
    </SettingsScopeProvider>
  );
};

const show = async (
  name = "factory-macos",
  {
    os = "macos",
    keyboard = "tauri",
    editable = true,
    change = () => {},
  }: {
    os?: "macos" | "windows" | "linux";
    keyboard?: "tauri" | "handy_keys";
    editable?: boolean;
    change?: (view: WorkflowView) => void;
  } = {},
) => {
  cleanup();
  setOsType(os);
  const view = structuredClone(VIEWS[name]);
  change(view);
  mockCommand("getWorkflowView", async () => ok(structuredClone(view)));
  const exitsNow = () => [
    ...new Map(
      view.diagram.transitions.flatMap((one) =>
        one.exit
          ? [
              [
                one.exit,
                {
                  id: one.exit,
                  from: view.diagram.states[one.from].circle,
                  on: one.on,
                  keys: one.keys,
                  ms: null,
                  to: one.to === null ? 0 : view.diagram.states[one.to].circle,
                  steps: [],
                  pieces: null,
                  end: null,
                  entry: null,
                },
              ] as const,
            ]
          : [],
      ),
    ).values(),
  ];
  mockCommand(
    "getWorkflowEditing",
    async () =>
      ({
        editable,
        runs: true,
        changed: false,
        hold_ms: view.hold_ms,
        own_entries: 0,
        defaults: FACTORY,
        factory: FACTORY,
        parameters: [],
        circle_names: [],
        keys_at: [],
        exits: exitsNow(),
        circles: [
          ...new Set([0, ...exitsNow().flatMap((e) => [e.from, e.to])]),
        ],
      }) as unknown as WorkflowEditing,
  );
  for (const [begins, ends] of [
    ["suspendAllBindings", "resumeAllBindings"],
    ["startHandyKeysRecording", "stopHandyKeysRecording"],
  ] as const) {
    mockCommand(begins, async () => {
      off += 1;
      return ok(null);
    });
    mockCommand(ends, async () => {
      off = 0;
      return ok(null);
    });
  }
  const settings = settingsWith({
    profiles: [{ id: WORK, name: "Work" }],
    defaults: {
      bindings: {
        paste_last_transcript: binding("paste_last_transcript", "ctrl+shift+v"),
      },
      post_process_prompts: [
        prompt("tidy", "Tidy Up"),
        prompt("off", "Asleep"),
      ],
      post_process_prompt_order: [
        { id: "off", active: false },
        { id: "tidy", active: true },
      ],
    },
  });
  const all = settings as unknown as Record<string, unknown>;
  all.keyboard_implementation = keyboard;
  all.post_process_prompts = [
    prompt("tidy", "Tidy Up"),
    prompt("off", "Asleep"),
  ];
  all.bindings = {
    ...(all.bindings as object),
    paste_last_transcript: binding("paste_last_transcript", "ctrl+shift+v"),
  };
  await renderPage(<Page />, { settings });
  await screen.findByTestId("workflow-picture", {}, { timeout: 20_000 });
  await settle();
  return view;
};

const frame = () => screen.getByTestId("workflow-picture");
const inPicture = () => document.activeElement === frame();
const sentence = () => screen.getByTestId("workflow-stand").textContent;
const stands = () => frame().querySelectorAll("[data-stands]").length;
/** What lies over the drawing. */
const marks = () => screen.getByTestId("workflow-marks");
const field = () =>
  screen.getByRole("combobox", {
    name: "Key, action, prompt or state",
  }) as HTMLInputElement;
const entries = () =>
  [...document.querySelectorAll<HTMLElement>("[data-finds]")].map((one) =>
    saidText(one),
  );
const activeEntry = () =>
  saidText(
    document.getElementById(field().getAttribute("aria-activedescendant")!),
  );
const frames = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 40));
  });
const key = async (name: string, init: KeyboardEventInit = {}) => {
  let left = true;
  await act(async () => {
    left = fireEvent.keyDown(document.activeElement ?? document.body, {
      key: name,
      ...init,
    });
  });
  await settle();
  return left;
};
const find = async (typed = "") => {
  await openPanel("find");
  await frames();
  await type(typed);
};
const type = async (typed: string) => {
  await act(async () => {
    fireEvent.change(field(), { target: { value: typed } });
  });
};
const pressKey = async () => {
  await press(screen.getByRole("button", { name: "Press a Key" }));
};
const listens = () => screen.queryByTestId("workflow-find-keys") !== null;
const blur = async () => {
  await act(async () => {
    window.dispatchEvent(new Event("blur"));
  });
  await settle();
};
const said = () => screen.queryByTestId("workflow-find-pressed")?.textContent;

test("the button and F in the picture open it with the keys in its field; with ⌘ or Ctrl, or while a target is chosen, F isn't its", async () => {
  await show();
  await find();
  expect(document.activeElement === field()).toBe(true);
  expect(rawTextIn(document.body)).toEqual([]);
  await pressEscape();
  expect(panelOpen()).toBe(false);

  await act(async () => frame().focus());
  expect(screen.getByTestId("workflow-keys").textContent).toContain("F: find");
  expect(await key("f", { code: "KeyF", metaKey: true })).toBe(true);
  expect(await key("f", { code: "KeyF", ctrlKey: true })).toBe(true);
  expect(panelOpen()).toBe(false);
  expect(await key("f", { code: "KeyF" })).toBe(false);
  await frames();
  expect(document.activeElement === field()).toBe(true);
  expect(field().value).toBe("");
  // Closed without a choice the keys are where they were.
  await pressEscape();
  await frames();
  expect([panelOpen(), inPicture()]).toEqual([false, true]);
  // The key of F on a keyboard with other letters.
  await key("а", { code: "KeyF" });
  expect(panelOpen()).toBe(true);
  await pressEscape();

  await key("ArrowRight");
  await key("Enter");
  await press(screen.getByRole("button", { name: "Choose in the Picture" }));
  expect(inPicture()).toBe(true);
  await key("f", { code: "KeyF" });
  expect(panelOpen()).toBe(false);
});

test("the list has every circle and box, and what is typed makes it shorter: by key, by step, by prompt and by number", async () => {
  await show();
  await find();
  expect(entries().length).toBe(CIRCLES.length + BOXES.length);
  const typed = async (text: string) => {
    await type(text);
    return entries();
  };
  // A step, whatever its case, and a part of a word.
  const inserts = await typed("INSERT");
  expect(inserts.length).toBe(8);
  expect(inserts.every((one) => one.includes("insert"))).toBe(true);
  expect(await typed("nsert spac")).toEqual(inserts);
  // Keys by their sign, their name and as Windows calls them. An end that
  // appends everything pressed so far has the word "press" too, and comes along.
  const pressesOf = (found: string[], event: string) => {
    const [presses, others] = [true, false].map((is) =>
      found.filter((one) => one.startsWith(event) === is),
    );
    expect(others.every((one) => one.includes(TYPED))).toBe(true);
    return [presses.length, others.length];
  };
  const tab = await typed("press ⇥");
  expect(pressesOf(tab, "press ⇥")).toEqual([3, 2]);
  expect(await typed("press tab")).toEqual(tab);
  expect(pressesOf(await typed("press ctrl"), "press ⌃")).toEqual([5, 2]);
  // The prompt the settings have active, at the steps that take it.
  const tidy = await typed("tidy");
  expect(tidy.length).toBe(7);
  expect(tidy.every((one) => one.includes("Prompt: Tidy Up"))).toBe(true);
  expect(await typed("asleep")).toEqual([]);
  expect(screen.getByRole("dialog", { name: "Find" }).textContent).toContain(
    "No options found",
  );
  // A circle by its number: it, its boxes, then what leads there; and "1"
  // is no number that only begins with it.
  for (const text of ["state 3", "3", "3 sta"]) {
    const four = await typed(text);
    expect(four[0].startsWith("State 3:")).toBe(true);
    expect(four.slice(1, 3).every((one) => one.includes("state 3 →"))).toBe(
      true,
    );
    expect(four.slice(3).every((one) => one.includes("→ state 3"))).toBe(true);
    expect(four.length).toBe(4);
  }
  expect((await typed("1")).some((one) => /state 1\d/i.test(one))).toBe(false);
  expect((await typed("state 7"))[0].startsWith("State 7:")).toBe(true);
  expect(callsOf("editWorkflow").length).toBe(0);
});

test("a prompt a step names itself finds it, and a box that doesn't work here says so", async () => {
  await show("file-0.10.0-defaults", { os: "linux" });
  await find("example prompt release");
  expect(entries().length).toBeGreaterThan(0);
  expect(entries().every((one) => one.includes("“Example Prompt”"))).toBe(true);
  await show("windows-unregistered-f8", { os: "windows" });
  await find("f8 doesn't work");
  expect(entries().length).toBeGreaterThan(0);
});

test("arrows and Enter lead to a box: the keys are in the picture, it is marked and in sight, and no field opens", async () => {
  await show("users-keys");
  for (let i = 0; i < 8; i++)
    await press(screen.getByRole("button", { name: "Larger" }));
  await find();
  const all = entries().length;
  expect(all).toBeGreaterThan(100);
  await key("ArrowUp");
  expect(activeEntry()).toBe(entries()[0]);
  await key("PageDown");
  await key("ArrowDown");
  await key("ArrowUp");
  expect(activeEntry()).toBe(entries()[7]);
  for (let i = 0; i < all / 7 + 1; i++) await key("PageDown");
  expect(activeEntry()).toBe(entries()[all - 1]);
  const box = document.querySelector<HTMLElement>(
    '[data-finds][aria-selected="true"]',
  )!.dataset.finds!;
  expect(box.startsWith("box-")).toBe(true);
  // The Enter that opened something, still held down.
  await key("Enter", { repeat: true });
  expect(panelOpen()).toBe(true);
  const [left, top] = [frame().scrollLeft, frame().scrollTop];
  await key("Enter");
  expect([panelOpen(), inPicture(), stands()]).toEqual([false, true, 1]);
  expectSame(screen.queryByTestId("workflow-field"), null);
  expect(sentence()).toContain("Transition ");
  expect([frame().scrollLeft, frame().scrollTop]).not.toEqual([left, top]);
  // The marked one is the one chosen, and lies in the frame.
  const [mark] = frame().querySelectorAll("[data-stands]");
  const at = marks().querySelector(`[data-box="${box.slice(4)}"]`)!;
  const n = (of: Element, name: string) => Number(of.getAttribute(name));
  expect(n(mark, "x")).toBeLessThan(n(at, "x"));
  expect(n(mark, "x") + n(mark, "width")).toBeGreaterThan(n(at, "x"));
  const inner = frame().firstElementChild as HTMLElement;
  const wide = Number(
    frame().querySelector("svg")!.getAttribute("viewBox")!.split(" ")[2],
  );
  const px = (text: string) => parseFloat(text) || 0;
  const scale = px(inner.style.width) / wide;
  const x =
    px(inner.style.paddingLeft) - frame().scrollLeft + n(at, "x") * scale;
  const y = px(inner.style.paddingTop) - frame().scrollTop + n(at, "y") * scale;
  expect(x).toBeGreaterThanOrEqual(0);
  expect(y).toBeGreaterThanOrEqual(0);
  expect(y).toBeLessThan(300);
  // From there the arrows go on.
  await key("ArrowLeft");
  expect(sentence()?.startsWith("State")).toBe(true);
});

test("a click leads there too: the pointer that lay on the list takes the mark away only by a key or a press", async () => {
  await show();
  await find("state 3");
  const box = marks().querySelector("[data-box]")!;
  const at = (name: string) =>
    ((Number(box.getAttribute(name)) + 5) *
      parseFloat((frame().firstElementChild as HTMLElement).style.width)) /
    Number(
      frame().querySelector("svg")!.getAttribute("viewBox")!.split(" ")[2],
    );
  const [clientX, clientY] = [at("x"), at("y")];
  await act(async () => {
    fireEvent.pointerMove(document.querySelector("[data-finds]")!, {
      clientX,
      clientY,
    });
  });
  await press(document.querySelector("[data-finds]")!);
  expect([panelOpen(), inPicture(), stands()]).toEqual([false, true, 1]);
  expect(sentence()?.startsWith("State 3:")).toBe(true);
  const strong = () => {
    const now = standing();
    return now ? [now] : [];
  };
  const lines = strong();
  expect(lines.length).toBe(1);
  // The browser says where the pointer is, now that nothing lies over the
  // picture.
  await act(async () => {
    fireEvent.pointerOver(frame(), { clientX, clientY });
  });
  expect(strong()).toEqual(lines);
  await act(async () => {
    fireEvent.pointerMove(frame(), { clientX: clientX + 2, clientY });
  });
  expect(strong()).not.toEqual(lines);
  expect(stands()).toBe(1);
  await act(async () => {
    fireEvent.mouseDown(frame(), { button: 0, clientX, clientY });
  });
  expect(stands()).toBe(0);
});

test("a click leads there with the field open too, itself opened by a click", async () => {
  await show();
  const circle = frame().querySelector('[data-state="1"] circle')!;
  await act(async () => {
    fireEvent.pointerDown(circle, { button: 0, clientX: 9, clientY: 9 });
    fireEvent.pointerUp(circle, { button: 0, clientX: 9, clientY: 9 });
  });
  await settle();
  expect(screen.queryAllByTestId("workflow-field").length).toBe(1);
  // One is in the form of a new box.
  await press(screen.getByRole("button", { name: "Add a Transition" }));
  await press(
    within(screen.getByTestId("workflow-add")).getAllByRole("combobox")[0],
  );
  await press(screen.getAllByRole("option")[1]);
  await find("state 3");
  await act(async () => {
    fireEvent.pointerDown(document.querySelector("[data-finds]")!);
  });
  await press(document.querySelector("[data-finds]")!);
  expect(screen.queryAllByTestId("workflow-field").length).toBe(0);
  // The keys are in the picture, which brings what they are at in sight.
  expect([panelOpen(), inPicture(), stands()]).toEqual([false, true, 1]);
  expect(sentence()?.startsWith("State 3:")).toBe(true);
});

test("the field open at another box closes, and what was typed in it is stored", async () => {
  await show();
  await act(async () => frame().focus());
  for (let i = 0; i < 3; i++) await key("ArrowRight");
  while (!sentence()!.startsWith("Hold")) await key("ArrowDown");
  await key("Enter");
  const ms = screen.getByRole("spinbutton") as HTMLInputElement;
  await act(async () => {
    ms.focus();
    fireEvent.change(ms, { target: { value: "450" } });
  });
  mockCommand("editWorkflow", async () =>
    ok({ told: { kind: "changed" as const }, undo: null as never }),
  );
  await act(async () => panelButton("find").focus());
  await find("state 1");
  expect(JSON.stringify(callsOf("editWorkflow"))).toContain("450");
  await key("Enter");
  expectSame(screen.queryByTestId("workflow-field"), null);
  expect(sentence()?.startsWith("State 1:")).toBe(true);
});

for (const keyboard of ["tauri", "handy_keys"] as const) {
  /** Presses keys as this library tells of them. */
  const type = async (hotkey: string, codes: string[]) => {
    if (keyboard === "tauri") return typeKeys(...codes);
    const parts = hotkey.split("+");
    const main = parts.pop()!;
    for (const down of [true, false])
      await act(async () => {
        emitEvent("handyKeysEvent", {
          modifiers: parts,
          key: main,
          is_key_down: down,
          hotkey_string: hotkey,
        });
      });
    await settle();
  };

  test(`a key pressed leaves its boxes, with the shortcuts off only until then (${keyboard})`, async () => {
    await show("factory-macos", { keyboard });
    await find("state");
    expect(off).toBe(0);
    await pressKey();
    expect([off, listens(), keyCaptureRuns()]).toEqual([1, true, true]);
    await type("ctrl+space", ["ControlLeft", "Space"]);
    expect([off, listens(), keyCaptureRuns()]).toEqual([0, false, false]);
    expect(said()).toContain("Transitions with ⌃ Space");
    expect(field().value).toBe("");
    expect(entries().length).toBe(
      BOXES.filter((one) => one.keys === "ctrl+space").length,
    );
    expect(entries().every((one) => one.includes("⌃ Space"))).toBe(true);
    expect(document.activeElement === field()).toBe(true);
    expect(rawTextIn(document.body)).toEqual([]);
    // What is typed then makes that list shorter.
    await act(async () => {
      fireEvent.change(field(), { target: { value: "insert release" } });
    });
    expect(entries().length).toBe(2);
    await act(async () => {
      fireEvent.change(field(), { target: { value: "" } });
    });
    await press(screen.getByRole("button", { name: "Show All" }));
    expect(entries().length).toBe(CIRCLES.length + BOXES.length);
    expect(callsOf("checkKeyChoice").length).toBe(0);
    expect(callsOf("changeBinding").length).toBe(0);
  });

  test(`a key with one box leads right to it, and one without says so (${keyboard})`, async () => {
    await show("one-start-key", {
      keyboard,
      change: (view) => {
        const [first] = view.diagram.transitions;
        view.diagram.transitions = [
          first,
          ...view.diagram.transitions
            .slice(1)
            .map((one) => ({ ...one, keys: "f9", main_key: "f9" })),
        ];
        first.keys = "f7";
        first.main_key = "f7";
      },
    });
    await find();
    await pressKey();
    await type("ctrl+j", ["ControlLeft", "KeyJ"]);
    expect(said()).toContain("⌃J isn't in the workflow.");
    expect(entries()).toEqual([]);
    expect(off).toBe(0);
    await pressKey();
    await type("f7", ["F7"]);
    expect([panelOpen(), inPicture(), stands(), off]).toEqual([
      false,
      true,
      1,
      0,
    ]);
    expect(sentence()?.startsWith("Press F7")).toBe(true);
  });

  test(`Escape, a click beside it, another window in front and closing end the recording and give the shortcuts back (${keyboard})`, async () => {
    await show("factory-macos", { keyboard });
    const begin = async () => {
      if (!panelOpen()) await find();
      await pressKey();
      expect([off, listens()]).toEqual([1, true]);
    };
    await begin();
    await pressEscape();
    await settle();
    // It ends the recording alone.
    expect([off, listens(), panelOpen()]).toEqual([0, false, true]);
    expect(document.activeElement === field()).toBe(true);
    await begin();
    await act(async () => {
      fireEvent.pointerDown(screen.getByTestId("workflow-find-list"));
    });
    await settle();
    expect([off, listens(), panelOpen()]).toEqual([0, false, true]);
    await begin();
    await blur();
    expect([off, listens(), said()]).toEqual([0, false, undefined]);
    await begin();
    await press(screen.getByRole("button", { name: "Close" }));
    expect([off, panelOpen(), keyCaptureRuns()]).toEqual([0, false, false]);
    await begin();
    cleanup();
    await settle();
    expect([off, keyCaptureRuns()]).toEqual([0, false]);
  });

  test(`the window left or the field closed while the shortcuts still go off gives them back as well (${keyboard})`, async () => {
    for (const leave of [
      blur,
      async () => press(screen.getByRole("button", { name: "Close" })),
      async () => {
        cleanup();
        await settle();
      },
    ]) {
      await show("factory-macos", { keyboard });
      let gone = () => {};
      const slow = async () => {
        await new Promise<void>((resolve) => (gone = resolve));
        off += 1;
        return ok(null);
      };
      mockCommand("suspendAllBindings", slow);
      mockCommand("startHandyKeysRecording", slow);
      await find();
      await pressKey();
      await leave();
      expect(off).toBe(0);
      await act(async () => gone());
      await settle();
      expect([off, listens(), keyCaptureRuns()]).toEqual([0, false, false]);
    }
  });
}

test("keys that bring another window to the front are looked up all the same", async () => {
  await show();
  await find();
  await pressKey();
  await act(async () => {
    fireEvent.keyDown(window, { key: "Tab", code: "Tab" });
  });
  await blur();
  expect([off, listens()]).toEqual([0, false]);
  expect(said()).toContain("Transitions with ⇥");
});

test("a shortcut of the whole app is named, with the way to App Settings › General", async () => {
  await show();
  await find();
  await pressKey();
  await typeKeys("ControlLeft", "ShiftLeft", "KeyV");
  expect(said()).toContain(
    "⌃⇧V is “Paste Last Transcript”, a shortcut for the whole app.",
  );
  expect(said()).not.toContain("isn't in the workflow");
  await press(screen.getByRole("button", { name: "App Settings › General" }));
  expect(useNavigationRequest.getState().requested).toEqual({
    kind: "application",
    page: "general",
  });
  expect([panelOpen(), off]).toEqual([false, 0]);
});

test("the key that cancels a recording is named", async () => {
  await show("factory-macos", {
    change: (view) => (view.cancel_keys = "ctrl+shift+k"),
  });
  await find();
  await pressKey();
  await typeKeys("ControlLeft", "ShiftLeft", "KeyK");
  expect(said()).toContain("⌃⇧K cancels the recording, in every state.");
  expect(said()).not.toContain("isn't in the workflow");
});

test("a workflow that can't be changed here is searched as well", async () => {
  await show("factory-macos", { editable: false });
  await act(async () => frame().focus());
  await key("f", { code: "KeyF" });
  await frames();
  await act(async () => {
    fireEvent.change(field(), { target: { value: "state 10" } });
  });
  await key("Enter");
  expect(sentence()?.startsWith("State 10:")).toBe(true);
  expect(inPicture()).toBe(true);
});

test("on macOS, where the page takes Tab's step itself, the last button of the window is a stop too, and Tab goes round after it", async () => {
  await show();
  await find();
  const name = () =>
    document.activeElement?.getAttribute("aria-label") ??
    document.activeElement?.textContent;
  await key("Tab");
  expect(name()).toBe("Press a Key");
  await key("Tab");
  expect(name()).toBe("Close");
  await key("Tab", { shiftKey: true });
  expect(name()).toBe("Press a Key");
});

const picture = drawnAlone;
const drawnAgain = async (before: string) => {
  await waitFor(() => expect(picture() === before).toBe(false), {
    timeout: 20_000,
  });
  await settle();
};

test("a workflow that changes while the list is open leaves the mark, what is typed and the keys where they are", async () => {
  const view = await show();
  await find("release");
  for (let i = 0; i < 20 && !activeEntry().includes("insert"); i++)
    await key("ArrowDown");
  expect(activeEntry()).toContain("insert");
  const before = picture();
  const taken = activeEntry();
  const index = entries().indexOf(taken);
  // Another window takes a box away that stands before it.
  view.diagram.transitions = view.diagram.transitions.filter(
    (one) => !(one.from === 1 && one.on === "release"),
  );
  await act(async () => {
    setBackendSettings(structuredClone(useSettingsStore.getState().settings!));
    await useSettingsStore.getState().refreshSettings();
  });
  await drawnAgain(before);
  expect([panelOpen(), field().value]).toEqual([true, "release"]);
  expect(document.activeElement === field()).toBe(true);
  const plain = (text: string) => text.replace(/state \d+/g, "state");
  expect(plain(activeEntry())).toBe(plain(taken));
  expect(entries().indexOf(activeEntry())).not.toBe(index);
  const marked = activeEntry();
  await key("Enter");
  expect([panelOpen(), inPicture(), stands()]).toEqual([false, true, 1]);
  expect(sentence()).toContain(/state \d+/.exec(marked)![0]);
});

for (const keyboard of ["tauri", "handy_keys"] as const)
  test(`whatever one does on the page, the shortcuts are off exactly while it asks for a key, and nothing is stored (${keyboard})`, async () => {
    await show("factory-linux", { os: "linux", keyboard });
    let seed = 7;
    const next = (below: number) => {
      seed = (seed * 48271) % 2147483647;
      return seed % below;
    };
    let work = false;
    const steps: [string, () => Promise<unknown>][] = [
      ["open", async () => panelOpen() || (await openPanel("find"))],
      [
        "ask",
        async () => {
          if (panelOpen() && !listens()) await pressKey();
        },
      ],
      [
        "ask twice",
        async () => {
          const button = screen.queryByRole("button", { name: "Press a Key" });
          if (!button) return;
          await act(async () => {
            fireEvent.click(button);
            fireEvent.click(button);
          });
        },
      ],
      ["Escape", () => pressEscape()],
      ["another window", blur],
      [
        "a key",
        async () => {
          if (keyboard === "tauri") return typeKeys("F7");
          for (const down of [true, false])
            await act(async () => {
              emitEvent("handyKeysEvent", {
                modifiers: [],
                key: "f7",
                is_key_down: down,
                hotkey_string: "f7",
              });
            });
        },
      ],
      [
        "close",
        async () => {
          const close = screen.queryByRole("button", { name: "Close" });
          if (close) await press(close);
        },
      ],
      [
        "another profile",
        async () => {
          work = !work;
          await act(async () =>
            turnTo(work ? { kind: "profile", id: WORK } : DEFAULTS_SCOPE),
          );
        },
      ],
    ];
    const done: string[] = [];
    let asked = 0;
    for (let i = 0; i < 200; i++) {
      // Twice as often what leads to a recording.
      const [name, step] = steps[next(steps.length + 4) % steps.length];
      done.push(name);
      await step();
      await settle();
      asked += listens() ? 1 : 0;
      expect([done.slice(-6).join(), off > 0, keyCaptureRuns()]).toEqual([
        done.slice(-6).join(),
        listens(),
        listens(),
      ]);
    }
    expect(asked).toBeGreaterThan(10);
    cleanup();
    await settle();
    expect([off, keyCaptureRuns()]).toEqual([0, false]);
    for (const stores of [
      "editWorkflow",
      "changeBinding",
      "setProfileValue",
      "setProfileEntry",
    ] as const)
      expect([stores, callsOf(stores).length]).toEqual([stores, 0]);
  });

test("F typed in a field stays a letter there", async () => {
  await show();
  await act(async () => frame().focus());
  for (let i = 0; i < 3; i++) await key("ArrowRight");
  while (!sentence()!.startsWith("Hold")) await key("ArrowDown");
  await key("Enter");
  await act(async () => screen.getByRole("spinbutton").focus());
  expect(await key("f", { code: "KeyF" })).toBe(true);
  expect(panelOpen()).toBe(false);
  await pressEscape();
  await find();
  expect(await key("f", { code: "KeyF" })).toBe(true);
  expect(panelOpen()).toBe(true);
});
