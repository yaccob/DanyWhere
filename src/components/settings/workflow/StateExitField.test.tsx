// DanyWhere: a state on the page "Workflow", a circle in which no recording
// runs and keys mean something else: naming it, changing its keys and taking
// it away, with clicks and keys, and what goes to the program; what the form
// adds there is `possibleHere.test.tsx`'s. The changes (`testdata/state-edits.json`) are made by the program's own test
// too (`transcription_coordinator/workflow_page_tests.rs`), which says what
// is stored and registered after each and what the keys do then, and writes
// what the page reads before and after (`testdata/states.json`).
import { afterEach, describe, expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import {
  ADD_ACTION,
  chooseDoes,
  doesNow,
  inActions,
  ONLY_LEADS,
} from "@/test/keyForm";
import type { WorkflowEditing, WorkflowView } from "@/bindings";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { saveBeforeQuit } from "@/lib/fieldSaves";
import { anyDraftHeld } from "@/lib/heldDrafts";
import { settingsWith } from "@/test/fixtures";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { setOsType } from "@/test/tauri-mock";
import { press, pressKeys, renderPage } from "@/test/render";
import i18n, { switchTestLanguage } from "@/test/i18n";
import { rawTextIn } from "@/test/visible";
import { WorkflowSettings } from "./WorkflowSettings";
import changes from "./testdata/state-edits.json";
import states from "./testdata/states.json";
import { keysUp } from "./testdata/stateWorkflows";

setDefaultTimeout(60_000);
afterEach(() => switchTestLanguage("en"));

interface State {
  names: Record<string, unknown>;
  view: WorkflowView;
  editing: WorkflowEditing;
}
const STATES = (states as unknown as State[]).map(keysUp);
const WORK = "profile_1795300000001";
const settings = settingsWith({ profiles: [{ id: WORK, name: "Work" }] });
const UNDO = { op: "replace", workflow: { format: 1 }, entries: [] };

/** The change `n` of the file, with this system's exits and circles. */
const change = (n: number): unknown => {
  const { names } = STATES[n];
  const filled = (value: unknown): unknown =>
    typeof value === "string" && value.startsWith("$")
      ? names[value]
      : Array.isArray(value)
        ? value.map(filled)
        : value && typeof value === "object"
          ? Object.fromEntries(
              Object.entries(value).map(([key, one]) => [key, filled(one)]),
            )
          : value;
  return filled(changes[n].edit);
};
const at = (name: string) => changes.findIndex((one) => one.name === name);

/** The page as it is before the change `n`; the next one is there once one
 * was made. */
const show = async (n: number, scope: Scope = DEFAULTS_SCOPE) => {
  cleanup();
  setOsType("linux");
  let now = n;
  before = callsOf("editWorkflow").length;
  mockCommand("getWorkflowView", async () => ok(STATES[now].view));
  mockCommand("getWorkflowEditing", async () => STATES[now].editing);
  mockCommand("editWorkflow", async () => {
    now = Math.min(now + 1, STATES.length - 1);
    return ok({ told: { kind: "changed" as const }, undo: UNDO });
  });
  await renderPage(<WorkflowSettings />, { settings, scope });
  await screen.findByTestId("workflow-picture", {}, { timeout: 20_000 });
};
const drawn = async (ready: () => boolean) => {
  for (let i = 0; i < 400 && !ready(); i++)
    await act(async () => {
      await new Promise((done) => setTimeout(done, 25));
    });
  expect(ready()).toBe(true);
};

const svg = () => screen.getByTestId("workflow-picture").querySelector("svg")!;
const clickOn = async (element: Element) => {
  await act(async () => {
    fireEvent.pointerDown(element, { button: 0, clientX: 10, clientY: 10 });
    fireEvent.pointerUp(element, { button: 0, clientX: 10, clientY: 10 });
  });
  await act(async () => {});
};
const textOf = (part: Element) =>
  [...part.querySelectorAll("text")].map((text) => text.textContent).join("|");
const circleNamed = (name: string) =>
  [...svg().querySelectorAll("[data-state]")].find((one) =>
    textOf(one).includes(name),
  );
const clickCircle = (name: string) =>
  clickOn(circleNamed(name)!.querySelector("circle")!);
const clickRest = () =>
  clickOn(svg().querySelector('[data-state="0"] circle')!);
const clickBox = (starts: string, circle?: string) => {
  const box = [...svg().querySelectorAll("[data-box]")].filter((one) =>
    textOf(one).startsWith(starts),
  );
  return clickOn(
    box[circle === undefined ? 0 : box.length - 1].querySelector("rect")!,
  );
};
const boxesOn = (starts: string) =>
  [...svg().querySelectorAll("[data-box]")].filter((one) =>
    textOf(one).startsWith(starts),
  ).length;
const field = () => within(screen.getByTestId("workflow-field"));
const button = (name: string) => field().getByRole("button", { name });
const choose = async (name: string | RegExp, option: string | RegExp) => {
  await press(field().getByRole("combobox", { name }));
  await press(
    screen
      .getAllByRole("option")
      .find((one) =>
        typeof option === "string"
          ? one.textContent === option
          : option.test(one.textContent ?? ""),
      )!,
  );
};
const optionsOf = async (name: string | RegExp) => {
  const box = field().getByRole("combobox", { name });
  await press(box);
  const options = screen.getAllByRole("option").map((one) => one.textContent);
  await act(async () => {
    fireEvent.keyDown(box, { key: "Escape" });
  });
  return options;
};
const selected = (name: string) =>
  field().getByRole("combobox", { name }).textContent ?? "";
/** What the page asked for since it was shown. */
let before = 0;
const edits = () =>
  callsOf("editWorkflow")
    .slice(before)
    .map(([, edit]) => edit as unknown);
const type = async (text: string, label = "Name of this state") => {
  const input = field().getByLabelText(label) as HTMLInputElement;
  await act(async () => {
    input.focus();
    fireEvent.change(input, { target: { value: text } });
  });
  return input;
};
/** The new state's name in the form that adds it. */
const NEW_NAME = "Name (optional)";
/** What of the form is only about the new state. */
const newState = () => field().queryByTestId("workflow-new-state");
const EVENT = "Event";
/** The form for a new box at the state whose field is open. */
const newBox = () => press(button("Add a Box"));
const missing = () =>
  field().queryByTestId("workflow-still-missing")?.textContent ?? "";
const canAdd = () => !(button("Add") as HTMLButtonElement).disabled;
const key = async (...codes: string[]) => {
  await press(button("Choose Key"));
  await pressKeys(...codes);
};
/** Whether the page says that a letter can't be typed any more. */
const letters = () =>
  field()
    .queryAllByTestId("workflow-takes-letter")
    .map((one) => one.textContent);

describe("a state on the page", () => {
  test("a new box begins empty, and can be added once key, event and target are chosen", async () => {
    await show(at("a dictation on a letter, back in the state"));
    await clickRest();
    expect(field().queryByRole("button", { name: "Add" }) === null).toBe(true);
    await newBox();
    expect(selected(EVENT)).toBe("Choose…");
    expect(selected("Leads to")).toBe("Choose…");
    expect(doesNow()).toBe(ONLY_LEADS);
    for (const row of ["Key", "Event", "Leads to"])
      expect(missing()).toContain(row);
    expect(canAdd()).toBe(false);
    await key("ControlLeft", "F9");
    expect(selected(EVENT)).toBe("Choose…");
    expect(missing()).not.toContain("Key");
    await choose(EVENT, /^press down/);
    expect(selected("Leads to")).toBe("Choose…");
    expect(canAdd()).toBe(false);
    await choose("Leads to", "a new state");
    expect(missing()).toBe("");
    expect(canAdd()).toBe(true);
    expect(edits()).toEqual([]);
  });

  test("another key leaves the event as chosen, and another event the key", async () => {
    await show(at("a dictation on a letter, back in the state"));
    await clickRest();
    await newBox();
    await choose(EVENT, /^press down/);
    await key("ControlLeft", "F9");
    expect(selected(EVENT)).toContain("press down");
    await choose(EVENT, /^tap/);
    expect(field().getByText(/F9/)).toBeTruthy();
    // Nothing is down at rest: letting go stands there, grey, with why.
    await press(field().getByRole("combobox", { name: EVENT }));
    const release = screen
      .getAllByRole("option")
      .find((one) => one.textContent?.startsWith("let go"))!;
    expect(release.getAttribute("aria-disabled")).toBe("true");
  });

  test("a letter alone can't be typed while the state applies: a new box says so where the key is pressed there", async () => {
    await show(at("a dictation on a letter, back in the state"));
    await clickCircle("Letters");
    await newBox();
    await key("KeyT");
    expect(letters()).toEqual([]);
    for (const event of [/^press down/, /^tap/]) {
      await choose(EVENT, event);
      expect(letters()).toEqual([
        "While this state applies, “T” doesn't reach other apps.",
      ]);
    }
    await press(button("Change Key: T"));
    await pressKeys("ControlLeft", "KeyT");
    expect(letters()).toEqual([]);
  });

  test("a new state is empty: only its name is asked, and no way out of it goes along", async () => {
    await show(at("a dictation on a letter, back in the state"));
    await clickRest();
    await newBox();
    await key("ControlLeft", "F9");
    await choose(EVENT, /^press down/);
    await choose("Leads to", "a new state");
    const part = within(newState()!);
    expect(part.getAllByRole("textbox").length).toBe(1);
    expect(part.queryAllByRole("button").length).toBe(0);
    expect(part.queryAllByRole("combobox").length).toBe(0);
    await choose("Leads to", /Letters/);
    expect(newState() === null).toBe(true);
    await choose("Leads to", "a new state");
    await type("English", NEW_NAME);
    await press(button("Add"));
    const NEW_STATE = { new: 0 };
    const [added] = edits() as [{ edits: Record<string, unknown>[] }];
    expect(added.edits.map(({ op }) => op)).toEqual([
      "add_exit",
      "set_circle_name",
    ]);
    expect(added.edits[0]).toMatchObject({ on: "press", to: NEW_STATE });
    expect(added.edits[1]).toMatchObject({ name: "English" });
  });

  test("the name typed for a new state stays through a look at another target", async () => {
    await show(at("a dictation on a letter, back in the state"));
    await clickRest();
    await newBox();
    await key("ControlLeft", "F9");
    await choose(EVENT, /^press down/);
    await choose("Leads to", "a new state");
    await type("English", NEW_NAME);
    await choose("Leads to", /Letters/);
    expect(newState() === null).toBe(true);
    await choose("Leads to", "a new state");
    const name = within(newState()!).getByLabelText(NEW_NAME);
    expect((name as HTMLInputElement).value).toBe("English");
    await press(button("Add"));
    const [added] = edits() as [{ edits: Record<string, unknown>[] }];
    expect(added.edits[1]).toMatchObject({
      op: "set_circle_name",
      circle: { new: 0 },
      name: "English",
    });
  });

  // The words of "leads to", "from" and "in", each with a value after it.
  const CASES = {
    de: {
      to: [
        "Führt zu",
        "der Ruhe (0)",
        /^Zustand \d+ · Letters$/,
        "einem neuen Zustand",
      ],
      heading: /^Neuer Kasten in Zustand \d+ · Letters$/,
    },
    pl: {
      to: [
        "Prowadzi do",
        "spoczynku (0)",
        /^stanu \d+ · Letters$/,
        "nowego stanu",
      ],
      heading: /^Nowe pole w stanie \d+ · Letters$/,
    },
    cs: {
      to: ["Vede do", "klidu (0)", /^stavu \d+ · Letters$/, "nového stavu"],
      heading: /^Nové pole ve stavu \d+ · Letters$/,
    },
  } as const;
  for (const [language, { to, heading }] of Object.entries(CASES))
    test(`in ${language} each value has the case the words before it ask for`, async () => {
      const words = i18n.getFixedT(language);
      const target = words("settings.workflow.edit.target");
      const add = () => press(button(words("settings.workflow.edit.add")));
      const [label, rest, state, another] = to;
      await show(at("a dictation on a letter, back in the state"));
      await switchTestLanguage(language);
      await clickRest();
      await add();
      expect(field().getByText(label)).toBeTruthy();
      const fromRest = await optionsOf(target);
      expect(fromRest.some((one) => state.test(one ?? ""))).toBe(true);
      expect(fromRest).toContain(another);
      await clickCircle("Letters");
      await add();
      expect(await optionsOf(target)).toContain(rest);
      // The state one is in, after "in".
      const plus = document.querySelector("[data-add-exit]")!;
      expect(plus.getAttribute("aria-label")).toMatch(heading);
      expect(rawTextIn()).toEqual([]);
    });

  test("in a profile's own workflow the change goes to that profile", async () => {
    await show(0, { kind: "profile", id: WORK });
    await clickRest();
    await newBox();
    await key("ControlLeft", "F9");
    await choose(EVENT, /^press down/);
    await choose("Leads to", "a new state");
    await press(button("Add"));
    expect(callsOf("editWorkflow")[0]).toEqual([
      { kind: "profile", id: WORK },
      expect.objectContaining({ op: "add_exit" }),
    ] as never);
  });

  test("its circle has a name in its field, stored once the field is left", async () => {
    const n = at("another name");
    for (const leave of ["Enter", "blur", "Escape", "box", "close"]) {
      await show(n);
      await clickCircle("English");
      const input = await type(" Letters ");
      expect(edits()).toEqual([]);
      if (leave === "Enter")
        await act(async () => {
          fireEvent.keyDown(input, { key: "Enter" });
        });
      else if (leave === "blur") await act(async () => input.blur());
      else if (leave === "Escape")
        await act(async () => {
          fireEvent.keyDown(input, { key: "Escape" });
        });
      else if (leave === "close") {
        // A press elsewhere takes the cursor out of the text.
        await act(async () => input.blur());
        await press(button("Close"));
      } else {
        await act(async () => input.blur());
        await clickBox("press Ctrl+F9");
      }
      expect(edits()).toEqual([change(n)]);
      await drawn(() => circleNamed("Letters") !== undefined);
      expect(circleNamed("English") === undefined).toBe(true);
    }
  });

  test("a name taken away goes as none, one refused stands as it is stored, and a Quit waits for one typed", async () => {
    const n = at("another key");
    await show(n);
    await clickCircle("Letters");
    let input = await type("   ");
    await act(async () => input.blur());
    expect(edits()).toEqual([{ ...(change(n - 1) as object), name: null }]);

    await show(n);
    mockCommand("editWorkflow", async () => err("circle-not-found:4"));
    await clickCircle("Letters");
    input = await type("Other");
    await act(async () => input.blur());
    expect(input.value).toBe("Letters");

    await show(n);
    let store = () => {};
    mockCommand("editWorkflow", async () => {
      await new Promise<void>((done) => {
        store = done;
      });
      return ok({ told: { kind: "changed" as const }, undo: UNDO });
    });
    await clickCircle("Letters");
    input = await type("Other");
    let over = false;
    await act(async () => {
      input.blur();
      void saveBeforeQuit().then(() => {
        over = true;
      });
    });
    expect(over).toBe(false);
    await act(async () => store());
    await act(async () => {});
    expect(over).toBe(true);
  });

  test("rest has no name", async () => {
    await show(1);
    await clickRest();
    expect(field().queryAllByRole("textbox").length).toBe(0);
  });

  test("its key is changed at its box, there and back each at its own", async () => {
    const n = at("another key");
    await show(n);
    await clickBox("press Ctrl+F9");
    await press(button("Change Key (Press and Release): Ctrl+F9"));
    await pressKeys("ControlLeft", "F8");
    expect(edits()).toEqual([change(n)]);
    // The key back is on the old one still, and so is its box.
    await drawn(() => boxesOn("press Ctrl+F8") === 1);
    expect(boxesOn("press Ctrl+F9")).toBe(1);
    await clickBox("press Ctrl+F9");
    await press(button("Change Key (Press and Release): Ctrl+F9"));
    await pressKeys("ControlLeft", "F8");
    expect(edits()).toEqual([change(n), change(n + 1)]);
  });

  test("a circle clicked in the picture is where it leads, the actions stay, and why it can't is said", async () => {
    const n = at("a dictation in the branch there is");
    await show(n);
    await clickCircle("Letters");
    await newBox();
    await key("KeyE");
    await choose(EVENT, /^press down/);
    await press(button("Choose in the Picture"));
    // Whichever recording's circle: none is started by what is chosen.
    const recording = [...svg().querySelectorAll("[data-state]")].find(
      (one) =>
        one.getAttribute("data-state") !== "0" &&
        !textOf(one).includes("Letters"),
    )!;
    await clickOn(recording.querySelector("circle")!);
    expect(doesNow()).toBe(ONLY_LEADS);
    expect(field().getByTestId("workflow-misfit").textContent).toContain(
      "A recording runs in",
    );
    expect(canAdd()).toBe(false);
    await chooseDoes("start text recording");
    expect(field().queryByTestId("workflow-misfit") === null).toBe(true);
    expect(edits()).toEqual([]);
  });

  test("its way in is taken away with the box at rest, and Undo brings it back", async () => {
    const n = at("the way in taken away");
    await show(n);
    await clickBox("press Ctrl+F8");
    await press(button("Delete Box"));
    expect(edits()).toEqual([change(n)]);
    await drawn(() => circleNamed("Letters") === undefined);
    await press(screen.getAllByRole("button", { name: "Undo" })[0]);
    expect(edits()[1]).toEqual(UNDO);
  });

  test("a box that starts offers no step that delivers a text: each is grey, with why", async () => {
    await show(at("an instruction, back in the state"));
    const offered = async () => {
      await press(inActions().getByRole("combobox", { name: ADD_ACTION }));
      return screen
        .getAllByRole("option")
        .filter((one) => one.getAttribute("aria-disabled") !== "true").length;
    };
    await clickBox("press T");
    expect(await offered()).toBe(0);
    await clickBox("press Ctrl+Alt+Space", "an end");
    expect((await offered()) > 0).toBe(true);
  });

  test("a restart waits for the name and key typed, which Cancel ends and a field closed keeps", async () => {
    for (const way of ["Cancel", "Close"]) {
      await show(0);
      await clickRest();
      await newBox();
      await key("ControlLeft", "F9");
      expect(anyDraftHeld()).toBe(true);
      await choose("Leads to", "a new state");
      await type("English", NEW_NAME);
      await press(button(way));
      const kept = way === "Close";
      expect(anyDraftHeld()).toBe(kept);
      await clickRest();
      const name = field().queryByLabelText<HTMLInputElement>(NEW_NAME);
      expect(name?.value).toBe(kept ? "English" : undefined);
      expect(
        field().queryAllByRole("button", { name: "Add a Box" }).length,
      ).toBe(kept ? 0 : 1);
    }
  });

  test("in every language, with no raw text", async () => {
    for (const language of ["de", "sl", "hu"]) {
      await switchTestLanguage(language);
      await show(at("a dictation on a letter, back in the state"));
      await clickCircle("Letters");
      expect(rawTextIn()).toEqual([]);
    }
  });
});
