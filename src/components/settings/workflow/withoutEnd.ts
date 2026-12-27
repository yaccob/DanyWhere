/**
 * DanyWhere: the circles of the diagram the page warns of: those in which a
 * recording runs that no key ends with its text (`workflow::without_end` in
 * the core), and those no key leads back to rest from, also over others
 * (`deadEnds`): where they are in the picture, and what the page says of
 * them: what it means, what to do, and how one gets out.
 */
import type { WorkflowView } from "@/bindings";
import {
  nameLines,
  type Drawn,
  type DrawnAt,
  type DrawnCircle,
} from "@/lib/workflowDiagram/draw";
import { phasesOf, type T } from "@/lib/workflowDiagram/fromView";
import { drawnName } from "./circleNames";
import { commandAsTyped } from "./workflowEdits";

const sorted = (keys: readonly string[]) => [...keys].sort().join(" ");

type Circle = Pick<DrawnCircle, "circles" | "held">;

/** Whether `circle` of the picture shows the state `index` of the view. */
const shows = (view: WorkflowView, circle: Circle, index: number): boolean => {
  const state = view.diagram.states[index];
  return (
    circle.circles.includes(state.circle) &&
    sorted(state.held) === sorted(circle.held)
  );
};

/** The commands from outside that end a recording in `circle` with its text;
 * null where a key does, or where no recording runs. */
const commandsWithoutEnd = (
  view: WorkflowView,
  circle: Circle,
): string[] | null =>
  view.without_end.find(({ state }) => shows(view, circle, state))?.commands ??
  null;

const found = new WeakMap<WorkflowView, ReadonlySet<number>>();

/** The states of the view's diagram from which no way of a key leads to rest,
 * by their index. A way that never happens here (a press that isn't
 * registered) is none; but where that holds only because nothing leads to its
 * state, or because no key at all is heard, which the page says once, it
 * counts. The commands from outside are no key's way, as in `without_end`. */
export const deadEnds = (view: WorkflowView): ReadonlySet<number> => {
  const known = found.get(view);
  if (known) return known;
  const { states, transitions } = view.diagram;
  const never = new Set(view.keys_unheard ? [] : view.unreached_transitions);
  const unreached = new Set(view.unreached_states);
  const into = new Map<number, number[]>();
  const open: number[] = states.flatMap(({ circle }, index) =>
    circle === 0 ? [index] : [],
  );
  transitions.forEach(({ from, to }, index) => {
    if (never.has(index) && !unreached.has(from)) return;
    if (to === null) open.push(from);
    else into.set(to, [...(into.get(to) ?? []), from]);
  });
  const reaching = new Set(open);
  for (let at = open.pop(); at !== undefined; at = open.pop())
    for (const from of into.get(at) ?? [])
      if (!reaching.has(from)) {
        reaching.add(from);
        open.push(from);
      }
  const dead = new Set(
    [...states.keys()].filter((index) => !reaching.has(index)),
  );
  found.set(view, dead);
  return dead;
};

/** The state without a way to rest that `circle` shows; null for none. */
const deadEndAt = (view: WorkflowView, circle: Circle): number | null =>
  [...deadEnds(view)].find((index) => shows(view, circle, index)) ?? null;

const records = (view: WorkflowView, state: number) =>
  phasesOf(view)[state] !== "rest";

/** The drawn circles the picture marks, by their ids. */
export const circlesWarnedOf = (
  drawn: Drawn,
  view: WorkflowView,
): ReadonlySet<number> =>
  new Set(
    drawn.states
      .filter(
        (circle) =>
          commandsWithoutEnd(view, circle) !== null ||
          deadEndAt(view, circle) !== null,
      )
      .map((circle) => circle.id),
  );

const insert = (t: T) => ({ insert: t("overlay.keyLock.insert") });

/** How whoever is in such a state gets out of it now: "Back to Rest" in the
 * tray's menu, which waits while a recording runs, or cancelling that. */
const waysOut = (t: T, atRest: boolean, recording: boolean): string[] => [
  ...(atRest
    ? [t("settings.workflow.deadEnd.stuck", { toRest: t("tray.circleToRest") })]
    : []),
  ...(recording ? [t("settings.workflow.deadEnd.recording")] : []),
];

/** What is said at `circle`, null where there is nothing to warn of. `what`:
 * that no key ends the recording there with its text, and what does, or that
 * none leads back to rest; `todo`, may be empty: what to do about it, where
 * the workflow can be changed here (`editable`), and how one gets out. */
export const warningAt = (
  view: WorkflowView,
  circle: Circle,
  t: T,
  editable: boolean,
): { what: string; todo: string } | null => {
  const commands = commandsWithoutEnd(view, circle);
  const dead = deadEndAt(view, circle);
  if (commands === null && dead === null) return null;
  const what: string[] = [];
  const todo: string[] = [];
  if (commands !== null) {
    what.push(t("settings.workflow.withoutEnd.here", insert(t)));
    if (commands.length > 0)
      what.push(
        t("settings.workflow.withoutEnd.commands", {
          commands: commands
            .map(commandAsTyped)
            .join(t("settings.workflow.steps.separator")),
        }),
      );
  } else what.push(t("settings.workflow.deadEnd.here"));
  if (dead !== null) {
    if (editable) todo.push(t("settings.workflow.deadEnd.fix"));
    // "Insert" is the way out of a recording no key ends, said already.
    if (commands === null) {
      const recording = records(view, dead);
      todo.push(...waysOut(t, !recording, recording));
    }
  }
  return { what: what.join(" "), todo: todo.join(" ") };
};

