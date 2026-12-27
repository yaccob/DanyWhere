/**
 * The worker the pictures are laid out in, so that the window answers
 * meanwhile (`layouter.ts` speaks with it). It says once that it runs, then
 * answers each layout by its number.
 */
import { layOut, type LayoutWork } from "./layoutWork";
import type { ElkNode } from "./draw";

export interface Asked {
  id: number;
  work: LayoutWork;
}
export type Answer =
  | { runs: true }
  | { id: number; laidOut: ElkNode }
  | { id: number; failed: string };

const say = (answer: Answer) => self.postMessage(answer);

// In the place of the one elkjs sets as it is loaded in a worker.
self.onmessage = ({ data: { id, work } }: MessageEvent<Asked>) => {
  layOut(work).then(
    (laidOut) => say({ id, laidOut }),
    (error) => say({ id, failed: String(error) }),
  );
};
say({ runs: true });
