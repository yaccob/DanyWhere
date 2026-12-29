/**
 * DanyWhere: the factory's workflows for tests of the page "Workflow", as the
 * stand-in of the program has them (`pretendCore.ts`), one with a second area
 * whose recordings end in it, and their picture without a place for anything.
 */
import i18n from "i18next";
import type { CircleName, EditableExit } from "@/bindings";
import {
  draw,
  type Drawn,
  type ElkNode,
  type Layouter,
} from "@/lib/workflowDiagram/draw";
import {
  drawWords,
  graphOf,
  keyNames,
  startOrder,
  type T,
} from "@/lib/workflowDiagram/fromView";
import widths from "@/lib/workflowDiagram/widths.json";
import type { OSType } from "@/lib/utils/keyboard";
import factoryLinux from "../../../../../src-tauri/crates/danywhere-core/src/workflow/factory-linux.json";
import factoryMacos from "../../../../../src-tauri/crates/danywhere-core/src/workflow/factory-macos.json";
import factoryWindows from "../../../../../src-tauri/crates/danywhere-core/src/workflow/factory-windows.json";
import type { WorkflowEdit } from "../workflowEdits";
import {
  editedBy,
  editingOf,
  NOTHING_YET,
  viewOf,
  type Pretended,
} from "./pretendCore";

/** A workflow as the program stores it. */
export interface Stored {
  exits: {
    id: string;
    from: number;
    on: string;
    keys?: string | null;
    ms?: number | null;
    to: number;
    steps?: unknown;
    pieces?: unknown;
  }[];
  circle_names?: Record<string, string>;
}

/** `stored` for the stand-in of the program. The exits of one end are those that
 * do the same. */
export const pretended = ({ exits, circle_names }: Stored): Pretended => {
  const plain = exits.map((exit) => {
    const steps = (exit.steps ?? []) as { do: string }[];
    return {
      ms: null,
      ...exit,
      keys: exit.keys ?? null,
      steps,
      pieces: exit.pieces ?? null,
      end: steps.some((step) => step.do === "stop_recording")
        ? JSON.stringify(steps)
        : null,
      phase: "idle",
      entry: null,
    } as unknown as EditableExit;
  });
  const names = Object.entries(circle_names ?? {}).map(
    ([circle, name]): CircleName => ({ circle: Number(circle), name }),
  );
  const { exits: read } = editingOf({ exits: plain, names });
  return { exits: read, names, complete: true };
};

/** `workflow` with a second area: a key leads into a state in which nothing is
 * recorded, where the start key begins recordings that end there again. */
export const withArea = (workflow: Pretended, start: string): Pretended => {
  const [own] = workflow.exits.filter(
    ({ from, on, keys }) => from === 0 && on === "press" && keys === start,
  );
  const ends = workflow.exits.find(
    ({ on, keys, end }) => on === "press" && keys === start && end !== null,
  )!;
  const way = (
    from: number,
    on: string,
    keys: string,
    to: number,
    like?: EditableExit,
  ): WorkflowEdit => ({
    op: "add_exit",
    from: from < 0 ? { new: -from } : { circle: from },
    on,
    keys,
    to: to < 0 ? { new: -to } : { circle: to },
    steps: like?.steps ?? [],
    like: like?.id ?? null,
  });
  const made = editedBy(workflow, {
    op: "several",
    edits: [
      way(0, "press", "f8", -1),
      way(-1, "release", "f8", -2),
      way(-2, "press", "f8", -3),
      way(-3, "release", "f8", 0),
      way(-2, "press", start, -4, own),
      way(-4, "release", start, -5),
      way(-5, "press", start, -6, ends),
      way(-6, "release", start, -2),
      { op: "set_circle_name", circle: { new: 2 }, name: "Off" },
    ],
  });
  if (typeof made === "string") throw new Error(made);
  return made;
};

export const FACTORY = {
  macos: pretended(factoryMacos as Stored),
  windows: pretended(factoryWindows as Stored),
  linux: pretended(factoryLinux as Stored),
};

/** Where a picture lies doesn't matter here: all lies at one place. */
const NOWHERE: Layouter = {
  layout: async (graph: ElkNode) => ({
    ...graph,
    width: 10,
    height: 10,
    children: graph.children!.map((node) => ({ ...node, x: 0, y: 0 })),
    edges: graph.edges!.map((edge) => ({
      ...edge,
      sections: [
        {
          startPoint: { x: 0, y: 0 },
          endPoint: { x: 40, y: 0 },
          bendPoints: [],
        },
      ],
    })),
  }),
};

export const drawnOf = (workflow: Pretended, os: OSType): Promise<Drawn> => {
  const t = i18n.getFixedT("en") as unknown as T;
  const view = viewOf(workflow);
  return draw(
    {
      graph: graphOf(view, os, t, undefined, workflow.names),
      names: keyNames(os, t),
      words: drawWords(view, os, t),
      widths,
      startOrder: startOrder(view),
      ids: true,
      asLaidOut: true,
    },
    NOWHERE,
  );
};

/** Two keys lead to one state, which each leaves as it goes up: it is drawn
 * once for each, and its box on F7 stands at
 * each. */
export const TWO_STARTS: Pretended = (() => {
  const box = (
    from: number,
    on: "press" | "release",
    keys: string,
    to: number,
  ) =>
    ({
      op: "add_exit",
      from: { circle: from },
      on,
      keys,
      to: { circle: to },
      steps: [],
      like: null,
    }) as const;
  const result = editedBy(NOTHING_YET, {
    op: "several",
    edits: [
      box(0, "press", "f5", 1),
      box(0, "press", "f6", 1),
      box(1, "release", "f5", 0),
      box(1, "release", "f6", 0),
      box(1, "press", "f7", 2),
      box(2, "release", "f5", 2),
      box(2, "release", "f6", 2),
      box(2, "release", "f7", 1),
    ],
  });
  if (typeof result === "string") throw new Error(result);
  return result;
})();
