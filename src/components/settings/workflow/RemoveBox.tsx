import React from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../ui/Button";
import { FormFoot } from "./FormFoot";

/**
 * DanyWhere: the button that takes a box away, in sight at the end of the form.
 * It takes that box and nothing else; which others don't run without it say the
 * picture and the form of its state then (`StoppedElsewhere`), and "Undo" stands
 * beside it.
 */
export const RemoveBox: React.FC<{
  onRemove: () => void;
  /** The button beside it. */
  children?: React.ReactNode;
}> = ({ onRemove, children }) => {
  const { t } = useTranslation();
  return (
    <FormFoot reason={null} says={null}>
      <Button variant="secondary" size="sm" onClick={onRemove}>
        {t("settings.workflow.form.removeBox")}
      </Button>
      {children}
    </FormFoot>
  );
};
