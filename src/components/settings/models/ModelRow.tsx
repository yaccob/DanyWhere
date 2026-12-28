import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Download, Loader2, Lock, Trash2, X } from "lucide-react";
import { DownloadMark } from "@/components/shared/DownloadMark";
import { Radio } from "@/components/ui/Radio";
import { Button } from "@/components/ui/Button";
import { ModelTableRow } from "@/components/shared/modelTable/ModelTableRow";
import { useModelTable } from "@/components/shared/modelTable/context";
import { useModelSize } from "@/hooks/useModelSize";
import { useModelStore } from "@/stores/modelStore";
import { useModelsLocked } from "@/stores/transcriptionJobsStore";
import {
  cancelDownload,
  chooseModel,
  pickModel,
  useIsTarget,
  useOnServer,
  usePlace,
  useIsChosen,
  useChosenModel,
  type Entry,
} from "./modelEntries";
import { downloadStateOf } from "@/lib/models/downloadState";
import { useModelPlaces, useWorksNow } from "./modelPlaces";
import { MODEL_NOTE_TEXT } from "./modelNote";
import { chosenHere, forHere, modelOf, staysHere } from "@/lib/modelChoice";
import { useSettingsScope } from "../profiles/scope/SettingsScope";
import { deleteSpeechModel, useDeleteQuestion } from "./deleteQuestion";

/** A Models page row: the shared table row plus use, stop and delete.
 * DanyWhere: `here` is the line of this computer, else the one of the
 * server; a model both have has a line in each (680 a). */
