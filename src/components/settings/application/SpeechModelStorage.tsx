import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Lock, Trash2 } from "lucide-react";
import type { ModelInfo } from "@/bindings";
import { Button } from "../../ui/Button";
import { SettingsGroup } from "../../ui/SettingsGroup";
import { useModelSize } from "@/hooks/useModelSize";
import { getTranslatedModelName } from "@/lib/utils/modelTranslation";
import { useModelStore } from "@/stores/modelStore";
import { modelOf } from "@/lib/modelChoice";
import { useModelsLocked } from "@/stores/transcriptionJobsStore";
import { deleteSpeechModel, useDeleteQuestion } from "../models/deleteQuestion";

const FOCUSABLE =
  "button:not([disabled]), select:not([disabled]), input:not([disabled]), [tabindex]:not([tabindex='-1'])";

/** Where the focus goes once `row` is deleted: the next row's delete, else
 * the one before, else the first control of the group above the list's
 * group, else of the one below. */
const focusAfter = (row: HTMLElement): HTMLElement | null => {
  const deleteOf = (el: Element | null) =>
    el?.querySelector<HTMLElement>("[data-delete]:not([disabled])") ?? null;
  const nearby =
    deleteOf(row.nextElementSibling) ?? deleteOf(row.previousElementSibling);
  if (nearby) return nearby;
  const group = row.closest("[data-speech-models]");
  return (
    group?.previousElementSibling?.querySelector<HTMLElement>(FOCUSABLE) ??
    group?.nextElementSibling?.querySelector<HTMLElement>(FOCUSABLE) ??
    null
  );
};

interface RowProps {
  model: ModelInfo;
  /** It downloads: no delete. */
  downloading: boolean;
}

/** One speech model on disk: its name and size as the Models page shows
 * them, and a delete that asks first, with the Models page's question. */
const SpeechModelRow: React.FC<RowProps> = ({ model, downloading }) => {
  const { t } = useTranslation();
  const modelSize = useModelSize();
  const lockedNow = useModelsLocked();
  const inUse = useModelStore((s) => modelOf(s.currentModel) === model.id);
  // While History transcribes, the model in use can't go (as on the Models
  // page, and as the backend's `ensure_unlocked` refuses it).
  const locked = lockedNow && inUse;
  const [asking, setAsking] = useState(false);
  const [deleting, setDeleting] = useState(false);
  // Set when the focus is to go back to this row's delete.
  const [refocus, setRefocus] = useState(false);
  const rowRef = useRef<HTMLDivElement>(null);
  const askRef = useRef<HTMLDivElement>(null);
  const trashRef = useRef<HTMLButtonElement>(null);

  const name = getTranslatedModelName(model, t);
  const size = modelSize(Number(model.size_mb));
  const question = useDeleteQuestion(model.id, name, size, asking);
  const shown = asking && question !== null && !downloading && !locked;

  useEffect(() => {
    if (shown) askRef.current?.querySelector("button")?.focus();
  }, [shown]);

  useEffect(() => {
    if (!refocus || asking || deleting) return;
    setRefocus(false);
    trashRef.current?.focus();
  }, [refocus, asking, deleting]);

  const close = () => {
    setAsking(false);
    setRefocus(true);
  };

  const remove = async () => {
    const next = rowRef.current ? focusAfter(rowRef.current) : null;
    setAsking(false);
    setDeleting(true);
    const deleted = await deleteSpeechModel(t, model.id, name);
    if (deleted && next?.isConnected) {
      next.focus();
      return;
    }
    setDeleting(false);
    if (!deleted) setRefocus(true);
  };

  const deleteLabel = t("settings.models.deleteModel", { name });
  const line = downloading
    ? t("settings.storage.localModel.downloading")
    : locked
      ? t("modelSelector.lockedWhileTranscribing")
      : size;

  return (
    <div
      ref={rowRef}
      data-speech-model={model.id}
      className="space-y-2 px-4 py-2"
    >
      <div className="flex items-center justify-between gap-3">
        <div className="min-w-0">
          <p className="m-0 text-sm font-medium text-text break-words">
            {name}
          </p>
          <p className="m-0 text-sm text-ink-3 tabular-nums">{line}</p>
        </div>
        {locked ? (
          <Lock
            className="size-[15px] shrink-0 text-ink-3 mx-[6px]"
            aria-hidden="true"
          />
        ) : (
          !downloading &&
          !shown && (
            <button
              ref={trashRef}
              type="button"
              data-delete=""
              onClick={() => setAsking(true)}
              disabled={deleting}
              title={deleteLabel}
              aria-label={deleteLabel}
              className="grid size-[28px] shrink-0 cursor-pointer place-items-center rounded-[7px] text-ink-3 hover:bg-line hover:text-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary disabled:cursor-default disabled:opacity-50 disabled:hover:bg-transparent disabled:hover:text-ink-3"
            >
              <Trash2 className="size-[15px]" aria-hidden="true" />
            </button>
          )
        )}
      </div>
      {shown && (
        <div
          ref={askRef}
          className="flex flex-wrap items-center justify-end gap-2"
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              e.preventDefault();
              e.stopPropagation();
              close();
            }
          }}
        >
          <span className="me-auto min-w-0 text-sm text-text break-words">
            {question}
          </span>
          <Button variant="secondary" size="sm" onClick={close}>
            {t("settings.models.cancel")}
          </Button>
          <Button variant="danger" size="sm" onClick={() => void remove()}>
            {t("common.delete")}
          </Button>
        </div>
      )}
    </div>
  );
};

/**
 * DanyWhere: Storage lists every speech model on this computer, from the
 * catalog, put there by the user or no longer offered, as the Models page
 * lists it among "Yours": its name and size (the Models page's, which for
 * a catalog model is the catalog's size), the largest first, and a delete
 * that asks the Models page's question (`deleteQuestion.ts`) and goes the
 * Models page's way (`deleteModel` of the store). A model downloading has
 * no delete; the model in use is locked while History transcribes. A model
 * only on a server isn't listed, and nothing is shown when there is none.
 */
export const SpeechModelStorage: React.FC = () => {
  const { t } = useTranslation();
  const models = useModelStore((s) => s.models);
  const downloadingModels = useModelStore((s) => s.downloadingModels);
  const verifyingModels = useModelStore((s) => s.verifyingModels);

  useEffect(() => {
    void useModelStore.getState().initialize();
  }, []);

  const downloads = (model: ModelInfo) =>
    model.is_downloading ||
    model.id in downloadingModels ||
    model.id in verifyingModels;
  const rows = models
    .filter((model) => model.is_downloaded || downloads(model))
    .sort(
      (a, b) =>
        Number(b.size_mb) - Number(a.size_mb) ||
        getTranslatedModelName(a, t).localeCompare(
          getTranslatedModelName(b, t),
        ),
    );
  if (rows.length === 0) return null;

  return (
    <div data-speech-models="">
      <SettingsGroup title={t("settings.storage.speechModels")}>
        {rows.map((model) => (
          <SpeechModelRow
            key={model.id}
            model={model}
            downloading={downloads(model)}
          />
        ))}
      </SettingsGroup>
    </div>
  );
};
