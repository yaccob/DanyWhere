/*******************************************************************************
 * Copyright (c) 2010, 2021 Kiel University and others.
 *
 * This program and the accompanying materials are made available under the
 * terms of the Eclipse Public License 2.0 which is available at
 * https://www.eclipse.org/legal/epl-2.0.
 *
 * SPDX-License-Identifier: EPL-2.0
 *******************************************************************************/

// Parts of elkjs (lib/elk-worker.js, translated from ELK's Java) written anew
// by DanyWhere for speed; `scripts/faster-elk.ts` puts them in the place of
// the ones of the same name as the app is built. They take the same steps in
// the same order, down to the order in which numbers are added up, so each
// layout is the same to the last bit; what is gone are the iterators, the
// casts and the hash maps of the translation. Names that aren't defined here
// are elkjs's own.

/** Java's cast. It checked the class each time, a tenth of the whole layout;
 * only a comparison of Java's collections catches what it threw, for things
 * of another class, which no layout compares. */
function castTo(value) {
  return value;
}

/** A hash map's lookup. It made an empty chain, with all a Java array has, for
 * each key that isn't there. */
function $getEntry_0(map, key) {
  const chain = map.backingMap.get(map.host.getHashCode(key));
  return chain ? $findEntryInChain(map, key, chain) : null;
}

/**
 * NetworkSimplex.execute: gives each node its layer (or, as ELK places nodes
 * with it, its height) so that the weighted edges are as short as they can
 * be.
 */
function $execute_0(simplex, monitor) {
  monitor.begin("Network simplex", 1);
  if (simplex.graph_0.nodes.array.length < 1) {
    monitor.done_1();
    return;
  }
  for (const node of simplex.graph_0.nodes.array) node.layer = 0;
  const removeSubtrees = simplex.graph_0.nodes.array.length >= 40;
  if (removeSubtrees) $removeSubtrees(simplex);
  $initialize(simplex);
  $layeringTopologicalNumbering(simplex, simplex.sources);
  if (simplex.edges.array.length > 0)
    dwSimplex(
      simplex.graph_0.nodes.array,
      simplex.edges.array,
      simplex.iterationLimit,
    );
  if (removeSubtrees) $reattachSubtrees(simplex);
  if (simplex.balance) $balance(simplex, $normalize(simplex));
  else $normalize(simplex);
  simplex.cutvalue = null;
  simplex.edges = null;
  simplex.treeEdges = null;
  simplex.edgeVisited = null;
  simplex.lowestPoID = null;
  simplex.poID = null;
  simplex.sources = null;
  simplex.subtreeNodesStack = null;
  monitor.done_1();
}

/** The feasible tree and its exchanges, on arrays: nodes and edges are their
 * `internalId`, which is their index. */
