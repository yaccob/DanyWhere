/**
 * DanyWhere: the numbers the workflow's picture writes in the circles that
 * have no name, for the overlay and the tray, which say "State 2"
 * (`danywhere_core::circle_sign`). The picture numbers its circles as it is
 * laid out, so a window draws it, as the page "Workflow" does, and tells the
 * numbers: the main window, which is there from the start on, open or not.
 */
import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { commands, type CircleNumber, type CirclesToNumber } from "@/bindings";
import { useOsType } from "@/hooks/useOsType";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import type { T } from "@/lib/workflowDiagram/fromView";

/** How long the settings rest before the pictures are drawn again. */
const SETTLED_MS = 300;

/** The numbers `drawn` writes in `circles`. A circle drawn more than once
 * has the number of the one with no key down, else its lowest. */
export const numbersIn = (
  drawn: Pick<Drawn, "states">,
  circles: readonly number[],
): CircleNumber[] =>
  circles.flatMap((circle) => {
    const states = drawn.states.filter((s) => s.circles.includes(circle));
    const free = states.filter((s) => s.held.length === 0);
    // Rest is 0: a circle drawn as one with it has no number of its own.
    const numbers = (free.length ? free : states)
      .map((s) => s.number)
      .filter((number) => number > 0);
    return numbers.length ? [{ circle, number: Math.min(...numbers) }] : [];
  });

const numbersOf = async (
  { layer, circles }: CirclesToNumber,
  os: OSType,
  t: T,
): Promise<CircleNumber[]> => {
  const answer = await commands.getWorkflowView(
    layer === "default" ? { kind: "defaults" } : { kind: "profile", id: layer },
  );
  if (answer.status !== "ok") throw new Error(answer.error);
  if (!answer.data) return [];
  // The drawer comes only where a circle asks for it.
  const { drawView } = await import("@/lib/workflowDiagram/drawView");
  return numbersIn(await drawView(answer.data, os, t), circles);
};

/** Tells the numbers as the settings are now and after each change. */
export const useCircleNumbers = (settings: unknown): void => {
  const { t } = useTranslation();
  const os = useOsType();
  useEffect(() => {
    if (!settings) return;
    let current = true;
    const tell = async () => {
      for (const asked of (await commands.getCirclesToNumber()) ?? []) {
        const numbers = await numbersOf(asked, os, t);
        if (!current) return;
        await commands.tellCircleNumbers(asked.layer, numbers);
      }
    };
    const timer = setTimeout(() => {
      tell().catch((error) =>
        console.warn("The workflow's circles have no number yet:", error),
      );
    }, SETTLED_MS);
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [settings, os, t]);
};
