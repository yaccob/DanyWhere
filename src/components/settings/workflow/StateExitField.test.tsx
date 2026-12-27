// DanyWhere: adding, naming, changing and taking away a state on the page
// "Workflow", a circle in which no recording runs and keys mean something
// else: with clicks and keys, what goes to the program. The very changes
// made here (`testdata/state-edits.json`) are made by the program's own test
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

setDefaultTimeout(60_000);
afterEach(() => switchTestLanguage("en"));

interface State {
  names: Record<string, unknown>;
  view: WorkflowView;
  editing: WorkflowEditing;
}
const STATES = states as unknown as State[];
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
const field = () => within(screen.getByTestId("workflow-field"));
const button = (name: string) => field().getByRole("button", { name });
const choose = async (name: string, option: string | RegExp) => {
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
const optionsOf = async (name: string) => {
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
const type = async (text: string, label = "Name") => {
  const input = field().getByLabelText(label) as HTMLInputElement;
  await act(async () => {
    input.focus();
    fireEvent.change(input, { target: { value: text } });
  });
  return input;
};
/** The new state's name in the form that adds it. */
const NEW_NAME = "Name of the new state";
/** What of the form is only about the new state. */
const newState = () => field().queryByRole("group", { name: "The new state" });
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
  test("a click on rest, a key and a name are enough for one, with its way back on the same key", async () => {
    await show(0);
    await clickRest();
    await key("ControlLeft", "F9");
    // It asks for nothing more: the key switches, into a new circle.
    expect(selected("Does")).toContain("only switch to another state");
    expect(selected("Where the new exit leads")).toContain("a new state");
    expect(
      field().getByText("From the new state back to rest: with Ctrl+F9"),
    ).toBeTruthy();
    await type("English", NEW_NAME);
    expect(rawTextIn()).toEqual([]);
    await press(button("Add"));
    expect(edits()).toEqual([change(0)]);
    // The picture has the name at its circle.
    await drawn(() => circleNamed("English") !== undefined);
  });

  test("what is about the new state stands in a part of its own, only while a new one is chosen", async () => {
    const n = at("a dictation on a letter, back in the state");
    await show(n);
    await clickRest();
    await choose("Where the new exit leads", "a new state");
    const part = within(newState()!);
    expect(
      part.getByText(
        "Every state needs a way back to rest. You add further exits afterwards in the diagram, at the circle of the new state.",
      ),
    ).toBeTruthy();
    expect(part.getByLabelText(NEW_NAME)).toBeTruthy();
    await key("ControlLeft", "F9");
    // The key back and the button that changes it belong together.
    const back = part.getByRole("group", {
      name: "From the new state back to rest: with Ctrl+F9",
    });
    expect(
      within(back).getAllByRole("button", { name: "Choose Another Key" })
        .length,
    ).toBe(1);
    // The way there isn't in it.
    expect(part.queryByText("Key: Ctrl+F9") === null).toBe(true);
    expect(
      part.queryByRole("combobox", { name: "Where the new exit leads" }) ===
        null,
    ).toBe(true);
    await choose("Where the new exit leads", /Letters/);
    expect(newState() === null).toBe(true);
    expect(field().queryAllByLabelText(NEW_NAME).length).toBe(0);
    expect(field().queryAllByText(/^From the new state/).length).toBe(0);
    expect(field().queryAllByText(/^Every state needs/).length).toBe(0);
    // A recording started into a new state has its end there too.
    await clickCircle("Letters");
    await key("KeyT");
    expect(newState() === null).toBe(true);
    await choose("Does", "start text recording");
    expect(within(newState()!).getByText("Key that ends it: T")).toBeTruthy();
  });

  test("a look at another target loses neither the new state's name nor its key back", async () => {
    await show(at("a dictation on a letter, back in the state"));
    await clickRest();
    await key("ControlLeft", "F9");
    await type("English", NEW_NAME);
    await press(
      within(newState()!).getByRole("button", { name: "Choose Another Key" }),
    );
    await pressKeys("ControlLeft", "F8");
    const back = "From the new state back to rest: with Ctrl+F8";
    expect(within(newState()!).getByText(back)).toBeTruthy();
    await choose("Where the new exit leads", /Letters/);
    expect(newState() === null).toBe(true);
    await choose("Where the new exit leads", "a new state");
    const part = within(newState()!);
    expect((part.getByLabelText(NEW_NAME) as HTMLInputElement).value).toBe(
      "English",
    );
    expect(part.getByText(back)).toBeTruthy();
    await press(button("Add"));
    const added = JSON.stringify(edits());
    expect(edits().length).toBe(1);
    for (const said of ["English", "f9", "f8"])
      expect(added.toLowerCase()).toContain(said.toLowerCase());
  });

  // The words of "leads to", "from" and "in", each with a value after it.
  const CASES = {
    fr: {
      to: [
        "Mène à",
        "l'état de repos",
        /^l'état \d+ · Letters$/,
        "un nouvel état",
      ],
      heading: /^Ajouter une sortie depuis l'état \d+ · Letters$/,
      back: "Du nouvel état vers le repos : avec Ctrl+F9",
    },
    it: {
      to: [
        "Dove porta",
        "a riposo",
        /^allo stato \d+ · Letters$/,
        "a un nuovo stato",
      ],
      heading: /^Aggiungi un'uscita dallo stato \d+ · Letters$/,
      back: "Dal nuovo stato di nuovo a riposo: con Ctrl+F9",
    },
    de: {
      to: [
        "Führt zu",
        "der Ruhe",
        /^Zustand \d+ · Letters$/,
        "einem neuen Zustand",
      ],
      heading: /^Ausgang von Zustand \d+ · Letters hinzufügen$/,
      back: "Vom neuen Zustand zurück in die Ruhe: mit Strg+F9",
    },
    pl: {
      to: ["Prowadzi do", "spoczynku", /^stanu \d+ · Letters$/, "nowego stanu"],
      heading: /^Dodaj wyjście ze stanu \d+ · Letters$/,
      back: "Z nowego stanu z powrotem do spoczynku: klawiszem Ctrl+F9",
    },
    cs: {
      to: ["Vede do", "klidu", /^stavu \d+ · Letters$/, "nového stavu"],
      heading: /^Přidat výstup ze stavu \d+ · Letters$/,
      back: "Z nového stavu zpět do klidu: klávesou Ctrl+F9",
    },
  } as const;
  for (const [language, { to, heading, back }] of Object.entries(CASES))
    test(`in ${language} each value has the case the words before it ask for`, async () => {
      const words = i18n.getFixedT(language);
      const target = words("settings.workflow.edit.newTarget");
      const [label, rest, state, another] = to;
      await show(at("a dictation on a letter, back in the state"));
      await switchTestLanguage(language);
      await clickRest();
      expect(field().getByText(label)).toBeTruthy();
      const fromRest = await optionsOf(target);
      expect(fromRest.some((one) => state.test(one ?? ""))).toBe(true);
      expect(fromRest).toContain(another);
      await press(button(words("settings.workflow.edit.chooseKey")));
      await pressKeys("ControlLeft", "F9");
      await choose(target, another);
      expect(field().getByText(back)).toBeTruthy();
      await clickCircle("Letters");
      expect(await optionsOf(target)).toContain(rest);
      expect(field().getByText(heading)).toBeTruthy();
      expect(rawTextIn()).toEqual([]);
    });

  test("without a name it is added too, and has its number", async () => {
    await show(0);
    await clickRest();
    await key("ControlLeft", "F9");
    await press(button("Add"));
    const { edits: made } = change(0) as { edits: unknown[] };
    expect(edits()).toEqual([{ op: "several", edits: made.slice(0, 2) }]);
  });

  test("in a profile's own workflow the change goes to that profile", async () => {
    await show(0, { kind: "profile", id: WORK });
    await clickRest();
    await key("ControlLeft", "F9");
    await type("English", NEW_NAME);
    await press(button("Add"));
    expect(callsOf("editWorkflow")[0]).toEqual([
      { kind: "profile", id: WORK },
      change(0),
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
    expect(field().queryAllByLabelText("Name").length).toBe(0);
    // The one there is belongs to the new state, which the form adds.
    expect(field().getAllByLabelText(NEW_NAME).length).toBe(1);
  });

  test("its key is changed at its box, for both ways", async () => {
    const n = at("another key");
    await show(n);
    await clickBox("press Ctrl+F9");
    await press(button("Change Key: Ctrl+F9"));
    await pressKeys("ControlLeft", "F8");
    expect(edits()).toEqual([change(n)]);
  });

  test("a letter starts a dictation there, which ends as one there is does and comes back; the page says which letter is gone", async () => {
    const n = at("a dictation on a letter, back in the state");
    await show(n);
    await clickCircle("Letters");
    expect(await optionsOf("Does")).toEqual([
      "only switch to another state",
      "start text recording",
      "start instruction recording",
    ]);
    // A key that only switches goes back to rest from here.
    expect(selected("Where the new exit leads")).toContain("rest");
    expect(letters()).toEqual([]);
    await key("KeyT");
    expect(callsOf("checkKeyChoice")[0][0]).toStartWith("workflow_state:");
    expect(letters()).toEqual([
      "While this state applies, you can't type “T”.",
    ]);
    await choose("Does", "start text recording");
    expect(selected("Where the new exit leads")).toContain("a new state");
    expect(field().getByText("Key that ends it: T")).toBeTruthy();
    // By what becomes of the text, the first of the ends there are.
    expect(selected("Ends like")).toBe("post-process, insert");
    expect((await optionsOf("Ends like")).length).toBe(3);
    expect(
      field().getByText(/^A new branch can't have an end of its own yet/),
    ).toBeTruthy();
    expect(rawTextIn()).toEqual([]);
    await press(button("Add"));
    expect(edits()).toEqual([change(n)]);
  });

  test("as a prefix: the recording started there leads to rest", async () => {
    const n = at("a dictation on a letter, back in the state");
    await show(n);
    await clickCircle("Letters");
    await key("KeyT");
    await choose("Does", "start text recording");
    expect(selected("After that back to")).toContain("Letters");
    await choose("After that back to", /^rest/);
    await press(button("Add"));
    const { edits: made } = change(n) as { edits: object[] };
    expect(edits()).toEqual([
      { op: "several", edits: [made[0], { ...made[1], to: { circle: 0 } }] },
    ]);
  });

  test("a state reached from a state comes back to that one, on the same key", async () => {
    const n = at("a dictation on a letter, back in the state");
    await show(n);
    await clickCircle("Letters");
    await key("KeyT");
    await choose("Where the new exit leads", "a new state");
    expect(selected("Does")).toContain("only switch");
    expect(
      field().getByText(
        /^From the new state back to state \d+ · Letters: with T$/,
      ),
    ).toBeTruthy();
    // The state's own name stands in a field of its own above it.
    expect((field().getByLabelText("Name") as HTMLInputElement).value).toBe(
      "Letters",
    );
    await type("Inner", NEW_NAME);
    await press(button("Add"));
    const state = { circle: STATES[n].names.$state };
    const way = {
      op: "add_exit",
      on: "press",
      keys: "t",
      steps: [],
      like: null,
    };
    expect(edits()).toEqual([
      {
        op: "several",
        edits: [
          { ...way, from: state, to: { new: 0 } },
          { ...way, from: { new: 0 }, to: state },
          { op: "set_circle_name", circle: { new: 0 }, name: "Inner" },
        ],
      },
    ]);
  });

  test("at rest no key is down, so no way out waits for one let go of or held", async () => {
    const n = at("a dictation on a letter, back in the state");
    await show(n);
    await clickRest();
    const events = () =>
      field().queryAllByRole("combobox", { name: "Event of the new exit" })
        .length;
    expect(events()).toBe(0);
    await clickCircle("Letters");
    expect(events()).toBe(1);
  });

  test("a circle that takes a held key for granted is named with the one that doesn't", async () => {
    const n = at("a dictation in the branch there is");
    await show(n);
    await clickCircle("Letters");
    await key("KeyE");
    await choose("Does", "start text recording");
    const { editing, names } = STATES[n];
    const held = editing.exits.find(
      (exit) => exit.from !== 0 && exit.phase === "text" && exit.on === "time",
    )!.from;
    const state = STATES[n].view.diagram.states;
    expect(state.some((one) => one.circle === held)).toBe(true);
    const options = await optionsOf("Where the new exit leads");
    for (const option of options.filter((one) => one !== "a new state")) {
      await choose("Where the new exit leads", option!);
      if (screen.queryByTestId("workflow-needs-held")) break;
    }
    const says = within(screen.getByTestId("workflow-needs-held"));
    expect(
      says.getByText(/expects Ctrl\+Alt\+.* to be held down/),
    ).toBeTruthy();
    await press(says.getByRole("button", { name: /^Lead to state \d+$/ }));
    expect(screen.queryByTestId("workflow-needs-held") === null).toBe(true);
    await press(button("Add"));
    expect(edits()).toEqual([change(n)]);
    expect(names.$free !== held).toBe(true);
  });

  test("a circle clicked in the picture says what the key does there", async () => {
    const n = at("a dictation in the branch there is");
    await show(n);
    await clickCircle("Letters");
    await key("KeyE");
    await press(button("Choose in the Picture"));
    // Whichever recording's circle: the key starts one.
    const recording = [...svg().querySelectorAll("[data-state]")].find(
      (one) =>
        one.getAttribute("data-state") !== "0" &&
        !textOf(one).includes("Letters"),
    )!;
    await clickOn(recording.querySelector("circle")!);
    expect(selected("Does")).toMatch(/^start (text|instruction) recording/);
    await press(button("Choose in the Picture"));
    await clickRest();
    expect(selected("Does")).toContain("only switch");
  });

  test("an instruction starts there and comes back", async () => {
    const n = at("an instruction, back in the state");
    await show(n);
    await clickCircle("Letters");
    await key("KeyI");
    await choose("Does", "start instruction recording");
    await press(button("Add"));
    expect(edits()).toEqual([change(n)]);
  });

  test("the way back on letting the key go: the state is there only while it is held", async () => {
    const n = at("only while the key is held");
    await show(n);
    await clickCircle("Letters");
    // The box that leads out by the key that led in.
    await act(async () => {});
    await clickBox("press Ctrl+F8", "back");
    await press(button("More"));
    await choose("Event", "release");
    expect(edits()).toEqual([change(n)]);
  });

  test("its way in is taken away with the box at rest, and Undo brings it back", async () => {
    const n = at("the way in taken away");
    await show(n);
    await clickBox("press Ctrl+F8");
    await press(button("Remove Exit"));
    expect(edits()).toEqual([change(n)]);
    await drawn(() => circleNamed("Letters") === undefined);
    await press(screen.getByRole("button", { name: "Undo" }));
    expect(edits()[1]).toEqual(UNDO);
  });

  test("a box that only switches or starts offers no step that delivers a text", async () => {
    await show(at("an instruction, back in the state"));
    await clickBox("press T");
    expect(
      field().queryAllByRole("combobox", { name: "Add a step" }).length,
    ).toBe(0);
    await clickBox("press Ctrl+Alt+Space", "an end");
    expect(
      field().queryAllByRole("combobox", { name: "Add a step" }).length,
    ).toBe(1);
  });

  test("nothing typed is lost: the form keeps its name and key, and a restart waits for them", async () => {
    await show(0);
    await clickRest();
    await key("ControlLeft", "F9");
    expect(anyDraftHeld()).toBe(true);
    await type("English", NEW_NAME);
    await press(button("Close"));
    expect(anyDraftHeld()).toBe(true);
    await clickRest();
    expect((field().getByLabelText(NEW_NAME) as HTMLInputElement).value).toBe(
      "English",
    );
    expect(field().getByText("Key: Ctrl+F9")).toBeTruthy();
    await press(button("Cancel"));
    await clickRest();
    expect((field().getByLabelText(NEW_NAME) as HTMLInputElement).value).toBe(
      "",
    );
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
