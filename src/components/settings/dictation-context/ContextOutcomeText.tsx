// DanyWhere (user, 2026-12-08, "88": variant 1 of the sidecar's
// qa/2026-12-08_1554_auftrag-kontext-und-bekannte-begriffe.md): what the
// line "Context" of a History entry reads: its label, then how many earlier
// dictations went along, from where and since when, or "none." and why
// (`contextLine`). `EntryContextInfo` puts it into the row that opens the
// list of those dictations, or on a line of its own.
import React from "react";
import { useTranslation } from "react-i18next";
import type { EntryContextOutcome, HistoryEntry } from "@/bindings";
import { useOsType } from "@/hooks/useOsType";
import { ownRunIn } from "@/lib/bidi";
import { timeOnEntryDay } from "../history/stepLine";
import { contextLine, formatDuration } from "./contextOutcome";

const KEYS = "settings.history.context";

export const ContextOutcomeText: React.FC<{
  entry: Pick<HistoryEntry, "timestamp">;
  outcome: EntryContextOutcome;
}> = ({ entry, outcome }) => {
  const { t, i18n } = useTranslation();
  const language = i18n.language;
  const line = contextLine(outcome, useOsType() === "linux");

  /** What the line says after its label. */
  const said = (): string => {
    if (!line.sent) {
      // The units' words come from the language (`formatDuration`).
      const values: Record<string, string> = {};
      if (line.age) values.age = formatDuration(language, line.age);
      if (line.limit) values.limit = formatDuration(language, line.limit);
      return `${t(`${KEYS}.none`)} ${t(line.key, values)}`;
    }
    const counted = t(line.key, { count: line.count });
    if (line.oldestAt === null) return counted;
    // Its time on the entry's day, else its date, as the entry's other
    // lines; a run of its own in a sentence written from right to left.
    const time = timeOnEntryDay(entry, language)(line.oldestAt);
    const since = t(`${KEYS}.since`, { time: ownRunIn(counted, time) });
    return `${counted} ${since}`;
  };

  return (
    <span>
      <span className="font-medium">{t(`${KEYS}.label`)}</span>{" "}
      <span className="font-normal">{said()}</span>
    </span>
  );
};
