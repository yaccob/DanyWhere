/**
 * DanyWhere: the circles of the diagram the page warns of: those in which a
 * recording runs that no key ends with its text (`workflow::without_end` in
 * the core), and those no key leads back to rest from, also over others
 * (`workflow::dead_ends` there): where they are in the picture, and what the
 * page says of them: what it means, what to do, and how one gets out.
 */
import type { StateWithoutRest, WorkflowView } from "@/bindings";
import {
  nameLines,
  type Drawn,
  type DrawnAt,
  type DrawnCircle,
} from "@/lib/workflowDiagram/draw";
import type { T } from "@/lib/workflowDiagram/fromView";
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

/** What the core says of `circle` where no key leads back to rest from it, the
 * state in which an exit can be added first; null where one does. */
const deadEndAt = (
  view: WorkflowView,
  circle: Circle,
): StateWithoutRest | null => {
  const here = view.no_way_to_rest.filter(({ state }) =>
    shows(view, circle, state),
  );
  return here.find(({ state, mend }) => state === mend) ?? here[0] ?? null;
};

/** The drawn circle an exit is missing from, so that a key leads back from
 * `circle`: itself, or one it leads to; null where none can be added. */
const missingAt = (
  drawn: Drawn,
  view: WorkflowView,
  circle: Circle,
): DrawnCircle | null => {
  const mend = deadEndAt(view, circle)?.mend ?? null;
  if (mend === null) return null;
  return drawn.states.find((other) => shows(view, other, mend)) ?? null;
};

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

/** Whether the page asks for an exit out of `circle` that leads back to rest:
 * no key leads there, and one can be added here. */
export const asksForRest = (
  drawn: Drawn,
  view: WorkflowView,
  circle: Circle,
): boolean =>
  commandsWithoutEnd(view, circle) === null &&
  !!missingAt(drawn, view, circle)?.circles.some((nr) =>
    circle.circles.includes(nr),
  );

const insert = (t: T) => ({ insert: t("overlay.keyLock.insert") });

/** What is said at `circle`, null where there is nothing to warn of: that no
 * key ends the recording there with its text, and what does; or that none
 * leads back to rest and, where the workflow can be changed here
 * (`editable`), what to do about it: to add an exit there, or, where the core
 * takes none that leads to rest, from which state one is missing. */
export const warningSentence = (
  drawn: Drawn,
  view: WorkflowView,
  circle: Circle,
  t: T,
  editable: boolean,
): string | null => {
  const commands = commandsWithoutEnd(view, circle);
  if (commands !== null) {
    const here = t("settings.workflow.withoutEnd.here", insert(t));
    if (commands.length === 0) return here;
    const typed = commands
      .map(commandAsTyped)
      .join(t("settings.workflow.steps.separator"));
    return `${here} ${t("settings.workflow.withoutEnd.commands", { commands: typed })}`;
  }
  if (deadEndAt(view, circle) === null) return null;
  const here = t("settings.workflow.deadEnd.here");
  const missing = editable ? missingAt(drawn, view, circle) : null;
  if (!missing) return here;
  const what = asksForRest(drawn, view, circle)
    ? t("settings.workflow.deadEnd.fix")
    : t("settings.workflow.deadEnd.missing", {
        state: drawnName(missing.number, drawn, t, "from"),
      });
  return `${here} ${what}`;
};

/** What is said above the diagram where a recording can't be ended; nothing
 * where `DeadEndLine` leads to each such state already. */
export const withoutEndNote = (view: WorkflowView, t: T): string[] =>
  view.without_end.some(
    ({ state }) => !view.no_way_to_rest.some((dead) => dead.state === state),
  )
    ? [t("settings.workflow.withoutEnd.note", insert(t))]
    : [];

/** Of the drawn circles `dead`, those in which an exit can be added that
 * leads back to rest; all of them where that is so in none. */
export const mendable = (
  drawn: Drawn,
  view: WorkflowView,
  dead: DrawnCircle[],
): DrawnCircle[] => {
  const here = dead.filter(
    (circle) => missingAt(drawn, view, circle)?.id === circle.id,
  );
  return here.length ? here : dead;
};

/** The drawn circles no key leads back to rest from, by their number. */
export const deadEndsDrawn = (
  drawn: Drawn,
  view: WorkflowView,
): DrawnCircle[] =>
  drawn.states
    .filter((circle) => deadEndAt(view, circle) !== null)
    .sort((a, b) => a.number - b.number);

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

/** Where the triangles of the circles `warned` stand, by their ids. */
export const warningPlaces = (
  drawn: Drawn,
  warned: ReadonlySet<number>,
): ReadonlyMap<number, DrawnAt> =>
  new Map(
    drawn.states
      .filter(({ id }) => warned.has(id))
      .map((circle) => [circle.id, warningPlace(drawn, circle)]),
  );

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
