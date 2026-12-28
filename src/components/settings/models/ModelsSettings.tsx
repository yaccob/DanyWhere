import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { RefreshCw } from "lucide-react";
import { Tooltip } from "@/components/ui/Tooltip";
import { useModelStore } from "@/stores/modelStore";
import {
  ModelTable,
  Note,
  useModelFilters,
  type TableSection,
} from "@/components/shared/modelTable/ModelTable";
import RetiredModelsNotice from "./RetiredModelsNotice";
import DroppedModelsNotice from "./DroppedModelsNotice";
import { ModelRow } from "./ModelRow";
import { Legend } from "./Legend";
import { LivePreviewOverlayNotice } from "./LivePreviewOverlayNotice";
import { useChosenModel, useModelEntries } from "./modelEntries";
import { InUseCard } from "./InUseCard";
import { modelOf } from "@/lib/modelChoice";
import { useFollowModelPlaces, useModelPlaces } from "./modelPlaces";
import { reasonLabel } from "@/lib/serverNeeded";
import { useSpeechHere } from "@/hooks/useSpeechHere";
import { useRightPackage } from "@/hooks/useRightPackage";
import { WrongPackageNotice } from "@/components/shared/WrongPackageNotice";
import { noSpeechReasonKey } from "@/components/onboarding/serverWay";
// DanyWhere (strand E2): the chosen model's chain, or the profiles that
// deviate from it.
import { ScopedSetting } from "../profiles/scope/ScopedSetting";
import { ManualHelpButton } from "../../ui/ManualHelpButton";
import { MANUAL_PAGES } from "@/lib/manual";

/** Past this many models on disk, the rest fold under "Show N more". */
const YOURS_LIMIT = 5;

/** Look for model files added outside Handy: quiet, beside its section's name. */
const Rescan: React.FC = () => {
  const { t } = useTranslation();
  const rescanning = useModelStore((s) => s.isRescanning);
  return (
    <Tooltip text={t("settings.models.rescan.tooltip")}>
      <button
        type="button"
        onClick={() => useModelStore.getState().rescanLocalModels()}
        disabled={rescanning}
        aria-label={t("settings.models.rescan.tooltip")}
        className="ms-[6px] grid size-[22px] cursor-pointer place-items-center rounded-full text-ink-3 hover:bg-wash hover:text-text disabled:cursor-default focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
      >
        <RefreshCw
          className={`size-[12px] ${rescanning ? "animate-spin" : ""}`}
          aria-hidden="true"
        />
      </button>
    </Tooltip>
  );
};

interface ModelsSettingsProps {
  /** Where the languages are changed (General). */
  onChangeLanguages?: () => void;
}

/** The Models page: onboarding's model table, filling the window.
 * DanyWhere (the user's choice of 2026-12-16, proposal A): a card says
 * which model works now and where, and the list is ordered by the place a
 * model runs: on the server in use, on this computer, or only after a
 * download. A model both have stands in both groups, and exactly one of the
 * lines is chosen (680 a). No button leads to the server's settings; the footer's line
 * does, as everywhere. */
