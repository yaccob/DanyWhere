/**
 * DanyWhere: what a change of the page is about, in the words of the picture
 * it was made in: its boxes with their states, a key's old name and new one,
 * or what stands above the diagram. "Undo" and "Redo" say it, also days later
 * and with another picture on the page (`workflowStepsStore.ts`).
 */
import type { EditableExit } from "@/bindings";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import type { T } from "@/lib/workflowDiagram/fromView";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import { circleName, drawnName } from "./circleNames";
import { boxEvent, exitEvent } from "./wayWords";
import { commandAsTyped, type WorkflowEdit } from "./workflowEdits";

interface Picture {
  exits: readonly EditableExit[];
  drawn: Drawn | null;
  os: OSType;
  t: T;
}

/** How many parts of a change are named; of more, a "…" says so. */
const NAMED_AT_MOST = 2;

/** `parts` in one line, each once. */
export const inOneLine = (parts: readonly string[], t: T): string => {
  const all = [...new Set(parts)];
  const named = all
    .slice(0, NAMED_AT_MOST)
    .join(t("settings.workflow.steps.separator"));
  return all.length > NAMED_AT_MOST ? `${named} …` : named;
};

/** An exit by its box and the state that stands in. */
const exitWords = (id: string, { exits, drawn, os, t }: Picture): string[] => {
  const exit = exits.find((one) => one.id === id);
  if (!exit) return [];
  if (exit.on === "command")
    return [
      t("settings.workflow.edit.commandIn", {
        command: commandAsTyped(exit.keys ?? ""),
        circle: circleName(exit.from, drawn, t, "in"),
      }),
    ];
  const box = drawn?.boxes.find((one) => one.exits.includes(id));
  return [
    t("settings.workflow.edit.boxIn", {
      event: box ? boxEvent(drawn!, box, os, t) : exitEvent(exit, os, t),
      circle: box
        ? drawnName(box.from, drawn!, t, "in")
        : circleName(exit.from, drawn, t, "in"),
    }),
  ];
};

const partsOf = (edit: WorkflowEdit, picture: Picture): string[] => {
  const { os, t, drawn } = picture;
  const key = (keys: string) => formatKeyCombination(keys, os, t);
  const became = (was: string[], is: string) =>
    was.map((one) => `${one} → ${is}`);
  switch (edit.op) {
    case "several":
      return edit.edits.flatMap((one) => partsOf(one, picture));
    case "rename_key":
      return became([key(edit.from)], key(edit.to));
    case "change_key":
      return became(
        [...new Set(edit.exits.flatMap((id) => exitWords(id, picture)))],
        key(edit.keys),
      );
    case "set_event":
      return became(
        exitWords(edit.exit, picture),
        exitEvent({ on: edit.on, keys: edit.keys }, os, t),
      );
    case "add_exit":
      // What it adds in a state of its own comes with the way there.
      return "circle" in edit.from
        ? [
            t("settings.workflow.edit.boxIn", {
              event:
                edit.on === "command"
                  ? commandAsTyped(edit.keys ?? "")
                  : exitEvent(edit, os, t),
              circle: circleName(edit.from.circle, drawn, t, "in"),
            }),
          ]
        : [];
    case "remove_exit":
    case "set_target":
    case "set_exit_ms":
    case "set_steps_of_end":
    case "set_pieces_of_end":
      return exitWords(edit.exit, picture);
    case "set_circle_name":
      return "circle" in edit.circle
        ? [circleName(edit.circle.circle, drawn, t)]
        : [];
    case "set_hold_ms":
    case "set_earlier_dictations":
    case "set_default_pieces":
      return [t("settings.workflow.defaults.title")];
  }
};

/** What `edit` changes; "" where the picture has no words for it. */
export const changeInWords = (edit: WorkflowEdit, picture: Picture): string =>
  inOneLine(partsOf(edit, picture), picture.t);
