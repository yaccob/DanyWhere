import React from "react";
import { useTranslation } from "react-i18next";

/**
 * DanyWhere: that something is begun at a box or a state whose field is
 * closed, and not added (`useBegunFields.ts`): where, on one line, and a click
 * leads there; of several to the first, which the next click leads on from.
 */
export const BegunLine: React.FC<{ what: string[]; onGo: () => void }> = ({
  what,
  onGo,
}) => {
  const { t } = useTranslation();
  const text = t("settings.workflow.begun", {
    what: what.join(t("settings.workflow.steps.separator")),
  });
  return (
    <button
      type="button"
      data-testid="workflow-begun"
      title={text}
      className="block max-w-full cursor-pointer truncate rounded text-start underline decoration-dotted underline-offset-2 hover:text-text focus:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary"
      onClick={onGo}
    >
      {text}
    </button>
  );
};
