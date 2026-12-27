// The layout goes to a worker, and to the window where none runs: one that
// can't be made, that fails, or that never says a word costs no picture.
// Run with: bun src/lib/workflowDiagram/layouter.test.ts
import assert from "node:assert/strict";
import type { ElkNode } from "./draw";
import { lastOnes } from "./lastOnes";
import type { Answer, Asked } from "./layout.worker";
import { layOutInWorker, type LayoutWorker } from "./layouter";

// What it says as it gives up is meant here.
console.warn = () => {};

const graph = (id: string): ElkNode => ({ id });

/** A worker's stand-in: `asked` is what it was given, `says` its word. */
class Stand implements LayoutWorker {
  static made: Stand[] = [];
  onmessage: LayoutWorker["onmessage"] = null;
  onerror: LayoutWorker["onerror"] = null;
  asked: Asked[] = [];
  ended = false;
  constructor() {
    Stand.made.push(this);
  }
  postMessage(asked: Asked) {
    this.asked.push(asked);
  }
  terminate() {
    this.ended = true;
  }
  says(answer: Answer) {
    this.onmessage?.({ data: answer } as MessageEvent<Answer>);
  }
  fails(message: string) {
    this.onerror?.({ message } as ErrorEvent);
  }
}

const inWindow: string[] = [];
const here = async ({ graph }: { graph: ElkNode }) => {
  inWindow.push(graph.id);
  return { id: `${graph.id} in the window` };
};
const begin = () => {
  Stand.made = [];
  inWindow.length = 0;
};

// Each answer goes to the layout it is of, whatever their order, and one
// worker makes them all.
{
  begin();
  const layOut = layOutInWorker(() => new Stand(), here);
  assert.equal(Stand.made.length, 0, "none before the first picture");
  const [a, b] = [layOut({ graph: graph("a") }), layOut({ graph: graph("b") })];
  const [worker] = Stand.made;
  assert.equal(Stand.made.length, 1);
  assert.deepEqual(
    worker.asked.map(({ work }) => work.graph.id),
    ["a", "b"],
  );
  worker.says({ runs: true });
  worker.says({ id: worker.asked[1].id, laidOut: graph("b laid out") });
  worker.says({ id: worker.asked[0].id, laidOut: graph("a laid out") });
  assert.equal((await a).id, "a laid out");
  assert.equal((await b).id, "b laid out");
  // A layout that fails is that picture's failure, not the worker's.
  const c = layOut({ graph: graph("c") });
  worker.says({ id: worker.asked[2].id, failed: "no layout" });
  await assert.rejects(c, /no layout/);
  const d = layOut({ graph: graph("d") });
  worker.says({ id: worker.asked[3].id, laidOut: graph("d laid out") });
  assert.equal((await d).id, "d laid out");
  assert.deepEqual(inWindow, []);
}

// Where none can be made the window does it.
{
  begin();
  let tries = 0;
  const layOut = layOutInWorker(() => {
    tries++;
    throw new Error("no workers here");
  }, here);
  for (const id of ["a", "b"])
    assert.equal(
      (await layOut({ graph: graph(id) })).id,
      `${id} in the window`,
    );
  assert.equal(tries, 1);
}

// One that fails: what it was asked is made in the window, and all after it.
{
  begin();
  const layOut = layOutInWorker(() => new Stand(), here);
  const asked = [layOut({ graph: graph("a") }), layOut({ graph: graph("b") })];
  Stand.made[0].fails("refused");
  assert.deepEqual(
    (await Promise.all(asked)).map(({ id }) => id),
    ["a in the window", "b in the window"],
  );
  await layOut({ graph: graph("c") });
  assert.deepEqual(inWindow, ["a", "b", "c"]);
  assert.equal(Stand.made.length, 1);
  assert.ok(Stand.made[0].ended);
}

// One that never says that it runs; and one that does, and takes its time.
{
  begin();
  const silent = layOutInWorker(() => new Stand(), here, 20);
  assert.equal((await silent({ graph: graph("a") })).id, "a in the window");
  begin();
  const slow = layOutInWorker(() => new Stand(), here, 20);
  const late = slow({ graph: graph("b") });
  Stand.made[0].says({ runs: true });
  await new Promise((done) => setTimeout(done, 60));
  Stand.made[0].says({ id: Stand.made[0].asked[0].id, laidOut: graph("b") });
  assert.equal((await late).id, "b");
  assert.deepEqual(inWindow, []);
}

// One that runs and then never answers: the picture it was asked for fails, so
// that no page waits for good, and what waits behind it gets another worker.
// The window doesn't make it: it would stand still as long.
{
  begin();
  const layOut = layOutInWorker(() => new Stand(), here, 1000, 20);
  const outcome = (one: Promise<ElkNode>) =>
    Promise.race([
      one.then(
        ({ id }) => id,
        () => "failed",
      ),
      new Promise((done) => setTimeout(done, 500, "waits for good")),
    ]);
  const [hung, behind] = ["a", "b"].map((id) =>
    outcome(layOut({ graph: graph(id) })),
  );
  Stand.made[0].says({ runs: true });
  assert.equal(await hung, "failed");
  assert.ok(Stand.made[0].ended);
  assert.equal(Stand.made.length, 2);
  const [, next] = Stand.made;
  // What the ended one still says counts for nothing.
  Stand.made[0].says({ id: 1, laidOut: graph("late") });
  next.says({ runs: true });
  assert.deepEqual(
    next.asked.map(({ work }) => work.graph.id),
    ["b"],
  );
  next.says({ id: next.asked[0].id, laidOut: graph("b laid out") });
  assert.equal(await behind, "b laid out");
  assert.deepEqual(inWindow, []);
  // Nothing asked, nothing late: it goes on with the same one.
  await new Promise((done) => setTimeout(done, 60));
  const last = layOut({ graph: graph("c") });
  assert.equal(Stand.made.length, 2);
  next.says({ id: next.asked[1].id, laidOut: graph("c laid out") });
  assert.equal((await last).id, "c laid out");
}

// The last results: one under way is shared, one that failed is made again,
// and the one asked for longest ago goes first.
{
  const kept = lastOnes<string>(2);
  const made: string[] = [];
  const ask = (key: string) =>
    kept(key, async () => {
      made.push(key);
      return key;
    });
  await Promise.all([ask("a"), ask("a")]);
  assert.deepEqual(made, ["a"]);
  await ask("b");
  await ask("a");
  await ask("c");
  await ask("a");
  assert.deepEqual(made, ["a", "b", "c"]);
  await ask("b");
  assert.deepEqual(made, ["a", "b", "c", "b"]);
  const failing = () => kept("x", () => Promise.reject(new Error("once")));
  await assert.rejects(failing(), /once/);
  assert.equal(await ask("x"), "x");
}

console.log("layouts in a worker: ok");