/** {@link warningAt} as one text. */
export const warningSentence = (
  ...at: Parameters<typeof warningAt>
): string | null => {
  const said = warningAt(...at);
  return said && [said.what, said.todo].filter(Boolean).join(" ");
};

/** What is said above the diagram where a recording can't be ended. */
export const withoutEndNote = (view: WorkflowView, t: T): string[] =>
  view.without_end.length > 0
    ? [t("settings.workflow.withoutEnd.note", insert(t))]
    : [];

/** What is said above the diagram of the states no key leads to rest from,
 * by their names in the picture; null where it has none. */
export const deadEndNote = (
  drawn: Drawn,
  view: WorkflowView,
  t: T,
  editable: boolean,
): string | null => {
  const dead = drawn.states
    .map((circle) => ({ circle, state: deadEndAt(view, circle) }))
    .filter((one): one is { circle: DrawnCircle; state: number } => {
      return one.state !== null;
    })
    .sort((a, b) => a.circle.number - b.circle.number);
  if (dead.length === 0) return null;
  const recording = dead.map(({ state }) => records(view, state));
  const said = [
    t("settings.workflow.deadEnd.note", {
      states: dead
        .map(({ circle }) => drawnName(circle.number, drawn, t))
        .join(t("settings.workflow.steps.separator")),
    }),
    ...(editable ? [t("settings.workflow.deadEnd.fix")] : []),
    ...waysOut(t, recording.includes(false), recording.includes(true)),
  ].join(" ");
  // A state's name stands in lower case within a sentence.
  return said.charAt(0).toLocaleUpperCase() + said.slice(1);
};

/** The triangle's width by its circle's, the widest that finds room first. */
const SIZES = [0.6, 0.5, 0.42];
/** Where its middle lies seen from the circle's, clockwise from the right:
 * the upper right first, where one looks for it. */
const ANGLES = [
  -45, -60, -30, -75, -90, -105, -120, -135, -150, 45, 30, 60, 135, 150, 120,
  90,
];
/** A line's or a frame's own width, and air to it. */
const AIR = 1.5;

const meet = (a: DrawnAt, b: DrawnAt) =>
  a.x < b.x + b.width &&
  b.x < a.x + a.width &&
  a.y < b.y + b.height &&
  b.y < a.y + a.height;

/** What the triangle at `circle` may not lie on: the number, the names, the
 * lines, the boxes with their balls and the other circles. */
const takenAround = (drawn: Drawn, circle: DrawnCircle): DrawnAt[] => {
  const middle = ({ at }: DrawnCircle) => at.x + at.width / 2;
  const digits = String(circle.number).length * 9;
  return [
    {
      x: middle(circle) - digits / 2,
      y: circle.at.y + circle.at.height / 2 - 7,
      width: digits,
      height: 14,
    },
    ...drawn.states.flatMap((state) => {
      const lines = nameLines(state.name ?? "");
      // Bold letters of 12 pixels, at their widest.
      const width = Math.max(0, ...lines.map((line) => line.length)) * 9;
      const name = {
        x: middle(state) - width / 2,
        y: state.at.y + state.at.height,
        width,
        height: 6 + lines.length * 16,
      };
      return [
        ...(lines.length ? [name] : []),
        ...(state.id === circle.id ? [] : [state.at]),
      ];
    }),
    ...drawn.boxes.map(({ at, to }) =>
      to === null ? { ...at, width: at.width + 20 } : at,
    ),
    ...drawn.lines.flatMap(({ points }) =>
      points.slice(1).map(([x, y], i) => {
        const [fromX, fromY] = points[i];
        return {
          x: Math.min(x, fromX),
          y: Math.min(y, fromY),
          width: Math.abs(x - fromX),
          height: Math.abs(y - fromY),
        };
      }),
    ),
  ];
};

/** Where the triangle at `circle` stands in the picture: on the circle's
 * edge, inside the picture and on nothing one reads. Where there is no such
 * place, the smallest one that covers the least. */
export const warningPlace = (drawn: Drawn, circle: DrawnCircle): DrawnAt => {
  const taken = takenAround(drawn, circle);
  const radius = circle.at.width / 2;
  const places = SIZES.flatMap((size) =>
    ANGLES.map((angle): DrawnAt => {
      const width = circle.at.width * size;
      const turn = (angle * Math.PI) / 180;
      const out = radius + width * 0.15;
      return {
        x: circle.at.x + radius + out * Math.cos(turn) - width / 2,
        y: circle.at.y + radius + out * Math.sin(turn) - width / 2,
        width,
        height: width,
      };
    }),
  );
  const covers = (at: DrawnAt) => {
    const wide = {
      x: at.x - AIR,
      y: at.y - AIR,
      width: at.width + 2 * AIR,
      height: at.height + 2 * AIR,
    };
    const outside =
      wide.x < 0 ||
      wide.y < 0 ||
      wide.x + wide.width > drawn.width ||
      wide.y + wide.height > drawn.height;
    return taken.filter((one) => meet(wide, one)).length + (outside ? 100 : 0);
  };
  const free = places.find((at) => covers(at) === 0);
  if (free) return free;
  return places
    .slice(-ANGLES.length)
    .reduce((best, at) => (covers(at) < covers(best) ? at : best));
};
