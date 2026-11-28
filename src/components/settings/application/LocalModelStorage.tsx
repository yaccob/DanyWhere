import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Trash2 } from "lucide-react";
import { Button } from "../../ui/Button";
import { SettingsGroup } from "../../ui/SettingsGroup";
import {
  LOCAL_PROVIDER_ID,
  bytesLabel,
} from "@/lib/postProcessSetup/localModel";
import { useLocalModelStore } from "@/stores/localModelStore";
import { usePostProcessSetupStore } from "@/stores/postProcessSetupStore";
import { useSettingsStore } from "@/stores/settingsStore";

/**
 * DanyWhere: Storage lists the model on this computer for post-processing
 * (ROADMAP "Settings: Storage lists the downloaded models"; sidecar qa
 * 2026-11-28_1346) once it is downloaded or partly downloaded: its name,
 * its size and a Delete that asks first, as a speech model's row on the
 * Models page does. While it downloads it can't be deleted. Deleting the
 * model in use leaves post-processing with "the model isn't downloaded"
 * until it is set up again.
 */
export const LocalModelStorage: React.FC = () => {
  const { t, i18n } = useTranslation();
  const status = useLocalModelStore((s) => s.status);
  const running = useLocalModelStore((s) => s.running);
  const load = useLocalModelStore((s) => s.load);
  const listen = useLocalModelStore((s) => s.listen);
  // Through the setup, so its status follows and a failure is said.
  const remove = usePostProcessSetupStore((s) => s.deleteLocalModel);
  const inUse = useSettingsStore(
    (s) => s.settings?.post_process_provider_id === LOCAL_PROVIDER_ID,
  );
  const [asking, setAsking] = useState(false);
  const askRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    void listen();
    void load();
  }, [listen, load]);

  useEffect(() => {
    if (asking) askRef.current?.querySelector("button")?.focus();
  }, [asking]);

  if (!status) return null;
  const downloading = running || status.downloading;
  const partial = !status.downloaded && status.partial_bytes > 0;
  if (!status.downloaded && !partial && !downloading) return null;

  const language = i18n.language;
  const total = bytesLabel(status.size_bytes, language);
  const onDisk = status.downloaded
    ? total
    : bytesLabel(status.partial_bytes, language);
  const line = downloading
    ? t("settings.storage.localModel.downloading")
    : status.downloaded
      ? t("settings.storage.localModel.downloaded", { size: total })
      : t("settings.storage.localModel.partial", {
          done: onDisk,
          total,
        });
  const deleteLabel = t("settings.models.deleteModel", { name: status.name });

  return (
    <SettingsGroup title={t("sidebar.postProcessing")}>
      <div className="space-y-2 px-4 py-2">
        <div className="flex items-center justify-between gap-3">
          <div className="min-w-0">
            <p className="m-0 text-sm font-medium text-text">{status.name}</p>
            <p className="m-0 text-sm text-ink-3 tabular-nums">{line}</p>
          </div>
          {!downloading && !asking && (
            <button
              type="button"
              onClick={() => setAsking(true)}
              title={deleteLabel}
              aria-label={deleteLabel}
              className="grid size-[28px] shrink-0 cursor-pointer place-items-center rounded-[7px] text-ink-3 hover:bg-line hover:text-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
            >
              <Trash2 className="size-[15px]" aria-hidden="true" />
            </button>
          )}
        </div>
        {asking && !downloading && (
          <div
            ref={askRef}
            className="flex flex-wrap items-center justify-end gap-2"
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.preventDefault();
                setAsking(false);
              }
            }}
          >
            <span className="me-auto text-sm text-text">
              {inUse
                ? t("settings.storage.localModel.deleteAskInUse", {
                    name: status.name,
                  })
                : t("settings.models.deleteAsk", {
                    name: status.name,
                    size: onDisk,
                  })}
            </span>
            <Button
              variant="secondary"
              size="sm"
              onClick={() => setAsking(false)}
            >
              {t("settings.models.cancel")}
            </Button>
            <Button
              variant="danger"
              size="sm"
              onClick={() => {
                setAsking(false);
                void remove();
              }}
            >
              {t("common.delete")}
            </Button>
          </div>
        )}
      </div>
    </SettingsGroup>
  );
};
