import React from "react";
import { useTranslation } from "react-i18next";
import { Clock } from "lucide-react";
import { DoneMark } from "@/components/shared/DoneMark";

/**
 * DanyWhere: the footer's status line on the server's way, where this
 * computer's way shows the download (`DownloadStatus`): the server is ready,
 * or it waits for the person to be let in (sidecar qa 2026-12-11_1340,
 * screen 4).
 */
export const ServerStatus: React.FC<{ letIn: boolean }> = ({ letIn }) => {
  const { t } = useTranslation();
  return (
    <div className="flex min-w-0 items-center gap-[10px] text-start">
      {letIn ? (
        <DoneMark />
      ) : (
        <Clock
          aria-hidden="true"
          className="size-[16px] shrink-0 text-warning"
          strokeWidth={2.25}
        />
      )}
      <div
        role="status"
        className={`truncate text-small font-medium ${letIn ? "text-moss" : "text-warning"}`}
      >
        {t(letIn ? "onboarding.server.ready" : "onboarding.server.waiting")}
      </div>
    </div>
  );
};
