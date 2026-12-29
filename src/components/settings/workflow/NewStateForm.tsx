import React, { useId } from "react";
import { useTranslation } from "react-i18next";
import type { WorkflowEditing } from "@/bindings";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import type { T } from "@/lib/workflowDiagram/fromView";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import { Dropdown } from "../../ui/Dropdown";
import { Input } from "../../ui/Input";
import { AddKeyButton } from "../end-keys/AddKeyButton";
import { endingsOf } from "./boxActions";
import { CIRCLE_NAME_MAX } from "./circleFacts";
import { stateOption } from "./circleNames";
import { EarlierDictations } from "./EarlierDictations";
import { effectOptions } from "./effectWords";
import { menuFor } from "./fieldStyle";
import { FormRow } from "./FormRow";
import { NewStatePart } from "./NewStatePart";
import { isBothHalves } from "./possibleHere";
import {
  comesBackTo,
  firstTargets,
  waysBackTo,
  type Filled,
  type StateExit,
} from "./stateExit";
import { TakesFromTyping } from "./TakesFromTyping";

const P = "settings.workflow.possible";

/**
 * DanyWhere: what the new state a box leads to (`now`) still needs, asked
 * where the box is added and where it gets an action its state doesn't fit:
 * its name, and where no key is down in it the way out, which for a recording
 * says how it ends.
 */
export const NewStateForm: React.FC<{
  now: Filled;
  /** The states the key that leads to it moves in. */
  from: readonly number[];
  form: StateExit;
  put: (part: Partial<StateExit>) => void;
  editing: WorkflowEditing;
  drawn: Drawn;
  os: OSType;
  prompts: { id: string; name: string }[];
  onCapturing: (capturing: boolean) => void;
  part?: React.Ref<HTMLDivElement>;
}> = ({
  now,
  from,
  form,
  put,
  editing,
  drawn,
  os,
  prompts,
  onCapturing,
  part,
}) => {
  const { t } = useTranslation();
  const nameId = useId();
  const { on, keys, back } = now;
  const keyed = (which: string) => formatKeyCombination(which, os, t as T);
  const ends = effectOptions(endingsOf(editing, now.phase), now.phase, true, {
    editing,
    drawn,
    os,
    t,
    prompts,
  });
  const backs = waysBackTo(editing).map((value) =>
    stateOption(Number(value), drawn, t),
  );
  const comesBack = comesBackTo(editing, from, Number(back.to));
  const backLabel = t(`${P}.${comesBack ? "backTo" : "onTo"}`);
  return (
    <NewStatePart
      part={part}
      why={
        now.down.length > 0
          ? t(`${P}.needsRelease`, { keys: now.down.map(keyed).join(", ") })
          : !comesBack
            ? // No way back: the state it leads on to may have none.
              t(`${P}.onward`)
            : isBothHalves(on) && keys
              ? t(`${P}.newAfterTap`, { keys: keyed(keys) })
              : t(`${P}.newState`)
      }
    >
      {now.phase === "idle" && (
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
          <label htmlFor={nameId}>
            {t("settings.workflow.edit.newStateName")}
          </label>
          <Input
            id={nameId}
            variant="compact"
            maxLength={CIRCLE_NAME_MAX}
            value={form.name}
            onChange={(event) => put({ name: event.target.value })}
          />
        </div>
      )}
      {now.down.length === 0 && keys !== "" && (
        <>
          <FormRow
            grouped
            label={t(`${P}.${now.phase === "idle" ? "left" : "ended"}By`, {
              keys: keyed(back.keys),
            })}
          >
            <AddKeyButton
              captureId={(at) => `workflow_state:back:${at}`}
              label={t("settings.workflow.edit.chooseOtherKey")}
              pressKeys={t("settings.workflow.edit.pressKeys")}
              onAdd={(captured) => put({ backKeys: captured })}
              onCapturingChange={onCapturing}
            />
          </FormRow>
          {back.keys !== keys && <TakesFromTyping keys={back.keys} os={os} />}
          {back.does && (
            <FormRow label={t(`${P}.thenText`)}>
              <Dropdown
                ariaLabel={t(`${P}.thenText`)}
                compact
                options={ends}
                menuClassName={menuFor(ends)}
                selectedValue={back.does.id}
                onSelect={(value) => put({ backDoes: value, backEarlier: "" })}
              />
            </FormRow>
          )}
          {typeof back.does?.earlier === "boolean" && (
            <EarlierDictations
              checked={back.does.earlier}
              onChange={(along) => put({ backEarlier: along ? "on" : "off" })}
            />
          )}
          <FormRow label={backLabel}>
            <Dropdown
              ariaLabel={backLabel}
              compact
              pinned={firstTargets(backs)}
              options={backs}
              menuClassName={menuFor(backs)}
              selectedValue={back.to}
              onSelect={(value) => put({ backTo: value })}
            />
          </FormRow>
        </>
      )}
    </NewStatePart>
  );
};
