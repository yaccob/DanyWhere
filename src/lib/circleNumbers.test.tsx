// DanyWhere: the main window tells the numbers the workflow's picture writes
// in its circles without a name (`lib/circleNumbers.ts`), for the overlay and
// the tray: nothing is drawn for a workflow without such circles.
import { describe, expect, mock, test } from "bun:test";
import { act, render } from "@testing-library/react";
import type { CircleName, StatePhase, WorkflowView } from "@/bindings";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { setOsType } from "@/test/tauri-mock";
import en from "@/i18n/locales/en/translation.json";
import states from "@/components/settings/workflow/testdata/states.json";
import type { T } from "./workflowDiagram/fromView";
import { drawView } from "./workflowDiagram/drawView";
import {
  namesDrawn,
  noteDrawn,
  numbersIn,
  useCircleNumbers,
} from "./circleNumbers";

const state = (
  number: number,
  circles: number[],
  held: string[] = [],
  phase: StatePhase = "idle",
) => ({
  id: number,
  number,
  circles,
  called: circles,
  held,
  phase,
  at: { x: 0, y: 0, width: 1, height: 1 },
});

const Told = ({
  settings,
  draw,
}: {
  settings: unknown;
  draw?: Parameters<typeof useCircleNumbers>[1];
}) => {
  useCircleNumbers(settings, draw);
  return null;
};

const wait = (ms: number) =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, ms));
  });

/** Rest, F9 into each of `circles` and back: circles that do the same. */
const view = (...circles: number[]): WorkflowView => {
  const press = (
    from: number,
    to: number | null,
    exit: string,
    keys: string,
  ) => ({
    from,
    on: "press" as const,
    keys,
    main_key: keys,
    modifiers: [],
    to,
    exit,
    steps: [],
  });
  const at = (circle: number) => ({
    circle,
    held: [],
    main_keys: [],
    phase: "idle" as const,
  });
  return {
    follows_defaults: false,
    hold_ms: 400,
    diagram: {
      states: [at(0), ...circles.map(at)],
      transitions: [
        ...circles.map((circle, i) =>
          press(0, i + 1, `in${circle}`, `f${i + 8}`),
        ),
        press(0, 1, "too", "f7"),
        ...circles.map((circle, i) => press(i + 1, null, `out${circle}`, "f9")),
      ],
    },
    exit_pieces: [],
    unregistered: [],
    unreached_states: [],
    unreached_transitions: [],
    not_running: [],
    left_out: [],
    hints: [],
    keys_unheard: null,
    prompts: [],
    cancel_keys: null,
  } as unknown as WorkflowView;
};

/** The words of the pictures, as the app has them in English. */
const words: T = (key, values) => {
  const found = key
    .split(".")
    .reduce<unknown>((at, part) => (at as Record<string, unknown>)?.[part], en);
  return String(found ?? key).replace(/\{\{(\w+)\}\}/g, (_, name) =>
    String(values?.[name] ?? ""),
  );
};

/** What the program answers for the layers `of`: each one's circles without
 * a name, its view and the names of its circles. */
const program = (
  of: Record<
    string,
    { circles: number[]; view: WorkflowView; names?: CircleName[] }
  >,
) => {
  const layer = (scope: unknown) =>
    of[(scope as { id?: string }).id ?? "default"];
  mockCommand("getCirclesToNumber", async () =>
    Object.entries(of).map(([layer, { circles }]) => ({ layer, circles })),
  );
  mockCommand("getWorkflowView", async (scope: unknown) =>
    ok(layer(scope).view),
  );
  mockCommand(
    "getWorkflowEditing",
    async (scope: unknown) =>
      ({ runs: true, circle_names: layer(scope).names ?? [] }) as never,
  );
};
const told = () => callsOf("tellCircleNumbers") as unknown[];

