import type { EditableExit } from "@/bindings";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { OTHER_KEY, type T } from "@/lib/workflowDiagram/fromView";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import { commandAsTyped, type Along } from "./workflowEdits";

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
  drawn: Drawn | null,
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
  return exit.keys === OTHER_KEY
    ? t("settings.workflow.drawing.otherKey")
    : `${t(`settings.workflow.edit.events.${exit.on}`)} ${formatKeyCombination(exit.keys ?? "", os, t)}`;
};

/** The circles and exits the program says went with a change, in words by the
 * picture `drawn` before it: each state it showed, with its boxes, and the
 * boxes of the states that stay. The commands from outside stand in no box. */
export const alongInWords = (
  went: { circles: number[]; exits: string[] },
  exits: EditableExit[],
  drawn: Drawn | null,
  os: OSType,
  t: T,
): Along => {
  const isGone = (circle: number) => went.circles.includes(circle);
  // One state may show several circles, which do the same.
  const states = (drawn?.states ?? []).filter(
    ({ circles }) => circles.length > 0 && circles.every(isGone),
  );
  return {
    states: states.map(({ number }) => ({
      name: drawnName(number, drawn!, t),
      boxes: drawn!.boxes.filter((box) => box.from === number).length,
    })),
    exits: exits
      .filter(
        (exit) =>
          went.exits.includes(exit.id) &&
          exit.on !== "command" &&
          !isGone(exit.from),
      )
      .map((exit) => exitName(exit, drawn, os, t)),
  };
};
