import React from "react";
import { useTranslation } from "react-i18next";
import { BookOpen } from "lucide-react";
import { useOsType } from "@/hooks/useOsType";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import { manualKeys } from "@/lib/windowKeys";
import { showManual } from "@/stores/navigationRequestStore";

/** DanyWhere: opens the user manual where one read last, in its window. */
const ManualButton: React.FC = () => {
  const { t } = useTranslation();
  const os = useOsType();
  const label = t("sidebar.manual");
  return (
    <button
      type="button"
      aria-label={label}
      title={`${label} (${formatKeyCombination(manualKeys(os), os, t)})`}
      onClick={() => showManual()}
      className="-mx-1 shrink-0 max-[899px]:ms-0 max-[899px]:-me-0.5 max-[899px]:p-0 cursor-pointer rounded-sm p-0.5 text-ink-2 transition-colors hover:text-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
    >
      <BookOpen className="size-3.5" aria-hidden="true" />
    </button>
  );
};

export default ManualButton;
