import React from "react";
import { useTranslation } from "react-i18next";
import { Cpu } from "lucide-react";
import { openUrl } from "@tauri-apps/plugin-opener";
import type { RightPackage } from "@/bindings";
import {
  RIGHT_PACKAGE_DOWNLOAD,
  wrongPackageSentenceKey,
} from "@/lib/rightPackage";
import { Button } from "../ui/Button";

interface WrongPackageNoticeProps {
  /** The package this computer should run (`get_right_package`). */
  right: RightPackage;
}

/**
 * DanyWhere: DanyWhere runs in the package for another processor
 * (`danywhere_core::package_fit`): which one runs, which one is right, that
 * settings, models and History stay, and one button that downloads the
 * right one. The onboarding shows it before the choice where speech becomes
 * text, the Models page in place of "this computer can't".
 */
export const WrongPackageNotice: React.FC<WrongPackageNoticeProps> = ({
  right,
}) => {
  const { t } = useTranslation();
  return (
    <div
      role="status"
      className="flex items-center gap-3 rounded-lg border border-line-strong px-3 py-2.5"
    >
      <Cpu className="h-5 w-5 shrink-0 text-ink-2" aria-hidden="true" />
      <div className="min-w-0 flex-1">
        <p className="text-sm font-medium leading-5">
          {t("errors.wrongPackageTitle")}
        </p>
        <p className="text-sm leading-5 text-ink-2">
          {t(wrongPackageSentenceKey(right))} {t("wrongPackage.stays")}
        </p>
      </div>
      <Button
        variant="primary"
        size="md"
        onClick={() => void openUrl(RIGHT_PACKAGE_DOWNLOAD[right])}
        className="shrink-0"
      >
        {t("wrongPackage.download")}
      </Button>
    </div>
  );
};
