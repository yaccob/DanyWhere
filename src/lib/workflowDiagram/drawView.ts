/**
 * The program's view of a workflow drawn: ELK is loaded only when a
 * picture is drawn, so it stays out of the window's first bundle.
 */
import type { CircleName, WorkflowView } from "@/bindings";
import type { OSType } from "@/lib/utils/keyboard";
import { draw, LIGHT, type Drawn, type Layouter, type Palette } from "./draw";
import {
  drawWords,
  graphOf,
  keyNames,
  startOrder,
  type T,
  type ValueWords,
} from "./fromView";
import widths from "./widths.json";

let elk: Promise<Layouter> | null = null;

/** ELK, loaded once. Its bundled form lays out on this thread: no worker,
 * so nothing the window's content security policy would have to allow. */
const layouter = (): Promise<Layouter> => {
  elk ??= import("elkjs/lib/elk.bundled.js").then(
    ({ default: ELK }) => new ELK() as unknown as Layouter,
  );
  return elk;
};

export async function drawView(
  view: WorkflowView,
  os: OSType,
  t: T,
  palette: Palette = LIGHT,
  ids = false,
  valueWords?: ValueWords,
  names: readonly CircleName[] = [],
): Promise<Drawn> {
  return draw(
    {
      graph: graphOf(view, os, t, valueWords, names),
      names: keyNames(os, t),
      words: drawWords(view, os, t),
      widths,
      startOrder: startOrder(view),
      palette,
      ids,
    },
    await layouter(),
  );
}
