import React from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { canBeLedTo } from "./circleFacts";
import { circleName } from "./circleNames";
import {
  COMMANDS,
  commandAsTyped,
  several,
  type WorkflowEdit,
} from "./workflowEdits";

/** The commands from outside among a workflow's exits. */
export const commandsOf = (editing: WorkflowEditing): EditableExit[] =>
  editing.exits.filter((exit) => exit.on === "command");

/** What the rows change a workflow with. */
export interface CommandRowsProps {
  editing: WorkflowEditing;
  drawn: Drawn | null;
  /** Makes a change; true where it went in. */
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
}

/**
 * DanyWhere: commands from outside, one row each: which command, where it
 * leads and its removal. `named` says before each which circle it leaves,
 * where that isn't said around them. A circle of the picture that stands for
 * several of the workflow has the same command once for all of them.
 */
export const CommandRows: React.FC<
  CommandRowsProps & { exits: EditableExit[]; named?: boolean }
> = ({ editing, drawn, onEdit, exits, named = false }) => {
  const { t } = useTranslation();
  const rows = new Map<string, EditableExit[]>();
  for (const exit of exits) {
    const same = JSON.stringify([exit.keys, exit.to, named && exit.from]);
    rows.set(same, [...(rows.get(same) ?? []), exit]);
  }
  return (
    <ul className="space-y-2">
      {[...rows.values()].map((alike) => {
        const [first] = alike;
        const command = commandAsTyped(first.keys ?? "");
        const circle = circleName(first.from, drawn, t, "in");
        const forAll = (edit: (exit: string) => WorkflowEdit) =>
          void onEdit(several(alike.map((exit) => edit(exit.id))));
        return (
          <li
            key={first.id}
            className="flex flex-wrap items-center gap-x-2 gap-y-1"
          >
            {named && <span>{circleName(first.from, drawn, t)}:</span>}
            <Dropdown
              ariaLabel={t("settings.workflow.edit.commandOf", { circle })}
              compact
              options={COMMANDS.map((value) => ({
                value,
                label: commandAsTyped(value),
              }))}
              selectedValue={first.keys}
              onSelect={(keys) =>
                forAll((exit) => ({
                  op: "set_event",
                  exit,
                  on: "command",
                  keys,
                }))
              }
            />
            <span>{t("settings.workflow.edit.target")}</span>
            <Dropdown
              ariaLabel={`${t("settings.workflow.edit.commandIn", {
                command,
                circle,
              })}: ${t("settings.workflow.edit.target")}`}
              compact
              options={canBeLedTo(editing, first.to).map((value) => ({
                value: String(value),
                label: circleName(value, drawn, t, "to"),
              }))}
              selectedValue={String(first.to)}
              onSelect={(to) =>
                forAll((exit) => ({
                  op: "set_target",
                  exit,
                  to: { circle: Number(to) },
                }))
              }
            />
            <Button
              variant="secondary"
              size="sm"
              onClick={() => forAll((exit) => ({ op: "remove_exit", exit }))}
            >
              {t("settings.workflow.edit.removeCommand", { command })}
            </Button>
          </li>
        );
      })}
    </ul>
  );
};