export const ModelsSettings: React.FC<ModelsSettingsProps> = ({
  onChangeLanguages,
}) => {
  const { t } = useTranslation();
  const loading = useModelStore((s) => s.loading);
  // DanyWhere (172 a): where no speech model runs, nothing is offered to
  // download; the models already here stay listed.
  const noSpeechReason = noSpeechReasonKey(useSpeechHere());
  // DanyWhere: the package for another processor says so in place of
  // "this computer can't" (`package_fit`).
  const rightPackage = useRightPackage();
  const { facts, lists } = useModelEntries();
  // DanyWhere: where the page's models run, followed while it shows.
  const chosen = useChosenModel();
  useFollowModelPlaces(!noSpeechReason, chosen);
  const places = useModelPlaces((s) => s.places);
  // The model the card's line is about: the one chosen when it was asked,
  // so its name, line and reason change together.
  const placesChosen = useModelPlaces((s) => s.chosen);
  const infos = useModelStore((s) => s.models);
  const { filters, setFilters, searching, matches } = useModelFilters();
  const [more, setMore] = useState(false);
  // DanyWhere: a note also follows settings of other pages, such as
  // "Hardware Acceleration".
  const loadNotes = useModelStore((s) => s.loadNotes);
  useEffect(() => void loadNotes(), [loadNotes]);

  if (loading) {
    return (
      <div className="max-w-3xl w-full mx-auto">
        <div className="flex items-center justify-center py-16">
          <div className="w-8 h-8 border-2 border-logo-primary border-t-transparent rounded-full animate-spin" />
        </div>
      </div>
    );
  }

  const keep = (xs: typeof lists.yours) => xs.filter(matches);
  const moreButton = !searching && lists.yours.length > YOURS_LIMIT && (
    <button
      type="button"
      onClick={() => setMore((m) => !m)}
      className="ms-[40px] mt-[2px] flex h-[28px] cursor-pointer items-center gap-[8px] rounded-[7px] px-[2px] text-small font-medium text-ink-2 hover:text-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
    >
      {more
        ? t("settings.models.showFewer")
        : t("settings.models.showMore", {
            count: lists.yours.length - YOURS_LIMIT,
          })}
      <span
        aria-hidden="true"
        className={`inline-block size-[6px] shrink-0 border-e-[1.5px] border-b-[1.5px] border-current ${more ? "mt-[3px] -rotate-[135deg]" : "-mt-[3px] rotate-45"}`}
      />
    </button>
  );

  // DanyWhere: the server's group, headed by its name; below the heading,
  // that nothing is downloaded, or why nobody knows what it offers.
  const server = places?.server ?? null;
  const serverName = server
    ? server.own_service
      ? t("settings.models.sections.onDanywhereServer")
      : t("settings.models.sections.onServer", { name: server.name })
    : "";
  const serverNote = !server
    ? undefined
    : server.models
      ? t("settings.models.noDownloadNeeded")
      : server.down
        ? t(
            // Only where waiting helps does the list come back by itself.
            server.down === "unreachable" || server.down === "busy"
              ? "settings.models.serverModelsUnknown"
              : "settings.models.serverDown",
            { reason: reasonLabel(t, server.down) },
          )
        : undefined;
  const serverSection = (rows: typeof lists.yours): TableSection[] =>
    lists.server
      ? [
          {
            key: "server",
            label: serverName,
            name: serverName,
            rows,
            note: serverNote,
          },
        ]
      : [];
  // On a computer that runs no speech models, the models here only wait to
  // be deleted.
  const yoursName = noSpeechReason
    ? t("settings.models.sections.yoursStranded")
    : t("settings.models.sections.yours");
  const fitsName = t("settings.models.sections.fits");
  const partialName = t("modelTable.missingLanguage");
  const untestedName = t("settings.models.sections.untested");

  const offered: TableSection[] = searching
    ? [
        ...serverSection(keep(lists.server ?? [])),
        {
          key: "yours",
          label: yoursName,
          name: yoursName,
          rows: keep(lists.yours),
        },
        {
          key: "fits",
          label: fitsName,
          name: fitsName,
          rows: keep(lists.fits),
        },
        {
          key: "partial",
          label: partialName,
          name: partialName,
          rows: keep(lists.partial),
        },
        {
          key: "untested",
          label: untestedName,
          name: untestedName,
          rows: filters.query.trim() ? keep(lists.untested) : [],
          note: t("settings.models.untestedNote"),
        },
      ]
    : [
        ...serverSection(lists.server ?? []),
        {
          key: "yours",
          label: yoursName,
          tools: noSpeechReason ? undefined : <Rescan />,
          name: yoursName,
          note: noSpeechReason
            ? t("settings.models.serverOnlyHere")
            : undefined,
          rows: more ? lists.yours : lists.yours.slice(0, YOURS_LIMIT),
          after: lists.yours.length ? (
            moreButton
          ) : (
            <Note>
              {t(
                // With a server, nothing needs a download.
                server
                  ? "settings.models.emptyYoursWithServer"
                  : "settings.models.emptyYours",
              )}
            </Note>
          ),
        },
        {
          key: "fits",
          label: fitsName,
          name: fitsName,
          note: t("settings.models.runsAfterDownload"),
          rows: lists.fits,
        },
        {
          key: "partial",
          label: partialName,
          name: partialName,
          rows: lists.partial,
        },
      ];

  const sections = noSpeechReason
    ? offered.filter((s) => s.key === "server" || s.key === "yours")
    : offered;

  // The card's model: its shown name, or its id where the list doesn't
  // hold it.
  const placesModel = modelOf(placesChosen);
  const chosenInfo = infos.find((m) => m.id === placesModel);
  const chosenName = placesModel
    ? ((lists.server ?? [])
        .concat(lists.yours, lists.fits, lists.partial, lists.untested)
        .find((e) => e.id === placesModel)?.name ??
      chosenInfo?.name ??
      placesModel)
    : null;
  // Shown at rest: the server's group with lines or a note, "On this
  // computer" (its empty note) except where nothing runs here, the rest
  // with lines; a search hides empty groups.
  const shownSections = sections.filter((s) =>
    searching
      ? s.rows.length > 0
      : s.rows.length > 0 ||
        (s.key === "server" && !!s.note) ||
        (s.key === "yours" && !noSpeechReason),
  );

  return (
    <div className="mx-auto flex min-h-0 w-full max-w-3xl flex-1 flex-col">
      {/* The title, and across from it where to change the languages the
          grades are for. */}
      <div
        data-setting-group={t("settings.models.title")}
        className="mb-[16px] flex flex-none items-center justify-between gap-[12px] px-[12px]"
      >
        <div className="min-w-0">
          <div className="flex items-center gap-1">
            <h1 className="text-xl font-semibold">
              {t("settings.models.title")}
            </h1>
            {/* DanyWhere: the manual's chapter on speech models (and word
                lists, after them). */}
            <ManualHelpButton
              page={MANUAL_PAGES.speechModels}
              chapter={t("manual.chapters.speechModels")}
            />
          </div>
          {/* DanyWhere: the speech model is a profile value (P11). */}
          <div className="-mx-4 mt-[2px]">
            <ScopedSetting field="selected_model">{null}</ScopedSetting>
          </div>
        </div>
        {onChangeLanguages && (
          <button
            type="button"
            onClick={onChangeLanguages}
            className="shrink-0 cursor-pointer text-sm text-text underline decoration-line-strong underline-offset-[3px] hover:decoration-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
          >
            {t("settings.models.changeLanguages")}
          </button>
        )}
      </div>
      {rightPackage && (
        <div className="mx-[12px] mb-[16px] flex-none">
          <WrongPackageNotice right={rightPackage} />
        </div>
      )}
      {/* DanyWhere: which model works now, and where. */}
      {places && (
        <div className="mx-[12px] mb-[16px] flex-none empty:hidden">
          <InUseCard
            places={places}
            model={chosenName}
            reason={noSpeechReason && !rightPackage ? t(noSpeechReason) : null}
          />
        </div>
      )}
      <div className="mx-[12px] mb-[16px] flex-none empty:hidden">
        <RetiredModelsNotice />
      </div>
      {/* DanyWhere: files of models it no longer runs (the user's 173 a). */}
      <div className="mx-[12px] mb-[16px] flex-none empty:hidden">
        <DroppedModelsNotice />
      </div>
      {/* DanyWhere, Linux: the chosen model previews, but no overlay shows it. */}
      <div className="mx-[12px] mb-[16px] flex-none empty:hidden">
        <LivePreviewOverlayNotice />
      </div>
      <ModelTable
        grading={facts}
        filters={filters}
        setFilters={setFilters}
        sections={shownSections}
        renderRow={(e, section) => (
          <ModelRow key={e.id} entry={e} here={section !== "server"} />
        )}
        actionsHead={<Legend tier={facts.tier} />}
        footer={
          !searching &&
          !noSpeechReason &&
          lists.untested.length > 0 && (
            <Note>
              {t("settings.models.untestedHidden", {
                count: lists.untested.length,
              })}
            </Note>
          )
        }
        thinEdge
      />
    </div>
  );
};
