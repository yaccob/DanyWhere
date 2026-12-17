import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../ui/Button";
import { useSettings } from "../../hooks/useSettings";
import { commands } from "@/bindings";

/** DanyWhere: the version the person skipped, with the way back
 * (`updates::notice`): shown while it is still newer than the installed
 * one, as the rules say (`get_update_offer`). */
export const SkippedUpdate: React.FC = () => {
  const { t } = useTranslation();
  const { settings, refreshSettings } = useSettings();
  const notice = settings?.update_notice;
  const candidate =
    notice?.put_off.kind === "skipped" && notice.version
      ? notice.version
      : null;
  const [skipped, setSkipped] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let current = true;
    if (!candidate) {
      setSkipped(null);
      return;
    }
    void commands
      .getUpdateOffer(candidate)
      .then((offer) => {
        if (current) setSkipped(offer?.skipped ? offer.version : null);
      })
      .catch((error) => {
        console.error("Failed to ask about the skipped version:", error);
      });
    return () => {
      current = false;
    };
  }, [candidate]);

  if (!skipped) return null;

  return (
    <div className="flex flex-wrap items-center justify-between gap-2 px-4 py-2">
      <p className="text-sm">
        {t("updates.settings.skipped", { version: skipped })}
      </p>
      <Button
        size="sm"
        variant="secondary"
        disabled={busy}
        onClick={async () => {
          setBusy(true);
          const stored = await commands.takeBackUpdateSkip();
          if (stored.status === "error") {
            console.error("Failed to take the skip back:", stored.error);
          }
          await refreshSettings();
          setBusy(false);
        }}
      >
        {t("updates.settings.showAgain")}
      </Button>
    </div>
  );
};
