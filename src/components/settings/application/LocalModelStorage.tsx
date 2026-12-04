import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Trash2 } from "lucide-react";
import type { LocalModelStatus } from "@/bindings";
import { Button } from "../../ui/Button";
import { SettingsGroup } from "../../ui/SettingsGroup";
import {
  LOCAL_PROVIDER_ID,
  bytesLabel,
} from "@/lib/postProcessSetup/localModel";
import { chosenLocalModel } from "@/lib/postProcessSetup/localModels";
import { useLocalModelStore } from "@/stores/localModelStore";
import { notify } from "@/stores/noticeStore";
import { usePostProcessSetupStore } from "@/stores/postProcessSetupStore";
import { useSettingsStore } from "@/stores/settingsStore";

/** Deletes `model`. The suggested one through the setup, which also forgets
 * its sample and set-up error; another one directly, with the setup's
 * notice on a failure and its status refreshed after. */
const deleteModel = async (model: LocalModelStatus, failedTitle: string) => {
  if (model.suggested) {
    await usePostProcessSetupStore.getState().deleteLocalModel();
    return;
  }
  const removed = await useLocalModelStore.getState().remove(model.model_id);
  if (!removed) {
    notify({
      title: failedTitle,
      detail: useLocalModelStore.getState().errors[model.model_id],
    });
  }
  await usePostProcessSetupStore.getState().refresh();
};

/** One local model on disk: its name, how much is there, and a Delete
 * that asks first (none while it downloads). */
const LocalModelRow: React.FC<{ model: LocalModelStatus; inUse: boolean }> = ({
  model,
  inUse,
}) => {
  const { t, i18n } = useTranslation();
  const running = useLocalModelStore((s) => s.running[model.model_id]);
  const [asking, setAsking] = useState(false);
  const askRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (asking) askRef.current?.querySelector("button")?.focus();
  }, [asking]);

  const downloading = running === true || model.downloading;
  const language = i18n.language;
  const total = bytesLabel(model.size_bytes, language);
  const onDisk = model.downloaded
    ? total
    : bytesLabel(model.partial_bytes, language);
  const line = downloading
    ? t("settings.storage.localModel.downloading")
    : model.downloaded
      ? t("settings.storage.localModel.downloaded", { size: total })
      : t("settings.storage.localModel.partial", {
          done: onDisk,
          total,
        });
  const deleteLabel = t("settings.models.deleteModel", { name: model.name });

  return (
    <div className="space-y-2 px-4 py-2">
      <div className="flex items-center justify-between gap-3">
        <div className="min-w-0">
          <p className="m-0 text-sm font-medium text-text">{model.name}</p>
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
                  name: model.name,
                })
              : t("settings.models.deleteAsk", {
                  name: model.name,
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
              void deleteModel(
                model,
                t("settings.postProcessing.setup.errors.deleteLocalModel"),
              );
            }}
          >
            {t("common.delete")}
          </Button>
        </div>
      )}
    </div>
  );
};

/**
 * DanyWhere: Storage lists the models on this computer for post-processing
 * (ROADMAP "Settings: Storage lists the downloaded models"; sidecar qa
 * 2026-11-28_1346; several since qa 2026-12-04_1255), each one downloaded,
 * partly downloaded or downloading as a row of its own: its name, its size
 * and a Delete that asks first, as a speech model's row on the Models page
 * does. While one downloads it can't be deleted. Deleting the model in use
 * leaves post-processing with "the model isn't downloaded" until it is set
 * up again. Nothing when none is on disk.
 */
export const LocalModelStorage: React.FC = () => {
  const { t } = useTranslation();
  const models = useLocalModelStore((s) => s.models);
  const running = useLocalModelStore((s) => s.running);
  const load = useLocalModelStore((s) => s.load);
  const listen = useLocalModelStore((s) => s.listen);
  // The model post-processing uses now, if it uses one on this computer.
  const providerInUse = useSettingsStore(
    (s) => s.settings?.post_process_provider_id,
  );
  const modelInUse = useSettingsStore(
    (s) => s.settings?.post_process_models?.[LOCAL_PROVIDER_ID],
  );

  useEffect(() => {
    void listen();
    void load();
  }, [listen, load]);

  const onDisk = models.filter(
    (model) =>
      model.downloaded ||
      model.partial_bytes > 0 ||
      model.downloading ||
      running[model.model_id] === true,
  );
  if (onDisk.length === 0) return null;
  const inUse =
    providerInUse === LOCAL_PROVIDER_ID
      ? chosenLocalModel(models, modelInUse)?.model_id
      : undefined;

  return (
    <SettingsGroup title={t("sidebar.postProcessing")}>
      {onDisk.map((model) => (
        <LocalModelRow
          key={model.model_id}
          model={model}
          inUse={model.model_id === inUse}
        />
      ))}
    </SettingsGroup>
  );
};
