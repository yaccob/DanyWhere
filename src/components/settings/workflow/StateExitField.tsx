import React, { useEffect, useId } from "react";
import { useTranslation } from "react-i18next";
import { useScopedDraft } from "@/hooks/useScopedDraft";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import type { DrawnCircle } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { Input } from "../../ui/Input";
import { AddKeyButton } from "../end-keys/AddKeyButton";
import { LeadsTo, type FieldProps } from "./BoxField";
import { CIRCLE_NAME_MAX, circlesIn, endsOf } from "./circleFacts";
import { circleName, endDoes, exitName } from "./circleNames";
import { FormRow } from "./FormRow";
import { HeldInstead } from "./HeldInstead";
import { hasBegun, newExitDraft } from "./newExitDrafts";
import type { AddedExit } from "./NewExitField";
import { NewStatePart } from "./NewStatePart";
import {
  addingOf,
  chosenOf,
  effectInto,
  effectsOf,
  NEW,
  NOTHING_CHOSEN,
  phaseAfter,
  SWITCH,
  targetOf,
  targetsOf,
  wayBackOf,
  type StateExit,
} from "./stateExit";
import { TakesFromTyping } from "./TakesFromTyping";

/**
 * DanyWhere: in the field at a circle without a recording, rest or one a
 * key switches to, a new way out of it: its key, what it does there (switch
 * to another such circle, or start a recording) and where it leads. A new
 * circle comes with its way back, on the same key where no other is chosen,
 * so that a key alone is enough to add a state; a new recording's circle
 * ends as one of the ends there are does, since a branch has none of its
 * own yet. What is chosen and not added stays with the profile it was
 * chosen in.
 */
export const StateExitField: React.FC<
  FieldProps & {
    circle: DrawnCircle;
    onAdded: (added: AddedExit) => void;
  }
