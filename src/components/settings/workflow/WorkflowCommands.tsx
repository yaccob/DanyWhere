import React from "react";
import { useTranslation } from "react-i18next";
import type { WorkflowEditing } from "@/bindings";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { circleName } from "./circleNames";
import { COMMANDS, commandAsTyped, type WorkflowEdit } from "./workflowEdits";

/**
 * DanyWhere: the commands from outside a workflow takes, which the diagram
 * doesn't draw: a closed row below it that says how many there are, and
 * opened each with its circle, to change or remove. One is added in the
 * field at a circle (`NewExitField`).
 */
export const WorkflowCommands: React.FC<{
  editing: WorkflowEditing;
  drawn: Drawn | null;
  /** Makes a change; true where it went in. */
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
  /** What came of a change made here. */
  children?: React.ReactNode;
}> = ({ editing, drawn, onEdit, children }) => {
  const { t } = useTranslation();
  const commands = editing.exits.filter((exit) => exit.on === "command");
  return (
    <details className="text-sm" data-testid="workflow-commands">
      <summary className="cursor-pointer text-ink-2">
        {t("settings.workflow.edit.commandsCount", {
          n: String(commands.length),
        })}
      </summary>
      <div className="mt-2 space-y-2">
        <p className="text-ink-2">{t("settings.workflow.commands")}</p>
        {children}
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
    </details>
  );
};
