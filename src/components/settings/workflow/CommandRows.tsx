import React from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import { useOsType } from "@/hooks/useOsType";
import type { Scope } from "@/lib/profileScope";
import type { Drawn, DrawnCircle } from "@/lib/workflowDiagram/draw";
import { LIGHT } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { targetsIn } from "./circleFacts";
import { circleName } from "./circleNames";
import { GoesAlong } from "./GoesAlong";
import { commandAt, notRunningSentence, type LacksAt } from "./notRunning";
import { WarningSign } from "./WarningSign";
import {
  COMMANDS,
  commandAsTyped,
  removal,
  several,
  type WorkflowEdit,
} from "./workflowEdits";

/** The commands from outside among a workflow's exits. */
export const commandsOf = (editing: WorkflowEditing): EditableExit[] =>
  editing.exits.filter((exit) => exit.on === "command");

/** Where none could be drawn. */
const NO_PICTURE: Drawn = {
  svg: "",
  width: 0,
  height: 0,
  circles: [],
  boxes: [],
  missing: [],
  states: [],
  lines: [],
  palette: LIGHT,
  problems: [],
};

/** What the rows change a workflow with. */
export interface CommandRowsProps {
  editing: WorkflowEditing;
  drawn: Drawn | null;
  /** Whose workflow it is. */
  scope: Scope;
  /** Makes a change; true where it went in. */
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
}

/**
 * DanyWhere: commands from outside, one row each: which command, where it
 * leads and its removal. `named` says before each which circle it leaves,
 * where that isn't said around them. A circle of the picture that stands for
 * several of the workflow has the same command once for all of them. Below one
 * that doesn't run stands why, as a box says it (`notRunning.ts`).
 */
export const CommandRows: React.FC<
  CommandRowsProps & {
    exits: EditableExit[];
    /** The circle of the picture they leave; none for those it doesn't show. */
    circle?: DrawnCircle;
    lacksAt: LacksAt;
    named?: boolean;
  }
> = ({
  editing,
  drawn,
  scope,
  onEdit,
  exits,
  circle: at,
  lacksAt,
  named = false,
}) => {
  const { t, i18n } = useTranslation();
  const os = useOsType();
  const around = {
    drawn: drawn ?? NO_PICTURE,
    editing,
    scope,
    os,
    t,
    language: i18n.language,
  };
  const rows = new Map<string, EditableExit[]>();
  for (const exit of exits) {
    const same = JSON.stringify([exit.keys, exit.to, named && exit.from]);
    rows.set(same, [...(rows.get(same) ?? []), exit]);
  }
  return (
    <ul className="space-y-2">
      {[...rows.values()].map((alike) => {
        const [first] = alike;
        const says = alike.flatMap(
          (exit) =>
            notRunningSentence(
              commandAt(exit, at, lacksAt(exit.id, at)),
              around,
            ) ?? [],
        );
        const command = commandAsTyped(first.keys ?? "");
        const circle = circleName(first.from, drawn, t, "in");
        const { edit: removed, ...along } = removal(
          editing,
          alike.map(({ id }) => id),
        );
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
              options={targetsIn(editing, drawn, first.to).map((value) => ({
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
              onClick={() => void onEdit(removed)}
            >
              {t("settings.workflow.edit.removeCommand", { command })}
            </Button>
            <GoesAlong {...along} drawn={drawn} />
            {[...new Set(says)].map((why) => (
              <p key={why} className="w-full" data-testid="command-not-running">
                <WarningSign /> {why}
              </p>
            ))}
          </li>
        );
      })}
    </ul>
  );
};
