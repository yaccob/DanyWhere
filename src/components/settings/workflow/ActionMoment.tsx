import React from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import { Dropdown } from "../../ui/Dropdown";
import { momentsOf, type Cannot } from "./boxActions";
import { menuFor } from "./fieldStyle";
import { FormRow } from "./FormRow";
import type { AddedExit } from "./NewCommandField";
import { stepsOfBox } from "./sharedEnd";
import type { Step } from "./stepsOfExit";
import { several, type WorkflowEdit } from "./workflowEdits";

const B = "settings.workflow.box";

/**
 * DanyWhere: at which moment of its key an action of a box applies: as the key
 * goes down, once it was held or as it goes up (user, 2026-12-27: "wann eine
 * Aktion gilt … das sollte wahrscheinlich frei definierbar sein"). Another one
 * chosen, it stands at the key's box for that moment, which opens; what can't
 * be is grey, with why (`momentsOf`).
 */
export const ActionMoment: React.FC<{
  step: Step;
  /** The action's name in the picture. */
  name: string;
  /** Every exit the box stands for. */
  exits: readonly EditableExit[];
  editing: WorkflowEditing;
  why: (cannot: Cannot) => string;
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
  /** The box it stands at now. */
  onMoved: (to: AddedExit) => void;
}> = ({ step, name, exits, editing, why, onEdit, onMoved }) => {
  const { t } = useTranslation();
  const moments = momentsOf(editing, exits, step);
  const options = moments.map(({ on, cannot }) => ({
    value: on,
    label: t(`${B}.moments.${on}`),
    ...(cannot && { disabled: true, description: why(cannot) }),
  }));
  const move = async (to: string) => {
    const moment = moments.find(({ on }) => on === to);
    if (!moment || moment.cannot !== null || to === exits[0].on) return;
    const { at, steps } = moment;
    const edit = several(
      [...steps].map(([exit, next]) => stepsOfBox([exit], next)),
    );
    if (!(await onEdit(edit))) return;
    onMoved({
      from: at.map(({ from }) => from),
      on: at[0].on,
      key: at[0].keys ?? "",
    });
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
