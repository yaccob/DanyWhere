import React, { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { Dropdown, type DropdownOption } from "../../ui/Dropdown";
import { bytesLabel, percentLabel } from "@/lib/postProcessSetup/localModel";
import {
  localModelShown,
  shortStateKey,
} from "@/lib/postProcessSetup/localModelState";
import { chosenLocalModel } from "@/lib/postProcessSetup/localModels";
import { useLocalModelStore } from "@/stores/localModelStore";
import { useModelStore } from "@/stores/modelStore";
import { useWatchLocalModel } from "../post-processing/setup/LocalModelState";

const UNAVAILABLE =
  "settings.postProcessing.setup.local.state.short.unavailable";

interface LocalModelSelectProps {
  /** The model stored for the provider `local` here; empty: none. */
  value: string;
  onSelect: (modelId: string) => void;
  disabled?: boolean;
}

/**
 * DanyWhere: the model menu of the provider "DanyWhere (local)" (sidecar qa
 * 2026-12-04_1255): the catalog's models in its order, each by its name
 * with its size and what it is doing in the short form the folded rows use
 * ("6.5 GB · downloaded", "3.0 GB · not downloaded", "… · downloading,
 * 40%"), never by its id. A model that can't run here says so and can't be
 * chosen. With nothing stored the suggested model shows as chosen, as the
 * backend then uses it.
 */
export const LocalModelSelect: React.FC<LocalModelSelectProps> = ({
  value,
  onSelect,
  disabled = false,
}) => {
  const { t, i18n } = useTranslation();
  const language = i18n.language;
  useWatchLocalModel(true);
  const models = useLocalModelStore((s) => s.models);
  const running = useLocalModelStore((s) => s.running);
  const errors = useLocalModelStore((s) => s.errors);
  const progress = useModelStore((s) => s.downloadProgress);
  const verifying = useModelStore((s) => s.verifyingModels);

  const options = useMemo<DropdownOption[]>(
    () =>
      models.map((model) => {
        const shown = localModelShown(
          model,
          {
            downloading: running[model.model_id] === true || model.downloading,
            progress: progress[model.download_id],
            verifying: model.download_id in verifying,
          },
          errors[model.model_id] ?? null,
          { models, running },
        );
        const short = shortStateKey(shown);
        const state = short
          ? t(short.key, {
              percent: percentLabel(short.percent ?? 0, language),
            })
          : t(UNAVAILABLE);
        return {
          value: model.model_id,
          label: model.name,
          description: `${bytesLabel(model.size_bytes, language)} · ${state}`,
          disabled: model.unavailable !== null,
        };
      }),
    [models, running, errors, progress, verifying, t, language],
  );

  return (
    <Dropdown
      options={options}
      selectedValue={chosenLocalModel(models, value)?.model_id ?? null}
      onSelect={onSelect}
      disabled={disabled}
      placeholder={t("common.loading")}
      className="flex-1 min-w-[380px]"
    />
  );
};
