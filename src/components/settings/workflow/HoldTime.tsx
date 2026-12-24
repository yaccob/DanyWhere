import React, { useId } from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import { useDraft } from "@/hooks/useDraft";
import { several, type WorkflowEdit } from "./workflowEdits";

/**
 * DanyWhere: the hold time in the field at a box that waits for it: its
 * number, and whether that is the workflow's, for every box that waits, or
 * this box's own. A number typed and then given to the one or the other is
 * one change: it is stored once the keys leave the number and its two
 * choices, and a press on a choice leaves the number where it is.
 */
export const HoldTime: React.FC<{
  editing: WorkflowEditing;
  /** The exits the box stands for, which all wait for the hold time. */
  exits: EditableExit[];
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
}> = ({ editing, exits, onEdit }) => {
  const { t } = useTranslation();
  const id = useId();
  const own = exits[0].ms;
  const ms = own ?? editing.hold_ms;
  const number = useDraft(String(ms), editing);
  const typed = number.draft.trim() === "" ? null : Number(number.draft);

  const ownMs = (to: number | null): WorkflowEdit[] =>
    exits.map((exit) => ({ op: "set_exit_ms", exit: exit.id, ms: to }));
  /** Stores what was typed, `onlyHere` or for every box. */
  const store = (onlyHere: boolean) => {
    const changed = number.isTyped() && typed !== ms;
    if (!changed && onlyHere === (own !== null)) {
      number.back();
      return;
    }
    number.put(number.draft);
    // Emptied, the box has none of its own.
    const edits: WorkflowEdit[] =
      onlyHere && typed !== null
        ? ownMs(typed)
        : [
            ...(own === null ? [] : ownMs(null)),
            ...(changed && !onlyHere && typed !== null
              ? [{ op: "set_hold_ms", ms: typed } as const]
              : []),
          ];
    if (edits.length === 0) {
      number.back();
      return;
    }
    void onEdit(several(edits)).then((done) => {
      // Not stored, the field shows what is.
      if (!done) number.back();
    });
  };

  const choice = (onlyHere: boolean, label: string) => (
    <label
      className="flex items-center gap-1"
      // The number keeps the keys, so it isn't stored for the choice before.
      onMouseDown={(event) => event.preventDefault()}
    >
      <input
        type="radio"
        name={`${id}-for`}
        className="accent-logo-primary"
        checked={(own !== null) === onlyHere}
        onChange={() => store(onlyHere)}
      />
      {label}
    </label>
  );
  return (
    <div
      role="group"
      aria-labelledby={`${id}-label`}
      data-testid="workflow-hold"
      className="flex flex-wrap items-center gap-x-3 gap-y-1"
      onBlur={(event) => {
        if (event.currentTarget.contains(event.relatedTarget)) return;
        if (number.isTyped()) store(own !== null);
      }}
    >
      <label id={`${id}-label`} htmlFor={`${id}-ms`}>
        {t("settings.workflow.edit.holdMs")}
      </label>
      <input
        id={`${id}-ms`}
        type="number"
        data-saves-on-blur
        min={50}
        max={3000}
        step={10}
        className="w-20 px-2 py-1 rounded border border-line bg-transparent"
        value={number.draft}
        onChange={(event) => number.type(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Enter" && number.isTyped()) store(own !== null);
        }}
      />
      <div className="flex items-center gap-x-3">
        {choice(
          false,
          own === null || typed !== ms
            ? t("settings.workflow.edit.holdForAll")
            : t("settings.workflow.edit.holdForAllMs", {
                ms: String(editing.hold_ms),
              }),
        )}
        {choice(true, t("settings.workflow.edit.holdOnlyHere"))}
      </div>
    </div>
  );
};
