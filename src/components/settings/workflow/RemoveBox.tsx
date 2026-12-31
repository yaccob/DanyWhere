import React from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../ui/Button";
import { FormFoot } from "./FormFoot";

/**
 * DanyWhere: the button that takes a box away, in sight at the end of the form.
 * Above it stands what goes with that box (`GoesAlong`), beside it "Undo"; which
 * others don't run without it say the picture and the form of its state then
 * (`StoppedElsewhere`).
 */
export const RemoveBox: React.FC<{
  onRemove: () => void;
  says: React.ReactNode;
  /** The button beside it. */
  children?: React.ReactNode;
}> = ({ onRemove, says, children }) => {
  const { t } = useTranslation();
  return (
    <FormFoot reason={null} says={says}>
      <Button variant="secondary" size="sm" onClick={onRemove}>
        {t("settings.workflow.form.removeBox")}
      </Button>
      {children}
    </FormFoot>
  );
};
