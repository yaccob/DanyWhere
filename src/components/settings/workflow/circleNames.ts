import type {
  EditableExit,
  StateForeseen,
  WorkflowEditing,
  WorkflowForeseen,
} from "@/bindings";
import type { Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";
import type { T } from "@/lib/workflowDiagram/fromView";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import { surelyDownAt } from "./possibleHere";
import { oneTapOf } from "./landing";
import { actionsInWords, boxEvent } from "./wayWords";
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
  return `${t(`settings.workflow.edit.events.${exit.on}`)} ${formatKeyCombination(exit.keys ?? "", os, t)}`;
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

/** The circles and exits the program says went with a change, in words by the
 * picture `drawn` before it: each state it showed, one that is there only
 * while a key is down too, with its boxes, and the boxes of the states that
 * stay. A box of a state that
 * stays is named with it. The commands from outside stand in no box. */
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
  // One the picture doesn't show is named by what is stored of it.
  const unseen = went.circles.filter(
    (circle) => !drawn?.states.some(({ circles }) => circles.includes(circle)),
  );
  return {
    states: [
      ...states.map(({ number, circles }) => {
        const own = drawn!.boxes.filter(({ from }) => from === number);
        return {
          name: drawnName(number, drawn!, t),
          boxes: own.length,
          empty: !exits.some(({ from }) => circles.includes(from)),
          // A release is here what lets go of the key: its press is a box of the
          // state before.
          keys: [
            ...new Set(
              own.map((box) =>
                box.on === "release" ? box.event : boxEvent(drawn!, box, os, t),
              ),
            ),
          ],
        };
      }),
      ...unseen.flatMap((circle) => {
        const own = exits.filter(
          ({ from, on }) => from === circle && on !== "command",
        );
        return own.length === 0
          ? []
          : {
              name: circleName(circle, drawn, t),
              boxes: own.length,
              empty: false,
              keys: own.map((exit) => exitName(exit, drawn, os, t)),
            };
      }),
    ],
    exits: exits
      .filter(
        (exit) =>
          went.exits.includes(exit.id) &&
          exit.on !== "command" &&
          !isGone(exit.from),
      )
      .map((exit) => {
        const box = drawn?.boxes.find((one) => one.exits.includes(exit.id));
        return t("settings.workflow.edit.boxIn", {
          event: exitName(exit, drawn, os, t),
          circle: box
            ? drawnName(box.from, drawn!, t, "in")
            : circleName(exit.from, drawn, t, "in"),
        });
      }),
  };
};

/** A state the program names, after the word "in" or `after`: by its number
 * once the change is made, or by the one it has. One whose number is its
 * circle's is that state alone, also where the picture draws the circle again
 * for other keys. */
export const foreseenName = (
  { circle, number }: StateForeseen,
  drawn: Drawn,
  t: T,
  after: NameAfter = "in",
): string =>
  number === null &&
  !drawn.states.some((state) => state.number === circle) &&
  drawn.states.some(({ circles }) => circles.includes(circle))
    ? circleName(circle, drawn, t, after)
    : drawnName(number ?? circle, drawn, t, after);

/** The states in which no key would end the recording any more, as the program
 * foresees it, after the word "in". Of those a key is down in only where there
 * is no other: they lead on to another one of them. */
export const withoutEndInWords = (
  foreseen: WorkflowForeseen | null,
  editing: WorkflowEditing,
  drawn: Drawn,
  t: T,
): string[] => {
  const all = foreseen?.without_end ?? [];
  const quiet = all.filter(
    ({ circle }) => surelyDownAt(editing, [circle]).length === 0,
  );
  return [
    ...new Set(
      (quiet.length > 0 ? quiet : all).map((state) =>
        foreseenName(state, drawn, t),
      ),
    ),
  ];
};