export const ModelRow: React.FC<{ entry: Entry; here: boolean }> = ({
  entry,
  here,
}) => {
  const { t } = useTranslation();
  const modelSize = useModelSize();
  const place = usePlace(entry.id, here);
  // DanyWhere: choosing writes into the page's scope.
  const scope = useSettingsScope();
  const target = useIsTarget(entry.id);
  const locked = useModelsLocked();
  const percent = useModelStore(
    (s) => s.downloadProgress[entry.id]?.percentage ?? 0,
  );
  const noted = useModelStore((s) => s.notes[entry.id]);
  // Its files are here, whatever its place says.
  const filesHere = useModelStore(
    (s) => downloadStateOf(s, entry.id).state === "ready",
  );
  const isChosen = useIsChosen(entry.id, here);
  const choice = useChosenModel();
  // DanyWhere: whether it stands with the server, and whether a dictation
  // with the chosen model works now (proposal A).
  const offered = useOnServer(entry.id);
  const onServerGroup = offered && !here;
  const places = useModelPlaces((s) => s.places);
  const runsHere = useModelPlaces((s) => s.runsHere);
  const works = useWorksNow();
  // DanyWhere: a model of the server's group lacks one of the person's
  // languages; the group says so on its line, as the models to download
  // say it with their group's name, before the click. A model chosen here
  // stays chosen whatever it lacks (`server_model_choice`).
  const { grading } = useModelTable();
  const lacksLanguage = grading.missing(entry.model).length > 0;
  const [asking, setAsking] = useState(false);
  // Pressed while locked: this row says why nothing happened.
  const [told, setTold] = useState(false);
  const askRef = useRef<HTMLSpanElement>(null);
  const trashRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!locked) setTold(false);
  }, [locked]);

  const onDisk =
    (filesHere && (here || !runsHere)) ||
    place === "active" ||
    place === "ready" ||
    place === "loading" ||
    place === "stranded";
  const on = place === "active";
  // DanyWhere: the chosen one, whether it works now or not, also while
  // its files come down through its own download sign.
  const chosen =
    on ||
    place === "server" ||
    place === "missing" ||
    (isChosen && (place === "downloading" || place === "checking"));
  // On a computer that runs no speech models, a model here is no choice.
  const choosable = place !== "stranded";
  // While History transcribes, the model in use can't change or go away.
  const holds = modelOf(choice) === entry.id;
  const deletable = onDisk && !(locked && holds);
  const inert = locked && (place === "ready" || place === "server_offered");
  const size = modelSize(entry.sizeMb);
  // DanyWhere: who dictates with it, asked when the question opens; the
  // question shows once the answer is there.
  const question = useDeleteQuestion(entry.id, entry.name, size, asking);
  const shown = asking && question !== null;

  useEffect(() => {
    if (shown) askRef.current?.querySelector("button")?.focus();
  }, [shown]);

  const download =
    place === "downloading" || place === "checking"
      ? { state: place, percent }
      : null;

  const mark = (() => {
    switch (place) {
      case "active":
      case "server":
      case "missing":
        return <Radio checked />;
      case "ready":
      case "server_offered":
        return <Radio checked={false} />;
      case "loading":
        return (
          <Loader2
            className="size-[18px] animate-spin text-ink-3"
            aria-hidden="true"
          />
        );
      case "remote":
        return <DownloadMark />;
      default:
        return null;
    }
  })();

  // DanyWhere: "In use", or "Chosen" where nothing transcribes with it now
  // (the card's word); that a model of the server is here too; why its
  // dictations take longer than usual or don't work.
  const said = [
    chosen && places
      ? t(works ? "settings.models.inUseWord" : "settings.models.chosenWord")
      : undefined,
    onServerGroup && lacksLanguage
      ? t("modelTable.missingLanguage")
      : undefined,
    // Only where this computer would take over; one that runs no speech
    // models never does.
    onServerGroup && filesHere && runsHere
      ? t("settings.models.alsoHere")
      : undefined,
    // The same model has a line with the server: what sets this one apart.
    here && offered && filesHere ? t("settings.models.staysHere") : undefined,
    onDisk && noted ? t(MODEL_NOTE_TEXT[noted]) : undefined,
  ].filter((text): text is string => !!text);
  const note = said.length ? said.join(" · ") : undefined;

  // Page-only states; the table handles downloads, custom and old models.
  const state = shown ? (
    <span className="text-text">{question}</span>
  ) : (locked && on) || (told && inert) ? (
    t("modelSelector.lockedWhileTranscribing")
  ) : place === "loading" ? (
    t("settings.models.loading")
  ) : place === "downloading" && target && !locked ? (
    <span className="tabular-nums">
      {t("settings.models.downloadingThenUse", {
        percent: Math.round(percent),
        total: size,
      })}
    </span>
  ) : undefined;

  // DanyWhere: the chosen model's progress beside its word ("In use" or
  // "Chosen"), so neither hides the other.
  const progress =
    download && note
      ? download.state === "checking"
        ? t("onboarding.download.checking")
        : t("modelTable.downloadingLine", {
            percent: Math.round(percent),
            total: size,
          })
      : undefined;
  const line =
    state ??
    (progress ? (
      <span className="tabular-nums">{`${progress} · ${note}`}</span>
    ) : download ? undefined : (
      note
    ));

  // Pressing a download makes it the one to switch to when it's done.
  // DanyWhere: a model of the server is chosen without a download; one
  // that can't be chosen does nothing, nor does the chosen one whose files
  // come down: it is chosen already.
  const act = () => {
    if (
      asking ||
      // One in use whose choice names no place yet can still be chosen for
      // this computer.
      (on && (staysHere(choice) || entry.kind === "custom")) ||
      place === "server" ||
      place === "loading" ||
      !choosable ||
      (isChosen && download)
    )
      return;
    if (inert) {
      setTold(true);
      return;
    }
    // A model of the server is chosen at once, also while its files come
    // down to this computer: the server takes it now.
    if (
      place === "server_offered" ||
      (onServerGroup &&
        !isChosen &&
        (place === "downloading" || place === "checking"))
    ) {
      chooseModel(entry.id, scope);
      return;
    }
    // A file of the person's own is no model a server knows: it needs no
    // place.
    pickModel(
      entry.id,
      forHere({ id: entry.id, is_custom: entry.kind === "custom" }),
      scope,
    );
  };

  const slotClass =
    "grid size-[24px] cursor-pointer place-items-center rounded-[7px] text-ink-3 hover:bg-line hover:text-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary";
  const slot = (() => {
    if (download) {
      const label = t("settings.models.cancelDownload", { name: entry.name });
      return (
        <button
          type="button"
          onClick={(e) => {
            e.stopPropagation();
            cancelDownload(entry.id);
          }}
          title={label}
          aria-label={label}
          className={slotClass}
        >
          <X className="size-[14px]" aria-hidden="true" />
        </button>
      );
    }
    if (deletable) {
      const label = t("settings.models.deleteModel", { name: entry.name });
      return (
        <button
          type="button"
          ref={trashRef}
          onClick={(e) => {
            e.stopPropagation();
            setAsking(true);
          }}
          title={label}
          aria-label={label}
          className={`${slotClass} opacity-40 transition-opacity group-hover:opacity-100 focus-visible:opacity-100`}
        >
          <Trash2 className="size-[14px]" aria-hidden="true" />
        </button>
      );
    }
    // Where the trash was: the reason it's gone.
    if (locked && holds && onDisk)
      return <Lock className="size-[13px] text-ink-3" aria-hidden="true" />;
    // DanyWhere: a model of the server also onto this computer, for when
    // the server doesn't answer; the choice stays as it is.
    if (
      (place === "server" || place === "server_offered") &&
      runsHere &&
      !filesHere &&
      entry.kind !== "custom"
    ) {
      const label = t("settings.models.downloadAlso", { name: entry.name });
      return (
        <button
          type="button"
          onClick={(e) => {
            e.stopPropagation();
            void useModelStore.getState().downloadModel(entry.id);
          }}
          title={label}
          aria-label={label}
          className={slotClass}
        >
          <Download className="size-[14px]" aria-hidden="true" />
        </button>
      );
    }
    return <span />;
  })();

  const ask = shown && (
    <span
      ref={askRef}
      className="col-span-2 flex items-center justify-end gap-[6px]"
    >
      <Button
        variant="secondary"
        size="sm"
        onClick={(e) => {
          e.stopPropagation();
          setAsking(false);
        }}
      >
        {t("settings.models.cancel")}
      </Button>
      <Button
        variant="danger"
        size="sm"
        onClick={(e) => {
          e.stopPropagation();
          setAsking(false);
          void deleteSpeechModel(t, entry.id, entry.name);
        }}
      >
        {t("common.delete")}
      </Button>
    </span>
  );

  return (
    <ModelTableRow
      entry={entry}
      rowId={here && offered ? chosenHere(entry.id) : undefined}
      selected={chosen}
      mark={mark}
      download={download}
      line={line}
      wrapLine={state === undefined && note !== undefined && !download}
      choosable={choosable}
      slot={slot}
      tail={ask || undefined}
      inert={inert}
      onDisk={onDisk}
      onActivate={act}
      onKeyDown={(e) => {
        // Escape closes the delete question from its buttons too.
        if (e.key === "Escape" && asking) {
          e.preventDefault();
          e.stopPropagation();
          setAsking(false);
          // A line that can't be chosen takes no focus: its delete does.
          if (choosable) (e.currentTarget as HTMLElement).focus();
          else requestAnimationFrame(() => trashRef.current?.focus());
          return;
        }
        if (e.target !== e.currentTarget) return;
        if ((e.key === "Delete" || e.key === "Backspace") && deletable) {
          e.preventDefault();
          setAsking(true);
        }
      }}
      hint={
        place === "remote" || place === "missing"
          ? t("settings.models.download")
          : undefined
      }
    />
  );
};
