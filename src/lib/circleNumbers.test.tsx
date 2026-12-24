// DanyWhere: the main window tells the numbers the workflow's picture writes
// in its circles without a name (`lib/circleNumbers.ts`), for the overlay and
// the tray: nothing is drawn for a workflow without such circles.
import { describe, expect, test } from "bun:test";
import { act, render } from "@testing-library/react";
import type { WorkflowView } from "@/bindings";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { numbersIn, useCircleNumbers } from "./circleNumbers";

const state = (number: number, circles: number[], held: string[] = []) => ({
  id: number,
  number,
  circles,
  held,
  at: { x: 0, y: 0, width: 1, height: 1 },
});

const Told = ({ settings }: { settings: unknown }) => {
  useCircleNumbers(settings);
  return null;
};

const wait = (ms: number) =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, ms));
  });

/** Rest, F9 into circle 14 and back. */
const view = (): WorkflowView => {
  const press = (
    from: number,
    to: number | null,
    exit: string,
    keys = "f9",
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
  const at = (circle: number) => ({ circle, held: [], main_keys: [] });
  return {
    follows_defaults: false,
    hold_ms: 400,
    diagram: {
      states: [at(0), at(14)],
      transitions: [
        press(0, 1, "in"),
        press(0, 1, "too", "f8"),
        press(1, null, "out"),
      ],
    },
    exit_pieces: [],
    unregistered: [],
    unreached_states: [],
    unreached_transitions: [],
    left_out: [],
    hints: [],
    keys_unheard: null,
    prompts: [],
    cancel_keys: null,
  } as unknown as WorkflowView;
};

describe("the numbers of the circles", () => {
  test("the picture's, not the stored workflow's", () => {
    const states = [state(0, [0]), state(1, [3]), state(2, [14])];
    expect(numbersIn({ states }, [14])).toEqual([{ circle: 14, number: 2 }]);
  });

  test("one drawn more than once has that of no key down", () => {
    const states = [
      state(0, [0]),
      state(1, [14], ["f9"]),
      state(4, [14]),
      state(5, [8], ["f9"]),
      state(6, [8], ["f8"]),
    ];
    expect(numbersIn({ states }, [14, 8, 99])).toEqual([
      { circle: 14, number: 4 },
      { circle: 8, number: 5 },
    ]);
    // Drawn as one with rest, it has none.
    expect(numbersIn({ states: [state(0, [0, 14])] }, [14])).toEqual([]);
  });

  test("are told for the layer they are of, and again after a change", async () => {
    mockCommand("getCirclesToNumber", () => [{ layer: "mail", circles: [14] }]);
    mockCommand("getWorkflowView", () => ok(view()));
    const { rerender } = render(<Told settings={{ a: 1 }} />);
    await wait(1500);
    expect(callsOf("getWorkflowView")).toEqual([
      [{ kind: "profile", id: "mail" }],
    ]);
    expect(callsOf("tellCircleNumbers")).toEqual([
      ["mail", [{ circle: 14, number: 1 }]],
    ]);
    rerender(<Told settings={{ a: 2 }} />);
    await wait(1000);
    expect(callsOf("tellCircleNumbers")).toHaveLength(2);
  });

  test("nothing is drawn where no circle asks for it", async () => {
    render(<Told settings={{}} />);
    await wait(500);
    expect(callsOf("getCirclesToNumber")).toHaveLength(1);
    expect(callsOf("getWorkflowView")).toHaveLength(0);
    expect(callsOf("tellCircleNumbers")).toHaveLength(0);
  });
});
