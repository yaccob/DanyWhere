// DanyWhere: a click on a state shows its keys (user, 2026-12-28: "dass ich
// beim Leertaste auslassen nach Zustand 57 eine Textaufnahme starte", and he
// didn't find where): what each does as it goes down and as it is let go of,
// and where one is then, one click away. Also a key that does nothing there and
// stays.
import { expect, setDefaultTimeout, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import i18n from "i18next";
import type { WorkflowEditing, WorkflowView } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { saidText } from "@/test/drawnTexts";
import { settingsWith } from "@/test/fixtures";
import { withSizes } from "@/test/layout";
import { switchTestLanguage } from "@/test/i18n";
import { doesNow, ONLY_LEADS, TYPED } from "@/test/keyForm";
import { press, renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn } from "@/test/visible";
import { editingOfView } from "@/test/workflowEditing";
import {
  editedBy,
  editingOf,
  NOTHING_YET,
  viewOf,
} from "./testdata/pretendCore";
import { WorkflowSettings } from "./WorkflowSettings";
import off from "./testdata/offState.json";
import views from "./testdata/views.json";

setDefaultTimeout(60_000);

/** "Off", which ⌥ Space leads to: Space let go of starts a recording there,
 * F12 does as it goes down, ⌥ Space leads back to rest. */
const OFF = off as unknown as { view: WorkflowView; editing: WorkflowEditing };
const FACTORY = views as unknown as Record<string, WorkflowView>;

const show = async (
  { view, editing }: { view: WorkflowView; editing: WorkflowEditing } = OFF,
  os: Parameters<typeof setOsType>[0] = "macos",
) => {
  cleanup();
  setOsType(os);
  mockCommand("getWorkflowView", async () => ok(structuredClone(view)));
  mockCommand("getWorkflowEditing", async () => structuredClone(editing));
  mockCommand("editWorkflow", async () =>
    ok({ told: { kind: "changed" as const }, undo: {} as never }),
  );
  await renderPage(<WorkflowSettings />, {
    settings: settingsWith({}),
    scope: DEFAULTS_SCOPE,
  });
  await screen.findByTestId("workflow-picture", {}, { timeout: 20_000 });
  await settle();
};

const field = () => screen.getByTestId("workflow-field");
const title = () => field().getAttribute("aria-label");
const click = async (element: Element) => {
  await act(async () => {
    const init = { button: 0, clientX: 0, clientY: 0 };
    fireEvent.pointerDown(element, init);
    fireEvent.pointerUp(element, init);
  });
  await settle();
};
const openState = async (number: number) => {
  const circles = screen
    .getByTestId("workflow-svg")
    .querySelectorAll("[data-state]");
  await click(
    [...circles].find(
      (one) => one.querySelector("text")!.textContent === String(number),
    )!,
  );
};
/** Each key of the field, line by line as one reads it. */
const rows = () =>
  within(screen.getByTestId("workflow-state-keys"))
    .queryAllByRole("listitem")
    .map((row) =>
      [...row.children].map((line) =>
        [...line.querySelectorAll("span")].length > 1 &&
        !line.className.includes("font-semibold")
          ? [...line.children].map((one) => saidText(one)).join(" | ")
          : saidText(line),
      ),
    );
const button = (name: string | RegExp) =>
  within(field()).getByRole("button", { name });

const numberOf = async (name: string) => {
  const circle = [
    ...screen.getByTestId("workflow-svg").querySelectorAll("[data-state]"),
  ].find((one) => one.textContent!.includes(name))!;
  return Number(circle.querySelector("text")!.textContent);
};

test("a state shows its keys: what the press does, what the release does, and where one is then", async () => {
  await show();
  await openState(await numberOf("Off"));
  expect(title()).toMatch(/^State \d+ · Off$/);
  const shown = rows().map((row) =>
    row.map((line) => line!.replace(/state \d+/, "state N")),
  );
  expect(shown.sort()).toEqual(
    [
      ["tap ⌥ Space", "only switches to rest"],
      [
        "tap Space",
        "on release | start text recording",
        "then state N, text recording runs",
      ],
      [
        "press F12",
        "on press | start text recording",
        "then state N, text recording runs",
      ],
    ].sort(),
  );
  // Nothing is missing there, so nothing says "yet".
  expect(screen.getByTestId("workflow-state-keys").textContent).not.toMatch(
    / yet|nothing/,
  );
  expect(rawTextIn()).toEqual([]);
});

test("the release that starts the recording is one click away, and so is the state after it", async () => {
  await show();
  const number = await numberOf("Off");
  await openState(number);
  /** The field shows the box of that half alone, with what it does. */
  const shows = () => [
    screen.getAllByTestId("box-steps").length,
    within(field()).getByRole("combobox", { name: "Event" }).textContent,
    doesNow(),
  ];
  await press(button("on release: start text recording"));
  expect(title()).toMatch(/^“release Space” in state \d+$/);
  expect(shows()).toEqual([1, "let go", "start text recording"]);
  await openState(number);
  await press(button("Change “tap Space” in state " + number + " · Off"));
  expect(title()).toBe(`“press Space” in state ${number} · Off`);
  expect(shows()).toEqual([1, "press down", ONLY_LEADS]);
  await openState(number);
  const [, then] = within(field()).getAllByRole("button", {
    name: /^then state/,
  });
  const [state] = /state \d+/.exec(then.textContent!)!;
  await press(then);
  expect(title()!.toLowerCase()).toBe(state);
  expect(rows().length).toBe(1);
  // Rest is a state too.
  await openState(number);
  await press(button("only switches to rest"));
  expect(title()).toBe("Rest (0)");
});

test("where more can happen while a key is down, one click leads to that", async () => {
  for (const [os, expected] of [
    [
      "macos",
      [
        [
          "press ⌃ Space",
          "start text recording",
          "what works while it is down",
        ],
      ],
    ],
    [
      "windows",
      [
        [
          "press Ctrl+Space",
          "start text recording",
          "what works while it is down",
        ],
      ],
    ],
    [
      "linux",
      [
        [
          "press Ctrl+Alt+Shift+Space",
          "start text recording",
          "what works while it is down",
        ],
        [
          "press Ctrl+Alt+Space",
          "start text recording",
          "what works while it is down",
        ],
      ],
    ],
  ] as const) {
    const view = FACTORY[`factory-${os}`];
    await show({ view, editing: editingOfView(view) }, os);
    await openState(0);
    expect(rows() as unknown).toEqual(expected as unknown);
    await press(
      within(field()).getAllByRole("button", {
        name: "what works while it is down",
      })[0],
    );
    expect(title()).toBe("State 1");
    expect(
      rows()
        .map(([event]) => event!.split(" ")[0])
        .sort(),
    ).toEqual(
      os === "linux" ? ["hold", "release"] : ["hold", "press", "release"],
    );
  }
});

test("held past its hold time and let go of: the two moments of one key", async () => {
  const view = FACTORY["factory-linux"];
  await show({ view, editing: editingOfView(view) }, "linux");
  await openState(2);
  expect(rows().sort()).toEqual(
    [
      [
        "hold Ctrl+Alt+Space",
        `on release | finish text recording, insert, ${TYPED}`,
        "then rest",
      ],
      [
        "release Ctrl+Alt+Space",
        "only switches to state 5, text recording runs",
      ],
    ].sort(),
  );
});

/** F9 starts a recording that ↩ drops; ⇥ and G do nothing there. */
const IGNORED = editedBy(NOTHING_YET, {
  op: "several",
  edits: (
    [
      [0, "f9", 1, "start_recording"],
      [1, "return", 0, "discard_recording"],
      [1, "tab", 1],
      [1, "g", 1],
    ] as [number, string, number, string?][]
  ).map(([from, keys, to, does]) => ({
    op: "add_exit",
    from: { circle: from },
    on: "press",
    keys,
    to: { circle: to },
    steps: does ? [{ do: does }] : [],
    like: null,
  })),
});
const ignoredShown = async (ignored?: WorkflowView["ignored"]) => {
  if (typeof IGNORED === "string") throw new Error(IGNORED);
  const view = viewOf(IGNORED);
  await show({
    view: ignored ? { ...view, ignored } : view,
    editing: editingOf(IGNORED),
  });
};

test("a key that does nothing and stays has its transition as any other: in the state, in the list and with its own field", async () => {
  await ignoredShown();
  const listed = [
    ...screen.getByTestId("workflow-list").querySelectorAll("tbody tr"),
  ].map((row) => saidText(row));
  expect(listed.find((row) => row!.includes("press ⇥"))).toContain(
    "no action, key is caught",
  );
  await openState(1);
  expect(rows().find(([event]) => event === "press ⇥")).toEqual([
    "press ⇥",
    "nothing, then here again",
  ]);
  await press(button("Change “press ⇥” in state 1"));
  expect(title()).toBe("“press ⇥” in state 1");
  expect(screen.getByTestId("workflow-stand").textContent).toContain(
    "no action, key is caught",
  );
  // It doesn't only lead on, and it can be given an action, or be deleted.
  expect(field().textContent).not.toContain("only leads on");
  button("Delete Transition");
  within(field()).getByRole("combobox", { name: /Add an action/ });
  expect(rawTextIn()).toEqual([]);
});

test("its field says what becomes of the key, and which end it keeps off", async () => {
  const end = { keys: "ctrl+space", while_down: "tab" };
  for (const [goes, keeps_off, says] of [
    ["to_app", null, ["Does nothing here and goes to the app in front."]],
    [
      "caught",
      end,
      [
        "Does nothing here. The app in front doesn't get the key, because it does something in another state.",
        "Without this transition, “press ⌃ Space” would apply while ⇥ is down.",
      ],
    ],
    [
      "caught_here",
      null,
      ["Does nothing here. The app in front doesn't get the key."],
    ],
  ] as const) {
    const exit = (IGNORED as { exits: { id: string; keys: string }[] }).exits;
    const { id } = exit.find(({ keys }) => keys === "tab")!;
    await ignoredShown([{ exit: id, keys: "tab", goes, keeps_off }]);
    await openState(1);
    await press(button("Change “press ⇥” in state 1"));
    for (const one of says) within(field()).getByText(one);
    expect(field().textContent!.split("Without this").length).toBe(
      keeps_off ? 2 : 1,
    );
  }
});

test("where a letter goes that does nothing and stays, its field says once", async () => {
  await ignoredShown();
  await openState(1);
  await press(button("Change “press G” in state 1"));
  expect(field().textContent!.split("doesn't get the key").length).toBe(2);
  expect(field().textContent).not.toContain("doesn't reach other apps");
});

test("two keys never stand there under one name, also where one of them does nothing", async () => {
  // With ⇧F7 down, ⇧F6 moves only F6; F6 alone the state takes and ignores.
  const ways: [number, string, string, number, string?][] = [
    [0, "press", "shift+f7", 1, "start_recording"],
    [1, "press", "shift+f6", 2, "stop_recording recognize history insert"],
    [1, "press", "f6", 1],
    [1, "release", "shift+f7", 0, "discard_recording"],
    [2, "release", "shift+f6", 0],
  ];
  const made = editedBy(NOTHING_YET, {
    op: "several",
    edits: ways.map(([from, on, keys, to, does]) => ({
      op: "add_exit",
      from: { circle: from },
      on,
      keys,
      to: { circle: to },
      steps: does?.split(" ").map((action) => ({ do: action })) ?? [],
      like: null,
    })),
  });
  if (typeof made === "string") throw new Error(made);
  for (const compact of [false, true]) {
    localStorage.setItem("danywhere.workflow.compact", String(compact));
    await show({ view: viewOf(made), editing: editingOf(made) });
    await openState(1);
    const events = rows().map(([event]) => event);
    expect(events.slice().sort()).toEqual([
      "press F6",
      "press ⇧F6",
      "release ⇧F7",
    ]);
    const ignored = rows().find(([event]) => event === "press F6")!;
    expect(ignored).toContain("nothing, then here again");
    // Each says of itself which it is, for a screen reader too.
    await press(button("Change “press ⇧F6” in state 1"));
    expect(title()).toBe("“press ⇧F6” in state 1");
  }
  localStorage.clear();
});

test("a state without a key says so, and adding one shows the form alone", async () => {
  const [view, editing] = [
    structuredClone(OFF.view),
    structuredClone(OFF.editing),
  ];
  const at = editing.circle_names[0].circle;
  const from = view.diagram.states.findIndex(({ circle }) => circle === at);
  view.diagram.transitions = view.diagram.transitions.filter(
    (one) => one.from !== from,
  );
  editing.exits = editing.exits.filter((exit) => exit.from !== at);
  await show({ view, editing });
  await openState(await numberOf("Off"));
  expect(rows()).toEqual([]);
  expect(screen.getByTestId("workflow-state-keys").textContent).toContain(
    "No key yet.",
  );
  await act(async () => {
    fireEvent.keyDown(screen.getByTestId("workflow-picture"), { key: "n" });
  });
  await settle();
  expectSame(screen.queryByTestId("workflow-state-keys"), null);
});

test("the field opens at its top, at the keys", async () => {
  const [view, editing] = [
    structuredClone(OFF.view),
    structuredClone(OFF.editing),
  ];
  // No key leads back to rest any more.
  const at = editing.circle_names[0].circle;
  const from = view.diagram.states.findIndex(({ circle }) => circle === at);
  const back = view.diagram.transitions.find(
    (one) => one.from === from && one.keys !== "space" && one.keys !== "f12",
  )!;
  view.diagram.transitions = view.diagram.transitions.filter(
    (one) => one !== back,
  );
  editing.exits = editing.exits.filter(({ id }) => id !== back.exit);
  // The form lies below what one sees of the field.
  withSizes({
    "[data-field-body]": { top: 0, height: 200, clientHeight: 200 },
    "[data-leads-to]": { top: 500, height: 30 },
  });
  const real = globalThis.ResizeObserver;
  globalThis.ResizeObserver = class {
    constructor(private readonly tell: () => void) {}
    observe() {
      this.tell();
    }
    unobserve() {}
    disconnect() {}
  } as unknown as typeof ResizeObserver;
  try {
    await show({ view, editing });
    await openState(await numberOf("Off"));
    const body = field().querySelector("[data-field-body]")!;
    expect(body.scrollTop).toBe(0);
  } finally {
    globalThis.ResizeObserver = real;
  }
});

test("a screen reader hears at the state what the release does", async () => {
  await show();
  await openState(await numberOf("Off"));
  const heard = screen.getByTestId("workflow-stand").textContent!;
  expect(heard).toContain("on release: start text recording");
});

test("in every language without a raw key", async () => {
  await show();
  await openState(await numberOf("Off"));
  for (const language of Object.keys(i18n.options.resources ?? {})) {
    await switchTestLanguage(language);
    await settle();
    expect([language, rawTextIn()]).toEqual([language, []]);
    expect([language, rows().length]).toEqual([language, 3]);
  }
});
