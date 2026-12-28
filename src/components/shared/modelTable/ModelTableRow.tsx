import React from "react";
import { useTranslation } from "react-i18next";
import { Tooltip } from "@/components/ui/Tooltip";
import { DownloadRing } from "@/components/shared/DownloadRing";
import { Tag } from "@/components/shared/Tag";
import { useModelSize } from "@/hooks/useModelSize";
import { useSettingsStore } from "@/stores/settingsStore";
import type { PickRole } from "@/lib/models/catalog";
import {
  CAPABILITIES,
  CAPABILITY_KEYS,
  capabilityLine,
  type Capability,
} from "./capabilities";
import { Values, rowGrid, type VtName } from "./columns";
import { useModelTable, type TableModel } from "./context";

export const ROLE_KEYS: Record<PickRole, string> = {
  pick: "recommended",
  faster: "faster",
  accurate: "accurate",
};

export interface RowDownload {
  state: "downloading" | "checking";
  /** 0–100. */
  percent: number;
}

interface ModelTableRowProps {
  entry: TableModel;
  /** Names the row in the table, the model's id without: a model with a row
   * in two sections needs one for each. */
  rowId?: string;
  /** In use (Models page) or picked to download (onboarding). */
  selected: boolean;
  /** First-column mark; replaced by a ring while downloading. */
  mark: React.ReactNode;
  /** Download progress, shown as a ring and on the second line. */
  download?: RowDownload | null;
  /** Second line; takes precedence over download progress and description. */
  line?: React.ReactNode;
  /** The second line takes as many lines as its text needs, instead of
   * ending in an ellipsis. */
  wrapLine?: boolean;
  /** Delete/stop button (Models page). */
  slot?: React.ReactNode;
  /** Replaces the columns and slot (the delete confirmation). */
  tail?: React.ReactNode;
  onActivate: () => void;
  /** Runs first; preventDefault() keeps Enter and Space from activating. */
  onKeyDown?: (e: React.KeyboardEvent<HTMLDivElement>) => void;
  hint?: string;
  /** Can't be picked right now: no hover, a faded mark. Still clickable. */
  inert?: boolean;
  /** Downloaded: never faded for missing your languages. */
  onDisk?: boolean;
  /** View-transition names for onboarding's animations. */
  vt?: VtName;
  /** DanyWhere: it can be chosen; one that can't (a model on a computer
   * that runs none) is no radio button, only a line with its delete. */
  choosable?: boolean;
}

/** One model row, shared by onboarding and the Models page. */
export const ModelTableRow: React.FC<ModelTableRowProps> = ({
  entry,
  rowId = entry.id,
  selected,
  mark,
  download,
  line,
  wrapLine = false,
  slot,
  tail,
  onActivate,
  onKeyDown,
  hint,
  inert = false,
  onDisk = false,
  vt,
  choosable = true,
}) => {
  const { t } = useTranslation();
  const modelSize = useModelSize();
  const { grading, actions, highlighted, previewLacksOverlay } =
    useModelTable();
  const debug = useSettingsStore((s) => s.settings?.debug_mode ?? false);
  const role = grading.roleOf(entry.model);
  const dim = grading.missing(entry.model).length > 0 && !tail && !onDisk;
  const capabilities = CAPABILITY_KEYS.filter(
    (c) => entry[CAPABILITIES[c].flag],
  );

  const capability = (key: Capability) => {
    const { Icon } = CAPABILITIES[key];
    return (
      <Tooltip
        key={key}
        title={t(`modelTable.tags.${key}`)}
        text={capabilityLine(key, t, previewLacksOverlay)}
      >
        <span className="grid size-[18px] place-items-center hover:text-text">
          <Icon
            role="img"
            aria-label={t(`modelTable.tags.${key}`)}
            className="size-[13px]"
          />
        </span>
      </Tooltip>
    );
  };

  const shownMark = download ? (
    <DownloadRing
      checking={download.state === "checking"}
      percent={download.percent}
      size={18}
    />
  ) : (
    mark
  );

  const shownLine =
    line ??
    (download ? (
      download.state === "checking" ? (
        t("onboarding.download.checking")
      ) : (
        <span className="tabular-nums">
          {t("modelTable.downloadingLine", {
            percent: Math.round(download.percent),
            total: modelSize(entry.sizeMb),
          })}
        </span>
      )
    ) : entry.kind === "custom" ? (
      t("modelTable.customLine")
    ) : (
      entry.description
    ));

  return (
    <div
      role={choosable ? "radio" : undefined}
      aria-checked={choosable ? selected : undefined}
      aria-disabled={(choosable && inert) || undefined}
      tabIndex={choosable ? 0 : undefined}
      data-row={rowId}
      {...vt?.()}
      data-vt-row={vt ? "" : undefined}
      onClick={onActivate}
      onKeyDown={(e) => {
        onKeyDown?.(e);
        if (e.defaultPrevented || e.target !== e.currentTarget) return;
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          onActivate();
        }
      }}
      title={hint}
      className={`group relative ${rowGrid(actions)} min-h-[50px] w-full min-w-0 flex-none rounded-control px-[14px] py-[9px] text-start text-small leading-[1.5] text-text focus:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary ${vt ? "[view-transition-class:mf-row_mf-box]" : ""} ${
        tail
          ? "bg-wash"
          : selected
            ? // A quiet grey fill, a step past hover's wash.
              "cursor-default bg-line"
            : `${inert || !choosable ? "cursor-default" : "cursor-pointer hover:bg-wash"} ${highlighted === rowId ? "bg-wash" : ""}`
      }`}
    >
      <span
        {...vt?.("m")}
        className={`grid place-items-center ${inert ? "opacity-40" : ""}`}
      >
        {shownMark}
      </span>
      <span className="flex min-w-0 flex-col items-start">
        <span className="flex min-w-0 max-w-full items-center gap-[6px]">
          <b
            {...vt?.("n")}
            title={entry.name}
            className={`min-w-0 overflow-hidden text-ellipsis whitespace-nowrap font-[650] ${dim ? "opacity-60" : ""}`}
          >
            {entry.name}
          </b>
          {/* The delete question needs the room. */}
          {role && !tail && (
            <Tag {...vt?.("r")}>{t(`modelTable.roles.${ROLE_KEYS[role]}`)}</Tag>
          )}
          {entry.kind === "custom" && <Tag>{t("modelSelector.custom")}</Tag>}
          {capabilities.length > 0 && (
            <span className="inline-flex shrink-0 items-center text-ink-3">
              {capabilities.map(capability)}
            </span>
          )}
          {debug && entry.quant && (
            <span className="shrink-0 text-tag font-semibold text-ink-3">
              {entry.quant}
            </span>
          )}
        </span>
        <span
          {...vt?.("d")}
          title={
            typeof shownLine === "string" && !wrapLine ? shownLine : undefined
          }
          className={`max-w-full ${wrapLine ? "" : "overflow-hidden text-ellipsis whitespace-nowrap"} text-ink-3 ${dim ? "opacity-60" : ""}`}
        >
          {shownLine}
        </span>
      </span>
      {tail ?? (
        <Values
          grading={grading}
          model={entry.model}
          streaming={entry.streaming}
          sizeMb={entry.sizeMb}
          vt={vt}
        />
      )}
      {actions && !tail && (
        <span className="grid place-items-center">{slot}</span>
      )}
    </div>
  );
};
