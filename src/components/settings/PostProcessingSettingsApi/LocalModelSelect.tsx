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
import {
  fitText,
  localModelBlock,
  localModelListed,
  offerLines,
  offeredModel,
} from "@/lib/postProcessSetup/localModelOffer";
import {
  useLocalModelOffer,
  useLocalModelStore,
} from "@/stores/localModelStore";
import { useModelStore } from "@/stores/modelStore";
import { useWatchLocalModel } from "../post-processing/setup/LocalModelState";

const UNAVAILABLE =
  "settings.postProcessing.setup.local.state.short.unavailable";

interface LocalModelSelectProps {
  /** The name of the row it stands in, for a screen reader. */
  ariaLabel: string;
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
 *
 * By computer and language (sidecar qa 2026-12-04_1800, part D): each entry
 * says whether its model fits this computer as Sharplight judged it ("6.5 GB
 * · fits this computer · downloaded"), or is greyed out with the reason
 * ("too little memory on this computer", "too little free space …"); under
 * its own description, lines from the numbers measured in the user's
 * languages (`offerLines`), for the chosen one under the closed menu too.
 *
 * A model the offer doesn't offer (Gemma 4 26B-A4B where Sharplight doesn't
 * say it runs on the graphics: user, 2026-12-16) is left out, unless it is
 * already here, being downloaded or chosen (`localModelListed`): then it
 * stays, greyed out with its reason, as a model that no longer fits does.
 */
export const LocalModelSelect: React.FC<LocalModelSelectProps> = ({
  ariaLabel,
  value,
  onSelect,
  disabled = false,
}) => {
  const { t, i18n } = useTranslation();
  const language = i18n.language;
  useWatchLocalModel(true);
  const offer = useLocalModelOffer(true);
  /** What the model `modelId` is good for (none without a text), then
   * what was measured of it in the user's languages. */
  const detailOf = useCallback(
    (modelId: string): string[] => {
      const key = localModelDescriptionKey(modelId);
      return [
        ...(i18n.exists(key) ? [t(key)] : []),
        ...offerLines(offeredModel(offer, modelId), t, language),
      ];
    },
    [i18n, t, language, offer],
  );
  const models = useLocalModelStore((s) => s.models);
  const running = useLocalModelStore((s) => s.running);
  const errors = useLocalModelStore((s) => s.errors);
  const progress = useModelStore((s) => s.downloadProgress);
  const verifying = useModelStore((s) => s.verifyingModels);

  const chosen = chosenLocalModel(models, value);

  const options = useMemo<DropdownOption[]>(
    () =>
      models
        .filter((model) =>
          localModelListed(
            model,
            offeredModel(offer, model.model_id),
            chosen?.model_id,
          ),
        )
        .map((model) => {
          const offered = offeredModel(offer, model.model_id);
          const block = localModelBlock(model, offered);
          // The memory rule's "too little" gives way where the offer says it
          // fits (Sharplight's word).
          const status =
            block === null && model.unavailable === "too_little_memory"
              ? { ...model, unavailable: null }
              : model;
          const shown = localModelShown(
            status,
            {
              downloading:
                running[model.model_id] === true || model.downloading,
              progress: progress[model.download_id],
              verifying: model.download_id in verifying,
            },
            errors[model.model_id] ?? null,
            { models, running },
          );
          const short = shortStateKey(shown);
          const fit = fitText(offered, block, t);
          const state =
            block === "memory" || block === "graphics" || block === "disk"
              ? null
              : short
                ? t(short.key, {
                    percent: percentLabel(short.percent ?? 0, language),
                  })
                : t(UNAVAILABLE);
          return {
            value: model.model_id,
            label: model.name,
            description: [bytesLabel(model.size_bytes, language), fit, state]
              .filter((part) => part !== null)
              .join(" · "),
            detail: detailOf(model.model_id),
            disabled: block !== null,
          };
        }),
    [
      models,
      chosen,
      offer,
      running,
      errors,
      progress,
      verifying,
      t,
      language,
      detailOf,
    ],
  );

  const chosenDetail = chosen ? detailOf(chosen.model_id) : [];

  return (
    <div className="flex-1 min-w-[380px]">
      <Dropdown
        ariaLabel={ariaLabel}
        options={options}
        selectedValue={chosen?.model_id ?? null}
        onSelect={onSelect}
        disabled={disabled}
        placeholder={t("common.loading")}
        className="w-full"
      />
      {chosenDetail.map((line) => (
        <p key={line} className="mt-1 text-xs text-ink-3">
          {line}
        </p>
      ))}
    </div>
  );
};
