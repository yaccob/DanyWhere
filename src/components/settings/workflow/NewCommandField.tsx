import React, { useEffect } from "react";
import { useTranslation } from "react-i18next";
import type { DrawnCircle } from "@/lib/workflowDiagram/draw";
import { useSettingsStore } from "@/stores/settingsStore";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import type { FieldProps } from "./BoxField";
import { effectsOfCommand, endsARecording, like, once } from "./boxActions";
import { targetsIn } from "./circleFacts";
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
  quotedList,
  several,
  type WorkflowEdit,
} from "./workflowEdits";

/** A new exit on a command as far as it is chosen. */
interface NewCommand {
  command: string;
  to: string;
  does: string;
}

const NOTHING_CHOSEN: NewCommand = { command: "", to: "", does: "" };

/** An exit just added, by which its box is found in the next picture. */
export interface AddedExit {
  from: number[];
  /** The number of the state it was added at. */
  state?: number;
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
 * new, empty one, doing what an exit of that state can. It begins empty and
 * can be added once command, effect and target are chosen. What is chosen and
 * not added goes with the field (`newExitDrafts.ts`).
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
  const { t, i18n } = useTranslation();
  const prompts = useSettingsStore(
    (s) => s.settings?.post_process_prompts ?? NO_PROMPTS,
  );
  const from = circle.circles;
  const here = from[0] ?? 0;
  // First of what it can do stands what the state's other command does, else
  // what an end out of the state does.
  const there = editing.exits.filter((exit) => exit.from === here);
  const commands = there.filter((exit) => exit.on === "command");
  const model =
    commands[0] ?? there.find((exit) => endsARecording(stepsOf(exit)));
  const as =
    model && stepsOf(model).length ? like(editing, model, true) : undefined;
  const effects = once([
    ...(as ? [as] : []),
    ...effectsOfCommand(editing, circle),
  ]);
  const [form, setForm] = useNewExitDraft<NewCommand>(
    "command",
    NOTHING_CHOSEN,
    (form) => hasBegun(form, NOTHING_CHOSEN),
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

  const does = effects.find((one) => one.id === form.does);
  const target = t("settings.workflow.edit.target");
  /** What is still to be chosen, by the names of its rows. */
  const missing = [
    ...(command ? [] : [t("settings.workflow.edit.command")]),
    ...(does ? [] : [t("settings.workflow.edit.does")]),
    ...(to ? [] : [target]),
  ];
  const told = { editing, drawn, os, t, prompts };
  /** Cancelled or added, the draft is over: the next exit begins afresh. */
  const over = () => {
    setForm(NOTHING_CHOSEN);
    onClose();
  };

  const add = async () => {
    if (!does || missing.length > 0) return;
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

  const doing = effectOptions(effects, circle.phase, false, told);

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
          selectedValue={does?.id ?? ""}
          onSelect={(value) => put({ does: value })}
        />
      </FormRow>
      <LeadsTo
        label={target}
        ariaLabel={t("settings.workflow.edit.newTarget")}
        options={[
          ...targetsIn(editing, drawn).map((circle) =>
            stateOption(circle, drawn, t),
          ),
          { value: NEW, label: t("settings.workflow.edit.newCircle") },
        ]}
        selected={to}
        onSelect={(value) => put({ to: value })}
        onPick={() => onPicking(true)}
      />
      <FormFoot
        reason={null}
        says={
          missing.length > 0 && (
            <p className="text-ink-2" data-testid="workflow-still-missing">
              {t("settings.workflow.form.stillMissing", {
                what: quotedList(missing, t, i18n.language),
              })}
            </p>
          )
        }
      >
        <Button
          size="sm"
          disabled={missing.length > 0}
          onClick={() => void add()}
        >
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
