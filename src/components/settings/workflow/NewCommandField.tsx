import React, { useEffect } from "react";
import { useTranslation } from "react-i18next";
import type { DrawnCircle } from "@/lib/workflowDiagram/draw";
import { useSettingsStore } from "@/stores/settingsStore";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import type { FieldProps } from "./BoxField";
import { effectsOfCommand, like, once } from "./boxActions";
import { canBeLedTo, leadsTo, phaseOfCircle } from "./circleFacts";
import { stateOption } from "./circleNames";
import { effectOptions } from "./effectWords";
import { menuFor } from "./fieldStyle";
import { FormFoot } from "./FormFoot";
import { FormRow } from "./FormRow";
import { hasBegun, useNewExitDraft } from "./newExitDrafts";
import { LeadsTo } from "./LeadsTo";
import { NEW } from "./stateExit";
import { stepsOf, type Step } from "./stepsOfExit";
import {
  COMMANDS,
  commandAsTyped,
  several,
  type WorkflowEdit,
} from "./workflowEdits";

/** A new exit on a command as far as it is chosen. */
interface NewCommand {
  command: string;
  to: string;
  does: string;
}

/** An exit just added, by which its box is found in the next picture. */
export interface AddedExit {
  from: number[];
  on: string;
  key: string;
  /** The person goes on at the state it leads to: a key is down there. */
  thenState?: boolean;
  /** What went in is whole without that: it stays when the person leaves. */
  whole?: boolean;
}

export type NewExitProps = FieldProps & {
  circle: DrawnCircle;
  onAdded: (added: AddedExit) => void;
};

/**
 * DanyWhere: a new exit by a command from outside, to a state there is or a
 * new, empty one, doing what an exit of that state can. What is
 * chosen and not added goes with the field (`newExitDrafts.ts`).
 */
export const NewCommandField: React.FC<NewExitProps> = ({
  circle,
  editing,
  drawn,
  os,
  onEdit,
  picking,
  onPicking,
  onTarget,
  onClose,
  onAdded,
}) => {
  const { t } = useTranslation();
  const prompts = useSettingsStore(
    (s) => s.settings?.post_process_prompts ?? NO_PROMPTS,
  );
  const from = circle.circles;
  const here = from[0] ?? 0;
  const runs = phaseOfCircle(editing, here);
  // A command does and leads where the state's other one does, else what an
  // end out of the state does: anything else is chosen, not the rule.
  const there = editing.exits.filter((exit) => exit.from === here);
  const commands = there.filter((exit) => exit.on === "command");
  const model =
    commands[0] ??
    there.find((exit) => exit.end !== null && leadsTo(editing, exit) === 0);
  const as =
    model && stepsOf(model).length ? like(editing, model, true) : undefined;
  const effects = once([
    ...(as ? [as] : []),
    ...effectsOfCommand(editing, from),
  ]);
  const fresh: NewCommand = {
    command:
      COMMANDS.find((name) => !commands.some((exit) => exit.keys === name)) ??
      COMMANDS[0],
    to: String(model ? leadsTo(editing, model) : 0),
    does: effects[0].id,
  };
  const [form, setForm] = useNewExitDraft<NewCommand>(
    "command",
    fresh,
    (form) => hasBegun(form, fresh),
  );
  const { command, to } = form;
  const put = (part: Partial<NewCommand>) =>
    setForm((now) => ({ ...now, ...part }));

  useEffect(() => {
    onTarget(
      picking
        ? (circle) => {
            put({ to: String(circle) });
            onPicking(false);
          }
        : null,
    );
    return () => onTarget(null);
  });

  const does = effects.find((one) => one.id === form.does) ?? effects[0];
  const told = { editing, drawn, os, t, prompts };
  /** Cancelled or added, the draft is over: the next exit begins afresh. */
  const over = () => {
    setForm(fresh);
    onClose();
  };

  const add = async () => {
    const edits: WorkflowEdit[] = from.map((circle) => ({
      op: "add_exit",
      from: { circle },
      on: "command",
      keys: command,
      to: to === NEW ? { new: 0 } : { circle: Number(to) },
      steps: does.steps,
      like: does.like,
    }));
    if (!(await onEdit(several(edits)))) return;
    onAdded({ from, on: "command", key: command });
    over();
  };

  const doing = effectOptions(effects, runs, false, told);

  return (
    <div className="space-y-2" data-testid="workflow-add-command">
      <FormRow label={t("settings.workflow.edit.command")}>
        <Dropdown
          ariaLabel={t("settings.workflow.edit.command")}
          compact
          options={COMMANDS.map((value) => ({
            value,
            label: commandAsTyped(value),
          }))}
          selectedValue={command}
          onSelect={(value) => put({ command: value })}
        />
      </FormRow>
      <FormRow label={t("settings.workflow.edit.does")}>
        <Dropdown
          ariaLabel={t("settings.workflow.edit.does")}
          compact
          options={doing}
          menuClassName={menuFor(doing)}
          selectedValue={does.id}
          onSelect={(value) => put({ does: value })}
        />
      </FormRow>
      <LeadsTo
        ariaLabel={t("settings.workflow.edit.newTarget")}
        options={[
          ...canBeLedTo(editing).map((circle) => stateOption(circle, drawn, t)),
          { value: NEW, label: t("settings.workflow.edit.newCircle") },
        ]}
        selected={to}
        onSelect={(value) => put({ to: value })}
        onPick={() => onPicking(true)}
      />
      <FormFoot reason={null} says={null}>
        <Button size="sm" onClick={() => void add()}>
          {t("settings.workflow.edit.addConfirm")}
        </Button>
        <Button variant="secondary" size="sm" onClick={over}>
          {t("settings.workflow.edit.cancel")}
        </Button>
      </FormFoot>
    </div>
  );
};

const NO_PROMPTS: { id: string; name: string }[] = [];
