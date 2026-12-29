/**
 * DanyWhere: a press that is stored where its key is down, so that it can't
 * happen and has no box in the picture. It can as soon as the box that holds
 * the key down gets another one, and one that leads to rest keeps the program
 * from changing that key (`rest-with-key-down`).
 */
import type { EditableExit, WorkflowEditing } from "@/bindings";
import { mainKeyOf } from "@/lib/keyPress";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { keysDownAt, stillDown } from "./possibleHere";

/** Such a press that leads to rest, of the key the exits `ids` are on and in a
 * state where it is down by them, with that state's number in the picture;
 * null where there is none, or none that can be opened there. */
export const unseenPressOf = (
  editing: WorkflowEditing,
  drawn: Drawn,
  ids: readonly string[],
): { press: EditableExit; n: string } | null => {
  const mainKey = (keys: string | null) => mainKeyOf(keys ?? "");
  const held = editing.exits
    .filter(({ id }) => ids.includes(id))
    .flatMap(({ from, on, to, keys }) =>
      (on === "press" ? [to] : on === "release" ? [from] : [from, to]).map(
        (circle) => ({ circle, key: mainKey(keys) }),
      ),
    );
  const press = editing.exits.find(
    ({ id, from, on, keys, to }) =>
      on === "press" &&
      to === 0 &&
      held.some(
        ({ circle, key }) => circle === from && key === mainKey(keys),
      ) &&
      stillDown(keysDownAt(editing, [from]), keys ?? "")?.pressable === false &&
      !drawn.boxes.some(({ exits }) => exits.includes(id)),
  );
  const states = drawn.states.filter(
    ({ circles }) => press && circles.includes(press.from),
  );
  return press && states.length > 0
    ? { press, n: states.map(({ number }) => number).join(", ") }
    : null;
};
