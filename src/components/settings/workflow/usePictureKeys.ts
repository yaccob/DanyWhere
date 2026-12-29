/**
 * DanyWhere: the keys of the diagram on the page "Workflow" (user,
 * 2026-12-23: "dass alles ohne Maus über Tasten zu bedienen ist"): the
 * arrows and Home go from part to part (`pictureWalk.ts`), Enter opens the
 * field there, N the one for a new box (as the "+" at the circle does), ⌫ or
 * Delete takes the box away; where others would go with it, it opens the field,
 * which names them at its button (`RemoveBox`), and so it does at a release
 * several boxes lead to, where that button asks which is meant.
 * F opens "Find" (`FindPart`), which with ⌘ or Ctrl stays History's.
 * While a target is chosen the arrows go over the circles and Enter takes
 * one. Moving and sizing the picture stays the picture's
 * (`WorkflowPicture`), Escape the open field's (`WorkflowField`) and undo
 * the page's (`useWorkflowChanges`), which all of them do anywhere on it.
 *
 * Keys DanyWhere registered with the system never get here: a dictation
 * takes them first. Nothing here needs the space bar, which may be a hold
 * key by itself.
 */
import { useTranslation } from "react-i18next";
import type { WorkflowEditing, WorkflowView } from "@/bindings";
import { keyCaptureRuns } from "@/lib/keyCapture";
import type { Scope } from "@/lib/profileScope";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import { says } from "@/lib/windowKeys";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { boxOf, circleOf, type Chosen } from "./followPicture";
import { takesMore } from "./OtherTarget";
import { doingThere, standSentence } from "./pictureSentence";
import { warningSentence } from "./withoutEnd";
import {
  circleAt,
  walk,
  walkCircles,
  type Stand,
  type Step,
} from "./pictureWalk";
import { isShared, waysToRelease } from "./sharedWays";
import { removal, type WorkflowEdit } from "./workflowEdits";

const STEPS: Record<string, Step> = {
  ArrowRight: "right",
  ArrowLeft: "left",
  ArrowUp: "up",
  ArrowDown: "down",
  Home: "rest",
};

interface Asked {
  drawn: Drawn | null;
  view: WorkflowView | null | undefined;
  editing: WorkflowEditing | null | undefined;
  scope: Scope;
  os: OSType;
  /** What may be opened and changed there, as for a click. */
  takes: "all" | "circles" | "none";
  stand: Stand | null;
  setStand: (stand: Stand) => void;
  /** Opens the field at a part, for the keyboard. */
  onOpen: (at: Chosen) => void;
  /** Opens the field at a circle to add an exit there. */
  onAdd: (circle: Chosen) => void;
  /** The person goes on from where the field is open. */
  onLeave: () => void;
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
  /** Takes the circle one stands on as the target. */
  onTake: (at: Chosen) => void;
  /** Opens "Find". */
  onFind: () => void;
}

export const usePictureKeys = ({
  drawn,
  view,
  editing,
  scope,
  os,
  takes,
  stand,
  setStand,
  onOpen,
  onAdd,
  onLeave,
  onEdit,
  onTake,
  onFind,
}: Asked) => {
  const { t } = useTranslation();
  const picking = takes === "circles";
  const at = stand?.at ?? null;
  const box = boxOf(drawn, at);
  const there = box ? null : circleOf(drawn, at);

  const remove = async (
    drawn: Drawn,
    editing: WorkflowEditing,
    from: Stand,
    ids: string[],
  ) => {
    const edit = removal(ids);
    const exit = editing.exits.find(({ id }) => ids.includes(id));
    if (
      isShared(waysToRelease(drawn, editing, exit)) ||
      (await takesMore(scope, editing, edit))
    )
      onOpen(from.at);
    else await onEdit(edit);
  };

  const onKey = (event: React.KeyboardEvent, marked: boolean): boolean => {
    if (!drawn || !stand || event.shiftKey || keyCaptureRuns()) return false;
    const step = STEPS[event.key];
    if (step) {
      const next = (picking ? walkCircles : walk)(drawn, stand, step);
      if (!picking) onLeave();
      if (next !== stand) setStand(next);
      return true;
    }
    // Where nothing can be changed one still finds a box.
    if (!picking && says(event.nativeEvent, "f", "KeyF")) {
      if (!event.repeat) onFind();
      return true;
    }
    if (takes === "none") return false;
    const enter = event.key === "Enter";
    if (picking) {
      if (enter && !event.repeat && circleOf(drawn, at)) onTake(stand.at);
      return enter;
    }
    const removes = event.key === "Backspace" || event.key === "Delete";
    const adds = says(event.nativeEvent, "n", "KeyN");
    if (!enter && !removes && !adds) return false;
    // A key held down does it once.
    if (event.repeat) return true;
    if (enter) onOpen(stand.at);
    else if (adds) {
      const circle = circleAt(drawn, at);
      if (circle) onAdd({ kind: "circle", id: circle.id });
    } else if (box && marked) {
      // No box goes that one doesn't see marked: the key marks it first.
      const ids = (editing?.exits ?? [])
        .map(({ id }) => id)
        .filter((id) => box.exits.includes(id));
      // A key going up where nothing waits for it is no exit: its field
      // says so.
      if (editing && ids.length > 0) void remove(drawn, editing, stand, ids);
      else onOpen(stand.at);
    }
    return true;
  };

  const key = (name: string) => formatKeyCombination(name, os, t);
  const say = (name: string, of?: string) =>
    t(`settings.workflow.stand.keys.${name}`, of ? { key: of } : undefined);
  const keys = picking
    ? [
        say("over"),
        say("take", key("enter")),
        t("settings.workflow.drawing.corner", { key: key("esc") }),
      ]
    : [
        say("along"),
        ...(takes !== "all"
          ? [say("rest", key("home"))]
          : box
            ? [
                say("change", key("enter")),
                say("add", "N"),
                // The key above Enter on a Mac, Delete elsewhere; both do it.
                say(
                  "remove",
                  key(os === "macos" ? "backspace" : "forwarddelete"),
                ),
              ]
            : [say("add", `${key("enter")}, N`), say("rest", key("home"))]),
        say("find", "F"),
        say("pan", key("shift")),
      ];

  const warning =
    drawn && view && there
      ? warningSentence(drawn, view, there, t, !!editing?.editable)
      : null;
  return {
    onKey,
    sentence: drawn && view ? standSentence(drawn, view, at, os, t) : "",
    // The warning is seen in the picture, above it and in the field; here it
    // is for a screen reader alone.
    doing:
      drawn && view
        ? [warning, doingThere(drawn, view, at, os, t)]
            .filter(Boolean)
            .join(" ")
        : "",
    keys: keys.join(" · "),
  };
};
