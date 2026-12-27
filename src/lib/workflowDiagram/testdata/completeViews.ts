/**
 * The two whole workflows every way of which stands in the core's
 * `tests/rules_cases.json`, as views the drawer takes: the factory's
 * (`factory-macos.json`) and it with ⌃F9 switching to a state in which T
 * dictates. In a whole workflow a circle has the same keys down on every way
 * into it, so each is drawn once, with those the file says are down there.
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

/** One event of a way and the keys down after it. */
export interface WayStep {
  on: string;
  keys: string;
  down: string[];
}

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

const mainKey = (keys: string) => keys.split("+").at(-1)!;

const viewOf = (all: Exit[], ways: WayStep[][]): WorkflowView => {
  // Commands from outside aren't drawn, nor is a press that changes nothing.
  const exits = all.filter(
    (exit) =>
      exit.on !== "command" && (exit.from !== exit.to || exit.steps.length > 0),
  );
  const held = new Map<number, string[]>([[0, []]]);
  for (const way of ways) {
    let circle = 0;
    for (const { on, keys, down } of way) {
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
  (read("tests/rules_cases.json").cases as Case[]).map((one) => ({
    name: one.workflow,
    view: viewOf(one.exits ?? read("factory-macos.json").exits, one.ways),
    names: Object.entries(one.circle_names ?? {}).map(([circle, name]) => ({
      circle: Number(circle),
      name,
    })),
    ways: one.ways,
  }));