function dwSimplex(nodes, edges, iterationLimit) {
  const n = nodes.length;
  const m = edges.length;
  const layer = Float64Array.from(nodes, (node) => node.layer);
  const source = Int32Array.from(edges, (edge) => edge.source.internalId);
  const target = Int32Array.from(edges, (edge) => edge.target.internalId);
  const delta = Float64Array.from(edges, (edge) => edge.delta);
  const weight = Float64Array.from(edges, (edge) => edge.weight);
  // The edges of node i, in ELK's order: edgesAt[first[i]] on.
  const first = new Int32Array(n + 1);
  const edgesAt = new Int32Array(2 * m);
  for (let i = 0, at = 0; i < n; i++) {
    for (const edge of $getConnectedEdges(nodes[i]).array)
      edgesAt[at++] = edge.internalId;
    first[i + 1] = at;
  }
  const treeEdge = new Uint8Array(m);
  const visited = new Uint8Array(m);
  const treeNode = new Uint8Array(n);
  /** In the order they came in, which decides which one leaves. */
  const treeEdges = new Set();

  const slackOf = (e) => layer[target[e]] - layer[source[e]] - delta[e];

  function tightTree(node) {
    let count = 1;
    treeNode[node] = 1;
    for (let i = first[node]; i < first[node + 1]; i++) {
      const e = edgesAt[i];
      if (visited[e]) continue;
      visited[e] = 1;
      const other = source[e] === node ? target[e] : source[e];
      if (treeEdge[e]) count += tightTree(other);
      else if (
        !treeNode[other] &&
        delta[e] === layer[target[e]] - layer[source[e]]
      ) {
        treeEdge[e] = 1;
        treeEdges.add(e);
        count += tightTree(other);
      }
    }
    return count;
  }
  while (tightTree(0) < n) {
    let least = 2147483647;
    let tightest = -1;
    for (let e = 0; e < m; e++) {
      if (treeNode[source[e]] === treeNode[target[e]]) continue;
      const slack = slackOf(e);
      if (slack < least) {
        least = slack;
        tightest = e;
      }
    }
    if (tightest < 0) throw new Error("the graph isn't connected");
    const by = treeNode[target[tightest]] ? -least : least;
    for (let i = 0; i < n; i++) if (treeNode[i]) layer[i] += by;
    visited.fill(0);
  }

  // Each node's number in the tree's postorder, and the lowest below it.
  const order = new Int32Array(n);
  const lowest = new Int32Array(n);
  let next = 1;
  function postorder(node) {
    let low = 2147483647;
    for (let i = first[node]; i < first[node + 1]; i++) {
      const e = edgesAt[i];
      if (!treeEdge[e] || visited[e]) continue;
      visited[e] = 1;
      const below = postorder(source[e] === node ? target[e] : source[e]);
      if (below < low) low = below;
    }
    order[node] = next;
    lowest[node] = low < next ? low : next;
    next++;
    return lowest[node];
  }

  const cutvalue = new Float64Array(m);
  // The tree's edges at a node whose value isn't known yet: how many, and
  // their numbers in one (XOR), which is the edge's own once one is left.
  const unknown = new Int32Array(n);
  const unknownEdges = new Int32Array(n);
  const known = (e) => {
    unknown[source[e]]--;
    unknown[target[e]]--;
    unknownEdges[source[e]] ^= e;
    unknownEdges[target[e]] ^= e;
  };
  function cutvalues() {
    unknown.fill(0);
    unknownEdges.fill(0);
    for (let e = 0; e < m; e++) {
      if (!treeEdge[e]) continue;
      unknown[source[e]]++;
      unknown[target[e]]++;
      unknownEdges[source[e]] ^= e;
      unknownEdges[target[e]] ^= e;
    }
    const leafs = [];
    for (let i = 0; i < n; i++) if (unknown[i] === 1) leafs.push(i);
    for (const leaf of leafs) {
      let node = leaf;
      while (unknown[node] === 1) {
        const found = unknownEdges[node];
        const from = source[found];
        const to = target[found];
        let value = weight[found];
        for (let i = first[node]; i < first[node + 1]; i++) {
          const e = edgesAt[i];
          if (e === found) continue;
          if (treeEdge[e]) {
            if (from === source[e] || to === target[e])
              value -= cutvalue[e] - weight[e];
            else value += cutvalue[e] - weight[e];
          } else if ((node === from) === (source[e] === node))
            value += weight[e];
          else value -= weight[e];
        }
        cutvalue[found] = value;
        known(found);
        node = from === node ? to : from;
      }
    }
  }

  /** Which nodes lie on the side of the tree's edge `e` its target is on:
   * those below `e` in the tree, from `low` to `high` in the postorder, or
   * (`below` false) all but those. */
  function headOf(e) {
    const from = order[source[e]];
    const to = order[target[e]];
    const below = from >= to;
    const root = below ? target[e] : source[e];
    return { low: lowest[root], high: order[root], below };
  }
  function leaveEdge() {
    for (const e of treeEdges) if (cutvalue[e] < -1.0e-10) return e;
    return -1;
  }
  function enterEdge(head) {
    let least = 2147483647;
    let enter = -1;
    const { low, high, below } = head;
    for (let e = 0; e < m; e++) {
      const from = order[source[e]];
      const to = order[target[e]];
      if ((low <= from && from <= high) !== below) continue;
      if ((low <= to && to <= high) === below) continue;
      const slack = slackOf(e);
      if (slack < least) {
        least = slack;
        enter = e;
      }
    }
    return enter;
  }
  function numbered() {
    next = 1;
    visited.fill(0);
    postorder(0);
    cutvalues();
  }

  numbered();
  let leave = leaveEdge();
  for (let i = 0; leave >= 0 && i < iterationLimit; i++) {
    const head = headOf(leave);
    const enter = enterEdge(head);
    if (enter < 0) throw new Error("no edge takes the place of the one left");
    treeEdge[leave] = 0;
    treeEdges.delete(leave);
    treeEdge[enter] = 1;
    treeEdges.add(enter);
    // The edge that enters leads out of the head, so the tail goes back by
    // what it is too long.
    const by = -slackOf(enter);
    const { low, high, below } = head;
    for (let node = 0; node < n; node++)
      if ((low <= order[node] && order[node] <= high) !== below)
        layer[node] += by;
    numbered();
    leave = leaveEdge();
  }
  for (let i = 0; i < n; i++) nodes[i].layer = layer[i];
}

/** The nodes a ModelOrderNodeComparator found below (`dwBigger`) or above
 * (`dwSmaller`) `node`. */
function dwKnown(comparator, side, node) {
  const all = (comparator[side] ??= new Map());
  let known = all.get(node);
  if (!known) all.set(node, (known = new Set()));
  return known;
}

/** The nodes of a layer are sorted: what is known of them is forgotten. */
function dwForget(comparator) {
  comparator.dwBigger = undefined;
  comparator.dwSmaller = undefined;
}

/** ModelOrderNodeComparator.updateBiggerAndSmallerAssociations: `bigger`
 * goes after `smaller`, and so after all before that. */
function $updateBiggerAndSmallerAssociations(comparator, bigger, smaller) {
  const belowBigger = dwKnown(comparator, "dwBigger", bigger);
  const belowSmaller = dwKnown(comparator, "dwBigger", smaller);
  const aboveBigger = dwKnown(comparator, "dwSmaller", bigger);
  const aboveSmaller = dwKnown(comparator, "dwSmaller", smaller);
  belowBigger.add(smaller);
  aboveSmaller.add(bigger);
  for (const verySmall of belowSmaller) {
    belowBigger.add(verySmall);
    const above = dwKnown(comparator, "dwSmaller", verySmall);
    above.add(bigger);
    for (const node of aboveBigger) above.add(node);
  }
  for (const veryBig of aboveBigger) {
    aboveSmaller.add(veryBig);
    const below = dwKnown(comparator, "dwBigger", veryBig);
    below.add(smaller);
    for (const node of belowSmaller) below.add(node);
  }
}
