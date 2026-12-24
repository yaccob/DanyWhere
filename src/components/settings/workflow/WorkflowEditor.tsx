import React, { useId } from "react";
import { useTranslation } from "react-i18next";
import type { WorkflowEditing } from "@/bindings";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { useDraft } from "@/hooks/useDraft";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { circleName } from "./circleNames";
import { COMMANDS, commandAsTyped, type WorkflowEdit } from "./workflowEdits";

/**
 * DanyWhere: what of the workflow holds for all of it and stands in no box
 * (W10), below the diagram: the hold time and the commands from outside. A
 * box or a circle is changed in the field at it (`BoxField`,
 * `NewExitField`). It only calls the core's operations (`edit_workflow`),
 * which check and store each change.
 */
export const WorkflowEditor: React.FC<{
  editing: WorkflowEditing;
  drawn: Drawn | null;
  /** Makes a change; true where it went in. */
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
}> = ({ editing, drawn, onEdit }) => {
  const { t } = useTranslation();
  const id = useId();
  const hold = useDraft(String(editing.hold_ms), editing);

  const commitHold = () => {
    if (!hold.isTyped()) return;
    const ms = Number(hold.draft);
    if (hold.draft.trim() === "" || !Number.isFinite(ms)) {
      hold.put(String(editing.hold_ms));
      return;
    }
    hold.put(hold.draft);
    if (ms !== editing.hold_ms)
      void onEdit({ op: "set_hold_ms", ms }).then((done) => {
        // Not stored, the field shows what is.
        if (!done) hold.back();
      });
  };

  const commands = editing.exits.filter((exit) => exit.on === "command");

  return (
    <div className="space-y-3 text-sm" data-testid="workflow-editor">
      <div className="flex flex-wrap items-center gap-3">
        <label className="flex items-center gap-2" htmlFor={`${id}-hold`}>
          {t("settings.workflow.edit.holdMs")}
        </label>
        <input
          id={`${id}-hold`}
          type="number"
          min={50}
          max={3000}
          step={10}
          className="w-24 px-2 py-1 rounded border border-line bg-transparent"
          value={hold.draft}
          onChange={(event) => hold.type(event.target.value)}
          onBlur={commitHold}
          onKeyDown={(event) => {
            if (event.key === "Enter") commitHold();
          }}
        />
      </div>

      <div className="space-y-1" data-testid="workflow-commands">
        <p className="font-semibold">{t("settings.workflow.edit.commands")}</p>
        {commands.length === 0 && (
          <p className="text-ink-3">{t("settings.workflow.edit.noCommands")}</p>
        )}
        <ul className="space-y-1">
          {commands.map((exit) => (
            <li key={exit.id} className="flex flex-wrap items-center gap-2">
              <span>
                {t("settings.workflow.edit.commandLine", {
                  circle: circleName(exit.from, drawn, t),
                  to: circleName(exit.to, drawn, t),
                })}
              </span>
              <Dropdown
                ariaLabel={t("settings.workflow.edit.commandOf", {
                  circle: circleName(exit.from, drawn, t),
                })}
                compact
                options={COMMANDS.map((command) => ({
                  value: command,
                  label: commandAsTyped(command),
                }))}
                selectedValue={exit.keys}
                onSelect={(command) =>
                  void onEdit({
                    op: "set_event",
                    exit: exit.id,
                    on: "command",
                    keys: command,
                  })
                }
              />
              <Button
                variant="secondary"
                size="sm"
                onClick={() =>
                  void onEdit({ op: "remove_exit", exit: exit.id })
                }
              >
                {t("settings.workflow.edit.removeCommand", {
                  command: commandAsTyped(exit.keys ?? ""),
                })}
              </Button>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
};
