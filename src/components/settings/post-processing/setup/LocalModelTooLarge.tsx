import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../../ui/Button";
import type { LocalModelStatus } from "@/bindings";
import type { TooLarge } from "@/lib/postProcessSetup/localModelOffer";
import { bytesLabel } from "@/lib/postProcessSetup/localModel";
import { CardLine } from "./SetupCard";

const KEY = "settings.postProcessing.setup.local.tooLarge";

/** A size beside another one, with one decimal: the need rounded up and what
 * there is down, so that a need just above it never reads as the same
 * number. */
const exactSize = (
  bytes: number,
  language: string,
  round: (tenths: number) => number,
): string =>
  new Intl.NumberFormat(language, {
    style: "unit",
    unit: "gigabyte",
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  }).format(round((bytes / 1024 ** 3) * 10) / 10);

/**
 * DanyWhere: what a model too large for this computer says where it would
 * be downloaded: what it needs and what there is, the largest model that
 * fits, and the download only behind a second, named button (memory may be
 * added, and the measurement may be wrong). A model already here stays on
 * the disk; nothing is deleted by itself.
 */
export const LocalModelTooLarge: React.FC<{
  status: LocalModelStatus;
  tooLarge: TooLarge;
  inert: boolean;
  /** How to download it anyway; none when it is here or under way, or where
   * DanyWhere wouldn't start it. */
  download: { room: boolean; start: () => void } | null;
  onUse: (modelId: string) => void;
}> = ({ status, tooLarge, inert, download, onUse }) => {
  const { t, i18n } = useTranslation();
  const language = i18n.language;
  const [confirming, setConfirming] = useState(false);
  const { shortage, alternative, noneFits, usable } = tooLarge;
  const name = status.name;
  const why = (() => {
    if (!shortage) return t(`${KEY}.plain`, { name });
    const need = exactSize(shortage.need_bytes, language, Math.ceil);
    if (shortage.have_bytes === null) {
      return t(`${KEY}.graphicsUnknown`, { name, need });
    }
    const have = exactSize(shortage.have_bytes, language, Math.floor);
    return t(shortage.graphics ? `${KEY}.graphics` : `${KEY}.memory`, {
      name,
      need,
      have,
    });
  })();
  return (
    <div className="space-y-2">
      <CardLine tone="warning">{why}</CardLine>
      {status.downloaded && (
        <CardLine>{t(usable ? `${KEY}.stays` : `${KEY}.unusable`)}</CardLine>
      )}
      {noneFits && <CardLine>{t(`${KEY}.noneFits`)}</CardLine>}
      <div className="flex flex-wrap items-center gap-2">
        {alternative && (
          <Button
            variant="secondary"
            size="sm"
            disabled={inert}
            onClick={() => onUse(alternative.model_id)}
          >
            {t(`${KEY}.useInstead`, { name: alternative.name })}
          </Button>
        )}
        {download && (
          <Button
            variant="ghost"
            size="sm"
            disabled={inert || !download.room}
            onClick={(event) => {
              // A double click's second click is no second step.
              if (event.detail > 1) return;
              if (!confirming) {
                setConfirming(true);
                return;
              }
              setConfirming(false);
              download.start();
            }}
            onBlur={() => setConfirming(false)}
          >
            {confirming
              ? t(`${KEY}.downloadConfirm`, {
                  size: bytesLabel(
                    status.size_bytes - status.partial_bytes,
                    language,
                  ),
                })
              : t(`${KEY}.downloadAnyway`)}
          </Button>
        )}
      </div>
    </div>
  );
};
