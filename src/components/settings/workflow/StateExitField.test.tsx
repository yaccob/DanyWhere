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
  LEADS,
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
  test("what is about the new state stands in a part of its own, only while a new one is chosen", async () => {
    const n = at("a dictation on a letter, back in the state");
    await show(n);
    await clickRest();
    await choose(LEADS, "a new state");
    const part = within(newState()!);
    expect(
      part.getByText(
        "The way back is added along with it. You add further keys afterwards in the new state.",
      ),
    ).toBeTruthy();
    expect(part.getByLabelText(NEW_NAME)).toBeTruthy();
    await key("ControlLeft", "F9");
    // The key back and the button that changes it belong together.
    const back = part.getByRole("group", {
      name: "Leave with: tap Ctrl+F9",
    });
    expect(
      within(back).getAllByRole("button", { name: "Choose Another Key" })
        .length,
    ).toBe(1);
    // The way there isn't in it.
    expect(part.queryByText("Key: Ctrl+F9") === null).toBe(true);
    expect(part.queryByRole("combobox", { name: LEADS }) === null).toBe(true);
    await choose(LEADS, /Letters/);
    expect(newState() === null).toBe(true);
    expect(field().queryAllByLabelText(NEW_NAME).length).toBe(0);
    expect(field().queryAllByText(/^Leave with/).length).toBe(0);
    expect(field().queryAllByText(/way back/).length).toBe(0);
    // A recording started into a new state has its end there too.
    await clickCircle("Letters");
    await key("KeyT");
    await chooseDoes("start text recording");
    expect(within(newState()!).getByText("End with: tap T")).toBeTruthy();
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
    const back = "Leave with: tap Ctrl+F8";
    expect(within(newState()!).getByText(back)).toBeTruthy();
    await choose(LEADS, /Letters/);
    expect(newState() === null).toBe(true);
    await choose(LEADS, "a new state");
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
    de: {
      to: [
        "Danach führt sie zu",
        "der Ruhe (0)",
        /^Zustand \d+ · Letters$/,
        "einem neuen Zustand",
      ],
      heading: /^Taste in Zustand \d+ · Letters hinzufügen$/,
    },
    pl: {
      to: [
        "Potem prowadzi do",
        "spoczynku (0)",
        /^stanu \d+ · Letters$/,
        "nowego stanu",
      ],
      heading: /^Dodaj klawisz w stanie \d+ · Letters$/,
    },
    cs: {
      to: [
        "Potom vede do",
        "klidu (0)",
        /^stavu \d+ · Letters$/,
        "nového stavu",
      ],
      heading: /^Přidat klávesu ve stavu \d+ · Letters$/,
    },
  } as const;
  for (const [language, { to, heading }] of Object.entries(CASES))
    test(`in ${language} each value has the case the words before it ask for`, async () => {
      const words = i18n.getFixedT(language);
      const target = new RegExp(
        `^(${words("settings.workflow.edit.target")}|${words("settings.workflow.form.thenTo")})$`,
      );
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
      await clickCircle("Letters");
      expect(await optionsOf(target)).toContain(rest);
      // The state one is in, after "in".
      const plus = document.querySelector("[data-add-exit]")!;
      expect(plus.getAttribute("aria-label")).toMatch(heading);
      expect(rawTextIn()).toEqual([]);
    });

  test("in a profile's own workflow the change goes to that profile", async () => {
    await show(0, { kind: "profile", id: WORK });
    await clickRest();
    await key("ControlLeft", "F9");
    await type("English", NEW_NAME);
    await press(button("Add"));
    expect(callsOf("editWorkflow")[0]).toEqual([
      { kind: "profile", id: WORK },
      expect.objectContaining({ op: "several" }),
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
    expect(field().queryAllByLabelText("Name of this state").length).toBe(0);
    // The one there is belongs to the new state, which the form adds.
    expect(field().getAllByLabelText(NEW_NAME).length).toBe(1);
  });

  test("its key is changed at its box, there and back each at its own", async () => {
    const n = at("another key");
    await show(n);
    await clickBox("press Ctrl+F9");
    await press(button("Change Key: Ctrl+F9"));
    await pressKeys("ControlLeft", "F8");
    expect(edits()).toEqual([change(n)]);
    // The key back is on the old one still, and so is its box.
    await drawn(() => boxesOn("press Ctrl+F8") === 1);
    expect(boxesOn("press Ctrl+F9")).toBe(1);
    await clickBox("press Ctrl+F9");
    await press(button("Change Key: Ctrl+F9"));
    await pressKeys("ControlLeft", "F8");
    expect(edits()).toEqual([change(n), change(n + 1)]);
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
    expect(doesNow()).toMatch(/^start (text|instruction) recording/);
    await press(button("Choose in the Picture"));
    await clickRest();
    expect(doesNow()).toContain("only switch");
  });

  test("its way in is taken away with the box at rest, and Undo brings it back", async () => {
    const n = at("the way in taken away");
    await show(n);
    await clickBox("press Ctrl+F8");
    await press(button("Remove Box"));
    expect(edits()).toEqual([change(n)]);
    await drawn(() => circleNamed("Letters") === undefined);
    await press(screen.getByRole("button", { name: "Undo" }));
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
      await key("ControlLeft", "F9");
      expect(anyDraftHeld()).toBe(true);
      await type("English", NEW_NAME);
      await press(button(way));
      const kept = way === "Close";
      expect(anyDraftHeld()).toBe(kept);
      await clickRest();
      const name = field().getByLabelText(NEW_NAME) as HTMLInputElement;
      expect(name.value).toBe(kept ? "English" : "");
      expect(field().queryAllByText("No key chosen yet").length).toBe(
        kept ? 0 : 1,
      );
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
