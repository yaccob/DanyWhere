/**
 * The window's side of the layout: a worker makes it (`layout.worker.ts`),
 * loaded with the first picture, so that a large one leaves the window free
 * to answer. Where no worker starts, the window makes it itself, as it did
 * before there was one.
 */
import type { ElkNode, Layouter } from "./draw";
import type { Answer, Asked } from "./layout.worker";
import type { LayoutWork } from "./layoutWork";

/** What of a `Worker` is used here; a test gives a stand-in. */
export interface LayoutWorker {
  postMessage(asked: Asked): void;
  terminate(): void;
  onmessage: ((event: MessageEvent<Answer>) => void) | null;
  onerror: ((event: ErrorEvent) => void) | null;
}

export type LayOut = (work: LayoutWork) => Promise<ElkNode>;

/** How long the worker has to say that it runs, in milliseconds; it loads a
 * megabyte and a half of ELK first. */
const STARTS_WITHIN = 10_000;

export const layOutHere: LayOut = async (work) =>
  (await import("./layoutWork")).layOut(work);

const startWorker = (): LayoutWorker =>
  new Worker(new URL("./layout.worker.ts", import.meta.url), {
    type: "module",
  });

interface Waiting {
  work: LayoutWork;
  resolve: (laidOut: ElkNode | Promise<ElkNode>) => void;
  reject: (error: Error) => void;
}

/** Lays out in the worker `start` starts, once a first layout is asked for;
 * where it doesn't run, or breaks, with `here`, from then on. */
export function layOutInWorker(
  start: () => LayoutWorker = startWorker,
  here: LayOut = layOutHere,
  startsWithin = STARTS_WITHIN,
): LayOut {
  let worker: LayoutWorker | null = null;
  let broken = false;
  let asked = 0;
  const waiting = new Map<number, Waiting>();

  const giveUp = (why: unknown) => {
    if (broken) return;
    broken = true;
    console.warn("Workflow pictures are laid out in the window:", why);
    worker?.terminate();
    worker = null;
    const left = [...waiting.values()];
    waiting.clear();
    for (const { work, resolve } of left) resolve(here(work));
  };

  const started = (): LayoutWorker => {
    const made = start();
    const timer = setTimeout(
      () => giveUp("their worker didn't start"),
      startsWithin,
    );
    made.onmessage = ({ data }) => {
      clearTimeout(timer);
      if ("runs" in data) return;
      const one = waiting.get(data.id);
      waiting.delete(data.id);
      if ("laidOut" in data) one?.resolve(data.laidOut);
      else one?.reject(new Error(data.failed));
    };
    made.onerror = (event) => {
      clearTimeout(timer);
      giveUp(event.message || "their worker failed");
    };
    return made;
  };

  return (work) => {
    if (!broken && !worker) {
      try {
        worker = started();
      } catch (error) {
        giveUp(error);
      }
    }
    const to = worker;
    if (!to) return here(work);
    return new Promise((resolve, reject) => {
      const id = asked++;
      waiting.set(id, { work, resolve, reject });
      to.postMessage({ id, work });
    });
  };
}

/** A script has no window to keep free, and the component tests' has no
 * worker that could load the app's files (`src/test/setup.ts`). */
let where: LayOut =
  typeof document === "undefined" || typeof Worker === "undefined"
    ? layOutHere
    : layOutInWorker();

/** Lays out with `how` from here on, for the tests: in the window, where
 * nothing is said. */
export const layOutWith = (how: LayOut = layOutHere): void => {
  where = how;
};

export const layouter: Layouter = {
  layout: (graph) => where({ graph }),
  layoutStraight: (graph, room) => where({ graph, room }),
};
