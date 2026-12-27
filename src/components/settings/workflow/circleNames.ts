import type { EditableExit } from "@/bindings";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import type { T } from "@/lib/workflowDiagram/fromView";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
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
  numberedName(
    number,
    drawn.states.find((state) => state.number === number)?.name,
    t,
    after,
  );

/** The circle numbered `number` in the picture after "in", rest by its name
 * and its number. */
export const drawnIn = (number: number, drawn: Drawn, t: T): string =>
  number === 0 ? `${t(REST.in)} (0)` : drawnName(number, drawn, t, "in");

const capitalized = (text: string) =>
  text.charAt(0).toLocaleUpperCase() + text.slice(1);

/** The circle numbered `number` in the picture as the title of its field:
 * rest by its name and its number too. */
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
  if (circle === 0) return t(REST[after]);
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
  return `${t(`settings.workflow.edit.events.${exit.on}`)} ${formatKeyCombination(exit.keys ?? "", os, t)}`;
};

/** What becomes of the text at an end, in the picture's words, without the
 * line every end begins with (it finishes its recording); the whole exit
 * where its box says no more, or isn't in the picture. */
export const endDoes = (
  exit: EditableExit,
  drawn: Drawn | null,
  os: OSType,
  t: T,
): string => {
  const finishes = [
    t("settings.workflow.steps.finishText"),
    t("settings.workflow.steps.finishInstruction"),
  ];
  const does = (
    drawn?.boxes.find((b) => b.exits.includes(exit.id))?.steps ?? []
  ).filter((line) => !finishes.includes(line));
  return does.length
    ? does.join(t("settings.workflow.steps.separator"))
    : exitName(exit, drawn, os, t);
};
