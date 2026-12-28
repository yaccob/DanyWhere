import React from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { useRecordingNow } from "@/hooks/useRecordingNow";
import { Button } from "../../ui/Button";

/**
 * DanyWhere: in the field at a state no key leads back to rest from, while the
 * workflow is in it: the way out the tray's menu has, by its words, for whoever
 * has no tray icon. Grey during a recording, as there.
 */
export const BackToRest: React.FC = () => {
  const { t } = useTranslation();
  const recording = useRecordingNow();
  return (
    <Button
      variant="secondary"
      size="sm"
      disabled={recording}
      onClick={() => void commands.bringWorkflowToRest()}
    >
      {t("tray.circleToRest")}
    </Button>
  );
};
