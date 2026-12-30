/**
 * DanyWhere: the numbers the workflow's picture writes in the circles that
 * have no name, for the overlay and the tray, which say "State 2"
 * (`danywhere_core::circle_sign`). Which circles the picture draws as one or
 * more than once is known once it is made, so a window draws it, as the page "Workflow" does, and tells the
 * numbers: the main window, which is there from the start on, open or not.
 *
 * Laying one out takes up to a few seconds of a worker's time, so a picture
 * is drawn once: again only where the workflow, the names of its circles or the
 * language changed, and not at all where the page has just drawn it
 * (`noteDrawn`), whose numbers count.
 */
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type CircleName,
  type CircleNumber,
  type CirclesToNumber,
  type WorkflowEditing,
  type WorkflowView,
} from "@/bindings";
import { useOsType } from "@/hooks/useOsType";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import type { T } from "@/lib/workflowDiagram/fromView";

/** How long the settings rest before the pictures are asked for again. */
const SETTLED_MS = 300;

/** How many pictures' numbers are kept: those of the layers now, and the
 * ones an undo brings back. */
const KEPT = 32;

/** The names the picture of a view writes at its circles: another workflow
 * than the stored one has its circles numbered otherwise. */
export const namesDrawn = (
  editing: Pick<WorkflowEditing, "runs" | "circle_names"> | null,
): CircleName[] => (editing?.runs ? editing.circle_names : []);

/** The numbers `drawn` writes in its circles. A circle drawn more than once
 * has the number of the one without a recording, where the overlay says it, of
 * several the one with no key down, else the lowest. */
export const numbersIn = (drawn: Pick<Drawn, "states">): CircleNumber[] =>
  [...new Set(drawn.states.flatMap((state) => state.circles))]
    .sort((a, b) => a - b)
    .flatMap((circle) => {
      // Rest is 0: a circle drawn as one with it has no number of its own.
      const [said] = drawn.states
        .filter((s) => s.circles.includes(circle) && s.number > 0)
        .sort(
          (a, b) =>
            Number(a.phase !== "idle") - Number(b.phase !== "idle") ||
            a.held.length - b.held.length ||
            a.number - b.number,
        );
      return said ? [{ circle, number: said.number }] : [];
    });

/** The numbers of the pictures drawn, by what they show. */
const drawnBefore = new Map<string, CircleNumber[]>();

/** What a picture shows, whichever profile's it is. */
const keyOf = (
  view: WorkflowView,
  names: readonly CircleName[],
  os: OSType,
  language: string,
) => JSON.stringify([{ ...view, follows_defaults: null }, names, os, language]);

const keep = (key: string, numbers: CircleNumber[]) => {
  drawnBefore.delete(key);
  drawnBefore.set(key, numbers);
  for (const oldest of drawnBefore.keys()) {
    if (drawnBefore.size <= KEPT) break;
    drawnBefore.delete(oldest);
  }
};

/** Tells what is known now, where the hook is there. */
let tellAgain: (() => void) | null = null;

/** The page drew `view` with `names`: what it writes in the circles is what
 * the overlay and the tray say. */
export const noteDrawn = (
  view: WorkflowView,
  names: readonly CircleName[],
  os: OSType,
  language: string,
  drawn: Pick<Drawn, "states">,
): void => {
  const key = keyOf(view, names, os, language);
  const numbers = numbersIn(drawn);
  const before = drawnBefore.get(key);
  keep(key, numbers);
  if (before && JSON.stringify(before) !== JSON.stringify(numbers))
    tellAgain?.();
};

/** Draws a picture; its own file loads only where a circle asks for it. */
type Draw = (
  view: WorkflowView,
  os: OSType,
  t: T,
  names: readonly CircleName[],
) => Promise<Pick<Drawn, "states">>;

const draw: Draw = async (view, os, t, names) => {
  const { drawView } = await import("@/lib/workflowDiagram/drawView");
  return drawView(view, os, t, undefined, false, undefined, names);
};

const numbersOf = async (
  { layer, circles }: CirclesToNumber,
  os: OSType,
  t: T,
  language: string,
  draw: Draw,
): Promise<CircleNumber[]> => {
  const scope =
    layer === "default"
      ? ({ kind: "defaults" } as const)
      : ({ kind: "profile", id: layer } as const);
  const [answer, editing] = await Promise.all([
    commands.getWorkflowView(scope),
    commands.getWorkflowEditing(scope),
  ]);
  if (answer.status !== "ok") throw new Error(answer.error);
  if (!answer.data) return [];
  const names = namesDrawn(editing);
  const key = keyOf(answer.data, names, os, language);
  if (!drawnBefore.has(key)) {
    const numbers = numbersIn(await draw(answer.data, os, t, names));
    // The page may have drawn it meanwhile.
    if (!drawnBefore.has(key)) keep(key, numbers);
  }
  return drawnBefore.get(key)!.filter((one) => circles.includes(one.circle));
};

/** Tells the numbers as the settings are now and after each change. */
export const useCircleNumbers = (
  settings: unknown,
  drawWith: Draw = draw,
): void => {
  const { t, i18n } = useTranslation();
  const os = useOsType();
  const { language } = i18n;
  useEffect(() => {
    if (!settings) return;
    let current = true;
    const tell = async () => {
      for (const asked of (await commands.getCirclesToNumber()) ?? []) {
        try {
          const numbers = await numbersOf(asked, os, t, language, drawWith);
          if (!current) return;
          await commands.tellCircleNumbers(asked.layer, numbers);
        } catch (error) {
          // The other profiles' circles have theirs all the same.
          console.warn("A workflow's circles have no number yet:", error);
        }
      }
    };
    const start = () =>
      void tell().catch((error) =>
        console.warn("The workflow's circles have no number yet:", error),
      );
    const timer = setTimeout(start, SETTLED_MS);
    tellAgain = start;
    return () => {
      current = false;
      clearTimeout(timer);
      if (tellAgain === start) tellAgain = null;
    };
  }, [settings, os, t, language, drawWith]);
};
