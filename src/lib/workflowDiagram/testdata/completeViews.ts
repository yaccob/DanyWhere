/**
 * The whole workflows every way of which stands in the core's
 * `tests/rules_cases.json`, as views the drawer takes: the factory's
 * (`factory-macos.json`), it with ⌃F9 switching to a state in which T
 * dictates, and one key there and back. In a whole workflow a circle has the
 * same keys down on every way into it, so each is drawn once.
 */
import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { CircleName, WorkflowView } from "@/bindings";
import { keptViews } from "./pictures";

const CORE = join(
  import.meta.dir,
  "../../../../src-tauri/crates/danywhere-core/src/workflow",
);
const read = (path: string) =>
  JSON.parse(readFileSync(join(CORE, path), "utf8"));

interface Exit {
  id: string;
  from: number;
  on: "press" | "release" | "time" | "command";
  keys: string;
  to: number;
  steps: { do: string; earlier_dictations?: boolean; text?: string }[];
}

/** One event of a way and the main keys down after it. */
export interface WayStep {
  on: string;
  keys: string;
  down: string[];
}

/** The workflows of the file that are drawn as they are, by their names: the
 * others have events no box stands for. */
const WHOLE = ["factory-macos", "f9-and-t", "option-space-and-back"];
const MOVES = ["press", "release", "time"];

interface Case {
  workflow: string;
  exits?: Exit[];
  circle_names?: Record<string, string>;
  ways: WayStep[][];
}

export interface Complete {
  name: string;
  view: WorkflowView;
  names: CircleName[];
  /** Every way from rest to rest, each loop once. */
  ways: WayStep[][];
}

export const mainKey = (keys: string) => keys.slice(keys.lastIndexOf("+") + 1);

const viewOf = (all: Exit[], ways: WayStep[][]): WorkflowView => {
  // Commands from outside aren't drawn, nor is a press that changes nothing.
  const exits = all.filter(
    (exit) =>
      exit.on !== "command" && (exit.from !== exit.to || exit.steps.length > 0),
  );
  const held = new Map<number, string[]>([[0, []]]);
  for (const way of ways) {
    let circle = 0;
    let down: string[] = [];
    for (const { on, keys } of way) {
      if (on === "press") down = [...down, keys];
      if (on === "release") down = down.filter((key) => key !== keys);
      circle = exits.find(
        (exit) => exit.from === circle && exit.on === on && exit.keys === keys,
      )!.to;
      held.set(circle, down);
    }
  }
  const circles = [0];
  for (const circle of circles)
    for (const { from, to } of exits)
      if (from === circle && !circles.includes(to)) circles.push(to);
  const view = structuredClone(
    keptViews().find(([name]) => name === "factory-macos")![1],
  );
  view.diagram = {
    states: circles.map((circle) => ({
      circle,
      held: held.get(circle)!,
      main_keys: held.get(circle)!.map(mainKey),
    })),
    transitions: circles.flatMap((circle, from) =>
      exits
        .filter((exit) => exit.from === circle)
        .map((exit) => ({
          from,
          on: exit.on as "press" | "release" | "time",
          keys: exit.keys,
          main_key: mainKey(exit.keys),
          modifiers: [],
          to: exit.to === 0 ? null : circles.indexOf(exit.to),
          exit: exit.id,
          steps: exit.steps.map((step) => ({
            action: step.do,
            prompt_id: null,
            earlier_dictations: step.earlier_dictations ?? null,
            text: step.text ?? null,
            key: null,
            values: [],
          })),
        })),
    ),
  } as unknown as WorkflowView["diagram"];
  return view;
};

export const completeWorkflows = (): Complete[] =>
  (read("tests/rules_cases.json").cases as Case[]).flatMap((one) => {
    // The cases of the starts that wait begin anywhere and tell no whole way.
    const waits = one.ways.some((way) =>
      way.some((step) => "recorder" in step),
    );
    if (!WHOLE.includes(one.workflow) || waits) return [];
    // A key that goes up after something else than a box took the workflow
    // elsewhere is no way through the picture either.
    const ways = one.ways.filter((way) =>
      way.every(({ on }) => MOVES.includes(on)),
    );
    const exits = one.exits ?? (read("factory-macos.json").exits as Exit[]);
    return [
      {
        name: one.workflow,
        view: viewOf(exits, ways),
        names: Object.entries(one.circle_names ?? {}).map(([circle, name]) => ({
          circle: Number(circle),
          name,
        })),
        ways,
      },
    ];
  });
