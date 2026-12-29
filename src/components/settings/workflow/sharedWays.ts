/**
 * DanyWhere: what leads to one release. Where a box leads to rest while its key
 * is down, the state that waits for the key to go up is the same for all of
 * them, and so is the box that lets go of it. Which lead there, and how many,
 * is said here alone (`waysInto`, `inWords`): the sentence at the release, the
 * button for all of them, the question before one is deleted and the line at a
 * box before it say the same (user, 2026-12-29: what changes more than the box
 * one clicked stands on the button first).
 */
import type { EditableExit, WorkflowEditing } from "@/bindings";
import { mainKeyOf } from "@/lib/keyPress";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import type { T } from "@/lib/workflowDiagram/fromView";
import { downAfter, keysDownAt } from "./possibleHere";
import { stepsOf } from "./stepsOfExit";

/** A box before the release: its entries that lead there. */
export type Ways = string[];

/** What leads to a release. */
export interface Leading {
  /** The boxes, each of which can get a release of its own where there are
   * several. */
  ways: Ways[];
  /** How many commands from outside do, which stand in no box. */
  commands: number;
}

/** Those of the boxes `ways` got a release of their own on the key `keys`. */
export interface OwnRelease {
  ways: Ways;
  keys: string;
}

/** What leads to the state `from` with the key `keys` down, which is let go of
 * there; of the boxes the one of an entry of `cameFrom` first. Another key may
 * lead there too and be let go of by a box of its own: that way isn't one to
 * this release. */
export const waysInto = (
  drawn: Drawn,
  editing: WorkflowEditing,
  { from: circle, keys }: Pick<EditableExit, "from" | "keys">,
  cameFrom: readonly string[] = [],
): Leading => {
  const into = editing.exits.filter(
    ({ from, to }) => to === circle && from !== circle,
  );
  const main = mainKeyOf(keys ?? "");
  const isDownAfter = (way: EditableExit) =>
    downAfter(
      keysDownAt(editing, [way.from]),
      way.on,
      way.keys ?? "",
      stepsOf(way),
    ).some((key) => mainKeyOf(key) === main);
  const byKey = new Set(
    into
      .filter((way) => way.on !== "command" && isDownAfter(way))
      .map(({ id }) => id),
  );
  // The same entry may stand in several places of the picture.
  const drawnOnce = new Set(
    drawn.boxes.flatMap(({ exits }) => exits.filter((id) => byKey.has(id))),
  );
  const isLast = (id: string) => cameFrom.includes(id);
  const all = [...drawnOnce];
  return {
    ways: [...all.filter(isLast), ...all.filter((id) => !isLast(id))].map(
      (id) => [id],
    ),
    commands: into.filter(({ on }) => on === "command").length,
  };
};

/** What leads to the box of `exit`, one that lets go of its key; null for any
 * other. */
export const waysToRelease = (
  drawn: Drawn,
  editing: WorkflowEditing,
  exit: EditableExit | undefined,
  cameFrom: readonly string[] = [],
): Leading | null =>
  exit?.on === "release" ? waysInto(drawn, editing, exit, cameFrom) : null;

/** Whether a change of the release goes for several boxes, which is asked
 * first. */
export const isShared = (leading: Leading | null): boolean =>
  leading !== null && leading.ways.length > 1;

/** How many boxes and commands from outside lead there: "6 boxes and 2 commands
 * from outside". */
export const inWords = (
  { ways, commands }: Leading,
  t: T,
  language: string,
): string =>
  new Intl.ListFormat(language, { type: "conjunction" }).format([
    t("settings.workflow.stand.boxes", { count: ways.length }),
    ...(commands > 0
      ? [t("settings.workflow.sharedRelease.commands", { count: commands })]
      : []),
  ]);
