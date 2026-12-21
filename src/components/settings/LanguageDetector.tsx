import React from "react";
import { useTranslation } from "react-i18next";
import { SettingContainer } from "../ui/SettingContainer";
import { Button } from "../ui/Button";
import { LanguageDetectorDownload } from "./LanguageDetectorDownload";
import { useLanguageDetector } from "../../hooks/useLanguageDetector";

interface LanguageDetectorProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

/**
 * DanyWhere: the language detector's download beside the languages, while
 * it isn't here. Auto needs it for a model that can't tell the language
 * and where the workflow's defaults limit Auto to your languages
 * ("Limit Auto to My Languages", whose switch on the page Workflow doesn't
 * fetch it); a model's download brings it along too. Nothing once it is
 * here.
 */
export const LanguageDetector: React.FC<LanguageDetectorProps> = ({
  descriptionMode = "tooltip",
  grouped = false,
}) => {
  const { t } = useTranslation();
  const detector = useLanguageDetector();
  if (detector.downloaded !== false) return null;
  return (
    <SettingContainer
      title={t("settings.languages.detector.title")}
      description={t("settings.languages.detector.description")}
      descriptionMode={descriptionMode}
      grouped={grouped}
    >
      <div className="flex items-center gap-3">
        <LanguageDetectorDownload
          downloading={detector.downloading}
          percent={detector.percent}
          onCancel={detector.cancel}
        />
        {!detector.downloading && (
          <Button
            variant="secondary"
            size="sm"
            aria-label={t("settings.languages.detector.downloadLabel")}
            onClick={() => void detector.download()}
          >
            {t("settings.languages.detector.download")}
          </Button>
        )}
      </div>
    </SettingContainer>
  );
};
