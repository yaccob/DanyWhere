/**
 * DanyWhere: the sentence that says where the keyboard stands in the
 * diagram, above it to read and for a screen reader: what tells the boxes
 * apart comes first, and the keys are written in words.
 */
import type { WorkflowView } from "@/bindings";
import type { Drawn, DrawnCircle } from "@/lib/workflowDiagram/draw";
import { phasesOf, type Phase, type T } from "@/lib/workflowDiagram/fromView";
import {
  spokenKeyCombination,
  spokenSymbols,
  type OSType,
} from "@/lib/utils/keyboard";
import { boxOf, circleOf, type Chosen } from "./followPicture";
import { boxesFrom } from "./pictureWalk";

const phases = new WeakMap<WorkflowView, Map<number, Phase>>();

/** What records in the circle, as its workflow's circle has it; nothing to
 * say where it shows several of them in which something else does. */
const phaseIn = (view: WorkflowView, { circles }: DrawnCircle): Phase => {
  let known = phases.get(view);
  if (!known) {
    const each = phasesOf(view);
    known = new Map(view.diagram.states.map((s, i) => [s.circle, each[i]]));
    phases.set(view, known);
  }
  const each = new Set(circles.map((circle) => known.get(circle) ?? "rest"));
  return each.size === 1 ? [...each][0] : "rest";
};

const upper = (text: string) =>
  text.charAt(0).toLocaleUpperCase() + text.slice(1);

export const standSentence = (
  drawn: Drawn,
  view: WorkflowView,
  at: Chosen | null,
  os: OSType,
  t: T,
): string => {
  const say = (key: string, options?: Record<string, unknown>) =>
    t(`settings.workflow.stand.${key}`, options);
  const circleName = (n: number) =>
    n === 0
      ? t("settings.workflow.list.rest")
      : t("settings.workflow.list.circleNumber", { n });
  const between = t("settings.workflow.steps.separator");

  const box = boxOf(drawn, at);
  if (box) {
    const keys = spokenKeyCombination(box.names, os, t);
    const moves = { press: "press", release: "release", time: "hold" } as const;
    const event = box.other
      ? t("settings.workflow.drawing.otherKey")
      : t(`settings.workflow.drawing.${moves[box.on]}`, { key: keys });
    const all = boxesFrom(drawn, box.from);
    // A key a step sends is named by its symbols; a text it types stays.
    const does = (box.steps.length ? box.steps : [box.text])
      .filter(Boolean)
      .map((line) => (/^[⌃⌥⌘⇧]/u.test(line) ? spokenSymbols(line, t) : line))
      .join(between);
    return upper(
      say("box", {
        event: box.muted
          ? `${event} ${t("settings.workflow.list.notHere")}`
          : event,
        does: does || t("settings.workflow.list.nothing"),
        leads:
          box.to === null
            ? say("leadsToRest")
            : say("leadsTo", { circle: circleName(box.to) }),
        n: all.indexOf(box) + 1,
        all: all.length,
        circle: circleName(box.from),
      }),
    );
  }
  const circle = circleOf(drawn, at);
  if (!circle) return "";
  const phase = phaseIn(view, circle);
  const boxes = say("boxes", {
    count: boxesFrom(drawn, circle.number).length,
  });
  if (circle.number === 0)
    return upper(say("rest", { rest: circleName(0), boxes }));
  return upper(
    say("circle", {
      circle: circleName(circle.number),
      state: [
        phase === "rest" ? "" : say(`phase.${phase}`),
        circle.held.length
          ? say("held", {
              keys: circle.held
                .map((keys) => spokenKeyCombination(keys, os, t))
                .join(between),
            })
          : "",
        boxes,
      ]
        .filter(Boolean)
        .join(between),
    }),
  );
};
