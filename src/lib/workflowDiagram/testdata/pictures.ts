/**
 * Every picture the checks of the lines are held to: the user's keys as the
 * approved drawing's model says them, every view the program gives (the
 * factory's keys of each system, the templates, the kept settings files),
 * what is left of them when boxes are taken away at rest, and three keys to
 * hold that take over from each other.
 */
import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { WorkflowView } from "@/bindings";
import type { OSType } from "@/lib/utils/keyboard";
import type { DrawInput, Graph } from "../draw";
import { drawWords, graphOf, keyNames, startOrder, type T } from "../fromView";
import widths from "../widths.json";
import { takeovers } from "./takeovers";
import {
  DRAWING_KEYS,
  DRAWING_START,
  DRAWING_WORDS,
  drawingGraph,
  type DrawingModel,
} from "./drawingModel";

const read = (path: string) =>
  JSON.parse(readFileSync(join(import.meta.dir, path), "utf8"));

/** The user's keys as `users-keys.svg` draws them. */
export const usersKeysModel = (): DrawInput => ({
  graph: drawingGraph(read("users-keys-model.json") as DrawingModel),
  names: DRAWING_KEYS,
  words: DRAWING_WORDS,
  widths,
  startOrder: DRAWING_START,
});

type Kept = WorkflowView | { same_as: string };

/** Every view the program gives, by its name, one that is the same as
 * another left out. */
export function keptViews(): [string, WorkflowView][] {
  const views = read(
    "../../../components/settings/workflow/testdata/views.json",
  ) as Record<string, Kept>;
  return Object.entries(views).flatMap(([name, view]) =>
    "same_as" in view ? [] : [[name, view]],
  );
}

/** Each template as the program shows it once it is taken over. */
const templates = () =>
  Object.entries(read("templates.json") as Record<string, WorkflowView>);

/** Every workflow the page's tests have: the program's views, the templates and
 * those with many start keys. */
export const testViews = (): [string, WorkflowView][] => [
  ...keptViews(),
  ...templates(),
  ...Object.entries(read("manyKeys.json") as Record<string, WorkflowView>),
];

/** The system a view is drawn for: the one its name says, else macOS. */
export const systemOf = (name: string): OSType =>
  (["linux", "windows"] as const).find((os) => name.includes(os)) ?? "macos";

/** The boxes at rest that lead into a recording. */
const startsAtRest = (graph: Graph) =>
  graph.trans.filter((t) => t.from === 0 && t.to !== null);

/** So many boxes make a large picture, which takes a second to draw. */
const LARGE = 100;

/** `input` without some of its boxes at rest: one taken away, or, but for a
 * large picture, all but one. */
function takenAway(name: string, input: DrawInput): [string, DrawInput][] {
  const starts = startsAtRest(input.graph);
  if (starts.length < 2) return [];
  const without = (gone: Set<unknown>): DrawInput => ({
    ...input,
    graph: {
      ...input.graph,
      trans: input.graph.trans.filter((t) => !gone.has(t)),
    },
  });
  return starts.flatMap((start, i): [string, DrawInput][] => [
    [`${name}, start ${i + 1} away`, without(new Set([start]))],
    ...(starts.length > 2 && input.graph.trans.length < LARGE
      ? [
          [
            `${name}, start ${i + 1} alone`,
            without(new Set(starts.filter((s) => s !== start))),
          ] as [string, DrawInput],
        ]
      : []),
  ]);
}

/** Every picture, by its name, in the words of `t`. */
export function pictures(t: T): [string, DrawInput][] {
  const whole: [string, DrawInput][] = [
    ["users-keys-model.json", usersKeysModel()],
    ["users-keys-model.json as caps", { ...usersKeysModel(), keys: "caps" }],
    ...[...keptViews(), ...templates()].map(
      ([name, view]): [string, DrawInput] => {
        const os = systemOf(name);
        return [
          name,
          {
            graph: graphOf(view, os, t),
            names: keyNames(os, t),
            words: drawWords(view, os, t),
            widths,
            startOrder: startOrder(view),
          },
        ];
      },
    ),
  ];
  return [
    ...whole,
    ...whole
      .filter(([name]) => !/^file-| as caps$/.test(name))
      .flatMap(([name, input]) => takenAway(name, input)),
    ...takeovers(),
  ];
}