> = ({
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
  const nameId = useId();
  const from = circle.circles;
  const atRest = from.includes(0);
  const [form, setForm] = useScopedDraft<StateExit>(
    newExitDraft(from, "state"),
    NOTHING_CHOSEN,
    {
      unsaved: (form) =>
        hasBegun(chosenOf(editing, from, form), NOTHING_CHOSEN),
    },
  );
  const put = (part: Partial<StateExit>) =>
    setForm((now) => ({ ...now, ...part }));

  useEffect(() => {
    onTarget(
      picking
        ? (to) => {
            setForm((now) => ({
              ...now,
              does: effectInto(editing, from, now, to),
              to: String(to),
            }));
            onPicking(false);
          }
        : null,
    );
    return () => onTarget(null);
  });

  const { on, keys, does, name } = form;
  const to = targetOf(editing, from, form);
  const back = wayBackOf(editing, from, form);
  const phase = phaseAfter(editing, does);
  const switches = phase === "idle";
  const isNew = to === NEW;
  const nameOf = (value: string) =>
    value === NEW
      ? t("settings.workflow.edit.newCircle")
      : circleName(Number(value), drawn, t, "to");
  const keyed = (which: string) => formatKeyCombination(which, os, t);
  const effectName = (value: string) =>
    value === SWITCH
      ? t("settings.workflow.edit.onlySwitches")
      : value === "start_recording"
        ? t("settings.workflow.steps.startText")
        : value === "start_instruction"
          ? t("settings.workflow.steps.startInstruction")
          : exitName(
              editing.exits.find((exit) => exit.id === value)!,
              drawn,
              os,
              t,
            );
  /** The new state's way out in words, with where it leads: rest, or the
   * state it came from. */
  const backLabel = () => {
    const by = { keys: keyed(back.keys) };
    if (!switches) return t("settings.workflow.edit.endKey", by);
    if (back.to === "0") return t("settings.workflow.edit.backKey", by);
    return t("settings.workflow.edit.backKeyTo", {
      ...by,
      circle: circleName(Number(back.to), drawn, t, "to"),
    });
  };
  /** Cancelled or added, the draft is over: the next exit begins afresh. */
  const over = () => {
    setForm(NOTHING_CHOSEN);
    onClose();
  };
  const edit = addingOf(editing, from, form);
  const add = async () => {
    if (!edit || !(await onEdit(edit))) return;
    onAdded({ from, on, key: keys });
    over();
  };

  return (
    <div className="space-y-2" data-testid="workflow-add">
      <FormRow
        grouped
        label={
          keys
            ? t("settings.workflow.edit.key", { keys: keyed(keys) })
            : t("settings.workflow.edit.noKeyYet")
        }
      >
        <AddKeyButton
          // Rest takes no letter alone where it could never be typed again
          // (`key_combo::registration`); any other circle does.
          captureId={(now) =>
            `${atRest ? "workflow" : "workflow_state"}:new:${now}`
          }
          label={t("settings.workflow.edit.chooseKey")}
          pressKeys={t("settings.workflow.edit.pressKeys")}
          onAdd={(captured) => put({ keys: captured })}
          onCapturingChange={onCapturing}
        />
      </FormRow>
      {!atRest && <TakesFromTyping keys={keys} os={os} />}
      {/* At rest no key is down that could be let go of or held. */}
      {!atRest && (
        <FormRow label={t("settings.workflow.edit.event")}>
          <Dropdown
            ariaLabel={t("settings.workflow.edit.newEvent")}
            compact
            options={["press", "release", "time"].map((value) => ({
              value,
              label: t(`settings.workflow.edit.events.${value}`),
            }))}
            selectedValue={on}
            onSelect={(value) => put({ on: value, does: SWITCH, to: "" })}
          />
        </FormRow>
      )}
      <FormRow label={t("settings.workflow.edit.does")}>
        <Dropdown
          ariaLabel={t("settings.workflow.edit.does")}
          compact
          options={effectsOf(editing, from, on).map((value) => ({
            value,
            label: effectName(value),
          }))}
          selectedValue={does}
          onSelect={(value) => put({ does: value, to: "", backLike: "" })}
        />
      </FormRow>
      <LeadsTo
        ariaLabel={t("settings.workflow.edit.newTarget")}
        options={targetsOf(editing, from, does).map((value) => ({
          value,
          label: nameOf(value),
        }))}
        selected={to}
        onSelect={(value) => put({ to: value })}
        onPick={() => onPicking(true)}
      />
      {to !== "" && !isNew && keys !== "" && on === "press" && (
        <HeldInstead
          editing={editing}
          drawn={drawn}
          os={os}
          circle={Number(to)}
          from={from[0]}
          keys={keys}
          onInstead={(free) => put({ to: String(free) })}
        />
      )}
      {isNew && (
        <NewStatePart>
          {switches && (
            <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
              <label htmlFor={nameId}>
                {t("settings.workflow.edit.newStateName")}
              </label>
              <Input
                id={nameId}
                variant="compact"
                maxLength={CIRCLE_NAME_MAX}
                value={name}
                onChange={(event) => put({ name: event.target.value })}
              />
            </div>
          )}
          {keys !== "" && (
            <>
              <FormRow grouped label={backLabel()}>
                <AddKeyButton
                  captureId={(now) => `workflow_state:back:${now}`}
                  label={t(
                    switches
                      ? "settings.workflow.edit.chooseOtherKey"
                      : "settings.workflow.edit.chooseEndKey",
                  )}
                  pressKeys={t("settings.workflow.edit.pressKeys")}
                  onAdd={(captured) => put({ backKeys: captured })}
                  onCapturingChange={onCapturing}
                />
              </FormRow>
              {back.keys !== keys && (
                <TakesFromTyping keys={back.keys} os={os} />
              )}
            </>
          )}
          {!switches && (
            <>
              <FormRow label={t("settings.workflow.edit.endsLike")}>
                <Dropdown
                  ariaLabel={t("settings.workflow.edit.endsLike")}
                  compact
                  options={endsOf(editing, phase).map((end) => ({
                    value: end.id,
                    label: endDoes(end, drawn, os, t),
                    description: exitName(end, drawn, os, t),
                  }))}
                  selectedValue={back.like}
                  onSelect={(value) => put({ backLike: value })}
                />
              </FormRow>
              <p className="text-xs text-ink-2">
                {t("settings.workflow.edit.noOwnEnd")}
              </p>
            </>
          )}
          {circlesIn(editing, "idle").length > 1 && (
            <FormRow label={t("settings.workflow.edit.thenBackTo")}>
              <Dropdown
                ariaLabel={t("settings.workflow.edit.thenBackTo")}
                compact
                options={circlesIn(editing, "idle").map((value) => ({
                  value: String(value),
                  label: circleName(value, drawn, t, "to"),
                }))}
                selectedValue={back.to}
                onSelect={(value) => put({ backTo: value })}
              />
            </FormRow>
          )}
        </NewStatePart>
      )}
      <div className="flex gap-2">
        <Button size="sm" disabled={!edit} onClick={() => void add()}>
          {t("settings.workflow.edit.addConfirm")}
        </Button>
        <Button variant="secondary" size="sm" onClick={over}>
          {t("settings.workflow.edit.cancel")}
        </Button>
      </div>
    </div>
  );
};
