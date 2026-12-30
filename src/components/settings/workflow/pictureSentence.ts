/**
 * DanyWhere: the sentence that says where the keyboard stands in the
 * diagram, above it to read and for a screen reader: what tells the boxes
 * apart comes first, and the keys are written in words.
 */
import type { Drawn, DrawnBox, DrawnCircle } from "@/lib/workflowDiagram/draw";
import {
  phaseShown,
  PRESSED_KEY,
  sentKey,
  type T,
} from "@/lib/workflowDiagram/fromView";
import {
  spokenKeyCombination,
  spokenSymbols,
  type OSType,
} from "@/lib/utils/keyboard";
import { drawnName } from "./circleNames";
import { boxOf, circleOf, type Chosen } from "./followPicture";
import { keyWayOf, landingOf, landsIn } from "./landing";
import { boxesFrom } from "./pictureWalk";
import { wayDoes } from "./wayWords";

const upper = (text: string) =>
  text.charAt(0).toLocaleUpperCase() + text.slice(1);
const lower = (text: string) =>
  text.charAt(0).toLocaleLowerCase() + text.slice(1);

const nameOf = (n: number, drawn: Drawn, t: T) =>
  n === 0 ? t("settings.workflow.list.rest") : drawnName(n, drawn, t);

/** That a box leads to the circle `to`, null for rest. */
const leadsSentence = (to: number | null, drawn: Drawn, t: T): string =>
  to === null
    ? t("settings.workflow.stand.leadsToRest")
    : t("settings.workflow.stand.leadsTo", {
        circle: drawnName(to, drawn, t, "to"),
      });

/** A box in words: what moves it, what it does (empty where it does nothing
 * but lead on) and where it leads. */
const boxWords = (box: DrawnBox, drawn: Drawn, os: OSType, t: T) => {
  const moves = {
    press: "press",
    release: "release",
    time: "hold",
    tap: "tap",
  } as const;
  const event = box.other
    ? t("settings.workflow.drawing.otherKey")
    : t(`settings.workflow.drawing.${moves[box.on]}`, {
        key: spokenKeyCombination(box.names, os, t),
      });
  // A key a step sends is named by its symbols; a text it types stays.
  const ownKey = sentKey(PRESSED_KEY, box.names, os, t);
  const isKey = (line: string) =>
    line === ownKey || /^[⌃⌥⌘⇧⇥↩⌫⌦↖↘⇞⇟⇪]/u.test(line);
  return {
    event: box.lacks?.length
      ? `${event} ${t("settings.workflow.notRunning.short")}`
      : box.muted
        ? `${event} ${t("settings.workflow.list.notHere")}`
        : event,
    does: (box.steps.length ? box.steps : [box.text])
      .filter(Boolean)
      .map((line) => (isKey(line) ? spokenSymbols(line, t) : line))
      .join(t("settings.workflow.steps.separator")),
    leads: landsIn(landingOf(drawn, box), drawn, t, (to) =>
      leadsSentence(to, drawn, t),
    ),
  };
};

/** What tells a state from the same one drawn elsewhere: what records there and
 * the keys down. */
export const standsHere = (
  { phase, held }: Pick<DrawnCircle, "phase" | "held">,
  os: OSType,
  t: T,
): string[] => {
  const runs = phaseShown(phase);
  return [
    t(`settings.workflow.stand.phase.${runs === "rest" ? "none" : runs}`),
    ...(held.length
      ? [
          t("settings.workflow.stand.held", {
            keys: held
              .map((keys) => spokenKeyCombination(keys, os, t))
              .join(t("settings.workflow.steps.separator")),
          }),
        ]
      : []),
  ];
};

/** The circle one stands on, where no recording runs in it: a state, in
 * which keys mean something else. Rest is none. */
const stateAt = (drawn: Drawn, at: Chosen | null): DrawnCircle | null => {
  const circle = boxOf(drawn, at) ? null : circleOf(drawn, at);
  return circle?.number && circle.phase === "idle" ? circle : null;
};

/** What each box of a state does, for a screen reader, after the sentence
 * that names it: whoever sees the diagram has them beside its circle. */
export const doingThere = (
  drawn: Drawn,
  at: Chosen | null,
  os: OSType,
  t: T,
): string => {
  const state = stateAt(drawn, at);
  return (state ? boxesFrom(drawn, state.number) : [])
    .map((box) => {
      const { event, does: atOnce, leads } = boxWords(box, drawn, os, t);
      // What only the release of its key does is said with it.
      const moments = wayDoes(keyWayOf(drawn, box), t);
      const does = moments.some((moment) => moment.box !== box)
        ? moments
            .map(({ when, what }) => `${when}: ${what}`)
            .join(t("settings.workflow.steps.separator"))
        : atOnce;
      return upper(
        t("settings.workflow.stand.doing", {
          event,
          does: does || lower(leads),
        }),
      );
    })
    .join(" ");
};

export const standSentence = (
  drawn: Drawn,
  at: Chosen | null,
  os: OSType,
  t: T,
): string => {
  const say = (key: string, options?: Record<string, unknown>) =>
    t(`settings.workflow.stand.${key}`, options);

  const box = boxOf(drawn, at);
  if (box) {
    const all = boxesFrom(drawn, box.from);
    const { event, does, leads } = boxWords(box, drawn, os, t);
    return upper(
      say("box", {
        event,
        does: does || t("settings.workflow.list.nothing"),
        leads,
        n: all.indexOf(box) + 1,
        all: all.length,
        circle: drawnName(box.from, drawn, t, "in"),
      }),
    );
  }
  const circle = circleOf(drawn, at);
  if (!circle) return "";
  const between = t("settings.workflow.steps.separator");
  const boxes = say("boxes", {
    count: boxesFrom(drawn, circle.number).length,
  });
  if (circle.number === 0)
    return upper(say("rest", { rest: nameOf(0, drawn, t), boxes }));
  return upper(
    say("circle", {
      circle: nameOf(circle.number, drawn, t),
      state: [...standsHere(circle, os, t), boxes].join(between),
    }),
  );
};
