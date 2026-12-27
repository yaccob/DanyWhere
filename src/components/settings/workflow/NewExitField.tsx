import React, { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { useScopedDraft } from "@/hooks/useScopedDraft";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import type { DrawnCircle } from "@/lib/workflowDiagram/draw";
import { useSettingsStore } from "@/stores/settingsStore";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { AddKeyButton } from "../end-keys/AddKeyButton";
import { LeadsTo, type FieldProps } from "./BoxField";
import { phaseOfCircle } from "./circleFacts";
import { circleName } from "./circleNames";
import { effectOptions } from "./effectWords";
import { FormRow } from "./FormRow";
import { hasBegun, newExitDraft } from "./newExitDrafts";
import { NewStatePart } from "./NewStatePart";
import {
  effect,
  effectsOf,
  endingsOf,
  NEW,
  once,
  phaseThrough,
  tapping,
} from "./stateExit";
import { StateExitField } from "./StateExitField";
import { stepsOf } from "./stepsOfExit";
import { TakesFromTyping } from "./TakesFromTyping";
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
  backKeys: string;
  backDoes: string;
}

/** An exit just added, by which its box is found in the next picture. */
export interface AddedExit {
  from: number[];
  on: string;
  key: string;
  /** The person goes on at the state it leads to: a key is down there. */
  thenState?: boolean;
}

type Props = FieldProps & {
  circle: DrawnCircle;
  onAdded: (added: AddedExit) => void;
};

/**
 * DanyWhere: in the field at a state, a new exit from it: on a key
 * (`StateExitField`), or by a command from outside in the row of those
 * (`CircleCommands`).
 */
export const NewExitField: React.FC<
  Props & {
    by: "key" | "command";
    /** Whether the field was opened with the mouse. */
    asksPicture: boolean;
  }
> = ({ by, asksPicture: _, ...props }) =>
  by === "key" ? <StateExitField {...props} /> : <NewCommandField {...props} />;

/**
 * DanyWhere: a new exit by a command from outside, to a state there is or a
 * new one with its way back, doing what an exit of that state can. What is
 * chosen and not added stays with the profile it was chosen in.
 */
const NewCommandField: React.FC<Props> = ({
  circle,
  editing,
  drawn,
  os,
  onEdit,
  picking,
  onPicking,
  onTarget,
  onCapturing,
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
    commands[0] ?? there.find((exit) => exit.end !== null && exit.to === 0);
  const as =
    model && stepsOf(model).length
      ? effect(stepsOf(model), model.id, model.pieces)
      : undefined;
  const effects = once([...(as ? [as] : []), ...effectsOf(editing, from)]);
  const fresh: NewCommand = {
    command:
      COMMANDS.find((name) => !commands.some((exit) => exit.keys === name)) ??
      COMMANDS[0],
    to: String(model?.to ?? 0),
    does: effects[0].id,
    backKeys: "",
    backDoes: "",
  };
  const [form, setForm] = useScopedDraft<NewCommand>(
    newExitDraft(from, "command"),
    fresh,
    {
      // The way back shows only with a new state.
      unsaved: (form) =>
        hasBegun(
          form.to === NEW ? form : { ...form, backKeys: "", backDoes: "" },
          fresh,
        ),
    },
  );
  const { command, to, backKeys } = form;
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
  const phase = phaseThrough(does.steps, runs);
  const endings = endingsOf(editing, phase);
  const backDoes =
    endings.find((end) => end.id === form.backDoes) ?? endings[0] ?? null;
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
    if (to === NEW)
      edits.push(
        ...tapping([{ new: 0 }], backKeys, { new: 1 }, { circle: 0 }, backDoes),
      );
    if (!(await onEdit(several(edits)))) return;
    onAdded({ from, on: "command", key: command });
    over();
  };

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
          options={effectOptions(effects, runs, false, told)}
          selectedValue={does.id}
          onSelect={(value) => put({ does: value })}
        />
      </FormRow>
      <LeadsTo
        ariaLabel={t("settings.workflow.edit.newTarget")}
        options={[
          ...editing.circles.map((circle) => ({
            value: String(circle),
            label: circleName(circle, drawn, t, "to"),
          })),
          { value: NEW, label: t("settings.workflow.edit.newCircle") },
        ]}
        selected={to}
        onSelect={(value) => put({ to: value })}
        onPick={() => onPicking(true)}
      />
      {to === NEW && (
        <NewStatePart why={t("settings.workflow.edit.newStateWhy")}>
          {!backKeys && (
            <p className="text-ink-2" role="status">
              {t("settings.workflow.edit.newCircleWaits")}
            </p>
          )}
          <FormRow
            grouped
            label={
              backKeys
                ? t("settings.workflow.edit.backKey", {
                    keys: formatKeyCombination(backKeys, os, t),
                  })
                : t("settings.workflow.edit.noBackKeyYet")
            }
          >
            <AddKeyButton
              captureId={(now) => `workflow_state:back:${now}`}
              label={t(
                backKeys
                  ? "settings.workflow.edit.chooseOtherKey"
                  : "settings.workflow.edit.chooseKey",
              )}
              pressKeys={t("settings.workflow.edit.pressKeys")}
              onAdd={(captured) => put({ backKeys: captured })}
              onCapturingChange={onCapturing}
            />
          </FormRow>
          <TakesFromTyping keys={backKeys} os={os} />
          {backDoes && (
            <FormRow label={t("settings.workflow.edit.backDoes")}>
              <Dropdown
                ariaLabel={t("settings.workflow.edit.backDoes")}
                compact
                options={effectOptions(endings, phase, false, told)}
                selectedValue={backDoes.id}
                onSelect={(value) => put({ backDoes: value })}
              />
            </FormRow>
          )}
        </NewStatePart>
      )}
      <div className="flex gap-2">
        <Button
          size="sm"
          disabled={to === NEW && backKeys === ""}
          onClick={() => void add()}
        >
          {t("settings.workflow.edit.addConfirm")}
        </Button>
        <Button variant="secondary" size="sm" onClick={over}>
          {t("settings.workflow.edit.cancel")}
        </Button>
      </div>
    </div>
  );
};

const NO_PROMPTS: { id: string; name: string }[] = [];
