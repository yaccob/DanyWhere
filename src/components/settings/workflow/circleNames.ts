import type { EditableExit, WorkflowEditing } from "@/bindings";
import {
  combosOf,
  type Drawn,
  type DrawnBox,
} from "@/lib/workflowDiagram/draw";
import type { T } from "@/lib/workflowDiagram/fromView";
import { either } from "@/lib/keyedText";
import { keysOfExit } from "@/lib/keyPress";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import { oneTapOf } from "./landing";
import { actionsInWords, boxEvent, shownEvent } from "./wayWords";
import { commandAsTyped } from "./workflowEdits";

/** Where a circle's name stands: alone, or after the words "leads to",
 * "from" or "in", each of which asks for a grammatical case of its own in
 * many languages. */
export type NameAfter = "alone" | "to" | "from" | "in";

const NUMBERED: Record<NameAfter, string> = {
  alone: "settings.workflow.list.circleNumber",
  to: "settings.workflow.edit.stateTo",
  from: "settings.workflow.edit.stateFrom",
  in: "settings.workflow.edit.stateIn",
};
const REST: Record<NameAfter, string> = {
  alone: "settings.workflow.edit.rest",
  to: "settings.workflow.edit.restTo",
  from: "settings.workflow.edit.restFrom",
  in: "settings.workflow.edit.restIn",
};

/** Rest, by its name and its number in the picture, the same everywhere. */
const restName = (t: T, after: NameAfter): string => `${t(REST[after])} (0)`;

/** A circle's number in the picture, with the name a person gave it. */
const numberedName = (
  number: string | number,
  name: string | null | undefined,
  t: T,
  after: NameAfter,
): string => {
  const numbered = t(NUMBERED[after], { n: number });
  return name ? `${numbered} · ${name}` : numbered;
};

/** The circle numbered `number` in the picture. */
export const drawnName = (
  number: number,
  drawn: Drawn,
  t: T,
  after: NameAfter = "alone",
): string =>
  number === 0
    ? restName(t, after)
    : numberedName(
        number,
        drawn.states.find((state) => state.number === number)?.name,
        t,
        after,
      );

const capitalized = (text: string) =>
  text.charAt(0).toLocaleUpperCase() + text.slice(1);

/** The circle numbered `number` in the picture as the title of its field. */
export const drawnTitle = (number: number, drawn: Drawn, t: T): string =>
  number === 0
    ? `${t("settings.workflow.possible.rest")} (0)`
    : capitalized(drawnName(number, drawn, t));

/** The circle of the workflow `circle` as the picture numbers it. */
export const circleName = (
  circle: number,
  drawn: Pick<Drawn, "states"> | null,
  t: T,
  after: NameAfter = "alone",
): string => {
  if (circle === 0) return restName(t, after);
  const there = (drawn?.states ?? []).filter((s) => s.circles.includes(circle));
  return there.length
    ? numberedName(
        there.map((s) => s.number).join(", "),
        there[0].name,
        t,
        after,
      )
    : t("settings.workflow.edit.circleNotDrawn", {
        circle: t(NUMBERED[after], { n: circle }),
      });
};

/** The circle of the workflow `circle` in a list of where an exit may lead.
 * Where the picture draws several for it, one for each set of keys that can
 * be down there, it says why it has several numbers. */
export const stateOption = (
  circle: number,
  drawn: Drawn,
  t: T,
): { value: string; label: string; description?: string } => {
  const several =
    drawn.states.filter((state) => state.circles.includes(circle)).length > 1;
  return {
    value: String(circle),
    label: circleName(circle, drawn, t, "to"),
    ...(several && {
      description: t("settings.workflow.possible.severalNumbers"),
    }),
  };
};

/** Where `box`, of an exit to the circle of the workflow `circle`, leads in
 * that list: the one state behind it in the picture, by its number there. */
export const stateBehind = (
  box: DrawnBox,
  circle: number,
  drawn: Drawn,
  t: T,
): { value: string; label: string } => ({
  value: String(circle),
  label: drawnName(box.to ?? 0, drawn, t, "to"),
});

/** An exit in words: its box, else its command. */
export const exitName = (
  exit: EditableExit,
  drawn: Drawn | null,
  os: OSType,
  t: T,
): string => {
  if (exit.on === "command")
    return t("settings.workflow.edit.commandIn", {
      command: commandAsTyped(exit.keys ?? ""),
      circle: circleName(exit.from, drawn, t, "in"),
    });
  const box = drawn?.boxes.find((b) => b.exits.includes(exit.id));
  if (box)
    return box.text
      ? t("settings.workflow.edit.boxDoes", {
          event: box.event,
          does: box.text,
        })
      : box.event;
  const keys = keysOfExit(exit).map((one) => formatKeyCombination(one, os, t));
  return `${t(`settings.workflow.edit.events.${exit.on}`)} ${either(keys)}`;
};

/** The title of the field at `box`: what one clicked, as it stands there;
 * `shown`: with its keys marked. Several of them stand one below the other, and
 * a quotation mark would stand beside the middle one alone: they have none. */
export const boxTitle = (
  box: DrawnBox,
  drawn: Drawn,
  t: T,
  shown = false,
): string => {
  const title = (event: string) =>
    t("settings.workflow.edit.boxIn", {
      event,
      circle: drawnName(box.from, drawn, t, "in"),
    });
  const event = shown ? shownEvent(box, t) : box.event;
  // Which marks they are, and whether a space goes with them, the language says.
  return shown && combosOf(box).length > 1
    ? title("\uFFFC").replace(/\p{P}\s?\uFFFC\s?\p{P}/u, () => event)
    : title(event);
};

/** The boxes of `exits` in the picture, each once, by what happens and the
 * state it stands in. */
export const boxesInWords = (
  exits: readonly EditableExit[],
  drawn: Drawn,
  os: OSType,
  t: T,
): string[] => [
  ...new Set(
    exits.map((exit) =>
      t("settings.workflow.edit.boxIn", {
        event:
          drawn.boxes.find((box) => box.exits.includes(exit.id))?.event ??
          exitName(exit, drawn, os, t),
        circle: circleName(exit.from, drawn, t, "in"),
      }),
    ),
  ),
];

/** The key `box` belongs to, whole where it is a half of a tap, and the state
 * it is pressed in; `acting`: with what it does. */
export const wayInWords = (
  drawn: Drawn,
  box: DrawnBox,
  os: OSType,
  t: T,
  acting = false,
): string => {
  const tap = oneTapOf(drawn, box);
  const event = boxEvent(drawn, box, os, t);
  const does = acting
    ? actionsInWords(
        (tap?.does ?? [box]).flatMap(({ actions }) => actions),
        t,
      )
    : "";
  return t("settings.workflow.edit.boxIn", {
    event: does ? t("settings.workflow.edit.boxDoes", { event, does }) : event,
    circle: drawnName(tap?.first.from ?? box.from, drawn, t, "in"),
  });
};

/** The boxes of the exits `ids` in words by the picture `drawn`, each with its
 * state. The commands from outside stand in no box. */
export const exitsInWords = (
  ids: string[],
  exits: EditableExit[],
  drawn: Drawn | null,
  os: OSType,
  t: T,
): string[] =>
  exits
    .filter(({ id, on }) => ids.includes(id) && on !== "command")
    .map((exit) => {
      const box = drawn?.boxes.find((one) => one.exits.includes(exit.id));
      return t("settings.workflow.edit.boxIn", {
        event: exitName(exit, drawn, os, t),
        circle: box
          ? drawnName(box.from, drawn!, t, "in")
          : circleName(exit.from, drawn, t, "in"),
      });
    });
