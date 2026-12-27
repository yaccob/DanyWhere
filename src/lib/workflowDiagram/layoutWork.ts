/**
 * What takes a picture's time: ELK, and the straightening of its lines. It
 * runs in a worker (`layout.worker.ts`), or in the window where none starts
 * (`layouter.ts`).
 */
import ELK from "elkjs/lib/elk-api.js";
import * as elkWorker from "elkjs/lib/elk-worker.js";
import type { ElkNode, Layouter } from "./draw";
import { straighten, type JumpRoom } from "./straighten";

/** One layout to make; with `room` its lines are straightened. */
export interface LayoutWork {
  graph: ElkNode;
  room?: JumpRoom;
}

/** ELK's own "worker", which runs on the thread it is made on; its types
 * leave out that it is a class. */
const { Worker: ElkHere } = elkWorker as unknown as {
  Worker: new () => Worker;
};

let elk: Layouter | null = null;

export async function layOut({ graph, room }: LayoutWork): Promise<ElkNode> {
  elk ??= new ELK({
    workerFactory: () => new ElkHere(),
  }) as unknown as Layouter;
  const laidOut = await elk.layout(graph);
  if (room) straighten(laidOut, room);
  return laidOut;
}
