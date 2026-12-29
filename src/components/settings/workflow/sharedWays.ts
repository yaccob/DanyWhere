/**
 * DanyWhere: the boxes that lead to one release. Where a box leads to rest while
 * its key is down, the state that waits for the key to go up is the same for
 * all of them, and so is the box that lets go of it. Whether a release is one
 * of several boxes only the program says (`pressed_at`, `useOtherKey`).
 */
import type { EditableExit, Scope, WorkflowEditing } from "@/bindings";
import type { Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";
import { otherKeyOf } from "./SharedStateNote";
import { foresee } from "./useForeseen";

/** A box before the release: its entries that lead there. */
export type Ways = string[];

/** A release several boxes lead to. */
export interface Shared {
  /** How many. */
  boxes: number;
  /** Those that can get a release of their own: none where one entry alone
   * leads there. */
  ways: Ways[];
}

/** Those of the boxes `ways` got a release of their own on the key `keys`. */
export interface OwnRelease {
  ways: Ways;
  keys: string;
}

/** How many boxes lead to the release `exits`, asked anew: 0 where it isn't
 * several. */
export const askShared = async (
  scope: Scope,
  exits: readonly EditableExit[],
): Promise<number> => {
  const edit = exits[0]?.on === "release" ? otherKeyOf(exits) : null;
  const said = edit && (await foresee(scope, edit));
  return (typeof said === "object" && said?.pressed_at) || 0;
};

/** The boxes that lead to the state the release `exit` stands in as `box`; of
 * those the one with an entry of `cameFrom` first. */
export const waysTo = (
  drawn: Drawn,
  { exits }: WorkflowEditing,
  box: DrawnBox,
  exit: EditableExit,
  cameFrom: readonly string[],
): Ways[] => {
  const into = new Set(
    exits
      .filter(({ to, on }) => to === exit.from && on !== "command")
      .map(({ id }) => id),
  );
  if (into.size < 2) return [];
  // The same entry may stand in several places of the picture.
  const ways = new Map<string, Ways>();
  for (const one of drawn.boxes) {
    const own = one.exits.filter((id) => into.has(id));
    if (one.to === box.from && own.length > 0) ways.set(own.join(), own);
  }
  const isLast = (own: Ways) => own.some((id) => cameFrom.includes(id));
  const all = [...ways.values()];
  return [...all.filter(isLast), ...all.filter((own) => !isLast(own))];
};
