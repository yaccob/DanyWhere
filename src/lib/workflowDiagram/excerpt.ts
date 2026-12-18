/**
 * An excerpt of a workflow's picture, taken from its graph rather than
 * written by hand: the circles asked for with every exit they have, the
 * circles those exits lead to, and the way in to them. Each circle keeps
 * the number the whole picture writes, so the excerpt and the picture
 * name the same circle alike.
 */
import type { DrawTransition, Graph } from "./draw";

export interface ExcerptChoice {
  /** The whole picture's number of each state of `graph`, in its order. */
  numbers: number[];
  /** The circles drawn with every exit they have, by their numbers. */
  whole: number[];
  /** Exits of other circles that lead into `whole`, as [from, to] by
   * their numbers, drawn alone: the way in. */
  wayIn: [number, number][];
  /** Boxes the graph doesn't have, drawn dashed (a case still open);
   * `from` and `to` by the whole picture's numbers. */
  added?: DrawTransition[];
}

/** The excerpt of `graph` that `choice` names; rest (`numbers` 0) stays
 * the first state. */
export function excerpt(graph: Graph, choice: ExcerptChoice): Graph {
  const index = new Map(choice.numbers.map((n, i) => [n, i]));
  const at = (n: number) => {
    const i = index.get(n);
    if (i === undefined) throw new Error(`no circle ${n} in the graph`);
    return i;
  };
  const whole = new Set(choice.whole.map(at));
  const wayIn = new Set(choice.wayIn.map(([f, t]) => `${at(f)}>${at(t)}`));
  const kept = graph.trans.filter(
    (t) => whole.has(t.from) || wayIn.has(`${t.from}>${t.to}`),
  );
  for (const [f, t] of choice.wayIn)
    if (!kept.some((k) => k.from === at(f) && k.to === at(t)))
      throw new Error(`no exit from ${f} to ${t} in the graph`);
  const states = [0];
  const seen = new Set(states);
  const take = (s: number | null) => {
    if (s !== null && !seen.has(s)) {
      seen.add(s);
      states.push(s);
    }
  };
  for (const t of kept) {
    take(t.from);
    take(t.to);
  }
  const added = (choice.added ?? []).map((t) => ({
    ...t,
    from: at(t.from),
    to: t.to === null ? null : at(t.to),
    muted: true,
  }));
  for (const t of added) {
    take(t.from);
    take(t.to);
  }
  const into = new Map(states.map((s, i) => [s, i]));
  const moved = (t: DrawTransition) => ({
    ...t,
    from: into.get(t.from)!,
    to: t.to === null ? null : into.get(t.to)!,
  });
  return {
    states: states.map((s) => ({
      ...graph.states[s],
      number: choice.numbers[s],
    })),
    trans: [...kept, ...added].map(moved),
  };
}
