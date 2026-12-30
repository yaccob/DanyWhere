import React, { useId } from "react";
import { useTranslation } from "react-i18next";
import { Input } from "../../ui/Input";
import { CIRCLE_NAME_MAX } from "./circleFacts";
import type { StateExit } from "./stateExit";

/**
 * DanyWhere: the name of the new state a box leads to, the one thing it can
 * have before it is there: it begins empty, and what is missing in it the page
 * says once it is (user, 2026-12-29).
 */
export const NewStateForm: React.FC<{
  form: Pick<StateExit, "name">;
  put: (part: Partial<StateExit>) => void;
  part?: React.Ref<HTMLDivElement>;
}> = ({ form, put, part }) => {
  const { t } = useTranslation();
  const id = useId();
  return (
    <div
      ref={part}
      data-testid="workflow-new-state"
      className="flex flex-wrap items-center gap-x-2 gap-y-1"
    >
      <label htmlFor={id}>{t("settings.workflow.edit.newStateName")}</label>
      <Input
        id={id}
        variant="compact"
        maxLength={CIRCLE_NAME_MAX}
        value={form.name}
        onChange={(event) => put({ name: event.target.value })}
      />
    </div>
  );
};
