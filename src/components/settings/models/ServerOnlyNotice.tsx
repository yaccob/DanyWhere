import React from "react";
import { useTranslation } from "react-i18next";
import { Server } from "lucide-react";
import { Button } from "../../ui/Button";

interface ServerOnlyNoticeProps {
  /** Why no speech model runs here, as a text (`noSpeechReasonKey`). */
  reason: string;
  /** Opens the page Server. */
  onOpenServer?: () => void;
}

/**
 * DanyWhere (the user's 172 a and his words of 2026-12-07): on an Intel Mac
 * or a processor without AVX2 no speech model runs, so the Models page
 * offers none to download. This says why, that the models already here no
 * longer run and can be deleted, and leads to the page Server.
 */
export const ServerOnlyNotice: React.FC<ServerOnlyNoticeProps> = ({
  reason,
  onOpenServer,
}) => {
  const { t } = useTranslation();
  return (
    <div
      role="status"
      className="flex items-center gap-3 rounded-lg border border-line-strong px-3 py-2.5"
    >
      <Server className="h-5 w-5 shrink-0 text-ink-2" aria-hidden="true" />
      <div className="min-w-0 flex-1">
        <p className="text-sm font-medium leading-5">
          {t("settings.models.serverOnlyTitle")}
        </p>
        <p className="text-sm leading-5 text-ink-2">
          {reason} {t("settings.models.serverOnlyHere")}
        </p>
      </div>
      {onOpenServer && (
        <Button
          variant="secondary"
          size="md"
          onClick={onOpenServer}
          className="shrink-0"
        >
          {t("errors.serverDidNotTranscribeOpen")}
        </Button>
      )}
    </div>
  );
};
