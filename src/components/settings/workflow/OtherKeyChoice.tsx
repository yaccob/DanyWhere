import React, { useId } from "react";
import { useTranslation } from "react-i18next";
import type { OSType } from "@/lib/utils/keyboard";
import { Button } from "../../ui/Button";
import { otherMeans, whySentence, type NotOther } from "./anyOtherKey";

const P = "settings.workflow.possible.anyOther";

/** DanyWhere: beside the button that records a key, "any other key": what is
 * meant by it once it is chosen, and where it can't be chosen why. */
export const OtherKeyChoice: React.FC<{
  os: OSType;
  chosen: boolean;
  why: NotOther | null;
  onChoose: () => void;
}> = ({ os, chosen, why, onChoose }) => {
  const { t, i18n } = useTranslation();
  const id = useId();
  const name = t(`${P}.name`);
  return (
    <>
      {!chosen && (
        <Button
          variant="secondary"
          size="sm"
          disabled={why !== null}
          aria-describedby={id}
          onClick={onChoose}
        >
          {name.charAt(0).toLocaleUpperCase() + name.slice(1)}
        </Button>
      )}
      <p id={id} className="w-full text-ink-2" data-testid="workflow-any-other">
        {why === null || chosen
          ? otherMeans(os, t, i18n.language)
          : whySentence(why, t)}
      </p>
    </>
  );
};
