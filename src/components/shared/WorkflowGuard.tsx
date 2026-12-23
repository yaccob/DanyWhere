import React from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/Button";
import { Dialog } from "@/components/ui/Dialog";
import { storeLayerName } from "@/components/settings/end-keys/keyRefLabel";
import { useWorkflowGuard } from "@/stores/workflowGuardStore";

/** DanyWhere: the question before a change that replaces a workflow the
 * person changed in the diagram (`stores/workflowGuardStore.ts`): it names
 * the default settings or the profiles whose workflow goes. Cancelling
 * leaves everything as it was. */
export const WorkflowGuard: React.FC = () => {
  const { t } = useTranslation();
  const asked = useWorkflowGuard((state) => state.asked);
  const layerName = storeLayerName((key, options) => t(key, options));
  if (!asked) return null;
  return (
    <Dialog
      open
      title={t("settings.workflow.replaces.title")}
      closeLabel={t("common.close")}
      onOpenChange={(open) => {
        if (!open) asked.answer(false);
      }}
      contentFades={false}
      footer={
        <>
          <Button
            variant="secondary"
            size="md"
            onClick={() => asked.answer(false)}
          >
            {t("settings.workflow.edit.cancel")}
          </Button>
          <Button
            variant="primary"
            size="md"
            onClick={() => asked.answer(true)}
          >
            {t("settings.workflow.replaces.yes")}
          </Button>
        </>
      }
    >
      <div className="space-y-2 text-sm">
        <p>{t("settings.workflow.replaces.ask")}</p>
        <ul className="list-disc ps-5">
          {asked.layers.map((layer) => (
            <li key={layer}>{layerName(layer) ?? layer}</li>
          ))}
        </ul>
      </div>
    </Dialog>
  );
};
