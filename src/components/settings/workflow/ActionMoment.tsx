import React from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit, Scope, WorkflowEditing } from "@/bindings";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { Dropdown } from "../../ui/Dropdown";
import {
  momentsOf,
  phaseThrough,
  type AtMoment,
  type Cannot,
} from "./boxActions";
import { phaseOfCircle } from "./circleFacts";
import { boxesInWords } from "./circleNames";
import { useEndless } from "./endless";
import { menuFor } from "./fieldStyle";
import { FormRow } from "./FormRow";
import type { AddedExit } from "./NewCommandField";
import { stepsOfBox, useForThisBox } from "./sharedEnd";
import { asksForEnd } from "./stateExit";
import type { Step } from "./stepsOfExit";
import { foresee } from "./useForeseen";
import { several, type WorkflowEdit } from "./workflowEdits";

const B = "settings.workflow.box";

/**
 * DanyWhere: at which moment of its key an action of a box applies: as the key
 * goes down, once it was held or as it goes up (user, 2026-12-27: "wann eine
 * Aktion gilt … das sollte wahrscheinlich frei definierbar sein"). Another one
 * chosen, it stands at the key's box for that moment, which opens, or, where
 * nothing ends the recording yet, the form for the key that does; what can't
 * be is grey, with why (`momentsOf`). Where the key leads out of several states
 * into one, all its boxes there change: the choice names them first.
 */
export const ActionMoment: React.FC<{
  step: Step;
  /** The action's name in the picture. */
  name: string;
  /** Every exit the box stands for. */
  exits: readonly EditableExit[];
  editing: WorkflowEditing;
  /** The picture the box stands in. */
  drawn: Drawn;
  scope: Scope;
  os: OSType;
  why: (cannot: Cannot) => string;
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
  /** What opens then. */
  onMoved: (to: AddedExit) => void;
}> = ({
  step,
  name,
  exits,
  editing,
  drawn,
  scope,
  os,
  why,
  onEdit,
  onMoved,
}) => {
  const { t, i18n } = useTranslation();
  const endless = useEndless();
  const forThis = useForThisBox();
  const moments = momentsOf(editing, exits, step);
  /** The boxes a choice changes that one wouldn't expect: not this one, nor
   * the one box the action then stands at. */
  const besides = (moment: AtMoment): string => {
    if (moment.cannot !== null) return "";
    const there = boxesInWords(moment.at, drawn, os, t);
    const others = boxesInWords(
      [...moment.steps.keys()].filter((exit) => !exits.includes(exit)),
      drawn,
      os,
      t,
    ).filter((box) => there.length > 1 || !there.includes(box));
    return new Intl.ListFormat(i18n.language, { type: "conjunction" }).format(
      others,
    );
  };
  const options = moments.map((moment) => {
    const { on, cannot } = moment;
    const what = besides(moment);
    return {
      value: on,
      label: t(`${B}.moments.${on}`),
      disabled: cannot !== null,
      description: cannot
        ? why(cannot)
        : what
          ? t(`${B}.movesToo`, { what })
          : undefined,
    };
  });
  const move = async (to: string) => {
    const moment = moments.find(({ on }) => on === to);
    if (!moment || moment.cannot !== null || to === exits[0].on) return;
    const { at, steps } = moment;
    const edit = forThis(
      several([...steps].map(([exit, next]) => stepsOfBox([exit], next))),
    );
    // As after an action added: a recording nothing ends yet asks for that.
    const then = await foresee(scope, edit);
    const next = asksForEnd(
      editing,
      at,
      phaseThrough(steps.get(at[0])!, phaseOfCircle(editing, at[0].from)),
      endless(then),
    );
    if (!(await onEdit(edit))) return;
    onMoved(
      next ?? {
        from: at.map(({ from }) => from),
        on: at[0].on,
        key: at[0].keys ?? "",
      },
    );
  };
  return (
    <div className="ps-4 pb-1">
      <FormRow label={t(`${B}.applies`)}>
        <Dropdown
          ariaLabel={t(`${B}.appliesOf`, { step: name })}
          compact
          options={options}
          menuClassName={menuFor(options)}
          selectedValue={exits[0].on}
          onSelect={(value) => void move(value)}
        />
      </FormRow>
    </div>
  );
};
