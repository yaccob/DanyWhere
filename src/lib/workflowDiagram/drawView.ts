/**
 * The program's view of a workflow drawn. ELK is loaded only when a picture
 * is drawn, into a worker (`layouter.ts`), so it stays out of the window's
 * first bundle and off its thread; and a picture there was already is shown
 * again without being made again.
 */
import type { CircleName, WorkflowView } from "@/bindings";
import type { OSType } from "@/lib/utils/keyboard";
import {
  draw,
  LIGHT,
  type Drawn,
  type ElkNode,
  type Layouter,
  type Palette,
} from "./draw";
import {
  drawWords,
  graphOf,
  keyNames,
  startOrder,
  type T,
  type ValueWords,
} from "./fromView";
import { lastOnes } from "./lastOnes";
import { layouter } from "./layouter";
import widths from "./widths.json";

/** How many layouts and how many pictures are kept: what the page's layers
 * show, light and dark, and what an undo brings back. */
const KEPT = 12;

/** How often a picture was laid out and drawn since the window opened, for
 * the test that nothing is made twice (`drawnOnce.test.tsx`). */
export const made = { layouts: 0, pictures: 0 };

const layouts = lastOnes<ElkNode>(KEPT);
const pictures = lastOnes<Drawn>(KEPT);

/** The same graph is laid out once, whatever the colours. Nothing changes a
 * layout once its lines are straightened. */
const onceLaidOut: Layouter = {
  layout: (graph) => layouter.layout(graph),
  layoutStraight: (graph, room) =>
    layouts(JSON.stringify([graph, room]), () => {
      made.layouts += 1;
      return layouter.layoutStraight!(graph, room);
    }),
};

/** The view's picture; the very same object where it shows what one before
 * it showed. */
export async function drawView(
  view: WorkflowView,
  os: OSType,
  t: T,
  palette: Palette = LIGHT,
  ids = false,
  valueWords?: ValueWords,
  names: readonly CircleName[] = [],
  compact = false,
): Promise<Drawn> {
  return draw(
    {
      graph: graphOf(view, os, t, valueWords, names, compact),
      names: keyNames(os, t),
      words: drawWords(view, os, t),
      widths,
      startOrder: startOrder(view),
      palette,
      ids,
    },
    onceLaidOut,
    (shows, make) =>
      pictures(shows, () => {
        made.pictures += 1;
        return make();
      }),
  );
}
