import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type WorkerRow } from "@/bindings";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { useSettings } from "../../hooks/useSettings";

interface SpeechWorkerInRustProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

const TEXTS = "settings.advanced.speechWorker";

/** What the backend says the row says, as the text key of its line. */
const LINE_TEXT: Partial<Record<WorkerRow, string>> = {
  not_this_computer: `${TEXTS}.notThisComputer`,
  not_in_this_build: `${TEXTS}.notInThisBuild`,
  worker: `${TEXTS}.worker`,
  worker_at_next_start: `${TEXTS}.workerAtNextStart`,
  helper_at_next_start: `${TEXTS}.helperAtNextStart`,
};

/** The answers with which nothing ever changes: the switch can't go on. */
const NOT_HERE: WorkerRow[] = ["not_this_computer", "not_in_this_build"];

/** DanyWhere: the switch `speech_worker_in_rust`, the application's, among
 * the experimental settings of the Debug page. With it a worker written in
 * Rust holds the speech models Sharplight runs, instead of the helper
 * (`danywhere_core::speech_program`). The program is chosen once, when the
 * app starts, so the switch changes nothing before a restart; the row
 * therefore says what holds: which program runs, which one comes at the
 * next start, or why there is no worker. The backend decides which of these
 * it is (`get_speech_worker_row`); the row asks when it opens and whenever a
 * write of the setting has been answered. */
export const SpeechWorkerInRust: React.FC<SpeechWorkerInRustProps> = React.memo(
  ({ descriptionMode = "tooltip", grouped = false }) => {
    const { t } = useTranslation();
    const { getSetting, updateSetting, isUpdating } = useSettings();
    const enabled = getSetting("speech_worker_in_rust") ?? false;
    const writing = isUpdating("speech_worker_in_rust");
    const [row, setRow] = useState<WorkerRow | null>(null);

    useEffect(() => {
      // The store shows a new value at once and writes it afterwards: asked
      // meanwhile, the backend would answer for the old one.
      if (writing) return;
      let current = true;
      commands
        .getSpeechWorkerRow()
        .then((now) => {
          if (current) setRow(now);
        })
        .catch(() => {
          // Without an answer the row shows its description.
        });
      return () => {
        current = false;
      };
    }, [enabled, writing]);

    // An answer the row doesn't know says nothing.
    const line = (row && LINE_TEXT[row]) ?? null;

    return (
      <ToggleSwitch
        checked={enabled}
        onChange={(next) => updateSetting("speech_worker_in_rust", next)}
        isUpdating={writing}
        // A switch that is on can always be turned off.
        disabled={row !== null && NOT_HERE.includes(row) && !enabled}
        label={t(`${TEXTS}.title`)}
        description={line ? t(line) : t(`${TEXTS}.description`)}
        // What holds now is said in the row: a tooltip would hide it.
        descriptionMode={line ? "inline" : descriptionMode}
        grouped={grouped}
      />
    );
  },
);
