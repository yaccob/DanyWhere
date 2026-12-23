// DanyWhere: the dictation between the end of its recording and its History
// entry (`danywhere_core::dictation_flow::in_progress`), as the newest row
// of History's list: its time, how far it is in the words a file being
// transcribed has, and its text once there is one. It has no control: it is
// no entry yet, and its entry takes its place.
import React from "react";
import { useTranslation } from "react-i18next";
import type { DictationInProgress } from "@/bindings";
import { TRANSCRIBE_PULSE } from "./HistoryEntryItem";
import { timeOfDay } from "./historyDays";

/** What the row says of `stage`; nothing once only the entry is to come. */
const stageKey = (stage: DictationInProgress["stage"]): string | null => {
  switch (stage) {
    case "transcribing":
      return "settings.history.transcribing";
    case "post_processing":
      return "settings.history.postProcessing";
    case "transcribed":
      return null;
  }
};

export const InProgressRow: React.FC<{
  dictation: DictationInProgress;
  /** The list stands beside an entry: its rows have no arrow then. */
  beside?: boolean;
}> = ({ dictation, beside = false }) => {
  const { t, i18n } = useTranslation();
  const key = stageKey(dictation.stage);
  return (
    <div
      data-history-in-progress
      aria-busy="true"
      // Its time stands under the entries' times, which follow their arrow,
      // or beside an entry the mark of the chosen one.
      className={`flex items-center gap-2 pe-4 py-2.5 text-sm min-w-0 ${
        beside ? "ps-3.5" : "ps-[34px]"
      }`}
    >
      <time
        dateTime={new Date(dictation.recorded_at * 1000).toISOString()}
        className="shrink-0 tabular-nums text-ink-2"
      >
        {timeOfDay(dictation.recorded_at, i18n.language)}
      </time>
      {dictation.text !== null && (
        <span dir="auto" className="min-w-0 flex-1 truncate text-start">
          {dictation.text}
        </span>
      )}
      {key !== null && (
        <span
          className={`italic truncate ${dictation.text === null ? "flex-1" : "shrink-0"}`}
          style={TRANSCRIBE_PULSE}
        >
          {t(key)}
        </span>
      )}
    </div>
  );
};
