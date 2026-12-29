import React, { useId } from "react";
import { useTranslation } from "react-i18next";
import type { WorkflowEditing } from "@/bindings";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { OTHER_KEY } from "@/lib/workflowDiagram/fromView";
import type { OSType } from "@/lib/utils/keyboard";
import { Dropdown } from "../../ui/Dropdown";
import { Input } from "../../ui/Input";
import { AddKeyButton } from "../end-keys/AddKeyButton";
import { isOther, keyInWords, otherWhile, whyUnheard } from "./anyOtherKey";
import { endingsOf } from "./boxActions";
import { CIRCLE_NAME_MAX } from "./circleFacts";
import { stateOption } from "./circleNames";
import { EarlierDictations } from "./EarlierDictations";
import { effectOptions } from "./effectWords";
import { menuFor } from "./fieldStyle";
import { FormRow } from "./FormRow";
import { NewStatePart } from "./NewStatePart";
import { OtherKeyChoice } from "./OtherKeyChoice";
import { waysBackTo, type Filled, type StateExit } from "./stateExit";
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
  form: StateExit;
  put: (part: Partial<StateExit>) => void;
  editing: WorkflowEditing;
  drawn: Drawn;
  os: OSType;
  prompts: { id: string; name: string }[];
  onCapturing: (capturing: boolean) => void;
}> = ({ now, form, put, editing, drawn, os, prompts, onCapturing }) => {
  const { t } = useTranslation();
  const nameId = useId();
  const { on, keys, back } = now;
  const keyed = (which: string) => keyInWords(which, os, t);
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
  return (
    <NewStatePart
      why={
        now.down.length === 0
          ? on === "tap" && keys && !isOther(keys)
            ? t(`${P}.newAfterTap`, { keys: keyed(keys) })
            : t(`${P}.newState`)
          : t(`${P}.needsRelease`, { keys: now.down.map(keyed).join(", ") })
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
            label={
              back.keys
                ? t(`${P}.${now.phase === "idle" ? "left" : "ended"}By`, {
                    keys: keyed(back.keys),
                  })
                : t("settings.workflow.edit.noBackKeyYet")
            }
          >
            <AddKeyButton
              captureId={(at) => `workflow_state:back:${at}`}
              label={t(
                back.keys && !isOther(back.keys)
                  ? "settings.workflow.edit.chooseOtherKey"
                  : "settings.workflow.edit.chooseKey",
              )}
              pressKeys={t("settings.workflow.edit.pressKeys")}
              onAdd={(captured) => put({ backKeys: captured })}
              onCapturingChange={onCapturing}
            />
            <OtherKeyChoice
              os={os}
              chosen={isOther(back.keys)}
              why={
                whyUnheard(editing) ??
                (otherWhile(now.phase) ? null : "onlyRecording")
              }
              onChoose={() => put({ backKeys: OTHER_KEY })}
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
          <EarlierDictations
            of={back.does}
            onChange={(backEarlier) => put({ backEarlier })}
          />
          <FormRow label={t(`${P}.backTo`)}>
            <Dropdown
              ariaLabel={t(`${P}.backTo`)}
              compact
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
