import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../../ui/Button";
import {
  bytesLabel,
  freeForDownload,
  hasRoom,
  spaceNeeded,
} from "@/lib/postProcessSetup/localModel";
import {
  useLocalModelDownload,
  useLocalModelStore,
} from "@/stores/localModelStore";
import { usePostProcessSetupStore } from "@/stores/postProcessSetupStore";
import { CardLine, SetupCard } from "./SetupCard";
import { LocalModelDownloading, downloadFailureText } from "./LocalModelState";

const KEY = "settings.postProcessing.setup.local";

/**
 * DanyWhere: the suggestion of DanyWhere's own model on this computer
 * (sidecar qa 2026-11-28_1346), where it can run: its name and size, the
 * free space, that the texts stay here, what it needs; one button
 * downloads and sets it up. While it downloads, the progress and Cancel;
 * an interrupted download goes on or is deleted, a failed one says why.
 */
export const LocalModelCard: React.FC<{
  prominent: boolean;
  inert?: boolean;
}> = ({ prominent, inert = false }) => {
  const { t, i18n } = useTranslation();
  const language = i18n.language;
  const status = useLocalModelStore((s) => s.status);
  const error = useLocalModelStore((s) => s.error);
  const models = useLocalModelStore((s) => s.models);
  const running = useLocalModelStore((s) => s.running);
  const { downloading } = useLocalModelDownload();
  const setUp = usePostProcessSetupStore((s) => s.setUpLocalModel);
  const deletePartial = usePostProcessSetupStore((s) => s.deleteLocalModel);
  const setUpError = usePostProcessSetupStore((s) => s.localSetUpError);
  const [confirming, setConfirming] = useState(false);
  if (!status) return null;

  const size = bytesLabel(status.size_bytes, language);
  // Next to the other local models' running downloads (review of
  // feat/more-local-models, finding 2).
  const freeBytes = freeForDownload(status, models, running);
  const free = freeBytes === null ? null : bytesLabel(freeBytes, language);
  const partial = !status.downloaded && status.partial_bytes > 0;
  const room = status.downloaded || hasRoom(status, models, running);

  const action = (() => {
    if (downloading) {
      return <LocalModelDownloading total={status.size_bytes} inert={inert} />;
    }
    const label = status.downloaded
      ? t(`${KEY}.setUp`)
      : error
        ? t(`${KEY}.tryAgain`)
        : partial
          ? t(`${KEY}.continue`)
          : t(`${KEY}.download`);
    return (
      <div className="flex flex-wrap items-center gap-2">
        <Button
          variant={prominent ? "primary" : "outline"}
          size="md"
          disabled={inert || !room}
          onClick={() => void setUp()}
        >
          {label}
        </Button>
        {partial && (
          <Button
            variant="danger-ghost"
            size="sm"
            disabled={inert}
            onClick={() => {
              if (!confirming) {
                setConfirming(true);
                return;
              }
              setConfirming(false);
              void deletePartial();
            }}
            onBlur={() => setConfirming(false)}
          >
            {confirming
              ? t(`${KEY}.deletePartialConfirm`, {
                  size: bytesLabel(status.partial_bytes, language),
                })
              : t(`${KEY}.deletePartial`)}
          </Button>
        )}
      </div>
    );
  })();

  return (
    <SetupCard title={t(`${KEY}.title`, { name: status.name })}>
      <CardLine>{t(`${KEY}.body`)}</CardLine>
      <CardLine>
        {free === null
          ? t(`${KEY}.sizeOnly`, { size })
          : t(`${KEY}.size`, { size, free })}
      </CardLine>
      <CardLine tone="quiet">
        {t(`${KEY}.strong`)} {t(`${KEY}.firstAnswer`)}
      </CardLine>
      {status.downloaded && !downloading && (
        <CardLine>{t(`${KEY}.alreadyDownloaded`)}</CardLine>
      )}
      {partial && !downloading && (
        <CardLine>
          {t(`${KEY}.partial`, {
            done: bytesLabel(status.partial_bytes, language),
            total: size,
          })}
        </CardLine>
      )}
      {!room && !downloading && (
        <CardLine tone="warning">
          {t(`${KEY}.noRoom`, {
            needed: bytesLabel(spaceNeeded(status), language),
            free: free ?? "",
          })}
        </CardLine>
      )}
      {error && !downloading && (
        <CardLine tone="error">{downloadFailureText(t, error)}</CardLine>
      )}
      {setUpError && (
        <CardLine tone="error">
          {t(`${KEY}.setUpFailed`, { error: setUpError })}
        </CardLine>
      )}
      {action}
    </SetupCard>
  );
};