describe("the numbers of the circles", () => {
  test("the picture's, not the stored workflow's", () => {
    const states = [state(0, [0]), state(1, [3]), state(2, [14])];
    expect(numbersIn({ states })).toEqual([
      { circle: 3, number: 1 },
      { circle: 14, number: 2 },
    ]);
  });

  test("one drawn more than once has that of no key down", () => {
    const states = [
      state(0, [0]),
      state(1, [14], ["f9"]),
      state(4, [14]),
      state(5, [8], ["f9"]),
      state(6, [8], ["f8"]),
    ];
    expect(numbersIn({ states })).toEqual([
      { circle: 8, number: 5 },
      { circle: 14, number: 4 },
    ]);
    // Come to with a recording too, it is called as where none runs: nothing
    // else is said of it in the overlay.
    expect(
      numbersIn({
        states: [
          state(0, [0]),
          state(3, [14], [], "text"),
          state(9, [14], ["f9"]),
        ],
      }),
    ).toEqual([{ circle: 14, number: 9 }]);
    // Drawn as one with rest, it has none.
    expect(numbersIn({ states: [state(0, [0, 14])] })).toEqual([]);
  });

  test("are told for the layer they are of", async () => {
    program({ mail: { circles: [14], view: view(14) } });
    render(<Told settings={{ a: 1 }} />);
    await wait(1500);
    expect(callsOf("getWorkflowView")).toEqual([
      [{ kind: "profile", id: "mail" }],
    ]);
    expect(told()).toEqual([["mail", [{ circle: 14, number: 14 }]]]);
  });

  test("are those the page writes, also beside a circle with a name that does the same", async () => {
    // The page draws circles of different names apart, and a circle without
    // one from its twin with one (`mergedGraph`).
    const twins = view(21, 22, 23);
    for (const named of [21, 22, 23]) {
      const names = [{ circle: named, name: "English" }];
      const rest = [21, 22, 23].filter((circle) => circle !== named);
      program({ default: { circles: rest, view: twins, names } });
      const before = told().length;
      const { unmount } = render(<Told settings={{ named }} />);
      await wait(1000);
      unmount();
      const page = await drawView(
        twins,
        "linux",
        words,
        undefined,
        true,
        undefined,
        names,
      );
      const on = (circle: number) =>
        page.states.find((state) => state.circles.includes(circle))!.number;
      expect(told().slice(before)).toEqual([
        ["default", rest.map((circle) => ({ circle, number: on(circle) }))],
      ]);
    }
  });

  test("are those the page writes in every workflow the page can make of the factory's", async () => {
    // The other profiles' names are the picture's as well.
    for (const { view, editing } of states as unknown as {
      view: WorkflowView;
      editing: { circle_names: CircleName[]; circles: number[] };
    }[]) {
      const circles = editing.circles.filter(
        (circle) =>
          circle !== 0 &&
          !editing.circle_names.some((one) => one.circle === circle),
      );
      const names = editing.circle_names;
      program({ default: { circles, view, names } });
      const before = told().length;
      const { unmount } = render(<Told settings={{ view }} />);
      await wait(2500);
      unmount();
      const page = await drawView(
        view,
        "linux",
        words,
        undefined,
        true,
        undefined,
        names,
      );
      expect(told().slice(before)).toEqual([
        [
          "default",
          numbersIn(page).filter((one) => circles.includes(one.circle)),
        ],
      ]);
    }
  }, 60_000);

  test("a picture is drawn once, however often the settings change and whichever profiles have it", async () => {
    const drawn = mock(async () => ({
      states: [state(0, [0]), state(1, [31])],
    }));
    const one = { circles: [31], view: view(31) };
    const follows = { ...view(31), follows_defaults: true };
    program({ default: one, mail: { circles: [31], view: follows } });
    const { rerender } = render(<Told settings={{ a: 0 }} draw={drawn} />);
    await wait(400);
    for (let a = 1; a <= 4; a++) {
      rerender(<Told settings={{ a }} draw={drawn} />);
      await wait(400);
    }
    expect(drawn).toHaveBeenCalledTimes(1);
    // Told each time all the same: the program may have another workflow.
    expect(told()).toHaveLength(10);
    // Another name, another picture; the one before an undo is known.
    const names = [{ circle: 31, name: "Mail" }];
    program({ default: { ...one, names } });
    rerender(<Told settings={{ a: 5 }} draw={drawn} />);
    await wait(400);
    expect(drawn).toHaveBeenCalledTimes(2);
    program({ default: one });
    rerender(<Told settings={{ a: 6 }} draw={drawn} />);
    await wait(400);
    expect(drawn).toHaveBeenCalledTimes(2);
  });

  test("the page's own picture counts: nothing is drawn beside it, and another number is told at once", async () => {
    const drawn = mock(async () => ({
      states: [state(0, [0]), state(1, [41])],
    }));
    setOsType("linux");
    const shown = view(41);
    program({ default: { circles: [41], view: shown } });
    noteDrawn(shown, [], "linux", "en", {
      states: [state(0, [0]), state(2, [41])],
    });
    render(<Told settings={{}} draw={drawn} />);
    await wait(400);
    expect(drawn).not.toHaveBeenCalled();
    expect(told()).toEqual([["default", [{ circle: 41, number: 2 }]]]);
    // Drawn again with other words, its circles lie otherwise.
    await act(async () =>
      noteDrawn(shown, [], "linux", "en", {
        states: [state(0, [0]), state(3, [41])],
      }),
    );
    await wait(50);
    expect(told()).toHaveLength(2);
    expect(told()[1]).toEqual(["default", [{ circle: 41, number: 3 }]]);
    // The same once more says nothing new.
    await act(async () =>
      noteDrawn(shown, [], "linux", "en", {
        states: [state(0, [0]), state(3, [41])],
      }),
    );
    await wait(50);
    expect(told()).toHaveLength(2);
  });

  test("a profile whose picture fails leaves the others their numbers", async () => {
    program({
      default: { circles: [51], view: view(51) },
      mail: { circles: [52], view: view(52) },
    });
    mockCommand("getWorkflowView", async (scope: unknown) =>
      (scope as { id?: string }).id ? ok(view(52)) : err("gone"),
    );
    render(<Told settings={{}} />);
    await wait(1500);
    expect(told()).toEqual([["mail", [{ circle: 52, number: 52 }]]]);
  });

  test("names of a workflow that isn't the one that runs are not the picture's", () => {
    const circle_names = [{ circle: 1, name: "Mail" }];
    expect(namesDrawn({ runs: true, circle_names })).toEqual(circle_names);
    expect(namesDrawn({ runs: false, circle_names })).toEqual([]);
    expect(namesDrawn(null)).toEqual([]);
  });

  test("nothing is drawn where no circle asks for it", async () => {
    render(<Told settings={{}} />);
    await wait(500);
    expect(callsOf("getCirclesToNumber")).toHaveLength(1);
    expect(callsOf("getWorkflowView")).toHaveLength(0);
    expect(callsOf("tellCircleNumbers")).toHaveLength(0);
  });
});
