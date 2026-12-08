import React from "react";
import { useTranslation } from "react-i18next";
import { useOsType } from "@/hooks/useOsType";
import { useSettings } from "@/hooks/useSettings";
import { previewLacksOverlay } from "@/lib/models/livePreviewOverlay";
import { scopePage } from "@/lib/navigation";
import { getTranslatedModelName } from "@/lib/utils/modelTranslation";
import { useModelStore } from "@/stores/modelStore";
import { Button } from "../../ui/Button";
import {
  useOpenLocation,
  useSettingsScope,
} from "../profiles/scope/SettingsScope";
import { useSettingJump } from "../profiles/scope/settingJumpStore";
import { useChosenModel } from "./modelEntries";

/** DanyWhere: over the Models page's table, on Linux: the speech model of
 * the page's scope is marked "Live preview", but the overlay there isn't
 * "Live", so its words show nowhere. Says so and opens the overlay's
 * setting (`lib/models/livePreviewOverlay.ts`). */
export const LivePreviewOverlayNotice: React.FC = () => {
  const { t } = useTranslation();
  const osType = useOsType();
  const scope = useSettingsScope();
  const openLocation = useOpenLocation();
  const { getSetting } = useSettings();
  const chosen = useChosenModel();
  const model = useModelStore((s) => s.models.find((m) => m.id === chosen));
  const style = getSetting("overlay_style");

  if (!model?.supports_streaming) return null;
  if (!style || !previewLacksOverlay(osType, style)) return null;

  const open = () => {
    if (!scope || !openLocation) return;
    // Only a profile's page lights a setting up after a jump
    // (`ScopedSetting`); the defaults' Advanced page starts with the overlay.
    if (scope.kind === "profile") {
      useSettingJump
        .getState()
        .request({ profileId: scope.id, field: "overlay_style" });
    }
    openLocation(scopePage(scope, "advanced"));
  };

  return (
    <div
      role="status"
      className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2 rounded-lg border border-line px-3 py-2.5"
    >
      <p className="min-w-0 flex-1 text-sm leading-5 text-ink-2">
        {t("settings.models.livePreviewOverlay.text", {
          model: getTranslatedModelName(model, t),
          style: t(`settings.advanced.overlay.style.options.${style}`),
        })}
      </p>
      {scope && openLocation && (
        <Button
          variant="secondary"
          size="sm"
          className="shrink-0 whitespace-nowrap"
          onClick={open}
        >
          {t("settings.models.livePreviewOverlay.open")}
        </Button>
      )}
    </div>
  );
};
