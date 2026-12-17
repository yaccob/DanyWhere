import React from "react";
import { useTranslation } from "react-i18next";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { UpdateChecksChoice } from "../UpdateChecksChoice";
import { SkippedUpdate } from "../SkippedUpdate";
import { ShowWhatsNewOnUpdate } from "../ShowWhatsNewOnUpdate";

/** DanyWhere: Application settings › Updates (P11): how often DanyWhere
 * looks, the version skipped with its way back, and whether the news show
 * after an update (kept beside the choice, A231). */
export const UpdatesSettings: React.FC = () => {
  const { t } = useTranslation();
  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <SettingsGroup title={t("sidebar.updates")}>
        <UpdateChecksChoice descriptionMode="tooltip" grouped={true} />
        <SkippedUpdate />
        <ShowWhatsNewOnUpdate descriptionMode="tooltip" grouped={true} />
      </SettingsGroup>
    </div>
  );
};
