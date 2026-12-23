import React, { useState, useEffect } from "react";
import { useTranslation } from "react-i18next";
import { getVersion } from "@tauri-apps/api/app";
import { openUrl } from "@tauri-apps/plugin-opener";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { SettingContainer } from "../../ui/SettingContainer";
import { Button } from "../../ui/Button";
import { SOURCE_CODE_URL, UPSTREAM_URL } from "../../../lib/constants/branding";
import { commands } from "@/bindings";
import { ProblemReportRow } from "./ProblemReport";

interface AboutSettingsProps {
  /** The place the window was asked for, anew at each asking; with `report`
   * the problem report opens. */
  asked?: { report?: true };
}

export const AboutSettings: React.FC<AboutSettingsProps> = ({ asked }) => {
  const { t } = useTranslation();
  const [version, setVersion] = useState("");

  useEffect(() => {
    const fetchVersion = async () => {
      try {
        const appVersion = await getVersion();
        setVersion(appVersion);
      } catch (error) {
        console.error("Failed to get app version:", error);
        setVersion("0.1.2");
      }
    };

    fetchVersion();
  }, []);

  // DanyWhere: the notices every package ships (resources/licenses), opened
  // in the system's text viewer from a copy outside the app.
  const handleLicensesClick = async () => {
    try {
      const result = await commands.openLicenseNotices();
      if (result.status === "error") {
        console.error("Failed to open the license notices:", result.error);
      }
    } catch (error) {
      console.error("Failed to open the license notices:", error);
    }
  };

  const handleDonateClick = async () => {
    try {
      await openUrl("https://handy.computer/donate");
    } catch (error) {
      console.error("Failed to open donate link:", error);
    }
  };

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <SettingsGroup title={t("settings.about.title")}>
        {/* DanyWhere: the interface language, the appearance, "What's New"
            and the folders are in the application settings (General,
            Updates, Storage). */}
        <SettingContainer
          title={t("settings.about.version.title")}
          description={t("settings.about.version.description")}
          grouped={true}
        >
          {/* eslint-disable-next-line i18next/no-literal-string */}
          <span className="text-sm font-mono">v{version}</span>
        </SettingContainer>

        <SettingContainer
          title={t("settings.about.supportDevelopment.title")}
          description={t("settings.about.supportDevelopment.description")}
          grouped={true}
        >
          <Button variant="primary" size="md" onClick={handleDonateClick}>
            {t("settings.about.supportDevelopment.button")}
          </Button>
        </SettingContainer>

        <SettingContainer
          title={t("settings.about.sourceCode.title")}
          description={t("settings.about.sourceCode.description")}
          grouped={true}
        >
          <Button
            variant="secondary"
            size="md"
            onClick={() => openUrl(SOURCE_CODE_URL)}
          >
            {t("settings.about.sourceCode.button")}
          </Button>
        </SettingContainer>

        {/* DanyWhere: a report to GitHub with what helps us filled in. */}
        <ProblemReportRow asked={asked} />

        <SettingContainer
          title={t("settings.about.licenses.title")}
          description={t("settings.about.licenses.description")}
          grouped={true}
        >
          <Button variant="secondary" size="md" onClick={handleLicensesClick}>
            {t("settings.about.licenses.button")}
          </Button>
        </SettingContainer>
      </SettingsGroup>

      <SettingsGroup title={t("settings.about.acknowledgments.title")}>
        {/* DanyWhere: Handy comes first among the acknowledgments: the row
            says DanyWhere grew out of it and thanks its makers, on the page
            rather than behind the info icon. */}
        <SettingContainer
          title={t("settings.about.basedOn.title")}
          description={t("settings.about.basedOn.description")}
          descriptionMode="inline"
          grouped={true}
        >
          <Button
            variant="secondary"
            size="md"
            onClick={() => openUrl(UPSTREAM_URL)}
          >
            {t("settings.about.basedOn.button")}
          </Button>
        </SettingContainer>
        <SettingContainer
          title={t("settings.about.acknowledgments.ggml.title")}
          description={t("settings.about.acknowledgments.ggml.description")}
          grouped={true}
          layout="stacked"
        >
          <div className="text-sm text-ink-3">
            {t("settings.about.acknowledgments.ggml.details")}
          </div>
        </SettingContainer>
      </SettingsGroup>
    </div>
  );
};
