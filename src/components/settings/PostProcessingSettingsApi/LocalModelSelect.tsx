import React, { useCallback, useMemo } from "react";
import { useTranslation } from "react-i18next";
import { Dropdown, type DropdownOption } from "../../ui/Dropdown";
import { bytesLabel, percentLabel } from "@/lib/postProcessSetup/localModel";
import {
  localModelShown,
  shortStateKey,
} from "@/lib/postProcessSetup/localModelState";
import {
  chosenLocalModel,
  localModelDescriptionKey,
} from "@/lib/postProcessSetup/localModels";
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
 *
 * Each entry also says what its model is good for (user, 2026-12-04:
 * "bitte eine Beschreibung für jedes Modell"), and so does a line under the
 * closed menu for the chosen one. A model without a text of its own shows
 * none.
 */
export const LocalModelSelect: React.FC<LocalModelSelectProps> = ({
  value,
  onSelect,
  disabled = false,
}) => {
  const { t, i18n } = useTranslation();
  const language = i18n.language;
  /** What the model `modelId` is good for; none without a text. */
  const describe = useCallback(
    (modelId: string): string | undefined => {
      const key = localModelDescriptionKey(modelId);
      return i18n.exists(key) ? t(key) : undefined;
    },
    [i18n, t],
  );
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
          detail: describe(model.model_id),
          disabled: model.unavailable !== null,
        };
      }),
    [models, running, errors, progress, verifying, t, language, describe],
  );

  const chosen = chosenLocalModel(models, value);
  const chosenDetail = chosen ? describe(chosen.model_id) : undefined;

  return (
    <div className="flex-1 min-w-[380px]">
      <Dropdown
        options={options}
        selectedValue={chosen?.model_id ?? null}
        onSelect={onSelect}
        disabled={disabled}
        placeholder={t("common.loading")}
        className="w-full"
      />
      {chosenDetail && (
        <p className="mt-1 text-xs text-ink-3">{chosenDetail}</p>
      )}
    </div>
  );
};
