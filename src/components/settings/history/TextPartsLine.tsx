// DanyWhere: the parts an entry's text was made of, under its text in
// History, where its dictation had text pieces: what was spoken and each
// piece, in the dictation's order, each with where it came from
// (`HistoryEntry::text_parts`, `EntryTextPieces::shown_parts` of
// danywhere-core). Each went to the language model by itself.
import React from "react";
import { useTranslation } from "react-i18next";
import type { EntryPart } from "@/bindings";
import { partOrigin } from "./SentRequestView";

export interface TextPartsLineProps {
  /** The entry's parts; none or absent: nothing shows. */
  parts: readonly EntryPart[] | undefined;
}

export const TextPartsLine: React.FC<TextPartsLineProps> = ({ parts }) => {
  const { t } = useTranslation();
  if (parts === undefined || parts.length === 0) return null;
  return (
    <div className="w-full text-sm py-1">
      <span className="font-medium text-ink-2">
        {t("settings.history.textParts.label")}
      </span>
      <ol className="flex flex-col gap-0.5 ps-3">
        {parts.map((part, index) => (
          <li
            key={index}
            dir="auto"
            className="whitespace-pre-wrap break-words"
          >
            <span className="text-ink-3">
              {t("settings.history.textParts.item", {
                origin: partOrigin(t, part.spoken, part.app),
              })}
            </span>{" "}
            {part.text}
          </li>
        ))}
      </ol>
    </div>
  );
};
